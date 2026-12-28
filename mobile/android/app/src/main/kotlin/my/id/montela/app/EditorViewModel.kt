package my.id.montela.app

import android.content.ContentResolver
import android.content.Context
import android.graphics.Bitmap
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.media.MediaRecorder
import android.os.Build
import android.provider.OpenableColumns
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import java.nio.ByteBuffer
import java.util.UUID
import kotlin.math.cos
import kotlin.math.roundToLong
import kotlin.math.sin
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import uniffi.montela_mobile.MontelaEngine
import uniffi.montela_mobile.svgToPng

private const val TAG = "MontelaEditor"

/**
 * State + logic editor inti: import media, susun clip di timeline, preview
 * frame, export -- lapisan yang MENGGANTIKAN `EnginePreviewScreen` proof-of-
 * concept sebelumnya (lihat riwayat commit `ae9b8db`/`d601048`), sekarang
 * jadi editor sungguhan meski masih versi paling dasar (BELUM ada
 * transform/keyframe/transisi/efek -- lihat catatan di [EditorModel.kt]).
 *
 * Mirror peran gabungan `Timeline.tsx` + `engineClient.ts` + `*Import.tsx`
 * sisi web/desktop, tapi disederhanakan jadi satu ViewModel karena scope
 * Fase ini cuma inti (import + timeline + preview), bukan port 1:1 fitur
 * lengkap web yang py ribuan baris (lihat docs/mobile-architecture.md).
 */
class EditorViewModel(private val appContext: Context) : ViewModel() {

    /** Ukuran video per project, dipilih saat project dibuat. */
    var outputWidth by mutableStateOf(1080)
        private set
    var outputHeight by mutableStateOf(1920)
        private set

    private var engine = newEngine(1080, 1920)
    private var projectBackground = "Empty"

    private fun newEngine(width: Int, height: Int) =
        MontelaEngine("Montela Project", width.toUInt(), height.toUInt())

    /** Beranda (daftar project) sedang tampil, bukan editor. */
    var showHome by mutableStateOf(true)
        private set

    var tracks by mutableStateOf<List<UiTrack>>(emptyList())
        private set
    var importedMedia by mutableStateOf<List<ImportedMedia>>(emptyList())
        private set
    var selectedClipId by mutableStateOf<String?>(null)
        private set
    var playheadUs by mutableStateOf(0L)
        private set
    var previewBitmap by mutableStateOf<Bitmap?>(null)
        private set

    /** Kalau ada, ketukan berikutnya di preview mengambil warnanya. */
    var pipette by mutableStateOf<((Int) -> Unit)?>(null)
    var statusMessage by mutableStateOf<String?>(null)
        private set

    /** Klip yang layar crop isi medianya sedang terbuka. */
    var cropping by mutableStateOf<String?>(null)
    var isBusy by mutableStateOf(false)
        private set
    val exportProgress: Float? get() = ExportJob.progress

    /** Total durasi timeline saat ini (microseconds), dihitung dari engine
     * (bukan dihitung ulang manual di Kotlin) -- satu sumber kebenaran sama
     * seperti `duration()` dipanggil di `wasm_api`/Tauri command sisi
     * web/desktop. */
    var durationUs by mutableStateOf(0L)
        private set

    /** Hasil export terakhir, ditampilkan di halaman export. */
    val exported: SavedVideo? get() = ExportJob.result

    fun clearExported() {
        ExportJob.clearResult()
    }

    private val fontStore = FontStore(appContext)
    val fontCatalog: List<FontEntry> get() = fontStore.catalog
    var downloadingFont by mutableStateOf<String?>(null)
        private set
    var fontError by mutableStateOf<String?>(null)
        private set

    fun isFontDownloaded(entry: FontEntry) = fontStore.isDownloaded(entry)

    /** Unduh (kalau perlu), daftarkan ke engine, lalu pasang di klip teks terpilih. */
    fun applyFont(entry: FontEntry, onDone: () -> Unit) {
        if (downloadingFont != null) return
        val clipId = selectedClipId
        downloadingFont = entry.name
        fontError = null
        viewModelScope.launch {
            try {
                val family = withContext(Dispatchers.IO) {
                    fontStore.fetch(entry).map { engine.registerFont(it.readBytes()) }.first()
                }
                if (selectedClipId == clipId) updateText { it.copy(font = family) }
                onDone()
            } catch (e: Exception) {
                Log.w(TAG, "Gagal memuat font ${entry.name}", e)
                fontError = "Gagal mengunduh font. Cek koneksi internet."
            } finally {
                downloadingFont = null
            }
        }
    }

    private val storage = ProjectStorage(appContext)

    /** ID project yang sedang dibuka di folder `montela-projects/` -- null
     * berarti project belum pernah disimpan (save pertama akan membuat ID
     * baru, lihat [saveProject]). */
    var currentProjectId by mutableStateOf<String?>(null)
        private set
    var currentProjectName by mutableStateOf("Montela Project")
        private set
    var savedProjects by mutableStateOf<List<SavedProjectInfo>>(emptyList())
        private set

    var isPlaying by mutableStateOf(false)
        private set
    private var playJob: Job? = null
    private var renderJob: Job? = null
    private var renderVersion = 0

    private val mediaDir = java.io.File(appContext.filesDir, "montela-media")
    private val audio = AudioPlayback()

    private val saveMutex = Mutex()
    private var autosaveJob: Job? = null

    private val undoStack = ArrayDeque<List<UiTrack>>()
    private val redoStack = ArrayDeque<List<UiTrack>>()
    /** Timeline terakhir yang sudah masuk riwayat. */
    private var committed: List<UiTrack> = emptyList()
    private var lastEditMs = 0L
    var canUndo by mutableStateOf(false)
        private set
    var canRedo by mutableStateOf(false)
        private set

    init {
        // Media sesi lama yang tidak disimpan sudah tidak dirujuk siapa pun.
        // Ekspor yang masih jalan (layar sempat ditutup) masih membaca media ini.
        if (ExportJob.progress == null) mediaDir.deleteRecursively()
        mediaDir.mkdirs()
        refreshSavedProjects()
        // Font yang pernah diunduh didaftarkan lagi (registry engine hanya di memori).
        for (file in fontStore.downloadedFiles()) {
            try {
                engine.registerFont(file.readBytes())
            } catch (e: Exception) {
                Log.w(TAG, "Gagal mendaftarkan font ${file.path}", e)
            }
        }
    }

    fun refreshSavedProjects() {
        savedProjects = storage.listProjects()
    }

    fun renameProject(newName: String) {
        currentProjectName = newName
        scheduleAutosave()
    }

    /**
     * Simpan project saat ini ke penyimpanan lokal (lihat [ProjectStorage]).
     * Source media yang BELUM pernah disimpan untuk project ini (mis. baru
     * diimport sejak save terakhir) diambil ulang bytes-nya dari URI
     * `content://` asli lewat [ContentResolver] -- makanya [importedMedia]
     * menyimpan [ImportedMedia.sourceUri] (lihat [EditorModel.kt]), bukan
     * cuma `sourceId`, supaya save bisa dipanggil kapan saja tanpa perlu
     * menyimpan SEMUA bytes di memori sejak awal import.
     */
    fun saveProject() {
        autosaveJob?.cancel()
        viewModelScope.launch {
            if (persist(force = true)) statusMessage = "Project tersimpan: $currentProjectName"
        }
    }

    private fun scheduleAutosave() {
        autosaveJob?.cancel()
        autosaveJob = viewModelScope.launch {
            delay(1_000L)
            persist()
        }
    }

    /** Tulis dulu perubahan yang masih menunggu, sebelum ganti project. */
    private fun flushAutosave() {
        if (autosaveJob?.isActive != true) return
        autosaveJob?.cancel()
        viewModelScope.launch { persist() }
    }

    /** State diambil sebelum suspend pertama, jadi aman dipanggil tepat sebelum ganti project. */
    private suspend fun persist(force: Boolean = false): Boolean {
        if (!force && currentProjectId == null && tracks.all { it.clips.isEmpty() }) return false
        val id = currentProjectId ?: "proj-${System.currentTimeMillis()}".also { currentProjectId = it }
        val name = currentProjectName
        val projectJson = JSONObject(toProjectJson()).apply { put("name", name) }.toString()
        val media = importedMedia
        val width = outputWidth
        val height = outputHeight
        val cover = tracks.filter { it.kind == MediaKind.VIDEO }
            .flatMap { it.clips }.minByOrNull { it.startAtUs }?.sourceId
        return try {
            saveMutex.withLock {
                withContext(Dispatchers.IO) { storage.saveProject(id, name, projectJson, media, width, height, cover) }
            }
            refreshSavedProjects()
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.e(TAG, "Gagal simpan project", e)
            statusMessage = "Gagal simpan: ${e.message ?: e.javaClass.simpleName}"
            false
        }
    }

