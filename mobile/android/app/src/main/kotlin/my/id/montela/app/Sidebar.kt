package my.id.montela.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.BugReport
import androidx.compose.material.icons.filled.Cloud
import androidx.compose.material.icons.filled.Code
import androidx.compose.material.icons.filled.Description
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Language
import androidx.compose.material.icons.filled.PhotoCamera
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalDrawerSheet
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp

private const val REPO = "https://github.com/evanalmunawar/Montela"

private class Link(val label: String, val url: String, val icon: ImageVector)

private val LINKS = listOf(
    Link("GitHub", "https://github.com/evanalmunawar", Icons.Filled.Code),
    Link("Instagram", "https://www.instagram.com/evanalmunawar", Icons.Filled.PhotoCamera),
    Link("Bluesky", "https://bsky.app/profile/evanalmunawar.my.id", Icons.Filled.Cloud),
    Link("Website", "https://evanalmunawar.my.id", Icons.Filled.Language),
)

private fun Context.openUrl(url: String) {
    runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
        .onFailure { Toast.makeText(this, "Tidak ada aplikasi untuk membuka tautan", Toast.LENGTH_SHORT).show() }
}

private fun Context.cacheBytes(): Long = cacheDir.walkBottomUp().filter { it.isFile }.sumOf { it.length() }

/** Isi laci samping beranda. */
@Composable
fun Sidebar() {
    val context = LocalContext.current
    val prefs = remember { context.settings }
    var light by remember { mutableStateOf(context.lightPreview) }
    var imageSeconds by remember { mutableIntStateOf(prefs.getInt(KEY_IMAGE_SECONDS, 5)) }
    var textSeconds by remember { mutableIntStateOf(prefs.getInt(KEY_TEXT_SECONDS, 3)) }
    var cache by remember { mutableLongStateOf(context.cacheBytes()) }
    var info by remember { mutableStateOf<Pair<String, String>?>(null) }

    ModalDrawerSheet(
        modifier = Modifier.width(310.dp),
        drawerShape = RoundedCornerShape(topEnd = 28.dp, bottomEnd = 28.dp),
    ) {
        Column(
            modifier = Modifier.verticalScroll(rememberScrollState()).padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Column(
                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(20.dp))
                    .background(Brush.linearGradient(listOf(Purple, Teal))).padding(16.dp),
            ) {
                Text("Montela", style = MaterialTheme.typography.headlineSmall, color = Color.White)
                Text("Build ${BuildConfig.VERSION_CODE}", style = MaterialTheme.typography.labelMedium, color = Color.White)
                if (BuildConfig.UPDATE_ENABLED) {
                    Button(onClick = { requestUpdateCheck() }, modifier = Modifier.padding(top = 8.dp)) { Text("Cek update") }
                }
            }

            Section("Performa") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Preview ringan")
                        Hint("Lebih lancar, preview agak buram. Ekspor tetap tajam.")
                    }
                    Switch(
                        checked = light,
                        onCheckedChange = {
                            light = it
                            prefs.edit().putBoolean(KEY_LIGHT_PREVIEW, it).apply()
                        },
                    )
                }
            }

            Section("Durasi klip baru") {
                Seconds("Gambar", imageSeconds) {
                    imageSeconds = it
                    prefs.edit().putInt(KEY_IMAGE_SECONDS, it).apply()
                }
                Seconds("Teks & bentuk", textSeconds) {
                    textSeconds = it
                    prefs.edit().putInt(KEY_TEXT_SECONDS, it).apply()
                }
            }

            Section("Penyimpanan") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Cache ${"%.1f".format(cache / 1_048_576.0)} MB")
                        Hint("Project dan media tidak ikut terhapus.")
                    }
                    TextButton(
                        // Ekspor yang berjalan menulis ke cache.
                        enabled = cache > 0 && ExportJob.progress == null,
                        onClick = {
                            context.cacheDir.listFiles()?.forEach { it.deleteRecursively() }
                            cache = context.cacheBytes()
                        },
                    ) { Text("Bersihkan") }
                }
            }

            Section("Lainnya") {
                Item("Tentang", Icons.Filled.Info) {
                    info = "Tentang" to "Montela adalah video editor gratis buatan Kudo (Evan Almunawar).\nBuild ${BuildConfig.VERSION_CODE}"
                }
                Item("Lisensi open source", Icons.Filled.Description) {
                    info = "Lisensi open source" to
                        "Kode Montela: Apache 2.0\nFFmpeg + x264: GPL\nffmpeg-kit: LGPL / GPL\n" +
                        "Jetpack Compose, Kotlin: Apache 2.0\nGoogle Fonts: lisensi masing-masing font\n\nSumber: $REPO"
                }
                Item("Lapor bug", Icons.Filled.BugReport) { context.openUrl("$REPO/issues/new") }
            }

            Section("Ikuti") {
                LINKS.forEach { link -> Item(link.label, link.icon) { context.openUrl(link.url) } }
            }
        }
    }

    info?.let { (title, body) ->
        AlertDialog(
            onDismissRequest = { info = null },
            title = { Text(title) },
            text = { Text(body) },
            confirmButton = { TextButton(onClick = { info = null }) { Text("Tutup") } },
        )
    }
}

@Composable
private fun Section(title: String, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp))
            .background(MaterialTheme.colorScheme.surfaceVariant).padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(title, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
        content()
    }
}

@Composable
private fun Hint(text: String) =
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)

@Composable
private fun Seconds(label: String, selected: Int, onSelect: (Int) -> Unit) {
    Text(label)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (option in listOf(2, 3, 5)) {
            FilterChip(selected = selected == option, onClick = { onSelect(option) }, label = { Text("$option dtk") })
        }
    }
}

@Composable
private fun Item(label: String, icon: ImageVector, onClick: () -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick).padding(vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null)
        Text(label, modifier = Modifier.weight(1f).padding(start = 12.dp))
        Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null)
    }
}
