package my.id.montela.app

import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.RangeSlider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import android.Manifest
import android.content.Intent
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ExportScreen(viewModel: EditorViewModel, onBack: () -> Unit) {
    val context = LocalContext.current
    val width = viewModel.outputWidth
    val height = viewModel.outputHeight
    val short = minOf(width, height)
    var resolution by remember { mutableIntStateOf(short) }
    var fps by remember { mutableIntStateOf(30) }
    var mode by remember { mutableIntStateOf(0) }
    var png by remember { mutableStateOf(false) }
    var kbps by remember { mutableIntStateOf(192) }
    val totalSeconds = (viewModel.durationUs / 1_000_000f).coerceAtLeast(0.1f)
    var range by remember { mutableStateOf(0f..totalSeconds) }
    val deviceContext = LocalContext.current
    val best = remember { deviceContext.maxResolution() }
    val exporting = viewModel.exportProgress != null

    // Ukuran genap (syarat H.264), rasio sama dengan project.
    fun scaled(side: Int) = Math.round(side.toDouble() * resolution / short / 2).toInt() * 2

    // Gambar dirender seperti preview, jadi tidak bisa lebih besar dari project.
    val frameScale = minOf(1.0, resolution.toDouble() / short)
    fun frames() = ExportSpec.Frames(
        fps = fps,
        scale = frameScale,
        width = Math.round(width * frameScale).toInt(),
        height = Math.round(height * frameScale).toInt(),
        startUs = (range.start * 1_000_000L).toLong(),
        endUs = minOf(viewModel.durationUs, (range.endInclusive * 1_000_000L).toLong()),
        png = png,
    )

    fun spec(): ExportSpec = when (mode) {
        1 -> frames()
        2 -> ExportSpec.Audio(kbps)
        else -> ExportSpec.Video(scaled(width), scaled(height), fps)
    }

    // Ditolak pun ekspor tetap jalan, hanya tanpa notifikasi.
    val askNotification = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        viewModel.exportProject(spec())
    }

    BackHandler { onBack() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Export") },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Kembali")
                    }
                },
            )
        },
    ) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Choices(listOf("Video", "Gambar (ZIP)", "Audio (MP3)"), mode, !exporting) { mode = it }
            if (mode != 2) {
                Text("Resolusi", style = MaterialTheme.typography.labelLarge)
                val options = RESOLUTIONS.filter { it <= if (mode == 1) short else maxOf(best, short) }
                Choices(options.map { "${it}p" }, options.indexOf(resolution), !exporting) { resolution = options[it] }
                Text("FPS", style = MaterialTheme.typography.labelLarge)
                val rates = listOf(24, 30, 60)
                Choices(rates.map { "$it" }, rates.indexOf(fps), !exporting) { fps = rates[it] }
            }
            when (mode) {
                1 -> {
                    Text("Format", style = MaterialTheme.typography.labelLarge)
                    Choices(listOf("JPG", "PNG"), if (png) 1 else 0, !exporting) { png = it == 1 }
                    Text(
                        "Rentang %.1f – %.1f dtk".format(range.start, range.endInclusive),
                        style = MaterialTheme.typography.labelLarge,
                    )
                    RangeSlider(value = range, onValueChange = { range = it }, valueRange = 0f..totalSeconds, enabled = !exporting)
                    val spec = frames()
                    // Perkiraan kasar: JPG ~0,2 byte per pixel, PNG ~1,5.
                    val megabytes = spec.count.toLong() * spec.width * spec.height * (if (png) 15 else 2) / 10 / 1_000_000
                    Hint("${spec.count} gambar ${spec.width}×${spec.height} • kira-kira $megabytes MB\nDisimpan di Documents/Montela")
                }
                2 -> {
                    Text("Kualitas", style = MaterialTheme.typography.labelLarge)
                    val rates = listOf(128, 192, 320)
                    Choices(rates.map { "$it kbps" }, rates.indexOf(kbps), !exporting) { kbps = rates[it] }
                    Hint("${formatUs(viewModel.durationUs)} • disimpan di Music/Montela")
                }
                else -> Hint("${scaled(width)}×${scaled(height)} • ${formatUs(viewModel.durationUs)}")
            }

            val progress = viewModel.exportProgress
            if (progress != null) {
                LinearProgressIndicator(progress = { progress }, modifier = Modifier.fillMaxWidth())
                Text(listOfNotNull("Mengekspor ${ExportJob.name} ${(progress * 100).roundToInt()}%", ExportJob.remainingText()).joinToString(" • "))
                Text(
                    "Boleh lanjut ngedit atau tinggalkan aplikasinya.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                OutlinedButton(
                    enabled = !ExportJob.cancelling,
                    onClick = { ExportJob.cancel() },
                    modifier = Modifier.fillMaxWidth(),
                ) { Text("Batalkan ekspor") }
            } else {
                Button(
                    onClick = {
                        if (Build.VERSION.SDK_INT >= 33) askNotification.launch(Manifest.permission.POST_NOTIFICATIONS)
                        else viewModel.exportProject(spec())
                    },
                    enabled = !viewModel.isBusy,
                    modifier = Modifier.fillMaxWidth(),
                ) { Text("Mulai export") }
            }

            viewModel.exported?.let { result ->
                Text("Selesai. Tersimpan di ${result.location}")
                result.uri?.let { uri ->
                    OutlinedButton(
                        onClick = {
                            val send = Intent(Intent.ACTION_SEND)
                                .setType(result.mime)
                                .putExtra(Intent.EXTRA_STREAM, uri)
                                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                            context.startActivity(Intent.createChooser(send, "Bagikan hasil ekspor"))
                        },
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text("Bagikan") }
                }
            }
            // Kalau gagal, pesannya tampil di sini.
            viewModel.statusMessage?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
    }
}

@Composable
private fun Choices(labels: List<String>, selected: Int, enabled: Boolean, onSelect: (Int) -> Unit) {
    Row(
        modifier = Modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        labels.forEachIndexed { index, label ->
            FilterChip(selected = index == selected, enabled = enabled, onClick = { onSelect(index) }, label = { Text(label) })
        }
    }
}

@Composable
private fun Hint(text: String) =
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
