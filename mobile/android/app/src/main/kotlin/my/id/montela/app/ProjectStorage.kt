package my.id.montela.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * Penyimpanan project lokal di Android -- MENGGANTIKAN tidak-adanya save/load
 * sama sekali di versi editor inti sebelumnya (lihat catatan "BELUM ada ...
 * project file save/load" di [MainActivity]/[EditorModel.kt]).
 *
 * `MontelaEngine::project_json()`/`load_project_json()` (lihat `lib.rs`)
 * CUMA menyimpan timeline (track/clip beserta `source_id`-nya) -- source
 * media (bytes video/gambar/audio asli) TIDAK ikut tersimpan di JSON itu,
 * harus di-`register_source` ulang manual tiap kali project dibuka lagi
 * (lihat dokumentasi `load_project_json`: "Source media tidak ikut dibawa
 * JSON ini"). Karena itu satu project di sini disimpan sebagai SATU FOLDER,
 * bukan satu file:
 *
 * `filesDir/montela-projects/<projectId>/`
 *   - `manifest.json`  -- nama project, daftar [ImportedMedia] (termasuk
 *     `sourceId` yang jadi nama file di `sources/`), dan `project_json`
 *     mentah hasil `engine.projectJson()`.
 *   - `sources/<sourceId>.<extension>` -- salinan bytes tiap media yang
 *     pernah diimport ke project ini (disalin sekali saat import, BUKAN
 *     referensi ke URI content:// asli yang bisa invalid/dicabut izinnya
 *     setelah app ditutup -- lihat `ContentResolver` scoped storage).
 *
 * Mirror peran `.montela` project file sisi web/desktop (lihat
 * `project_file.rs`/`projectFile.ts`), tapi diwakili folder (bukan satu
 * arsip zip) karena ini VERSI PALING DASAR -- menggabungkan jadi satu file
 * `.montela` terkompresi adalah peningkatan lanjutan yang bisa ditambah di
 * atas fondasi ini tanpa mengubah format manifest.
 */
data class SavedProjectInfo(
    val id: String,
    val name: String,
    val updatedAtMs: Long,
    val width: Int,
    val height: Int,
    val thumbnailPath: String?,
)

class ProjectStorage(private val appContext: Context) {

    private val rootDir: File
        get() = File(appContext.filesDir, "montela-projects").apply { mkdirs() }

    private fun projectDir(id: String) = File(rootDir, id)
    private fun sourcesDir(id: String) = File(projectDir(id), "sources").apply { mkdirs() }
    private fun manifestFile(id: String) = File(projectDir(id), "manifest.json")

    /** Daftar semua project tersimpan, diurutkan dari yang paling baru diubah. */
    fun listProjects(): List<SavedProjectInfo> {
        val dirs = rootDir.listFiles { f -> f.isDirectory } ?: emptyArray()
        return dirs.mapNotNull { dir ->
            val manifest = File(dir, "manifest.json")
            if (!manifest.exists()) return@mapNotNull null
            try {
                val json = JSONObject(manifest.readText())
                SavedProjectInfo(
                    id = dir.name,
                    name = json.optString("projectName", dir.name),
                    updatedAtMs = manifest.lastModified(),
                    width = json.optInt("outputWidth", 1080),
                    height = json.optInt("outputHeight", 1920),
                    thumbnailPath = dir.listFiles()?.firstOrNull { it.name.startsWith("thumb-") }?.absolutePath,
                )
            } catch (e: Exception) {
                null
            }
        }.sortedByDescending { it.updatedAtMs }
    }

    /**
     * Simpan project saat ini: [projectJson] mentah dari `engine.projectJson()`,
     * [importedMedia] (metadata yang TIDAK ikut tersimpan di JSON engine), dan
     * [mediaBytesProvider] untuk mengambil bytes tiap source yang BELUM ada di
     * folder `sources/` project ini (dipanggil hanya untuk source yang benar-
     * benar baru, supaya tidak menyalin ulang file yang sudah pernah disimpan
     * di save sebelumnya -- penting untuk source besar seperti video).
     *
     * [existingId] null berarti project baru (ID baru dibuat); diisi untuk
     * menimpa (overwrite) save sebelumnya di folder yang sama.
     */
    fun saveProject(
        existingId: String?,
        projectName: String,
        projectJson: String,
        importedMedia: List<ImportedMedia>,
        width: Int,
        height: Int,
        coverSourceId: String?,
    ): String {
        val id = existingId ?: "proj-${System.currentTimeMillis()}"
        val srcDir = sourcesDir(id)

        val mediaArray = JSONArray()
        for (media in importedMedia) {
            val destFile = File(srcDir, "${media.sourceId}.${media.extension}")
            val source = media.localPath?.let { File(it) }
            if (!destFile.exists() && source?.exists() == true) source.copyTo(destFile)
            val mediaJson = JSONObject()
            mediaJson.put("sourceId", media.sourceId)
            mediaJson.put("displayName", media.displayName)
            mediaJson.put("extension", media.extension)
            mediaJson.put("durationUs", media.durationUs)
            mediaJson.put("kind", media.kind.name)
            mediaJson.put("width", media.width)
            mediaJson.put("height", media.height)
            mediaArray.put(mediaJson)
        }

        writeThumbnail(projectDir(id), importedMedia.find { it.sourceId == coverSourceId })

        val manifest = JSONObject()
        manifest.put("outputWidth", width)
        manifest.put("outputHeight", height)
        manifest.put("projectName", projectName)
        manifest.put("projectJson", projectJson)
        manifest.put("importedMedia", mediaArray)
        // Tulis ke file sementara dulu supaya manifest tidak rusak kalau app mati di tengah.
        val temp = File(projectDir(id), "manifest.tmp")
        temp.writeText(manifest.toString())
        if (!temp.renameTo(manifestFile(id))) throw java.io.IOException("gagal menulis manifest")

        return id
    }

    /** Hasil load: JSON timeline + metadata media + bytes tiap source siap
     * di-`register_source` ulang ke engine yang BARU (engine lama dibuang). */
    data class LoadedProject(
        val projectName: String,
        val projectJson: String,
        val importedMedia: List<ImportedMedia>,
        val width: Int,
        val height: Int,
    )

    /** Gambar sampul dari klip visual pertama; dibuat ulang hanya kalau sumbernya ganti. */
    private fun writeThumbnail(dir: File, media: ImportedMedia?) {
        val name = media?.let { "thumb-${it.sourceId}.jpg" }
        dir.listFiles()?.filter { it.name.startsWith("thumb-") && it.name != name }?.forEach { it.delete() }
        val path = media?.localPath ?: return
        val target = File(dir, name!!)
        if (target.exists()) return
        try {
            val full: Bitmap = (if (media.kind == MediaKind.IMAGE) {
                val options = BitmapFactory.Options().apply {
                    inSampleSize = (minOf(media.width, media.height) / 360).coerceAtLeast(1)
                }
                BitmapFactory.decodeFile(path, options)
            } else {
                val retriever = MediaMetadataRetriever()
                try {
                    retriever.setDataSource(path)
                    retriever.getFrameAtTime(0L)
                } finally {
                    retriever.release()
                }
            }) ?: return
            val scale = minOf(1f, 360f / minOf(full.width, full.height))
            val small = Bitmap.createScaledBitmap(full, (full.width * scale).toInt(), (full.height * scale).toInt(), true)
            target.outputStream().use { small.compress(Bitmap.CompressFormat.JPEG, 80, it) }
        } catch (e: Exception) {
            Log.w("MontelaStorage", "Gagal membuat sampul $path", e)
        }
    }

    fun loadProject(id: String): LoadedProject {
        val manifest = JSONObject(manifestFile(id).readText())
        val mediaArray = manifest.getJSONArray("importedMedia")
        val srcDir = sourcesDir(id)

        val mediaList = mutableListOf<ImportedMedia>()
        for (i in 0 until mediaArray.length()) {
            val m = mediaArray.getJSONObject(i)
            val sourceId = m.getString("sourceId")
            val extension = m.getString("extension")
            val file = File(srcDir, "$sourceId.$extension")
            mediaList += ImportedMedia(
                sourceId = sourceId,
                displayName = m.getString("displayName"),
                extension = extension,
                durationUs = m.getLong("durationUs"),
                kind = MediaKind.valueOf(m.getString("kind")),
                localPath = file.takeIf { it.exists() }?.absolutePath,
                width = m.optInt("width"),
                height = m.optInt("height"),
            )
        }

        return LoadedProject(
            projectName = manifest.optString("projectName", "Montela Project"),
            projectJson = manifest.getString("projectJson"),
            importedMedia = mediaList,
            width = manifest.optInt("outputWidth", 1080),
            height = manifest.optInt("outputHeight", 1920),
        )
    }

    fun deleteProject(id: String) {
        projectDir(id).deleteRecursively()
    }
}

/**
 * Bangun ulang representasi [UiTrack] (state timeline sisi Kotlin, lihat
 * [EditorModel.kt]) dari `project_json` mentah Rust -- dibutuhkan saat load
 * project karena [EditorViewModel] memegang state timeline-nya SENDIRI
 * (bukan hasil deserialize langsung dari JSON engine, lihat dokumentasi
 * [EditorModel.kt]), jadi setelah `engine.loadProjectJson(...)` dipanggil,
 * state `tracks` Kotlin juga harus disinkronkan manual dari JSON yang sama
 * supaya timeline UI tidak kosong padahal engine sudah terisi.
 *
 * Parsing manual (bukan deserialize lewat library) karena JSON ini milik
 * Rust (`timeline.rs::Project`) dan sisi Kotlin memang sengaja tidak punya
 * kelas data yang mirror penuh (lihat [EditorModel.kt]) -- field yang tidak
 * relevan untuk timeline UI dasar (transform/speed/dll) diabaikan di sini.
 */
internal fun parseTracksFromProjectJson(projectJson: String): List<UiTrack> {
    val root = JSONObject(projectJson)
    val tracksJson = root.optJSONArray("tracks") ?: JSONArray()
    val tracks = mutableListOf<UiTrack>()
    for (i in 0 until tracksJson.length()) {
        val t = tracksJson.getJSONObject(i)
        val kindTag = t.optString("kind", "Video")
        val kind = when (kindTag) {
            "Audio" -> MediaKind.AUDIO
            "Text" -> MediaKind.TEXT
            else -> MediaKind.VIDEO
        }
        val clipsJson = t.optJSONArray("clips") ?: JSONArray()
        val clips = mutableListOf<UiClip>()
        for (j in 0 until clipsJson.length()) {
            val c = clipsJson.getJSONObject(j)
            clips += UiClip(
                id = c.getString("id"),
                sourceId = c.getString("source_id"),
                startAtUs = c.getLong("start_at"),
                durationUs = c.getLong("duration"),
                sourceInUs = c.optLong("source_in", 0L),
                transitionIn = transitionInFromJson(c.optJSONObject("transition_in")),
                transitionOut = transitionOutFromJson(c.optJSONObject("transition_out")),
                text = textFromJson(c.optJSONObject("text")),
                // Disimpan terpisah dari kurva `volume` supaya mudah dibaca balik.
                volume = c.optDouble("ui_volume", 1.0).toFloat(),
                fadeInUs = c.optLong("ui_fade_in", 0L),
                fadeOutUs = c.optLong("ui_fade_out", 0L),
                effects = effectsFromJson(c.optJSONObject("effects")),
                speed = speedFromJson(c.optJSONObject("speed")),
                framing = framingFromJson(c.optJSONObject("framing")),
                shape = shapeFromJson(c.optJSONObject("shape")),
            ).liftTextStyle().let { parsedClip ->
                val (px, py, scale) = transformFromJson(c.optJSONObject("transform"))
                parsedClip.copy(
                    rotation = c.optDouble("ui_rotation", 0.0),
                    opacity = c.optDouble("ui_opacity", 1.0),
                    keys = keysFromJson(c.optJSONArray("ui_keys")),
                    // Posisi dasar disimpan sendiri: kurva `transform` sudah berisi animasi.
                    transformPositionX = c.optDouble("ui_x", px),
                    transformPositionY = c.optDouble("ui_y", py),
                    transformScale = c.optDouble("ui_scale", scale),
                    animIn = animFromJson(c.optJSONObject("ui_anim_in")),
                    animOut = animFromJson(c.optJSONObject("ui_anim_out")),
                    animLoop = animFromJson(c.optJSONObject("ui_anim_loop")),
                    textAnim = textAnimFromJson(c.optJSONObject("ui_text_anim")),
                    blend = c.optString("blend", "Normal"),
                    chroma = chromaFromJson(c.optJSONObject("chroma")),
                    style = styleFromJson(c.optJSONObject("ui_style")),
                    fill = fillFromJson(c.optJSONObject("ui_fill")),
                )
            }
        }
        tracks += UiTrack(
            id = t.getString("id"),
            // Di engine bentuk ada di baris Video; di UI barisnya sendiri.
            kind = if (clips.isNotEmpty() && clips.all { it.shape != null }) MediaKind.SHAPE else kind,
            name = t.optString("name", if (kind == MediaKind.AUDIO) "Audio" else "Video"),
            clips = clips,
        )
    }
    return tracks
}
