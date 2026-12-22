package my.id.montela.app

import androidx.compose.ui.Alignment
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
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
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.filled.Animation
import androidx.compose.material.icons.filled.RestartAlt
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Movie
import androidx.compose.material.icons.filled.Image
import androidx.compose.material.icons.filled.MusicNote

/**
 * Editor Montela Android -- layar utama, MENGGANTIKAN proof-of-concept
 * sebelumnya (lihat riwayat commit `ae9b8db`, yang cuma render teks demo
 * statis). Sekarang editor inti sungguhan: import media, susun clip di
 * timeline ([TimelineView]), preview hasil render ([PreviewView]), dan
 * export ([EditorViewModel.exportProject]) -- mirror fungsi gabungan
 * `App.tsx` + `Dashboard.tsx` sisi web/desktop, scope DIBATASI ke fitur
 * paling inti (lihat docs/mobile-architecture.md & diskusi 2026-12-20):
 * BELUM ada trim presisi dengan handle visual, transform/keyframe, efek,
 * transisi, atau project file save/load dari storage lokal -- semua itu
 * fitur lanjutan yang bisa ditambah di atas fondasi ini.
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MontelaTheme {
                Surface(modifier = Modifier.fillMaxSize()) {
                    EditorScreen()
                }
            }
        }
    }
}

private class EditorViewModelFactory(private val appContext: android.content.Context) : ViewModelProvider.Factory {
    @Suppress("UNCHECKED_CAST")
    override fun <T : androidx.lifecycle.ViewModel> create(modelClass: Class<T>): T {
        return EditorViewModel(appContext) as T
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EditorScreen() {
    val context = LocalContext.current
    val viewModel: EditorViewModel = viewModel(factory = remember { EditorViewModelFactory(context.applicationContext) })
    val snackbarHostState = remember { SnackbarHostState() }

    LaunchedEffect(viewModel.statusMessage) {
        viewModel.statusMessage?.let {
            snackbarHostState.showSnackbar(it)
            viewModel.clearStatus()
        }
    }

    val pickVideo = rememberMediaPickerLauncher("video/*") { viewModel.importMedia(it) }
    val pickImage = rememberMediaPickerLauncher("image/*") { viewModel.importMedia(it) }
    val pickAudio = rememberMediaPickerLauncher("audio/*") { viewModel.importMedia(it) }

    var showMenu by remember { mutableStateOf(false) }
    var showOpenDialog by remember { mutableStateOf(false) }
    var showRenameDialog by remember { mutableStateOf(false) }

    ProjectDialogs(
        viewModel = viewModel,
        showRename = showRenameDialog,
        showOpen = showOpenDialog,
        onDismissRename = { showRenameDialog = false },
        onDismissOpen = { showOpenDialog = false },
    )

    var showTransition by remember { mutableStateOf(false) }
    val selectedClipId = viewModel.selectedClipId
    val selectedTrack = viewModel.tracks.find { t -> t.clips.any { it.id == selectedClipId } }
    val selectedClip = selectedTrack?.clips?.find { it.id == selectedClipId }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Text(
                        viewModel.currentProjectName,
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        modifier = Modifier.clickable { showRenameDialog = true },
                    )
                },
                actions = {
                    IconButton(onClick = { viewModel.saveProject() }, enabled = !viewModel.isBusy) {
                        Icon(Icons.Filled.Save, contentDescription = "Simpan project")
                    }
                    IconButton(onClick = {
                        viewModel.refreshSavedProjects()
                        showOpenDialog = true
                    }, enabled = !viewModel.isBusy) {
                        Icon(Icons.Filled.FolderOpen, contentDescription = "Buka project")
                    }
                    Button(onClick = { viewModel.exportProject() }, enabled = !viewModel.isBusy) {
                        Text("Export")
                    }
                    IconButton(onClick = { showMenu = true }) {
                        Icon(Icons.Filled.MoreVert, contentDescription = "Menu lainnya")
                    }
                    DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                        DropdownMenuItem(
                            text = { Text("Project baru") },
                            enabled = !viewModel.isBusy,
                            onClick = { viewModel.newProject(); showMenu = false },
                        )
                        DropdownMenuItem(
                            text = { Text("Ganti nama") },
                            onClick = { showRenameDialog = true; showMenu = false },
                        )
                    }
                },
            )
        },
        snackbarHost = { SnackbarHost(snackbarHostState) },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            // Preview mengisi sisa ruang, jadi timeline & toolbar selalu terlihat.
            Box(
                modifier = Modifier.fillMaxWidth().weight(1f).padding(8.dp),
                contentAlignment = Alignment.Center,
            ) {
                PreviewView(
                    bitmap = viewModel.previewBitmap,
                    aspectRatio = 9f / 16f,
                    outputWidth = viewModel.outputWidth,
                    onTransformPan = selectedTrack?.let { track ->
                        { dx, dy -> viewModel.moveClipTransform(track.id, selectedClipId!!, dx, dy) }
                    },
                    onTransformZoom = selectedTrack?.let { track ->
                        { factor -> viewModel.scaleClipTransform(track.id, selectedClipId!!, factor) }
                    },
                )
                if (viewModel.isBusy) CircularProgressIndicator()
            }

            if (viewModel.exportProgress != null) {
                LinearProgressIndicator(
                    progress = { viewModel.exportProgress ?: 0f },
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            TransportBar(viewModel)

            TimelineView(
                tracks = viewModel.tracks,
                selectedClipId = selectedClipId,
                playheadUs = viewModel.playheadUs,
                durationUs = viewModel.durationUs,
                onSelectClip = viewModel::selectClip,
                onMoveClip = viewModel::moveClip,
                onTrimClip = viewModel::trimClip,
                onSeek = viewModel::seekTo,
                modifier = Modifier.fillMaxWidth(),
            )

            Surface(color = MaterialTheme.colorScheme.surfaceContainer, modifier = Modifier.fillMaxWidth()) {
                Column {
                    if (selectedTrack != null && selectedClip != null) {
                        if (showTransition) {
                            TransitionPanel(
                                clip = selectedClip,
                                onSetTransitionIn = { viewModel.setTransitionIn(selectedTrack.id, selectedClip.id, it) },
                                onSetTransitionOut = { viewModel.setTransitionOut(selectedTrack.id, selectedClip.id, it) },
                            )
                        }
                        Row(modifier = Modifier.horizontalScroll(rememberScrollState())) {
                            if (selectedTrack.kind != MediaKind.AUDIO) {
                                ToolButton(Icons.Filled.Animation, "Transisi") { showTransition = !showTransition }
                                ToolButton(Icons.Filled.RestartAlt, "Reset posisi", selectedClip.hasCustomTransform) {
                                    viewModel.resetClipTransform(selectedTrack.id, selectedClip.id)
                                }
                            }
                            ToolButton(Icons.Filled.Delete, "Hapus") {
                                viewModel.deleteClip(selectedTrack.id, selectedClip.id)
                            }
                            ToolButton(Icons.Filled.Check, "Selesai") {
                                showTransition = false
                                viewModel.selectClip(null)
                            }
                        }
                    } else {
                        if (viewModel.importedMedia.isNotEmpty()) {
                            LazyRow(
                                modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                items(viewModel.importedMedia) { media ->
                                    AssistChip(
                                        onClick = { viewModel.addClipToTimeline(media) },
                                        label = { Text("+ " + media.displayName.take(18), maxLines = 1) },
                                    )
                                }
                            }
                        }
                        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                            ToolButton(Icons.Filled.Movie, "Video", !viewModel.isBusy, pickVideo)
                            ToolButton(Icons.Filled.Image, "Gambar", !viewModel.isBusy, pickImage)
                            ToolButton(Icons.Filled.MusicNote, "Audio", !viewModel.isBusy, pickAudio)
                        }
                    }
                }
            }
        }
    }
}
