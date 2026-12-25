package my.id.montela.app

import android.Manifest
import android.content.ContentUris
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import android.provider.Settings
import android.util.Size
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.montela_mobile.svgToPng

private data class DeviceMedia(val uri: Uri, val name: String, val isVideo: Boolean)

private val PERMISSIONS: Array<String> = when {
    Build.VERSION.SDK_INT >= 34 -> arrayOf(
        Manifest.permission.READ_MEDIA_IMAGES,
        Manifest.permission.READ_MEDIA_VIDEO,
        Manifest.permission.READ_MEDIA_AUDIO,
        Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED,
    )
    Build.VERSION.SDK_INT >= 33 -> arrayOf(
        Manifest.permission.READ_MEDIA_IMAGES,
        Manifest.permission.READ_MEDIA_VIDEO,
        Manifest.permission.READ_MEDIA_AUDIO,
    )
    else -> arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
}

/** Android 14+: pengguna hanya memberi akses ke sebagian foto/video. */
private fun Context.hasPartialAccess() = Build.VERSION.SDK_INT >= 34 &&
    checkSelfPermission(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED) == PackageManager.PERMISSION_GRANTED &&
    checkSelfPermission(Manifest.permission.READ_MEDIA_IMAGES) != PackageManager.PERMISSION_GRANTED

private enum class MediaFilter(val label: String) { ALL("Semua"), VIDEO("Video"), IMAGE("Gambar") }

private fun Context.hasMediaAccess() =
    PERMISSIONS.any { checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }

/** Panel media: tap sekali = [onPick] lalu panel ditutup pemanggil. */
@Composable
fun MediaPanel(
    onPick: (Uri) -> Unit,
    onBrowseFiles: (mime: String) -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    var audioTab by remember { mutableStateOf(false) }
    var granted by remember { mutableStateOf(context.hasMediaAccess()) }
    var denied by remember { mutableStateOf(false) }
    var filter by remember { mutableStateOf(MediaFilter.ALL) }
    var partial by remember { mutableStateOf(context.hasPartialAccess()) }
    // Naik setiap izin berubah supaya daftar dibaca ulang.
    var reload by remember { mutableIntStateOf(0) }
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        granted = context.hasMediaAccess()
        denied = !granted
        partial = context.hasPartialAccess()
        reload++
    }
    BackHandler(onBack = onClose)

    Column(modifier = modifier.background(MaterialTheme.colorScheme.surfaceContainer)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = { audioTab = false }) { TabLabel("Media", !audioTab) }
            TextButton(onClick = { audioTab = true }) { TabLabel("Audio", audioTab) }
            Box(modifier = Modifier.weight(1f))
            TextButton(onClick = { onBrowseFiles(if (audioTab) "audio/*" else "*/*") }) { Text("File") }
            IconButton(onClick = onClose) { Icon(Icons.Filled.Close, contentDescription = "Tutup") }
        }

        if (!granted) {
            Column(
                modifier = Modifier.fillMaxSize().padding(24.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Text("Montela perlu akses ke foto, video, dan audio kamu.", textAlign = TextAlign.Center)
                Button(onClick = { request.launch(PERMISSIONS) }, modifier = Modifier.padding(top = 12.dp)) {
                    Text("Izinkan Akses")
                }
                if (denied) {
                    TextButton(onClick = {
                        context.startActivity(
                            Intent(
                                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                                Uri.fromParts("package", context.packageName, null),
                            ),
                        )
                        onClose()
                    }) { Text("Buka Pengaturan") }
                }
            }
            return@Column
        }

        if (!audioTab) {
            Row(
                modifier = Modifier.padding(horizontal = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (option in MediaFilter.entries) {
                    FilterChip(selected = filter == option, onClick = { filter = option }, label = { Text(option.label) })
                }
            }
            if (partial) {
                Row(modifier = Modifier.padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "Hanya media yang kamu pilih yang tampil.",
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.weight(1f),
                    )
                    TextButton(onClick = { request.launch(PERMISSIONS) }) { Text("Tambah") }
                }
            }
        }

        val items by produceState<List<DeviceMedia>?>(null, audioTab, reload) {
            value = null
            value = withContext(Dispatchers.IO) { queryMedia(context, audioTab) }
        }
        val list = items?.filter { item ->
            audioTab || filter == MediaFilter.ALL || item.isVideo == (filter == MediaFilter.VIDEO)
        }
        when {
            list == null -> Text("Memuat...", modifier = Modifier.padding(16.dp))
            list.isEmpty() -> Text("Tidak ada media.", modifier = Modifier.padding(16.dp))
            audioTab -> LazyColumn(modifier = Modifier.fillMaxSize()) {
                items(list) { item ->
                    ListItem(
                        leadingContent = { Icon(Icons.Filled.MusicNote, contentDescription = null) },
                        headlineContent = { Text(item.name, maxLines = 1) },
                        modifier = Modifier.clickable { onPick(item.uri) },
                    )
                }
            }
            else -> LazyVerticalGrid(
                columns = GridCells.Fixed(4),
                modifier = Modifier.fillMaxSize(),
                horizontalArrangement = Arrangement.spacedBy(2.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                items(list) { item -> Thumbnail(item) { onPick(item.uri) } }
            }
        }
    }
}

