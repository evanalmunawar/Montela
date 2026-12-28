package my.id.montela.app

import androidx.compose.material.icons.filled.ContentCut
import androidx.compose.material.icons.filled.Crop
import androidx.compose.material.icons.filled.Speed
import androidx.compose.material.icons.filled.FirstPage
import androidx.compose.material.icons.filled.LastPage
import androidx.compose.material3.FloatingActionButton
import androidx.compose.ui.Alignment
import android.os.Bundle
import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.Stop
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.compose.material.icons.filled.AutoFixHigh
import androidx.compose.material.icons.filled.VolumeUp
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.TextFields
import androidx.compose.material3.SmallFloatingActionButton
import androidx.compose.foundation.background
import kotlinx.coroutines.launch
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.activity.compose.BackHandler
import androidx.compose.material.icons.automirrored.filled.ArrowBack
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
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.PlayArrow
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
                    MontelaApp()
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

@Composable
fun MontelaApp() {
    val context = LocalContext.current
    val viewModel: EditorViewModel = viewModel(factory = remember { EditorViewModelFactory(context.applicationContext) })
    if (viewModel.showHome) HomeScreen(viewModel) else EditorScreen(viewModel)
    if (BuildConfig.UPDATE_ENABLED) UpdatePrompt()
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EditorScreen(viewModel: EditorViewModel) {
    val snackbarHostState = remember { SnackbarHostState() }
    val scope = androidx.compose.runtime.rememberCoroutineScope()

    LaunchedEffect(viewModel.statusMessage) {
        viewModel.statusMessage?.let {
            snackbarHostState.showSnackbar(it)
            viewModel.clearStatus()
        }
    }

    val context = LocalContext.current
    val pickFile = rememberMediaPickerLauncher("*/*") { viewModel.importMedia(it) }
    var showMedia by remember { mutableStateOf(false) }

    val askMic = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) viewModel.startVoiceOver()
    }
    // Rekaman dihentikan kalau app ditinggalkan.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) viewModel.stopVoiceOver()
        }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer) }
    }

    var showMenu by remember { mutableStateOf(false) }
    var showRenameDialog by remember { mutableStateOf(false) }

    ProjectDialogs(
        viewModel = viewModel,
        showRename = showRenameDialog,
        onDismissRename = { showRenameDialog = false },
    )

    // Porsi tinggi preview; diubah lewat gagang tarik dan diingat.
    val prefs = remember { context.getSharedPreferences("montela", android.content.Context.MODE_PRIVATE) }
    var previewShare by remember { mutableFloatStateOf(prefs.getFloat("previewShare", 0.42f)) }
    var areaHeight by remember { mutableIntStateOf(1) }

    // Panel di bawah timeline: "transisi", "volume", "efek", atau tidak ada.
    var panel by remember { mutableStateOf<String?>(null) }
    var showExport by remember { mutableStateOf(false) }
    var showAddText by remember { mutableStateOf(false) }
    var showEditText by remember { mutableStateOf(false) }
    var showFonts by remember { mutableStateOf(false) }
    val selectedClipId = viewModel.selectedClipId
    val selectedTrack = viewModel.tracks.find { t -> t.clips.any { it.id == selectedClipId } }
    val selectedClip = selectedTrack?.clips?.find { it.id == selectedClipId }

    // Pindah klip = kembali ke kotak alat.
    LaunchedEffect(selectedClipId) { panel = null }

    var drawing by remember { mutableStateOf<Drawing?>(null) }
    fun startDrawing(pen: Boolean) {
        viewModel.pause()
        viewModel.selectClip(null)
        drawing = Drawing(pen, viewModel.outputWidth, viewModel.outputHeight)
    }
    fun finishDrawing(active: Drawing, result: Triple<UiShape, Double, Double>?) {
        drawing = null
        val editing = active.editingId
        if (editing != null) viewModel.hideFromPreview(null)
        if (result == null) {
            if (editing != null) viewModel.selectClip(editing)
            return
        }
        val (shape, x, y) = result
        if (editing != null) viewModel.replaceShape(editing, shape, x, y) else viewModel.addShapeClip(shape, x, y)
    }
    var showClipMenu by remember { mutableStateOf(false) }
    if (showClipMenu) ClipMenu(viewModel, onDismiss = { showClipMenu = false })
    var showShapes by remember { mutableStateOf(false) }
    if (showShapes) {
        ShapePickerDialog(onDismiss = { showShapes = false }) {
            showShapes = false
            viewModel.addShape(it)
        }
    }
    if (showAddText) {
        TextInputDialog("Tambah teks", "", onDismiss = { showAddText = false }) {
            showAddText = false
            viewModel.addText(it)
        }
    }
    val editing = selectedClip?.text
    if (showEditText && editing != null) {
        TextInputDialog("Ubah teks", editing.content, onDismiss = { showEditText = false }) { content ->
            showEditText = false
            viewModel.updateText { it.copy(content = content) }
        }
    }

    if (showExport) {
        ExportScreen(viewModel, onBack = { showExport = false })
        return
    }

    if (showFonts && selectedClip?.text != null) {
        FontPickerDialog(viewModel, onDismiss = { showFonts = false })
    }

    BackHandler {
        when {
            viewModel.isRecording -> viewModel.stopVoiceOver()
            drawing != null -> drawing?.let { finishDrawing(it, null) }
            viewModel.multiSelection.isNotEmpty() -> viewModel.clearSelection()
            showMedia -> showMedia = false
            panel != null && selectedClip != null -> panel = null
            else -> viewModel.goHome()
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = {
                    IconButton(onClick = { viewModel.goHome() }, enabled = !viewModel.isBusy) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Beranda")
                    }
                },
                title = {
                    Text(
                        viewModel.currentProjectName,
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        modifier = Modifier.clickable { showRenameDialog = true },
                    )
                },
                actions = {
                    ExportChip()
                    Button(onClick = { viewModel.pause(); viewModel.clearExported(); showExport = true }, enabled = !viewModel.isBusy && !viewModel.isRecording) {
                        Text("Export")
                    }
                    IconButton(onClick = { showMenu = true }) {
                        Icon(Icons.Filled.MoreVert, contentDescription = "Menu lainnya")
                    }
                    DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                        DropdownMenuItem(
                            text = { Text("Simpan") },
                            enabled = !viewModel.isBusy,
                            onClick = { viewModel.saveProject(); showMenu = false },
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
        Column(modifier = Modifier.fillMaxSize().padding(padding).onSizeChanged { areaHeight = it.height }) {
            // Preview mengisi sisa ruang, jadi timeline & toolbar selalu terlihat.
            Box(
                modifier = Modifier.fillMaxWidth().weight(previewShare).padding(8.dp),
                contentAlignment = Alignment.Center,
            ) {
                val ratio = viewModel.outputWidth.toFloat() / viewModel.outputHeight
                Box(Modifier.aspectRatio(ratio)) {
                PreviewView(
                    bitmap = viewModel.previewBitmap,
                    aspectRatio = viewModel.outputWidth.toFloat() / viewModel.outputHeight,
                    outputWidth = viewModel.outputWidth,
                    onTransformPan = selectedTrack?.let { track ->
                        { dx, dy -> viewModel.moveClipTransform(track.id, selectedClipId!!, dx, dy) }
                    },
                    onTransformZoom = selectedTrack?.let { track ->
                        { factor -> viewModel.scaleClipTransform(track.id, selectedClipId!!, factor) }
                    },
                )
                drawing?.let { DrawingOverlay(it, Modifier.matchParentSize()) }
                viewModel.pipette?.let { pick ->
                    PipetteOverlay(viewModel.previewBitmap, Modifier.matchParentSize()) { color ->
                        if (color != null) pick(color)
                        viewModel.pipette = null
                    }
                }
                }
                if (viewModel.isBusy) CircularProgressIndicator()
            }

            if (viewModel.exportProgress != null) {
                LinearProgressIndicator(
                    progress = { viewModel.exportProgress ?: 0f },
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            // Gagang tarik: ke atas = timeline membesar, ke bawah = preview membesar.
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(20.dp)
                    .pointerInput(Unit) {
                        detectVerticalDragGestures(
                            onDragEnd = { prefs.edit().putFloat("previewShare", previewShare).apply() },
                        ) { change, delta ->
                            change.consume()
                            previewShare = (previewShare + delta / areaHeight).coerceIn(0.2f, 0.65f)
                        }
                    },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    Modifier.size(width = 44.dp, height = 4.dp)
                        .background(MaterialTheme.colorScheme.outline, RoundedCornerShape(2.dp)),
                )
            }

            if (viewModel.isRecording) {
                Button(onClick = { viewModel.stopVoiceOver() }, modifier = Modifier.align(Alignment.CenterHorizontally)) {
                    Icon(Icons.Filled.Stop, contentDescription = null)
                    Text(" Stop rekaman  " + formatUs(viewModel.playheadUs))
                }
            } else if (drawing == null) {
                TransportBar(viewModel, onClipMenu = { showClipMenu = true })
            }

            Column(modifier = Modifier.fillMaxWidth().weight(1f - previewShare)) {
                val active = drawing
                if (active != null) {
                    DrawingPanel(
                        active,
                        onDone = { finishDrawing(active, it) },
                        modifier = Modifier.fillMaxSize(),
                    )
                } else if (showMedia) {
                    MediaPanel(
                        onPick = { showMedia = false; viewModel.importMedia(it) },
                        onBrowseFiles = { showMedia = false; pickFile() },
                        onClose = { showMedia = false },
                        modifier = Modifier.fillMaxSize(),
                    )
                } else {
                    Box(modifier = Modifier.fillMaxWidth().weight(1f)) {
            TimelineView(
                tracks = viewModel.tracks,
                selectedClipId = selectedClipId,
                markers = viewModel.markers,
                onToggleMarker = viewModel::toggleMarker,
                markedIds = viewModel.multiSelection,
                onMark = viewModel::toggleMulti,
                onMoveMarked = viewModel::moveSelection,
                playheadUs = viewModel.playheadUs,
                durationUs = viewModel.durationUs,
                onSelectClip = viewModel::selectClip,
                onMoveClip = viewModel::moveClip,
                onTrimClip = viewModel::trimClip,
                onMoveRows = viewModel::moveClipRows,
                onMoveTrack = viewModel::moveTrackRows,
                onGestureEnd = viewModel::endClipGesture,
                snapGuideUs = viewModel.snapGuideUs,
                onSeek = viewModel::seekTo,
                modifier = Modifier.fillMaxSize(),
            )

                        if (selectedClip == null && viewModel.multiSelection.isEmpty() && !viewModel.isRecording) {
                            AddMenu(
                                onMedia = { viewModel.pause(); showMedia = true },
                                onText = { viewModel.pause(); showAddText = true },
                                onShape = { viewModel.pause(); showShapes = true },
                                onDraw = { startDrawing(pen = false) },
                                onPen = { startDrawing(pen = true) },
                                onRecord = {
                                    if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
                                        viewModel.startVoiceOver()
                                    } else {
                                        askMic.launch(Manifest.permission.RECORD_AUDIO)
                                    }
                                },
                                modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp),
                            )
                        }
                    }
                    if (viewModel.multiSelection.isNotEmpty()) {
                        Surface(color = MaterialTheme.colorScheme.surfaceContainer, modifier = Modifier.fillMaxWidth()) {
                            Row(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                                Text("${viewModel.multiSelection.size} klip dipilih", modifier = Modifier.weight(1f))
                                TextButton(onClick = { viewModel.clearSelection() }) { Text("Batal") }
                                Button(onClick = { showClipMenu = true }) { Text("Aksi") }
                            }
                        }
                    }
                    if (selectedTrack != null && selectedClip != null) {
                        Surface(color = MaterialTheme.colorScheme.surfaceContainer, modifier = Modifier.fillMaxWidth()) {
                            ToolDock(
                                viewModel, selectedTrack, selectedClip,
                                panel = panel,
                                onPanel = { panel = it },
                                onEditText = { showEditText = true },
                                onPickFont = { showFonts = true },
                                onEditPoints = {
                                    val offset = (viewModel.playheadUs - selectedClip.startAtUs).coerceIn(0L, selectedClip.durationUs)
                                    val edit = editDrawing(selectedClip, viewModel.outputWidth, viewModel.outputHeight, offset)
                                    if (edit == null) {
                                        scope.launch { snackbarHostState.showSnackbar("Hasil coretan belum bisa diedit titiknya") }
                                    } else {
                                        viewModel.pause()
                                        viewModel.selectClip(null)
                                        viewModel.hideFromPreview(selectedClip.id)
                                        drawing = edit
                                    }
                                },
                            )
                        }
                    }
                }
            }
        }
    }
}
