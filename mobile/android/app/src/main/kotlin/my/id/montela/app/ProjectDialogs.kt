package my.id.montela.app

import androidx.activity.compose.setContent
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.FolderOpen
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Save
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel

@Composable
fun ProjectDialogs(
    viewModel: EditorViewModel,
    showRename: Boolean,
    showOpen: Boolean,
    onDismissRename: () -> Unit,
    onDismissOpen: () -> Unit,
) {
    if (showRename) {
        var nameInput by remember { mutableStateOf(viewModel.currentProjectName) }
        AlertDialog(
            onDismissRequest = { onDismissRename() },
            title = { Text("Nama project") },
            text = {
                OutlinedTextField(value = nameInput, onValueChange = { nameInput = it }, singleLine = true)
            },
            confirmButton = {
                TextButton(onClick = {
                    viewModel.renameProject(nameInput.ifBlank { "Montela Project" })
                    viewModel.saveProject()
                    onDismissRename()
                }) { Text("Simpan") }
            },
            dismissButton = {
                TextButton(onClick = { onDismissRename() }) { Text("Batal") }
            },
        )
    }

    if (showOpen) {
        AlertDialog(
            onDismissRequest = { onDismissOpen() },
            title = { Text("Buka project") },
            text = {
                if (viewModel.savedProjects.isEmpty()) {
                    Text("Belum ada project tersimpan.")
                } else {
                    LazyColumn {
                        items(viewModel.savedProjects) { info ->
                            ListItem(
                                headlineContent = { Text(info.name) },
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable {
                                        viewModel.loadProject(info.id)
                                        onDismissOpen()
                                    },
                                trailingContent = {
                                    IconButton(onClick = { viewModel.deleteSavedProject(info.id) }) {
                                        Icon(Icons.Filled.Delete, contentDescription = "Hapus")
                                    }
                                },
                            )
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { onDismissOpen() }) { Text("Tutup") }
            },
        )
    }
}
