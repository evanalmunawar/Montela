package my.id.montela.app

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
            MaterialTheme {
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

    if (showRenameDialog) {
        var nameInput by remember { mutableStateOf(viewModel.currentProjectName) }
        AlertDialog(
            onDismissRequest = { showRenameDialog = false },
            title = { Text("Nama project") },
            text = {
                OutlinedTextField(value = nameInput, onValueChange = { nameInput = it }, singleLine = true)
            },
            confirmButton = {
                TextButton(onClick = {
                    viewModel.renameProject(nameInput.ifBlank { "Montela Project" })
                    viewModel.saveProject()
                    showRenameDialog = false
                }) { Text("Simpan") }
            },
            dismissButton = {
                TextButton(onClick = { showRenameDialog = false }) { Text("Batal") }
            },
        )
    }

    if (showOpenDialog) {
        AlertDialog(
            onDismissRequest = { showOpenDialog = false },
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
                                        showOpenDialog = false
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
                TextButton(onClick = { showOpenDialog = false }) { Text("Tutup") }
            },
        )
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(viewModel.currentProjectName) },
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
                    IconButton(onClick = { viewModel.exportProject() }, enabled = !viewModel.isBusy) {
                        Icon(Icons.Filled.PlayArrow, contentDescription = "Export")
                    }
                    IconButton(onClick = { showMenu = true }) {
                        Icon(Icons.Filled.MoreVert, contentDescription = "Menu lainnya")
                    }
                    DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                        DropdownMenuItem(
                            text = { Text("Project baru") },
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
            val selectedForTransform = viewModel.selectedClipId?.let { id ->
                viewModel.tracks.find { t -> t.clips.any { it.id == id } }
            }
            PreviewView(
                bitmap = viewModel.previewBitmap,
                aspectRatio = 9f / 16f,
                outputWidth = viewModel.outputWidth,
                modifier = Modifier.fillMaxWidth(),
                onTransformPan = selectedForTransform?.let { track ->
                    { dx, dy -> viewModel.moveClipTransform(track.id, viewModel.selectedClipId!!, dx, dy) }
                },
                onTransformZoom = selectedForTransform?.let { track ->
                    { factor -> viewModel.scaleClipTransform(track.id, viewModel.selectedClipId!!, factor) }
                },
            )

            if (viewModel.exportProgress != null) {
                LinearProgressIndicator(
                    progress = { viewModel.exportProgress ?: 0f },
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth().padding(8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(onClick = pickVideo, enabled = !viewModel.isBusy) {
                    Icon(Icons.Filled.Add, contentDescription = null, modifier = Modifier.padding(end = 4.dp))
                    Text("Video")
                }
                Button(onClick = pickImage, enabled = !viewModel.isBusy) {
                    Icon(Icons.Filled.Add, contentDescription = null, modifier = Modifier.padding(end = 4.dp))
                    Text("Gambar")
                }
                Button(onClick = pickAudio, enabled = !viewModel.isBusy) {
                    Icon(Icons.Filled.Add, contentDescription = null, modifier = Modifier.padding(end = 4.dp))
                    Text("Audio")
                }
                if (viewModel.isBusy) {
                    CircularProgressIndicator(modifier = Modifier.padding(start = 4.dp))
                }
            }

            if (viewModel.importedMedia.isNotEmpty()) {
                Text(
                    "Media diimport (tap untuk tambah ke timeline):",
                    style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.padding(horizontal = 8.dp),
                )
                LazyRow(
                    modifier = Modifier.fillMaxWidth().padding(8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(viewModel.importedMedia) { media ->
                        AssistChip(
                            onClick = { viewModel.addClipToTimeline(media) },
                            label = { Text(media.displayName, maxLines = 1) },
                        )
                    }
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    "Timeline (${formatUs(viewModel.playheadUs)} / ${formatUs(viewModel.durationUs)})",
                    style = MaterialTheme.typography.labelMedium,
                )
                if (viewModel.selectedClipId != null) {
                    IconButton(onClick = {
                        val clipId = viewModel.selectedClipId
                        if (clipId != null) {
                            val track = viewModel.tracks.find { t -> t.clips.any { it.id == clipId } }
                            if (track != null) viewModel.deleteClip(track.id, clipId)
                        }
                    }) {
                        Icon(Icons.Filled.Delete, contentDescription = "Hapus clip")
                    }
                }
            }

            val selectedClipId = viewModel.selectedClipId
            if (selectedClipId != null) {
                val selectedTrack = viewModel.tracks.find { t -> t.clips.any { it.id == selectedClipId } }
                val selectedClip = selectedTrack?.clips?.find { it.id == selectedClipId }
                if (selectedTrack != null && selectedClip != null) {
                    if (selectedClip.hasCustomTransform) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                "Posisi digeser / diskalakan di preview",
                                style = MaterialTheme.typography.labelSmall,
                            )
                            TextButton(onClick = { viewModel.resetClipTransform(selectedTrack.id, selectedClip.id) }) {
                                Text("Reset posisi")
                            }
                        }
                    }
                    TransitionPanel(
                        clip = selectedClip,
                        onSetTransitionIn = { kind -> viewModel.setTransitionIn(selectedTrack.id, selectedClip.id, kind) },
                        onSetTransitionOut = { kind -> viewModel.setTransitionOut(selectedTrack.id, selectedClip.id, kind) },
                    )
                }
            }

            TimelineView(
                tracks = viewModel.tracks,
                selectedClipId = viewModel.selectedClipId,
                playheadUs = viewModel.playheadUs,
                durationUs = viewModel.durationUs,
                onSelectClip = viewModel::selectClip,
                onMoveClip = viewModel::moveClip,
                onTrimClip = viewModel::trimClip,
                onSeek = viewModel::seekTo,
                modifier = Modifier.fillMaxWidth().padding(8.dp),
            )
        }
    }
}

