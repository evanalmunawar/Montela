package my.id.montela.app

import android.content.Intent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

/** Chip progres di bar atas; hilang kalau tidak ada ekspor atau hasilnya sudah dilihat. */
@Composable
fun ExportChip() {
    var open by remember { mutableStateOf(false) }
    val progress = ExportJob.progress
    if (progress != null || ExportJob.result != null) {
        TextButton(onClick = { open = true }) {
            Text(if (progress != null) "⏳ ${(progress * 100).roundToInt()}%" else "✓ Ekspor")
        }
    }
    if (open) ExportStatusDialog(onDismiss = { open = false })
}

@Composable
private fun ExportStatusDialog(onDismiss: () -> Unit) {
    val context = LocalContext.current
    val progress = ExportJob.progress
    val result = ExportJob.result
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Ekspor ${ExportJob.name}") },
        text = {
            Column {
                if (progress != null) {
                    LinearProgressIndicator(progress = { progress }, modifier = Modifier.fillMaxWidth())
                    Text(
                        listOfNotNull("${(progress * 100).roundToInt()}%", ExportJob.remainingText()).joinToString(" • "),
                        modifier = Modifier.padding(top = 8.dp),
                    )
                } else {
                    Text(result?.let { "Selesai. Tersimpan di ${it.location}" } ?: "Ekspor tidak berjalan.")
                }
            }
        },
        confirmButton = {
            val uri = result?.uri
            if (progress == null && uri != null) {
                TextButton(onClick = {
                    val send = Intent(Intent.ACTION_SEND)
                        .setType(result?.mime)
                        .putExtra(Intent.EXTRA_STREAM, uri)
                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    context.startActivity(Intent.createChooser(send, "Bagikan hasil ekspor"))
                }) { Text("Bagikan") }
            }
            if (progress != null) {
                TextButton(enabled = !ExportJob.cancelling, onClick = { ExportJob.cancel() }) { Text("Batalkan ekspor") }
            }
        },
        dismissButton = {
            TextButton(onClick = {
                if (progress == null) ExportJob.clearResult()
                onDismiss()
            }) { Text("Tutup") }
        },
    )
}