    /**
     * Buka project tersimpan [projectId]: register ulang semua source dari
     * bytes yang disalin di folder `sources/` (lihat [ProjectStorage]), lalu
     * load timeline JSON-nya ke [engine] dan bangun ulang state [tracks] UI
     * dari JSON yang sama (lihat [parseTracksFromProjectJson] kenapa ini
     * perlu dilakukan manual, bukan otomatis ikut [MontelaEngine.loadProjectJson]).
     */
    fun loadProject(projectId: String) {
        if (isBusy) return
        if (projectId == currentProjectId) {
            showHome = false
            return
        }
        flushAutosave()
        viewModelScope.launch {
            isBusy = true
            statusMessage = null
            try {
                val loaded = withContext(Dispatchers.IO) { storage.loadProject(projectId) }
                pause()
                val next = newEngine(loaded.width, loaded.height)
                for (media in loaded.importedMedia) {
                    media.localPath?.let { next.registerSourcePath(media.sourceId, it) }
                }
                next.loadProjectJson(loaded.projectJson)
                engine = next
                projectBackground = JSONObject(loaded.projectJson).optString("background", "Empty")
                outputWidth = loaded.width
                outputHeight = loaded.height
                previewBitmap = null
                tracks = parseTracksFromProjectJson(loaded.projectJson)
                markers = JSONObject(loaded.projectJson).optJSONArray("markers")
                    ?.let { list -> List(list.length()) { list.getLong(it) } }.orEmpty()
                // Ukuran video dibaca ulang: project lama menyimpan ukuran sebelum diputar.
                importedMedia = loaded.importedMedia.map { media ->
                    val path = media.localPath
                    if (media.kind != MediaKind.VIDEO || path == null) return@map media
                    val (w, h) = probeSize(path, media.kind)
                    if (w > 0 && h > 0) media.copy(width = w, height = h) else media
                }
                currentProjectId = projectId
                currentProjectName = loaded.projectName
                resetHistory()
                selectedClipId = null
                durationUs = engine.duration()
                playheadUs = 0L
                renderAtPlayhead()
                showHome = false
            } catch (e: Exception) {
                Log.e(TAG, "Gagal buka project $projectId", e)
                statusMessage = "Gagal buka project: ${e.message ?: e.javaClass.simpleName}"
            } finally {
                isBusy = false
            }
        }
    }

    /** Kembali ke beranda; perubahan yang belum tersimpan ditulis dulu. */
    fun goHome() {
        if (isBusy) return
        pause()
        flushAutosave()
        refreshSavedProjects()
        showHome = true
    }

    /** Nomor terkecil yang belum dipakai sebagai nama project. */
    fun nextProjectName(): String {
        val used = savedProjects.map { it.name }.toSet()
        return generateSequence(1) { it + 1 }.map { it.toString() }.first { it !in used }
    }

    /** [background]: nama varian `Background` di engine. */
    fun newProject(name: String, width: Int, height: Int, background: String) {
        if (isBusy) return
        flushAutosave()
        val title = name.trim().ifBlank { nextProjectName() }
        resetProject(title, width, height)
        projectBackground = background
        engine.loadProjectJson(toProjectJson())
        showHome = false
        renderAtPlayhead()
        // Langsung tersimpan supaya muncul di beranda.
        viewModelScope.launch { persist(force = true) }
    }

    private fun resetProject(name: String, width: Int, height: Int) {
        pause()
        engine = newEngine(width, height)
        outputWidth = width
        outputHeight = height
        previewBitmap = null
        tracks = emptyList()
        importedMedia = emptyList()
        markers = emptyList()
        selectedClipId = null
        currentProjectId = null
        currentProjectName = name
        durationUs = 0L
        playheadUs = 0L
        resetHistory()
    }

    fun deleteSavedProject(projectId: String) {
        if (ExportJob.progress != null && ExportJob.projectId == projectId) {
            statusMessage = "Project ini sedang diekspor"
            return
        }
        if (currentProjectId == projectId) {
            autosaveJob?.cancel()
            resetProject("Montela Project", 1080, 1920)
        }
        storage.deleteProject(projectId)
        refreshSavedProjects()
    }

    /**
     * Import satu file (video/gambar/audio) dari [uri] yang dipilih lewat
     * `ActivityResultContracts.GetContent` (lihat [MediaPickers]). Baca
     * SELURUH bytes-nya (lewat [ContentResolver], Android tidak expose path
     * filesystem langsung untuk URI content:// scoped storage), lalu
     * daftarkan ke [MontelaEngine.registerSource] -- sama pola seperti
     * `VideoImport.tsx` sisi web baca `File` jadi `ArrayBuffer` sebelum
     * diteruskan ke WASM.
     *
     * Dijalankan di [Dispatchers.IO] (baca file + decode metadata bisa
     * lambat untuk file besar) supaya tidak nge-block UI thread Compose.
     */
    /** Satu tap: salin media ke folder app, daftarkan ke engine, taruh di timeline. */
    fun importMedia(uri: Uri) {
        if (isBusy) return
        pause()
        isBusy = true
        statusMessage = null
        viewModelScope.launch {
            try {
                val media = withContext(Dispatchers.IO) { readAndRegisterMedia(uri) }
                importedMedia = importedMedia + media
                addClipToTimeline(media)
            } catch (e: Exception) {
                Log.e(TAG, "Gagal import media dari $uri", e)
                statusMessage = "Gagal import: ${e.message ?: e.javaClass.simpleName}"
            } finally {
                isBusy = false
            }
        }
    }

    /** Foto/video untuk mengisi teks atau bentuk, lalu layar crop dibuka. */
    fun importFillMedia(uri: Uri, clipId: String, fill: UiFill) {
        if (isBusy) return
        pause()
        isBusy = true
        statusMessage = null
        viewModelScope.launch {
            try {
                val media = withContext(Dispatchers.IO) { readAndRegisterMedia(uri) }
                require(media.kind == MediaKind.IMAGE || media.kind == MediaKind.VIDEO) { "bukan foto atau video" }
                importedMedia = importedMedia + media
                updateClip(clipId) { it.copy(fill = fill.copy(kind = "Media", media = UiFillMedia(media.sourceId))) }
                cropping = clipId
            } catch (e: Exception) {
                Log.e(TAG, "Gagal import isi media dari $uri", e)
                statusMessage = "Gagal import: ${e.message ?: e.javaClass.simpleName}"
            } finally {
                isBusy = false
            }
        }
    }

    fun mediaOf(sourceId: String) = importedMedia.find { it.sourceId == sourceId }

    /** Lebar/tinggi bidang teks atau bentuk, untuk rasio layar crop. */
    fun fillRatio(clipId: String, localUs: Long): Float {
        val start = tracks.flatMap { it.clips }.find { it.id == clipId }?.startAtUs ?: 0L
        val size = runCatching { engine.fillSize(clipId, start + localUs) }.getOrNull()
        val width = size?.getOrNull(0)?.toFloat() ?: outputWidth.toFloat()
        val height = size?.getOrNull(1)?.toFloat() ?: outputHeight.toFloat()
        return width / height.coerceAtLeast(1f)
    }

    private fun readAndRegisterMedia(uri: Uri): ImportedMedia {
        val resolver = appContext.contentResolver
        val (displayName, mimeType) = queryNameAndMime(resolver, uri)
        val original = extensionFromNameOrMime(displayName, mimeType)
        // SVG disimpan sebagai PNG transparan.
        val vector = original == "svg" || mimeType == "image/svg+xml"
        // GIF jadi gambar diam PNG, HEIC jadi JPEG: format yang pasti dibaca engine.
        val gif = original == "gif" || mimeType == "image/gif"
        val heic = original == "heic" || original == "heif" || mimeType == "image/heic" || mimeType == "image/heif"
        // AVIF dibaca Android 12 ke atas; disimpan sebagai PNG (transparansi tetap).
        val avif = original == "avif" || mimeType == "image/avif"
        val extension = when {
            vector || gif || avif -> "png"
            heic -> "jpg"
            else -> original
        }
        val kind = kindFromExtension(extension)
        val sourceId = "src-${UUID.randomUUID()}"

        val file = java.io.File(mediaDir, "$sourceId.$extension")
        val input = resolver.openInputStream(uri)
            ?: throw IllegalStateException("tidak bisa membuka stream untuk $uri")
        input.use { source ->
            when {
                vector -> file.writeBytes(svgToPng(source.readBytes(), 2048u))
                gif || heic || avif -> {
                    val bitmap = android.graphics.BitmapFactory.decodeStream(source)
                        ?: throw IllegalStateException(
                            if (avif) "AVIF butuh Android 12 ke atas" else "gambar tidak bisa dibaca",
                        )
                    val format = if (heic) Bitmap.CompressFormat.JPEG else Bitmap.CompressFormat.PNG
                    file.outputStream().use { bitmap.compress(format, 95, it) }
                }
                else -> file.outputStream().use { source.copyTo(it) }
            }
        }

        val durationUs = if (kind == MediaKind.IMAGE) appContext.imageDurationUs else probeDurationUs(uri)
        if (kind == MediaKind.IMAGE) applyPhotoOrientation(file, extension)
        engine.registerSourcePath(sourceId, file.absolutePath)
        val (width, height) = probeSize(file.absolutePath, kind)

        return ImportedMedia(
            sourceId = sourceId,
            displayName = displayName,
            extension = extension,
            durationUs = durationUs,
            kind = kind,
            localPath = file.absolutePath,
            width = width,
            height = height,
        )
    }

    /** Foto kamera menyimpan orientasi di EXIF; engine tidak membacanya, jadi diputar di sini. */
    private fun applyPhotoOrientation(file: java.io.File, extension: String) {
        if (extension.lowercase() !in listOf("jpg", "jpeg")) return
        try {
            val orientation = android.media.ExifInterface(file.absolutePath)
                .getAttributeInt(android.media.ExifInterface.TAG_ORIENTATION, 1)
            val matrix = android.graphics.Matrix()
            when (orientation) {
                2 -> matrix.postScale(-1f, 1f)
                3 -> matrix.postRotate(180f)
                4 -> matrix.postScale(1f, -1f)
                5 -> { matrix.postRotate(90f); matrix.postScale(-1f, 1f) }
                6 -> matrix.postRotate(90f)
                7 -> { matrix.postRotate(270f); matrix.postScale(-1f, 1f) }
                8 -> matrix.postRotate(270f)
                else -> return
            }
            val source = android.graphics.BitmapFactory.decodeFile(file.absolutePath) ?: return
            val turned = Bitmap.createBitmap(source, 0, 0, source.width, source.height, matrix, true)
            file.outputStream().use { turned.compress(Bitmap.CompressFormat.JPEG, 95, it) }
        } catch (e: Exception) {
            Log.w(TAG, "Gagal memutar foto ${file.path}", e)
        } catch (e: OutOfMemoryError) {
            Log.w(TAG, "Foto terlalu besar untuk diputar ${file.path}", e)
        }
    }

