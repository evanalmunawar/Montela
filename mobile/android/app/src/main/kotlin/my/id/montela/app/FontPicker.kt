package my.id.montela.app

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/** Cari & pilih font; yang belum ada diunduh saat diketuk. */
@Composable
fun FontPickerDialog(viewModel: EditorViewModel, onDismiss: () -> Unit) {
    var query by remember { mutableStateOf("") }
    val catalog = viewModel.fontCatalog
    val shown = remember(query) { catalog.filter { it.name.contains(query.trim(), ignoreCase = true) } }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Pilih font") },
        text = {
            Column {
                OutlinedTextField(value = query, onValueChange = { query = it }, label = { Text("Cari") }, singleLine = true)
                LazyColumn(modifier = Modifier.height(320.dp)) {
                    item {
                        ListItem(
                            headlineContent = { Text("Bawaan (Inter)") },
                            modifier = Modifier.clickable {
                                viewModel.updateText { it.copy(font = null) }
                                onDismiss()
                            },
                        )
                    }
                    items(shown, key = { it.name }) { entry ->
                        ListItem(
                            headlineContent = { Text(entry.name) },
                            trailingContent = {
                                when {
                                    viewModel.downloadingFont == entry.name -> CircularProgressIndicator()
                                    viewModel.isFontDownloaded(entry) -> Text("Tersimpan")
                                    else -> Text("Unduh")
                                }
                            },
                            modifier = Modifier.clickable(enabled = viewModel.downloadingFont == null) {
                                viewModel.applyFont(entry, onDone = onDismiss)
                            },
                        )
                    }
                }
                viewModel.fontError?.let { Text(it) }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Tutup") } },
    )
}
