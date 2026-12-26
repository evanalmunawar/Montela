package my.id.montela.app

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
    val deviceContext = LocalContext.current
    val best = remember { deviceContext.maxResolution() }
    val exporting = viewModel.exportProgress != null

    // Ukuran genap (syarat H.264), rasio sama dengan project.
    fun scaled(side: Int) = Math.round(side.toDouble() * resolution / short / 2).toInt() * 2

    // Ditolak pun ekspor tetap jalan, hanya tanpa notifikasi.
    val askNotification = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        viewModel.exportProject(scaled(width), scaled(height), fps)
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
            modifier = Modifier.fillMaxSize().padding(padding).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("Resolusi", style = MaterialTheme.typography.labelLarge)
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (option in RESOLUTIONS.filter { it <= maxOf(best, short) }) {
                    FilterChip(
                        selected = resolution == option,
                        enabled = !exporting,
                        onClick = { resolution = option },
                        label = { Text("${option}p") },
                    )
                }
            }
            Text("FPS", style = MaterialTheme.typography.labelLarge)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (option in listOf(24, 30, 60)) {
                    FilterChip(
                        selected = fps == option,
                        enabled = !exporting,
                        onClick = { fps = option },
                        label = { Text("$option") },
                    )
                }
            }
            Text(
                "${scaled(width)}×${scaled(height)} • ${formatUs(viewModel.durationUs)}",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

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
                        else viewModel.exportProject(scaled(width), scaled(height), fps)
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
                                .setType("video/mp4")
                                .putExtra(Intent.EXTRA_STREAM, uri)
                                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                            context.startActivity(Intent.createChooser(send, "Bagikan video"))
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