/**
 * Panel pilihan transisi untuk clip yang sedang terpilih -- muncul di bawah
 * timeline (bukan dialog modal, supaya pengguna masih bisa lihat clip
 * terkait sambil memilih). Tiga opsi transisi "masuk" (none/crossfade/
 * fade-from-black, mirror `TransitionInKind`) dan dua "keluar" (none/
 * fade-to-black, mirror `TransitionOutKind`) -- durasi transisi TIDAK bisa
 * disesuaikan dari panel ini dulu (selalu default 500ms, lihat
 * [EditorModel.kt]), penyesuaian durasi per-transisi adalah peningkatan
 * lanjutan di atas fondasi ini.
 */
@Composable
private fun TransitionPanel(
    clip: UiClip,
    onSetTransitionIn: (TransitionInKind?) -> Unit,
    onSetTransitionOut: (TransitionOutKind?) -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp)) {
        Text("Transisi masuk", style = MaterialTheme.typography.labelSmall)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            AssistChip(
                onClick = { onSetTransitionIn(null) },
                label = { Text("Tanpa transisi") },
                colors = chipColorsFor(selected = clip.transitionIn == null),
            )
            AssistChip(
                onClick = { onSetTransitionIn(TransitionInKind.Crossfade()) },
                label = { Text("Crossfade") },
                colors = chipColorsFor(selected = clip.transitionIn is TransitionInKind.Crossfade),
            )
            AssistChip(
                onClick = { onSetTransitionIn(TransitionInKind.FadeFromBlack()) },
                label = { Text("Fade dari hitam") },
                colors = chipColorsFor(selected = clip.transitionIn is TransitionInKind.FadeFromBlack),
            )
        }
        Text("Transisi keluar", style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(top = 4.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            AssistChip(
                onClick = { onSetTransitionOut(null) },
                label = { Text("Tanpa transisi") },
                colors = chipColorsFor(selected = clip.transitionOut == null),
            )
            AssistChip(
                onClick = { onSetTransitionOut(TransitionOutKind.FadeToBlack()) },
                label = { Text("Fade ke hitam") },
                colors = chipColorsFor(selected = clip.transitionOut is TransitionOutKind.FadeToBlack),
            )
        }
    }
}

@Composable
private fun chipColorsFor(selected: Boolean) = if (selected) {
    androidx.compose.material3.AssistChipDefaults.assistChipColors(
        containerColor = MaterialTheme.colorScheme.primaryContainer,
    )
} else {
    androidx.compose.material3.AssistChipDefaults.assistChipColors()
}

/** Format microseconds jadi "mm:ss" sederhana untuk ditampilkan di toolbar timeline. */
private fun formatUs(us: Long): String {
    val totalSeconds = us / 1_000_000
    val minutes = totalSeconds / 60
    val seconds = totalSeconds % 60
    return "%d:%02d".format(minutes, seconds)
}