    private fun probeSize(path: String, kind: MediaKind): Pair<Int, Int> = when (kind) {
        MediaKind.IMAGE -> {
            val options = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
            android.graphics.BitmapFactory.decodeFile(path, options)
            options.outWidth to options.outHeight
        }
        MediaKind.VIDEO -> {
            val retriever = MediaMetadataRetriever()
            try {
                retriever.setDataSource(path)
                val w = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull() ?: 0
                val h = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull() ?: 0
                // Video HP sering disimpan miring; engine menampilkannya sudah diputar.
                val rotation = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)?.toIntOrNull() ?: 0
                if (rotation % 180 != 0) h to w else w to h
            } catch (e: Exception) {
                Log.w(TAG, "Gagal probe ukuran $path", e)
                0 to 0
            } finally {
                retriever.release()
            }
        }
        MediaKind.AUDIO, MediaKind.TEXT, MediaKind.SHAPE -> 0 to 0
    }

    /** Skala supaya media pas di kanvas, lalu taruh di tengah. */
    private fun fitToCanvas(clip: UiClip, media: ImportedMedia?): UiClip {
        if (media == null || media.width <= 0 || media.height <= 0) {
            return clip.copy(transformPositionX = 0.0, transformPositionY = 0.0, transformScale = 1.0)
        }
        val (width, height) = clip.framing.sizeOf(media.width, media.height)
        val scale = minOf(outputWidth / width, outputHeight / height)
        return clip.copy(
            transformPositionX = (outputWidth - width * scale) / 2,
            transformPositionY = (outputHeight - height * scale) / 2,
            transformScale = scale,
        )
    }

    private fun queryNameAndMime(resolver: ContentResolver, uri: Uri): Pair<String, String?> {
        var name = uri.lastPathSegment ?: "media"
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (idx >= 0 && cursor.moveToFirst()) {
                cursor.getString(idx)?.let { name = it }
            }
        }
        return name to resolver.getType(uri)
    }

    private fun extensionFromNameOrMime(name: String, mimeType: String?): String {
        val fromName = name.substringAfterLast('.', missingDelimiterValue = "")
        if (fromName.isNotEmpty() && fromName.length <= 5) return fromName.lowercase()
        // Fallback dari MIME type kalau nama file tidak punya ekstensi jelas
        // (bisa terjadi untuk URI content:// tertentu, mis. dari Google Photos).
        return when {
            mimeType == null -> "mp4"
            mimeType.contains("mp4") -> "mp4"
            mimeType.contains("webm") -> "webm"
            mimeType.contains("quicktime") -> "mov"
            mimeType.contains("png") -> "png"
            mimeType.contains("jpeg") || mimeType.contains("jpg") -> "jpg"
            mimeType.contains("mpeg") || mimeType.contains("mp3") -> "mp3"
            mimeType.contains("wav") -> "wav"
            mimeType.contains("aac") -> "aac"
            else -> "mp4"
        }
    }

    private fun kindFromExtension(extension: String): MediaKind = when (extension.lowercase()) {
        "mp4", "mov", "webm", "mkv", "avi", "3gp" -> MediaKind.VIDEO
        "png", "jpg", "jpeg", "webp", "bmp" -> MediaKind.IMAGE
        "mp3", "wav", "aac", "m4a", "ogg", "flac" -> MediaKind.AUDIO
        else -> MediaKind.VIDEO
    }

    /** Pakai [MediaMetadataRetriever] (API Android bawaan) untuk baca durasi
     * asli video/audio -- TIDAK lewat engine Rust, karena source belum tentu
     * ter-decode penuh di titik ini & engine tidak expose "durasi source
     * mentah" secara terpisah dari durasi clip timeline (lihat `media/mod.rs`:
     * `SourceRegistry` fokus ke decode frame-by-frame, bukan metadata query). */
    private fun probeDurationUs(uri: Uri): Long {
        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(appContext, uri)
            val ms = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 5_000L
            ms * 1_000L
        } catch (e: Exception) {
            Log.w(TAG, "Gagal probe durasi $uri, pakai default 5 detik", e)
            5_000_000L
        } finally {
            retriever.release()
        }
    }

    /**
     * Tambahkan clip baru dari [media] ke track yang ada bernama sesuai
     * jenisnya (dibuat otomatis kalau belum ada), diletakkan menempel di
     * akhir clip terakhir pada track itu (append, bukan insert manual posisi
     * -- UI geser/trim ada di [moveClip]/[trimClip] untuk penyesuaian lebih
     * lanjut, sama alur seperti drag n drop di `Timeline.tsx` web).
     */
    fun addClipToTimeline(media: ImportedMedia) {
        val trackKind = if (media.kind == MediaKind.AUDIO) MediaKind.AUDIO else MediaKind.VIDEO
        val existing = tracks.find { it.kind == trackKind }
        val track = existing ?: UiTrack(
            id = "track-${UUID.randomUUID()}",
            kind = trackKind,
            name = if (trackKind == MediaKind.AUDIO) "Audio" else "Video",
        )
        val startAt = track.clips.maxOfOrNull { it.startAtUs + it.durationUs } ?: 0L
        val clip = fitToCanvas(UiClip(
            id = "clip-${UUID.randomUUID()}",
            sourceId = media.sourceId,
            startAtUs = startAt,
            durationUs = media.durationUs,
        ), media)
        val updatedTrack = track.copy(clips = track.clips + clip)
        tracks = if (existing != null) {
            tracks.map { if (it.id == track.id) updatedTrack else it }
        } else {
            // Baris video baru diletakkan di belakang teks.
            val text = tracks.indexOfFirst { it.kind == MediaKind.TEXT }
            val at = if (trackKind == MediaKind.VIDEO && text >= 0) text else tracks.size
            tracks.toMutableList().apply { add(at, updatedTrack) }
        }
        selectedClipId = null
        syncEngineAndRender()
        seekTo(startAt)
    }

    /** Tambah klip teks 3 detik di playhead, pada track teks yang masih kosong di situ. */
    /** Batas ukuran teks mengikuti ukuran project. */
    val textSizeRange: ClosedFloatingPointRange<Float>
        get() = minOf(outputWidth, outputHeight).let { it * 0.02f..it * 0.4f }

    fun addText(content: String) {
        if (isBusy || content.isBlank()) return
        pause()
        val start = playheadUs
        val duration = appContext.textDurationUs
        val free = tracks.find { track ->
            track.kind == MediaKind.TEXT &&
                track.clips.none { start < it.startAtUs + it.durationUs && it.startAtUs < start + duration }
        }
        val track = free ?: UiTrack("track-${UUID.randomUUID()}", MediaKind.TEXT, "Teks")
        val id = "clip-${UUID.randomUUID()}"
        val clip = UiClip(
            id = id,
            sourceId = "text:$id",
            startAtUs = start,
            durationUs = duration,
            text = UiText(content, size = minOf(outputWidth, outputHeight) * 0.09f),
        )
        val updated = track.copy(clips = track.clips + clip)
        tracks = if (free != null) tracks.map { if (it.id == track.id) updated else it } else tracks + updated
        selectedClipId = id
        syncEngineAndRender()
    }

    /** Tambah klip bentuk vektor di playhead, di baris bentuk yang kosong atau baris baru. */
    fun addShape(preset: ShapePreset) = addShapeClip(
        UiShape(preset.path, stretch = preset.stretch).let {
            if (preset.line) it.copy(fill = null, stroke = 0xFFFFFFFF.toInt()) else it
        },
    )

    /** [x], [y]: geser dari tengah kanvas, dalam pixel output. */
    fun addShapeClip(shape: UiShape, x: Double = 0.0, y: Double = 0.0) {
        if (isBusy) return
        pause()
        val start = playheadUs
        val duration = appContext.textDurationUs
        val free = tracks.find { track ->
            track.kind == MediaKind.SHAPE &&
                track.clips.none { start < it.startAtUs + it.durationUs && it.startAtUs < start + duration }
        }
        val track = free ?: UiTrack("track-${UUID.randomUUID()}", MediaKind.SHAPE, "Bentuk")
        val id = "clip-${UUID.randomUUID()}"
        val clip = UiClip(
            id = id,
            sourceId = "shape:$id",
            startAtUs = start,
            durationUs = duration,
            shape = shape,
            transformPositionX = x,
            transformPositionY = y,
        )
        val updated = track.copy(clips = track.clips + clip)
        tracks = if (free != null) tracks.map { if (it.id == track.id) updated else it } else tracks + updated
        selectedClipId = id
        syncEngineAndRender()
    }

    /** Klip yang disembunyikan dari preview selagi titiknya diedit. */
    private var hiddenClipId: String? = null

    fun hideFromPreview(clipId: String?) {
        hiddenClipId = clipId
        try {
            engine.loadProjectJson(toProjectJson())
            renderAtPlayhead()
        } catch (e: Exception) {
            Log.e(TAG, "Gagal memuat ulang preview", e)
        }
    }

    /** Terapkan hasil edit titik; rotasi dan skala sudah menyatu di path-nya. */
    fun replaceShape(clipId: String, shape: UiShape, x: Double, y: Double) {
        lastEditMs = 0L
        selectedClipId = clipId
        // Bentuk selalu di tengah frame-nya, jadi geseran pusatnya dipindah ke posisi klip.
        updateSelected { clip ->
            clip.copy(shape = shape).mapPoses { pose ->
                val angle = Math.toRadians(pose.rotation)
                pose.copy(
                    x = pose.x + pose.scale * (x * cos(angle) - y * sin(angle)),
                    y = pose.y + pose.scale * (x * sin(angle) + y * cos(angle)),
                )
            }
        }
    }

    /** Ukuran frame klip sebelum di-scale: teks dan bentuk selebar kanvas. */
    fun frameSize(clip: UiClip): Pair<Double, Double> {
        val canvas = outputWidth.toDouble() to outputHeight.toDouble()
        if (clip.text != null || clip.shape != null) return canvas
        val media = importedMedia.find { it.sourceId == clip.sourceId } ?: return canvas
        if (media.width <= 0 || media.height <= 0) return canvas
        return clip.framing.sizeOf(media.width, media.height)
    }

    private fun localOffset(clip: UiClip) = (playheadUs - clip.startAtUs).coerceIn(0L, clip.durationUs)

    private fun updateClip(clipId: String, change: (UiClip) -> UiClip) {
        val track = tracks.find { t -> t.clips.any { it.id == clipId } } ?: return
        val clip = track.clips.first { it.id == clipId }
        val updated = change(clip)
        if (updated != clip) replaceClip(track.id, updated)
    }

    /** Ubah posisi klip pada waktu playhead. */
    fun setPose(clipId: String, change: (Pose) -> Pose) = updateClip(clipId) { clip ->
        val offset = localOffset(clip)
        clip.withPose(offset, change(clip.poseAt(offset)))
    }

    /** Pasang animasi ([slot] 0 masuk, 1 keluar, 2 berulang) lalu putar sebagai contoh. */
    fun setAnim(clipId: String, slot: Int, anim: UiAnim?) {
        pause()
        updateClip(clipId) { it.withAnim(slot, anim) }
        val clip = tracks.flatMap { it.clips }.find { it.id == clipId } ?: return
        if (anim == null) return
        seekTo(clip.startAtUs + if (slot == 1) clip.durationUs - clip.animLength(anim) else 0L)
        togglePlay()
    }

    fun setAnimDuration(clipId: String, slot: Int, durationUs: Long) = updateClip(clipId) {
        val current = when (slot) {
            0 -> it.animIn
            1 -> it.animOut
            else -> it.animLoop
        }
        it.withAnim(slot, current?.copy(durationUs = durationUs))
    }

    private fun UiClip.withAnim(slot: Int, anim: UiAnim?) = when (slot) {
        0 -> copy(animIn = anim)
        1 -> copy(animOut = anim)
        else -> copy(animLoop = anim)
    }

    /** Pasang animasi per huruf lalu putar sebagai contoh. */
    fun setTextAnim(clipId: String, anim: UiTextAnim?) {
        pause()
        updateClip(clipId) { it.copy(textAnim = anim) }
        val clip = tracks.flatMap { it.clips }.find { it.id == clipId } ?: return
        if (anim == null) return
        seekTo(clip.startAtUs)
        togglePlay()
    }

    /** Ubah durasi/penandanya tanpa memutar. */
    fun setTextAnimValue(clipId: String, anim: UiTextAnim) {
        pause()
        updateClip(clipId) { it.copy(textAnim = anim) }
    }

    /** Ubah animasi jadi penanda biasa supaya bisa diedit satu per satu. */
    fun bakeAnim(clipId: String) {
        lastEditMs = 0L
        updateClip(clipId) { clip ->
            val (w, h) = frameSize(clip)
            clip.baked(w, h, outputWidth.toDouble(), outputHeight.toDouble(), editable = true)
        }
    }

    fun toggleKey(clipId: String) {
        pause()
        lastEditMs = 0L
        updateClip(clipId) { it.toggleKey(localOffset(it)) }
    }

    /** [atUs]: penanda awal rentang; null = semua penanda. */
    fun setKeyCurve(clipId: String, atUs: Long?, curve: Curve) = updateClip(clipId) { clip ->
        clip.copy(keys = clip.keys.map { if (atUs == null || it.atUs == atUs) it.copy(curve = curve) else it })
    }

    fun jumpKey(clipId: String, forward: Boolean) {
        val clip = tracks.flatMap { it.clips }.find { it.id == clipId } ?: return
        val times = clip.keys.map { clip.startAtUs + it.atUs }
            .filter { it in clip.startAtUs..clip.startAtUs + clip.durationUs }
        val target = if (forward) times.firstOrNull { it > playheadUs + KEY_SNAP_US }
        else times.lastOrNull { it < playheadUs - KEY_SNAP_US }
        target?.let { seekTo(it) }
    }

    /** Salinan klip tepat sesudahnya; kalau di situ terisi, di baris baru. */
    fun duplicateClip(clipId: String) = insert(gather(setOf(clipId)), 0L, newRow = true)

    fun updateShape(change: (UiShape) -> UiShape) {
        updateSelected { clip -> clip.shape?.let { clip.copy(shape = change(it)) } ?: clip }
    }

    /** Ubah properti klip terpilih (volume, efek). */
    fun updateSelected(change: (UiClip) -> UiClip) {
        val track = tracks.find { t -> t.clips.any { it.id == selectedClipId } } ?: return
        val clip = track.clips.first { it.id == selectedClipId }
        val updated = change(clip)
        if (updated != clip) replaceClip(track.id, updated)
    }

    /**
     * Ganti kecepatan klip terpilih. Bagian file yang dipakai tetap, jadi panjang
     * klip berubah; klip sebaris yang menempel ikut bergeser dan tidak tertimpa.
     */
    fun setSpeed(speed: Float) {
        if (isBusy) return
        val track = tracks.find { t -> t.clips.any { it.id == selectedClipId } } ?: return
        val clip = track.clips.first { it.id == selectedClipId }
        if (speed == clip.speed) return
        pause()
        val duration = (clip.durationUs * (clip.speed.toDouble() / speed)).roundToLong().coerceAtLeast(MIN_CLIP_US)
        val ratio = duration.toDouble() / clip.durationUs
        val keys = clip.keys.map { it.copy(atUs = (it.atUs * ratio).roundToLong()) }
        val updated = clip.copy(speed = speed, durationUs = duration, keys = keys)
        lastEditMs = 0L
        val clips = pushOverlaps(replaceAndClose(track.clips, clip, listOf(updated)))
        tracks = tracks.map { if (it.id == track.id) it.copy(clips = clips) else it }
        syncEngineAndRender()
    }

    /** Putar/balik/potong klip terpilih; ukurannya dipaskan lagi ke kanvas. */
    fun setFraming(framing: UiFraming) {
        updateSelected { clip ->
            val updated = clip.copy(framing = framing)
            val old = clip.framing
            // Balik saja tidak mengubah bentuk, posisi user dibiarkan.
            val sameShape = framing.turns == old.turns &&
                framing.left + framing.right == old.left + old.right &&
                framing.top + framing.bottom == old.top + old.bottom
            if (sameShape) updated
            else fitToCanvas(updated, importedMedia.find { it.sourceId == clip.sourceId })
        }
    }

    /** Ubah isi/gaya klip teks terpilih. */
    fun updateText(change: (UiText) -> UiText) {
        val track = tracks.find { t -> t.clips.any { it.id == selectedClipId } } ?: return
        val clip = track.clips.first { it.id == selectedClipId }
        val text = clip.text ?: return
        val next = change(text)
        var style = clip.style
        if (next.size != text.size && text.size > 0f) style = style?.resized(next.size / text.size)
        replaceClip(track.id, clip.copy(text = next, style = style).liftTextStyle())
    }

    /** Gaya teks siap pakai: border dan bayangan lama ikut diganti. */
    fun applyTextPreset(change: (UiText) -> UiText) {
        updateSelected { clip -> clip.text?.let { clip.copy(text = change(it), style = null, fill = null).liftTextStyle() } ?: clip }
    }

    fun selectClip(clipId: String?) {
        if (isRecording) return
        // Saat pilih banyak, ketuk klip menambah/mengurangi; ketuk kosong membatalkan.
        if (multiSelection.isNotEmpty()) {
            if (clipId == null) clearSelection() else toggleMulti(clipId)
            return
        }
        selectedClipId = clipId
    }

    /** Klip yang dipilih sekaligus; kosong = mode biasa (satu klip). */
    var multiSelection by mutableStateOf<Set<String>>(emptySet())
        private set

    private class Copied(val clip: UiClip, val track: UiTrack)

    private var clipboard by mutableStateOf<List<Copied>>(emptyList())
    val clipboardSize: Int get() = clipboard.size

    fun targetIds(): Set<String> = multiSelection.ifEmpty { setOfNotNull(selectedClipId) }

    fun toggleMulti(clipId: String) {
        if (isRecording) return
        val current = targetIds()
        // Ketuk pertama pada klip yang sudah terpilih tetap menandainya.
        multiSelection = if (multiSelection.isNotEmpty() && clipId in current) current - clipId else current + clipId
        selectedClipId = null
    }

    fun selectAll() {
        multiSelection = clipIds(tracks).toSet()
        selectedClipId = null
    }

    fun clearSelection() {
        multiSelection = emptySet()
        selectedClipId = null
    }

    private fun gather(ids: Set<String>): List<Copied> =
        tracks.flatMap { track -> track.clips.filter { it.id in ids }.map { Copied(it, track) } }

    fun copySelection() {
        val items = gather(targetIds())
        if (items.isEmpty()) return
        clipboard = items
        statusMessage = "${items.size} klip disalin"
    }

    fun paste() {
        val first = clipboard.minOfOrNull { it.clip.startAtUs } ?: return
        insert(clipboard, playheadUs - first)
    }

    /** Salinan muncul di baris baru tepat di bawah aslinya, di waktu yang sama. */
    fun duplicateSelection() = insert(gather(targetIds()), 0L, newRow = true)

    /** Masuk ke baris asal kalau kosong di waktu itu (kecuali [newRow]), kalau tidak baris baru di bawahnya. */
    private fun insert(items: List<Copied>, offsetUs: Long, newRow: Boolean = false) {
        if (items.isEmpty() || isBusy || isRecording) return
        pause()
        val added = mutableListOf<String>()
        var next = tracks
        for (group in items.groupBy { it.track.id }.values) {
            val origin = group.first().track
            val copies = group.map { item ->
                val id = "clip-${UUID.randomUUID()}"
                val clip = item.clip
                val sourceId = if (clip.text != null) "text:$id" else if (clip.shape != null) "shape:$id" else clip.sourceId
                added += id
                clip.copy(id = id, sourceId = sourceId, startAtUs = clip.startAtUs + offsetUs, transitionIn = null)
            }
            fun free(track: UiTrack) = track.kind == origin.kind && copies.all { copy ->
                track.clips.none {
                    copy.startAtUs < it.startAtUs + it.durationUs && it.startAtUs < copy.startAtUs + copy.durationUs
                }
            }
            val target = if (newRow) null else next.find { it.id == origin.id && free(it) }
            next = if (target != null) {
                next.map { if (it.id == target.id) it.copy(clips = it.clips + copies) else it }
            } else {
                val row = UiTrack("track-${UUID.randomUUID()}", origin.kind, origin.name, copies)
                val at = next.indexOfFirst { it.id == origin.id }
                // Baris visual ditampilkan terbalik (lihat displayTracks), audio tidak.
                val index = if (origin.kind == MediaKind.AUDIO) at + 1 else at
                if (at < 0) next + row else next.take(index) + row + next.drop(index)
            }
        }
        lastEditMs = 0L
        tracks = next
        if (added.size == 1 && multiSelection.isEmpty()) {
            selectedClipId = added.first()
        } else {
            multiSelection = added.toSet()
            selectedClipId = null
        }
        syncEngineAndRender()
    }

    fun deleteSelection() {
        if (isBusy || isRecording) return
        val ids = targetIds()
        if (ids.isEmpty()) return
        pause()
        lastEditMs = 0L
        tracks = tracks.map { track ->
            var clips = track.clips
            for (id in ids) {
                val clip = clips.find { it.id == id } ?: continue
                clips = replaceAndClose(clips, clip, emptyList())
            }
            track.copy(clips = clips)
        }.filterNot { it.clips.isEmpty() }
        clearSelection()
        syncEngineAndRender()
    }

    /** Bagian gaya klip pertama yang disalin dan cocok untuk klip terpilih. */
    fun pasteableStyles(): List<StylePart> {
        val source = clipboard.firstOrNull() ?: return emptyList()
        val targets = gather(targetIds())
        return StylePart.entries.filter { part ->
            part.fits(source.clip, source.track.kind) && targets.any { part.fits(it.clip, it.track.kind) }
        }
    }

    fun pasteStyle(parts: Set<StylePart>) {
        if (isBusy || isRecording) return
        val source = clipboard.firstOrNull()?.clip ?: return
        val ids = targetIds()
        lastEditMs = 0L
        tracks = tracks.map { track ->
            track.copy(clips = track.clips.map { clip ->
                if (clip.id !in ids) clip
                else parts.fold(clip) { done, part -> if (part.fits(done, track.kind)) part.apply(source, done) else done }
            })
        }
        syncEngineAndRender()
    }

    /** Geser semua klip terpilih bersama-sama; jarak antar klip tetap. */
    fun moveSelection(anchorId: String, desiredStartUs: Long, snapUs: Long) {
        val ids = multiSelection
        val moving = tracks.flatMap { it.clips }.filter { it.id in ids }
        val anchor = moving.find { it.id == anchorId } ?: return
        val still = tracks.flatMap { it.clips }.filter { it.id !in ids }
        val edges = still.flatMap { listOf(it.startAtUs, it.startAtUs + it.durationUs) } + markers + 0L + playheadUs
        val wanted = desiredStartUs - anchor.startAtUs
        val points = moving.flatMap { listOf(it.startAtUs + wanted, it.startAtUs + it.durationUs + wanted) }
        val snap = snapDelta(points, edges, snapUs)

        // Batas geser: awal timeline dan klip tak terpilih di baris yang sama.
        var low = -moving.minOf { it.startAtUs }
        var high = Long.MAX_VALUE
        for (track in tracks) {
            val (selected, others) = track.clips.partition { it.id in ids }
            for (clip in selected) for (other in others) {
                if (other.startAtUs < clip.startAtUs) low = maxOf(low, other.startAtUs + other.durationUs - clip.startAtUs)
                else high = minOf(high, other.startAtUs - clip.startAtUs - clip.durationUs)
            }
        }
        val asked = wanted + (snap?.first ?: 0L)
        val delta = asked.coerceIn(minOf(low, 0L), maxOf(high, 0L))
        snapGuideUs = snap?.second?.takeIf { delta == asked }
        if (delta == 0L) return
        tracks = tracks.map { track ->
            track.copy(clips = track.clips.map { if (it.id in ids) it.copy(startAtUs = it.startAtUs + delta) else it })
        }
        syncEngineAndRender()
    }

    /** Garis bantu magnet saat menggeser/trim klip. */
    var snapGuideUs by mutableStateOf<Long?>(null)
        private set

    fun endClipGesture() {
        snapGuideUs = null
    }

    /** Tepi semua klip di semua baris (kecuali [clipId]), titik 0, dan playhead. */
    private fun snapEdges(clipId: String): List<Long> =
        tracks.flatMap { it.clips }.filter { it.id != clipId }
            .flatMap { listOf(it.startAtUs, it.startAtUs + it.durationUs) } + markers + 0L + playheadUs

    /** Geser klip: tidak bisa menimpa klip sebaris, menempel (magnet) ke tepi di baris mana pun. */
    fun moveClip(trackId: String, clipId: String, desiredStartUs: Long, snapUs: Long) {
        val track = tracks.find { it.id == trackId } ?: return
        val clip = track.clips.find { it.id == clipId } ?: return
        val snap = snapDelta(listOf(desiredStartUs, desiredStartUs + clip.durationUs), snapEdges(clipId), snapUs)
        val wanted = desiredStartUs + (snap?.first ?: 0L)
        val start = placeClip(track.clips.filter { it.id != clipId }, wanted, clip.durationUs, 0L)
        snapGuideUs = snap?.second?.takeIf { it == start || it == start + clip.durationUs }
        if (start == clip.startAtUs) return
        replaceClip(trackId, clip.copy(startAtUs = start))
    }

    /** Geser tepi kiri ([left]) atau kanan klip ke [desiredEdgeUs], dengan magnet. */
    fun trimClip(trackId: String, clipId: String, left: Boolean, desiredEdgeUs: Long, snapUs: Long) {
        val track = tracks.find { it.id == trackId } ?: return
        val clip = track.clips.find { it.id == clipId } ?: return
        val others = track.clips.filter { it.id != clipId }
        val snap = snapDelta(listOf(desiredEdgeUs), snapEdges(clipId), snapUs)
        val wanted = desiredEdgeUs + (snap?.first ?: 0L)
        val end = clip.startAtUs + clip.durationUs
        // Trim berhenti di tepi klip tetangga.
        val updated = if (left) {
            val previousEnd = others.filter { it.startAtUs < clip.startAtUs }.maxOfOrNull { it.startAtUs + it.durationUs } ?: 0L
            // Video/audio tidak bisa mundur melewati awal file aslinya.
            val endless = clip.text != null || clip.shape != null || importedMedia.find { it.sourceId == clip.sourceId }?.kind == MediaKind.IMAGE
            val minStart = if (endless) previousEnd else maxOf(previousEnd, clip.startAtUs - (clip.sourceInUs / clip.speed.toDouble()).toLong())
            val start = wanted.coerceIn(minStart, maxOf(minStart, end - MIN_CLIP_US))
            clip.copy(
                startAtUs = start,
                durationUs = end - start,
                sourceInUs = (clip.sourceInUs + clip.toSourceUs(start - clip.startAtUs)).coerceAtLeast(0L),
                keys = clip.keys.shifted(start - clip.startAtUs),
            )
        } else {
            val maxEnd = others.filter { it.startAtUs > clip.startAtUs }.minOfOrNull { it.startAtUs } ?: Long.MAX_VALUE
            val newEnd = wanted.coerceIn(clip.startAtUs + MIN_CLIP_US, maxOf(clip.startAtUs + MIN_CLIP_US, maxEnd))
            clip.copy(durationUs = newEnd - clip.startAtUs)
        }
        val newEdge = if (left) updated.startAtUs else updated.startAtUs + updated.durationUs
        snapGuideUs = snap?.second?.takeIf { it == newEdge }
        if (updated != clip) replaceClip(trackId, updated)
    }

    /** Naik/turunkan satu baris utuh lewat tombol ≡. */
    fun moveTrackRows(trackId: String, rows: Int) {
        if (isRecording) return
        val updated = moveTrack(tracks, trackId, rows)
        if (updated == tracks) return
        tracks = updated
        syncEngineAndRender()
    }

    /** Pindah baris (lapisan); lihat [moveToRow]. */
    fun moveClipRows(clipId: String, rows: Int) {
        val updated = moveToRow(tracks, clipId, rows, "track-${UUID.randomUUID()}")
        if (updated == tracks) return
        tracks = updated
        syncEngineAndRender()
    }

    /** Suara video jadi klip audio sendiri; video aslinya dibisukan. */
    fun detachAudio(clipId: String) {
        if (isBusy) return
        val track = tracks.find { t -> t.clips.any { it.id == clipId } } ?: return
        val clip = track.clips.first { it.id == clipId }
        val path = importedMedia.find { it.sourceId == clip.sourceId }?.localPath ?: return
        if (!hasAudioStream(path)) {
            statusMessage = "Video ini tidak punya suara"
            return
        }
        val sound = UiClip(
            id = "clip-${UUID.randomUUID()}",
            sourceId = clip.sourceId,
            startAtUs = clip.startAtUs,
            durationUs = clip.durationUs,
            sourceInUs = clip.sourceInUs,
            volume = clip.volume,
            fadeInUs = clip.fadeInUs,
            fadeOutUs = clip.fadeOutUs,
            speed = clip.speed,
        )
        tracks = tracks.map { t ->
            if (t.id != track.id) t
            else t.copy(clips = t.clips.map { if (it.id == clipId) it.copy(volume = 0f, fadeInUs = 0L, fadeOutUs = 0L) else it })
        }
        addToAudioTrack(sound)
        syncEngineAndRender()
    }

    private fun hasAudioStream(path: String): Boolean {
        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(path)
            retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_HAS_AUDIO) != null
        } catch (e: Exception) {
            Log.w(TAG, "Gagal cek suara $path", e)
            false
        } finally {
            retriever.release()
        }
    }

    /** Masuk ke baris audio yang kosong di waktu itu, atau baris audio baru. */
    private fun addToAudioTrack(clip: UiClip) {
        val free = tracks.find { track ->
            track.kind == MediaKind.AUDIO && track.clips.none {
                clip.startAtUs < it.startAtUs + it.durationUs && it.startAtUs < clip.startAtUs + clip.durationUs
            }
        }
        tracks = if (free != null) {
            tracks.map { if (it.id == free.id) it.copy(clips = it.clips + clip) else it }
        } else {
            tracks + UiTrack("track-${UUID.randomUUID()}", MediaKind.AUDIO, "Audio", listOf(clip))
        }
    }

    var isRecording by mutableStateOf(false)
        private set
    private var recorder: MediaRecorder? = null
    private var recordFile: java.io.File? = null
    private var recordStartUs = 0L
    private var recordStartMs = 0L

    /** Rekam voice over mulai dari playhead sambil timeline diputar. */
    fun startVoiceOver() {
        if (isBusy || isRecording) return
        pause()
        val sourceName = "src-${UUID.randomUUID()}"
        val file = java.io.File(mediaDir, "$sourceName.m4a")
        val next = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) MediaRecorder(appContext) else {
            @Suppress("DEPRECATION")
            MediaRecorder()
        }
        try {
            next.setAudioSource(MediaRecorder.AudioSource.MIC)
            next.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            next.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
            next.setAudioSamplingRate(48_000)
            next.setAudioEncodingBitRate(128_000)
            next.setOutputFile(file.absolutePath)
            next.prepare()
            next.start()
        } catch (e: Exception) {
            Log.w(TAG, "Gagal mulai merekam", e)
            next.release()
            statusMessage = "Mikrofon tidak bisa dipakai"
            return
        }
        recorder = next
        recordFile = file
        selectedClipId = null
        isRecording = true
        isPlaying = true
        recordStartUs = playheadUs
        recordStartMs = android.os.SystemClock.elapsedRealtime()
        playJob = viewModelScope.launch {
            while (true) {
                playheadUs = recordStartUs + (android.os.SystemClock.elapsedRealtime() - recordStartMs) * 1_000L
                durationUs = maxOf(durationUs, playheadUs)
                renderAtPlayhead()
                audio.sync(tracks, importedMedia, playheadUs)
                delay(33L)
            }
        }
    }

    fun stopVoiceOver() {
        val current = recorder ?: return
        recorder = null
        isRecording = false
        pause()
        val elapsedUs = (android.os.SystemClock.elapsedRealtime() - recordStartMs) * 1_000L
        val file = recordFile ?: return
        val saved = try {
            current.stop()
            true
        } catch (e: RuntimeException) {
            Log.w(TAG, "Rekaman terlalu pendek", e)
            false
        } finally {
            current.release()
        }
        if (!saved || elapsedUs < MIN_CLIP_US * 3) {
            file.delete()
            durationUs = engine.duration()
            seekTo(recordStartUs)
            statusMessage = "Rekaman terlalu pendek"
            return
        }
        val sourceId = file.nameWithoutExtension
        engine.registerSourcePath(sourceId, file.absolutePath)
        val duration = probeDurationUs(Uri.fromFile(file))
        importedMedia = importedMedia + ImportedMedia(
            sourceId = sourceId,
            displayName = "Voice over",
            extension = "m4a",
            durationUs = duration,
            kind = MediaKind.AUDIO,
            localPath = file.absolutePath,
        )
        addToAudioTrack(UiClip("clip-${UUID.randomUUID()}", sourceId, recordStartUs, duration))
        syncEngineAndRender()
        seekTo(recordStartUs)
    }

    private fun replaceClip(trackId: String, updated: UiClip) {
        tracks = tracks.map { track ->
            if (track.id != trackId) track
            else track.copy(clips = track.clips.map { if (it.id == updated.id) updated else it })
        }
        syncEngineAndRender()
    }

    /** Set/ganti transisi awal clip terpilih. [kind] null menghapusnya (potongan
     * langsung, cut) -- panel UI transisi memanggil ini (lihat [MainActivity]). */
    fun setTransitionIn(trackId: String, clipId: String, kind: TransitionInKind?) {
        tracks = tracks.map { track ->
            if (track.id != trackId) return@map track
            track.copy(clips = track.clips.map { clip ->
                if (clip.id == clipId) clip.copy(transitionIn = kind) else clip
            })
        }
        syncEngineAndRender()
    }

    fun setTransitionOut(trackId: String, clipId: String, kind: TransitionOutKind?) {
        tracks = tracks.map { track ->
            if (track.id != trackId) return@map track
            track.copy(clips = track.clips.map { clip ->
                if (clip.id == clipId) clip.copy(transitionOut = kind) else clip
            })
        }
        syncEngineAndRender()
    }

    /**
     * Geser posisi visual clip (drag di [PreviewView]) sebesar [deltaX]/[deltaY]
     * pixel OUTPUT (sudah dikonversi dari pixel layar oleh pemanggil, lihat
     * [PreviewView]'s `onDragTransform`) -- menambah ke posisi SAAT INI, bukan
     * mengganti absolut, supaya drag terasa seperti menggeser gambar yang ada.
     */
    fun moveClipTransform(trackId: String, clipId: String, deltaX: Double, deltaY: Double) {
        setPose(clipId) { it.copy(x = it.x + deltaX, y = it.y + deltaY) }
    }

    /** Cubit di preview: ubah ukuran dengan pusat tetap. */
    fun scaleClipTransform(trackId: String, clipId: String, scaleFactor: Double) {
        val clip = tracks.flatMap { it.clips }.find { it.id == clipId } ?: return
        // Teks/bentuk yang belum beranimasi: ukuran huruf/bentuknya yang diubah, supaya tetap tajam.
        if (clip.keys.isEmpty() && clip.text != null) {
            updateText { it.copy(size = (it.size * scaleFactor.toFloat()).coerceIn(textSizeRange.start, textSizeRange.endInclusive)) }
        } else if (clip.keys.isEmpty() && clip.shape != null) {
            updateShape { it.copy(size = (it.size * scaleFactor.toFloat()).coerceIn(0.03f, 3f)) }
        } else {
            val (width, height) = frameSize(clip)
            setPose(clipId) { it.scaled((it.scale * scaleFactor).coerceIn(0.02, 8.0), width, height) }
        }
    }

    /** Hapus animasi, putaran, dan transparansi; klip dipaskan lagi ke kanvas. */
    fun resetClipTransform(clipId: String) {
        lastEditMs = 0L
        updateClip(clipId) { clip ->
            val still = clip.copy(keys = emptyList(), rotation = 0.0, opacity = 1.0, animIn = null, animOut = null, animLoop = null)
            fitToCanvas(still, importedMedia.find { it.sourceId == clip.sourceId })
        }
    }

    fun deleteClip(trackId: String, clipId: String) {
        tracks = tracks.map { track ->
            val clip = track.clips.find { it.id == clipId }
            if (track.id != trackId || clip == null) track
            else track.copy(clips = replaceAndClose(track.clips, clip, emptyList()))
        }
        // Baris yang sudah kosong ikut hilang.
        tracks = tracks.filterNot { it.clips.isEmpty() }
        if (selectedClipId == clipId) selectedClipId = null
        syncEngineAndRender()
    }

    fun seekTo(positionUs: Long) {
        if (isRecording) return
        pause()
        playheadUs = positionUs.coerceIn(0L, durationUs.coerceAtLeast(0L))
        renderAtPlayhead()
    }

    /** Lompat ke tepi klip terdekat sebelum/sesudah playhead. */
    fun jumpCut(forward: Boolean) {
        val edges = tracks.flatMap { it.clips }.flatMap { listOf(it.startAtUs, it.startAtUs + it.durationUs) }
        seekTo(
            if (forward) edges.filter { it > playheadUs }.minOrNull() ?: durationUs
            else edges.filter { it < playheadUs }.maxOrNull() ?: 0L,
        )
    }

    /**
     * Geser klip terpilih sampai awalnya ([atStart]) atau akhirnya pas di playhead.
     * Kalau di situ sudah ada klip lain, klip pindah ke baris baru di atasnya.
     */
    fun alignToPlayhead(atStart: Boolean) {
        if (isBusy || isRecording) return
        pause()
        val track = tracks.find { t -> t.clips.any { it.id == selectedClipId } } ?: return
        val clip = track.clips.first { it.id == selectedClipId }
        val start = if (atStart) playheadUs else playheadUs - clip.durationUs
        if (start < 0L) {
            statusMessage = "Klipnya lebih panjang dari jarak ke awal timeline"
            return
        }
        if (start == clip.startAtUs) return
        val moved = clip.copy(startAtUs = start)
        val others = track.clips.filter { it.id != clip.id }
        val free = others.none { start < it.startAtUs + it.durationUs && it.startAtUs < start + clip.durationUs }
        lastEditMs = 0L
        tracks = tracks.flatMap { t ->
            when {
                t.id != track.id -> listOf(t)
                free -> listOf(t.copy(clips = others + moved))
                else -> listOf(t.copy(clips = others), UiTrack("track-${UUID.randomUUID()}", t.kind, t.name, listOf(moved)))
            }
        }
        syncEngineAndRender()
    }

    fun togglePlay() {
        if (isRecording) return
        if (isPlaying) pause() else play()
    }

    /** Preview visual saja (audio belum diputar). Frame dilewati kalau render lambat. */
    private fun play() {
        if (durationUs <= 0L || isBusy) return
        if (playheadUs >= durationUs) playheadUs = 0L
        isPlaying = true
        val startUs = playheadUs
        val startNanos = System.nanoTime()
        playJob = viewModelScope.launch {
            while (playheadUs < durationUs) {
                playheadUs = (startUs + (System.nanoTime() - startNanos) / 1_000L).coerceAtMost(durationUs)
                renderAtPlayhead()
                audio.sync(tracks, importedMedia, playheadUs)
                delay(33L)
            }
            audio.stop()
            isPlaying = false
            renderAtPlayhead()
        }
    }

    override fun onCleared() {
        recorder?.release()
        audio.stop()
    }

    fun pause() {
        val wasPlaying = isPlaying
        playJob?.cancel()
        audio.stop()
        isPlaying = false
        // Gambar ulang tajam begitu berhenti.
        if (wasPlaying) renderAtPlayhead()
    }

    private fun resetHistory() {
        // Sumber media project lain tidak berlaku lagi.
        clipboard = emptyList()
        multiSelection = emptySet()
        undoStack.clear()
        redoStack.clear()
        committed = tracks
        canUndo = false
        canRedo = false
    }

    /** Perubahan beruntun pada klip yang sama (drag/pinch) digabung jadi satu langkah. */
    private fun recordHistory() {
        if (tracks == committed) return
        val now = android.os.SystemClock.elapsedRealtime()
        val sameClips = clipIds(tracks) == clipIds(committed)
        if (!(sameClips && now - lastEditMs < 500L && undoStack.isNotEmpty())) {
            undoStack.addLast(committed)
            if (undoStack.size > 100) undoStack.removeFirst()
        }
        redoStack.clear()
        committed = tracks
        lastEditMs = now
        canUndo = true
        canRedo = false
    }

    private fun clipIds(list: List<UiTrack>) = list.flatMap { track -> track.clips.map { it.id } }

    fun undo() = step(undoStack, redoStack)

    fun redo() = step(redoStack, undoStack)

    private fun step(from: ArrayDeque<List<UiTrack>>, to: ArrayDeque<List<UiTrack>>) {
        if (isBusy || from.isEmpty()) return
        to.addLast(tracks)
        tracks = from.removeLast()
        committed = tracks
        lastEditMs = 0L
        canUndo = undoStack.isNotEmpty()
        canRedo = redoStack.isNotEmpty()
        if (selectedClipId !in clipIds(tracks)) selectedClipId = null
        multiSelection = multiSelection.intersect(clipIds(tracks).toSet())
        syncEngineAndRender()
    }

    /** Klip terpilih bisa dipotong kalau playhead ada di dalamnya (bukan di ujung). */
    fun canCut(clip: UiClip): Boolean =
        playheadUs > clip.startAtUs + MIN_CLIP_US && playheadUs < clip.startAtUs + clip.durationUs - MIN_CLIP_US

    /** Belah klip terpilih jadi dua di playhead. */
    fun splitAtPlayhead() = cut { clip, offset ->
        listOf(
            clip.copy(durationUs = offset, transitionOut = null, fadeOutUs = 0L, animOut = null),
            rightPart(clip, offset).copy(id = "clip-${UUID.randomUUID()}", transitionIn = null, fadeInUs = 0L, animIn = null),
        )
    }

    /** Buang bagian sebelum playhead; sisanya dan klip yang menempel ikut merapat. */
    fun cutLeft() {
        val start = tracks.flatMap { it.clips }.find { it.id == selectedClipId }?.startAtUs ?: return
        if (cut(ripple = true) { clip, offset -> listOf(rightPart(clip, offset).copy(startAtUs = clip.startAtUs)) }) {
            seekTo(start)
        }
    }

    /** Buang bagian sesudah playhead; klip yang menempel ikut merapat. */
    fun cutRight() {
        cut(ripple = true) { clip, offset -> listOf(clip.copy(durationUs = offset, animOut = null)) }
    }

    /** Penanda beat di timeline, urut waktu. */
    var markers by mutableStateOf<List<Long>>(emptyList())
        private set

    /** Taruh penanda di playhead; kalau sudah ada di situ, dibuang. Bisa sambil memutar. */
    fun toggleMarker() {
        val at = playheadUs
        val near = markers.find { kotlin.math.abs(it - at) <= 150_000L }
        // Saat memutar hanya menambah, supaya ketukan cepat tidak saling menghapus.
        markers = when {
            near == null -> (markers + at).sorted()
            isPlaying -> markers
            else -> markers - near
        }
        scheduleAutosave()
    }

    /** Sisipkan frame di playhead sebagai klip gambar; klip sesudahnya di baris itu mundur. */
    fun freezeFrame(clipId: String) {
        if (isBusy || isRecording) return
        pause()
        val track = tracks.find { t -> t.clips.any { it.id == clipId } } ?: return
        val clip = track.clips.first { it.id == clipId }
        val media = importedMedia.find { it.sourceId == clip.sourceId } ?: return
        val path = media.localPath ?: return
        if (playheadUs < clip.startAtUs || playheadUs > clip.startAtUs + clip.durationUs) {
            statusMessage = "Taruh playhead di dalam klip dulu"
            return
        }
        // Terlalu dekat ujung: disisipkan di ujungnya, klip tidak dibelah.
        val raw = playheadUs - clip.startAtUs
        val offset = when {
            raw <= MIN_CLIP_US -> 0L
            raw >= clip.durationUs - MIN_CLIP_US -> clip.durationUs
            else -> raw
        }
        val frameAt = clip.sourceInUs + clip.toSourceUs(minOf(offset, clip.durationUs - 33_000L).coerceAtLeast(0L))
        isBusy = true
        viewModelScope.launch {
            try {
                val frozen = withContext(Dispatchers.IO) { saveFrame(path, frameAt, media) }
                importedMedia = importedMedia + frozen
                val at = clip.startAtUs + offset
                val length = frozen.durationUs
                val still = UiClip(
                    id = "clip-${UUID.randomUUID()}",
                    sourceId = frozen.sourceId,
                    startAtUs = at,
                    durationUs = length,
                    transformPositionX = clip.transformPositionX,
                    transformPositionY = clip.transformPositionY,
                    transformScale = clip.transformScale,
                    rotation = clip.rotation,
                    opacity = clip.opacity,
                    keys = if (clip.keys.isEmpty()) emptyList() else listOf(UiKey(0L, clip.poseAt(offset))),
                    effects = clip.effects,
                    framing = clip.framing,
                    blend = clip.blend,
                    chroma = clip.chroma,
                    style = clip.style?.mapParams { UiParam(it.at(offset)) },
                    fill = clip.fill?.mapParams { UiParam(it.at(offset)) },
                )
                val parts = when (offset) {
                    0L -> listOf(still, clip.copy(startAtUs = at + length))
                    clip.durationUs -> listOf(clip, still)
                    else -> listOf(
                        clip.copy(durationUs = offset, transitionOut = null, fadeOutUs = 0L, animOut = null),
                        still,
                        rightPart(clip, offset).copy(
                            id = "clip-${UUID.randomUUID()}", startAtUs = at + length, transitionIn = null, fadeInUs = 0L,
                        ),
                    )
                }
                val others = track.clips.filter { it.id != clip.id }
                    .map { if (it.startAtUs >= at) it.copy(startAtUs = it.startAtUs + length) else it }
                lastEditMs = 0L
                tracks = tracks.map { if (it.id == track.id) it.copy(clips = others + parts) else it }
                selectedClipId = still.id
                syncEngineAndRender()
            } catch (e: Exception) {
                Log.e(TAG, "Gagal membekukan frame", e)
                statusMessage = "Frame tidak bisa diambil dari video ini"
            } finally {
                isBusy = false
            }
        }
    }

    private fun saveFrame(path: String, atUs: Long, video: ImportedMedia): ImportedMedia {
        val retriever = MediaMetadataRetriever()
        var frame = try {
            retriever.setDataSource(path)
            checkNotNull(retriever.getFrameAtTime(atUs, MediaMetadataRetriever.OPTION_CLOSEST))
        } finally {
            retriever.release()
        }
        // Ukuran disamakan dengan videonya supaya posisi dan skala klip tetap pas.
        if (video.width > 0 && video.height > 0) frame = Bitmap.createScaledBitmap(frame, video.width, video.height, true)
        val sourceId = "src-${UUID.randomUUID()}"
        val file = java.io.File(mediaDir, "$sourceId.jpg")
        file.outputStream().use { frame.compress(Bitmap.CompressFormat.JPEG, 95, it) }
        engine.registerSourcePath(sourceId, file.absolutePath)
        return ImportedMedia(
            sourceId = sourceId,
            displayName = "Freeze.jpg",
            extension = "jpg",
            durationUs = appContext.imageDurationUs,
            kind = MediaKind.IMAGE,
            localPath = file.absolutePath,
            width = frame.width,
            height = frame.height,
        )
    }

    private fun rightPart(clip: UiClip, offset: Long) = clip.copy(
        startAtUs = clip.startAtUs + offset,
        durationUs = clip.durationUs - offset,
        sourceInUs = clip.sourceInUs + clip.toSourceUs(offset),
        keys = clip.keys.shifted(offset),
        animIn = null,
        textAnim = clip.textAnim?.shifted(offset, clip.durationUs),
        style = clip.style?.shifted(offset),
        fill = clip.fill?.shifted(offset),
        shape = clip.shape?.let { val w = it.width.shifted(offset); it.copy(strokeWidth = w.value, widthKeys = w.keys) },
    )

    /** [ripple]: klip yang menempel di belakang ikut maju menutup celah. */
    private fun cut(ripple: Boolean = false, parts: (UiClip, Long) -> List<UiClip>): Boolean {
        if (isBusy) return false
        pause()
        val track = tracks.find { t -> t.clips.any { it.id == selectedClipId } } ?: return false
        val clip = track.clips.first { it.id == selectedClipId }
        if (!canCut(clip)) return false
        val result = parts(clip, playheadUs - clip.startAtUs)
        lastEditMs = 0L
        tracks = tracks.map { t ->
            if (t.id != track.id) t
            else if (ripple) t.copy(clips = replaceAndClose(t.clips, clip, result))
            else t.copy(clips = t.clips.flatMap { if (it.id == clip.id) result else listOf(it) })
        }
        selectedClipId = result.last().id
        syncEngineAndRender()
        return true
    }

    private fun syncEngineAndRender() {
        pause()
        recordHistory()
        scheduleAutosave()
        try {
            engine.loadProjectJson(toProjectJson())
            durationUs = engine.duration()
            playheadUs = playheadUs.coerceIn(0L, durationUs.coerceAtLeast(0L))
            renderAtPlayhead()
        } catch (e: Exception) {
            Log.e(TAG, "Gagal sinkronkan timeline ke engine", e)
            statusMessage = "Gagal update timeline: ${e.message}"
        }
    }

    /** Pengali resolusi saat diputar; turun kalau satu frame terlalu lama. */
    private var playQuality = 1.0

    /** Render di background; permintaan beruntun (scrub/play) digabung. */
    private fun renderAtPlayhead() {
        renderVersion++
        if (renderJob?.isActive == true) return
        renderJob = viewModelScope.launch {
            do {
                val version = renderVersion
                val positionUs = playheadUs
                try {
                    val current = engine
                    // Saat diputar ukurannya lebih kecil; pembulatan sama dengan engine.
                    val playing = isPlaying
                    // Sisi pendek preview dibatasi, jadi project kecil tetap tajam.
                    val short = minOf(outputWidth, outputHeight)
                    val target = if (playing) 405.0 * playQuality else 540.0
                    val scale = minOf(1.0, (if (appContext.lightPreview) target * 2 / 3 else target) / short)
                    val width = Math.round(outputWidth * scale).toInt()
                    val height = Math.round(outputHeight * scale).toInt()
                    val started = System.nanoTime()
                    val frame = withContext(Dispatchers.Default) {
                        val rgba = current.renderPreviewAt(positionUs, scale)
                        val bmp = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
                        bmp.copyPixelsFromBuffer(ByteBuffer.wrap(rgba))
                        bmp
                    }
                    if (playing) {
                        val ms = (System.nanoTime() - started) / 1_000_000
                        if (ms > 45) playQuality = maxOf(0.5, playQuality * 0.85)
                        else if (ms < 22) playQuality = minOf(1.0, playQuality * 1.05)
                    }
                    // Project sudah diganti selagi render: buang hasilnya.
                    if (current === engine) previewBitmap = frame
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Log.e(TAG, "Gagal render frame di posisi $positionUs", e)
                }
            } while (version != renderVersion)
        }
    }

    /**
     * Bangun JSON `ProjectData` minimal (lihat dokumentasi [EditorModel.kt])
     * dari [tracks] saat ini -- field yang TIDAK diisi (transform/speed/
     * mask/dll) otomatis terisi default lewat `#[serde(default)]` di sisi
     * Rust (`timeline.rs::Clip`), jadi aman dikirim tanpa field tersebut.
     */
    /** [withVideoAudio]: cerminkan track video sebagai track audio, supaya
     * suara asli video ikut mixdown saat export (mixer hanya baca track Audio). */
    private fun toProjectJson(withVideoAudio: Boolean = false): String {
        val root = JSONObject()
        root.put("name", "Montela Project")
        root.put("background", projectBackground)
        root.put("markers", JSONArray(markers))
        val tracksJson = JSONArray()
        val mirrored = if (withVideoAudio) {
            tracks.filter { it.kind == MediaKind.VIDEO }
                .map { it.copy(id = it.id + "-suara", kind = MediaKind.AUDIO) }
        } else {
            emptyList()
        }
        // Urutan baris = urutan gambar: yang terakhir paling depan.
        for (track in tracks + mirrored) {
            val trackJson = JSONObject()
            trackJson.put("id", track.id)
            trackJson.put("kind", trackKindJsonTag(track.kind))
            trackJson.put("name", track.name)
            val clipsJson = JSONArray()
            for (clip in track.clips) {
                if (clip.id == hiddenClipId) continue
                val clipJson = JSONObject()
                clipJson.put("id", clip.id)
                clipJson.put("source_id", clip.sourceId)
                clipJson.put("start_at", clip.startAtUs)
                clipJson.put("duration", clip.durationUs)
                clipJson.put("source_in", clip.sourceInUs)
                clip.transitionIn?.let { clipJson.put("transition_in", transitionInToJson(it)) }
                clip.transitionOut?.let { clipJson.put("transition_out", transitionOutToJson(it)) }
                if (clip.hasCustomTransform) {
                    val (frameW, frameH) = frameSize(clip)
                    val moved = clip.baked(frameW, frameH, outputWidth.toDouble(), outputHeight.toDouble())
                    clipJson.put("transform", transformToJson(moved))
                    clipJson.put("ui_x", clip.transformPositionX)
                    clipJson.put("ui_y", clip.transformPositionY)
                    clipJson.put("ui_scale", clip.transformScale)
                    clip.animIn?.let { clipJson.put("ui_anim_in", animToJson(it)) }
                    clip.animOut?.let { clipJson.put("ui_anim_out", animToJson(it)) }
                    clip.animLoop?.let { clipJson.put("ui_anim_loop", animToJson(it)) }
                    clipJson.put("ui_rotation", clip.rotation)
                    clipJson.put("ui_opacity", clip.opacity)
                    clipJson.put("ui_keys", keysToJson(clip.keys))
                }
                if (clip.blend != "Normal") clipJson.put("blend", clip.blend)
                clip.chroma?.let { clipJson.put("chroma", chromaToJson(it)) }
                clip.style?.let {
                    clipJson.put("style", styleToEngine(it))
                    clipJson.put("ui_style", styleToJson(it))
                }
                clip.fill?.let {
                    clipJson.put("fill", fillToEngine(it))
                    clipJson.put("ui_fill", fillToJson(it))
                }
                clip.text?.let { text ->
                    val json = textToJson(text)
                    clip.textAnim?.let {
                        json.put("reveal", revealToJson(it, clip.durationUs))
                        clipJson.put("ui_text_anim", textAnimToJson(it))
                    }
                    clipJson.put("text", json)
                }
                clip.shape?.let { clipJson.put("shape", shapeToJson(it)) }
                if (clip.effects != UiEffects()) clipJson.put("effects", effectsToJson(clip.effects))
                if (clip.speed != 1f) clipJson.put("speed", speedToJson(clip.speed))
                if (clip.framing != UiFraming()) clipJson.put("framing", framingToJson(clip.framing))
                if (clip.hasCustomVolume) {
                    clipJson.put("volume", volumeToJson(clip))
                    clipJson.put("ui_volume", clip.volume.toDouble())
                    clipJson.put("ui_fade_in", clip.fadeInUs)
                    clipJson.put("ui_fade_out", clip.fadeOutUs)
                }
                clipsJson.put(clipJson)
            }
            trackJson.put("clips", clipsJson)
            tracksJson.put(trackJson)
        }
        root.put("tracks", tracksJson)
        return root.toString()
    }

    /** `TrackKind` Rust di-serialize serde default sebagai string tag polos
     * ("Video"/"Audio"/"Text") -- lihat `timeline.rs::TrackKind` (enum unit
     * tanpa `#[serde(rename_all = ...)]`), jadi harus persis match casing-nya. */
    private fun trackKindJsonTag(kind: MediaKind): String = when (kind) {
        MediaKind.VIDEO, MediaKind.IMAGE, MediaKind.SHAPE -> "Video"
        MediaKind.AUDIO -> "Audio"
        MediaKind.TEXT -> "Text"
    }

    /**
     * Export timeline saat ini jadi file MP4 di cache dir app (lihat
     * dokumentasi `export` di mobile/rust/src/lib.rs: `output_path` murni
     * path filesystem, menyalin ke `MediaStore`/galeri adalah langkah
     * terpisah -- BELUM diimplementasikan di editor dasar ini, file hasil
     * export baru ada di cache dir internal app, bisa dibagikan lewat
     * share sheet sebagai langkah lanjutan nanti).
     */
    fun exportProject(spec: ExportSpec) {
        if (tracks.none { it.clips.isNotEmpty() }) {
            statusMessage = "Timeline masih kosong, tidak ada yang bisa di-export"
            return
        }
        if (ExportJob.progress != null) return
        pause()
        statusMessage = null
        // Salinan kondisi sekarang: editan sesudah ini tidak ikut ke video.
        val json = toProjectJson(withVideoAudio = true)
        val media = importedMedia
        ExportJob.start(
            appContext,
            newEngine(outputWidth, outputHeight),
            prepare = { next ->
                for (item in media) item.localPath?.let { next.registerSourcePath(item.sourceId, it) }
                next.loadProjectJson(json)
            },
            projectName = currentProjectName,
            id = currentProjectId,
            spec,
        ) { error ->
            if (error != null) statusMessage = "Export gagal: $error"
        }
    }

    fun clearStatus() {
        statusMessage = null
    }
}

private const val MIN_CLIP_US = 100_000L