@Composable
private fun TabLabel(text: String, selected: Boolean) {
    Text(text, color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
}

@Composable
private fun Thumbnail(item: DeviceMedia, onClick: () -> Unit) {
    val context = LocalContext.current
    val bitmap by produceState<Bitmap?>(null, item.uri) {
        value = withContext(Dispatchers.IO) { loadThumbnail(context, item) }
    }
    Box(modifier = Modifier.aspectRatio(1f).background(Color.DarkGray).clickable(onClick = onClick)) {
        bitmap?.let {
            Image(it.asImageBitmap(), item.name, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        }
        if (item.isVideo) {
            Text("▶", color = Color.White, modifier = Modifier.align(Alignment.BottomEnd).padding(4.dp))
        }
    }
}

private fun loadThumbnail(context: Context, item: DeviceMedia): Bitmap? = try {
    val resolver = context.contentResolver
    when {
        // Android tidak bisa membaca SVG; engine yang menggambarnya.
        item.name.endsWith(".svg", ignoreCase = true) -> resolver.openInputStream(item.uri)?.use {
            val png = svgToPng(it.readBytes(), 240u)
            BitmapFactory.decodeByteArray(png, 0, png.size)
        }
        Build.VERSION.SDK_INT >= 29 -> resolver.loadThumbnail(item.uri, Size(240, 240), null)
        item.isVideo -> MediaMetadataRetriever().let { retriever ->
            try {
                retriever.setDataSource(context, item.uri)
                retriever.getFrameAtTime(0L)?.let { Bitmap.createScaledBitmap(it, 240, 240, true) }
            } finally {
                retriever.release()
            }
        }
        else -> resolver.openInputStream(item.uri)?.use {
            BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = 8 })
        }
    }
} catch (e: Exception) {
    null
}

/** Format yang bisa dibaca engine, langsung atau setelah diubah saat impor. */
private fun queryMedia(context: Context, audio: Boolean): List<DeviceMedia> {
    val collections = if (audio) {
        listOf(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI)
    } else {
        listOf(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, MediaStore.Video.Media.EXTERNAL_CONTENT_URI)
    }
    val supported = if (audio) {
        setOf("mp3", "wav", "aac", "m4a", "ogg", "flac")
    } else {
        setOf("jpg", "jpeg", "png", "webp", "bmp", "gif", "heic", "heif", "avif", "svg", "mp4", "mov", "mkv", "webm", "avi", "3gp")
    }
    val columns = arrayOf(
        MediaStore.MediaColumns._ID,
        MediaStore.MediaColumns.DISPLAY_NAME,
        MediaStore.MediaColumns.DATE_ADDED,
    )
    val result = mutableListOf<Pair<Long, DeviceMedia>>()
    for (collection in collections) {
        val isVideo = collection == MediaStore.Video.Media.EXTERNAL_CONTENT_URI
        context.contentResolver.query(collection, columns, null, null, null)?.use { cursor ->
            while (cursor.moveToNext()) {
                val name = cursor.getString(1) ?: continue
                if (name.substringAfterLast('.').lowercase() !in supported) continue
                val uri = ContentUris.withAppendedId(collection, cursor.getLong(0))
                result += cursor.getLong(2) to DeviceMedia(uri, name, isVideo)
            }
        }
    }
    return result.sortedByDescending { it.first }.map { it.second }
}
