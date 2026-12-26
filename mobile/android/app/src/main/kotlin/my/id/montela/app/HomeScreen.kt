package my.id.montela.app

import androidx.activity.compose.BackHandler
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material3.DrawerValue
import androidx.compose.material3.ModalNavigationDrawer
import androidx.compose.material3.rememberDrawerState
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.material.icons.filled.Edit
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Movie
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

private val RATIOS = listOf(
    "16:9" to (16 to 9), "9:16" to (9 to 16), "4:5" to (4 to 5), "1:1" to (1 to 1), "4:3" to (4 to 3),
    "Custom" to (0 to 0),
)

/** Label dan nama varian `Background` di engine. */
private val BACKGROUNDS = listOf(
    "Hitam" to "Black", "Putih" to "White", "Abu muda" to "LightGray",
    "Hijau" to "Green", "Biru" to "Blue", "Transparan" to "Checker",
)

/** Beranda: daftar project tersimpan + tombol project baru. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(viewModel: EditorViewModel) {
    val snackbar = remember { SnackbarHostState() }
    var showNew by remember { mutableStateOf(false) }
    var toDelete by remember { mutableStateOf<SavedProjectInfo?>(null) }

    LaunchedEffect(viewModel.statusMessage) {
        viewModel.statusMessage?.let {
            snackbar.showSnackbar(it)
            viewModel.clearStatus()
        }
    }

    val drawer = rememberDrawerState(DrawerValue.Closed)
    val scope = rememberCoroutineScope()
    BackHandler(enabled = drawer.isOpen) { scope.launch { drawer.close() } }

    ModalNavigationDrawer(
        drawerState = drawer,
        // Isi dibuat saat dibuka supaya ukuran cache selalu terbaru.
        drawerContent = { if (drawer.isOpen || drawer.targetValue == DrawerValue.Open) Sidebar() else Box(Modifier) },
    ) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Montela") },
                actions = { ExportChip() },
                navigationIcon = {
                    IconButton(onClick = { scope.launch { drawer.open() } }) {
                        Icon(Icons.Filled.Menu, contentDescription = "Menu")
                    }
                },
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
        floatingActionButton = {
            ExtendedFloatingActionButton(onClick = { showNew = true }) {
                Icon(Icons.Filled.Add, contentDescription = null)
                Text("Project baru", modifier = Modifier.padding(start = 8.dp))
            }
        },
    ) { padding ->
        if (viewModel.savedProjects.isEmpty()) {
            Box(Modifier.fillMaxSize().padding(padding), contentAlignment = Alignment.Center) {
                Text("Belum ada project. Tekan \"Project baru\".", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        } else {
            LazyVerticalGrid(
                columns = GridCells.Adaptive(150.dp),
                modifier = Modifier.fillMaxSize().padding(padding),
                contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 12.dp, bottom = 96.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                items(viewModel.savedProjects, key = { it.id }) { info ->
                    ProjectCard(info, onOpen = { viewModel.loadProject(info.id) }, onDelete = { toDelete = info })
                }
            }
        }
    }
    }

    if (showNew) {
        NewProjectDialog(
            defaultName = viewModel.nextProjectName(),
            onDismiss = { showNew = false },
            onCreate = { name, width, height, background ->
                showNew = false
                viewModel.newProject(name, width, height, background)
            },
        )
    }

    toDelete?.let { info ->
        AlertDialog(
            onDismissRequest = { toDelete = null },
            title = { Text("Hapus project?") },
            text = { Text("\"${info.name}\" akan dihapus permanen.") },
            confirmButton = {
                TextButton(onClick = {
                    viewModel.deleteSavedProject(info.id)
                    toDelete = null
                }) { Text("Hapus") }
            },
            dismissButton = { TextButton(onClick = { toDelete = null }) { Text("Batal") } },
        )
    }
}

@Composable
private fun ProjectCard(info: SavedProjectInfo, onOpen: () -> Unit, onDelete: () -> Unit) {
    val thumbnail = remember(info.thumbnailPath) {
        info.thumbnailPath?.let { BitmapFactory.decodeFile(it)?.asImageBitmap() }
    }
    Card(modifier = Modifier.clickable(onClick = onOpen)) {
        Box(
            modifier = Modifier.fillMaxWidth().aspectRatio(1f)
                .background(MaterialTheme.colorScheme.surfaceVariant),
            contentAlignment = Alignment.Center,
        ) {
            if (thumbnail != null) {
                Image(thumbnail, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            } else {
                Icon(Icons.Filled.Movie, contentDescription = null)
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(modifier = Modifier.weight(1f).padding(start = 10.dp, top = 6.dp, bottom = 6.dp)) {
                Text(info.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(
                    "${info.width}×${info.height}",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            IconButton(onClick = onDelete) { Icon(Icons.Filled.Delete, contentDescription = "Hapus") }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun NewProjectDialog(
    defaultName: String,
    onDismiss: () -> Unit,
    onCreate: (String, Int, Int, String) -> Unit,
) {
    val context = LocalContext.current
    val best = remember { context.maxResolution() }
    var name by remember { mutableStateOf("") }
    val prefs = remember { context.settings }
    var ratio by remember { mutableStateOf(RATIOS.find { it.first == prefs.getString("newRatio", null) } ?: RATIOS[1]) }
    var resolution by remember { mutableIntStateOf(prefs.getInt("newResolution", 1080).coerceAtMost(best)) }
    var background by remember { mutableStateOf(prefs.getString("newBackground", null) ?: BACKGROUNDS[0].second) }
    var customWidth by remember { mutableStateOf(prefs.getString("newWidth", null) ?: "1080") }
    var customHeight by remember { mutableStateOf(prefs.getString("newHeight", null) ?: "1920") }

    val custom = ratio.first == "Custom"
    // HP kurang kuat dibatasi 1920 px di sisi terpanjang.
    val longest = if (best > 1080) 2560 else 1920
    fun side(text: String) = text.toIntOrNull()?.takeIf { it in 64..longest }?.let { it / 2 * 2 }
    val size: Pair<Int, Int>? = if (custom) {
        side(customWidth)?.let { w -> side(customHeight)?.let { h -> w to h } }
    } else {
        sizeFor(ratio.second.first, ratio.second.second, resolution)
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        // Judulnya sekaligus kolom nama.
        title = {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                placeholder = { Text(defaultName) },
                trailingIcon = { Icon(Icons.Filled.Edit, contentDescription = "Nama project") },
                singleLine = true,
            )
        },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text("Rasio", style = MaterialTheme.typography.labelMedium)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (option in RATIOS) {
                        FilterChip(selected = ratio == option, onClick = { ratio = option }, label = { Text(option.first) })
                    }
                }
                if (custom) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SizeField("Lebar (px)", customWidth, Modifier.weight(1f)) { customWidth = it }
                        SizeField("Tinggi (px)", customHeight, Modifier.weight(1f)) { customHeight = it }
                    }
                    if (size == null) Text("Isi 64 sampai $longest px.", color = MaterialTheme.colorScheme.error)
                } else {
                    Text("Resolusi", style = MaterialTheme.typography.labelMedium)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        for (option in RESOLUTIONS.filter { it <= best }) {
                            FilterChip(
                                selected = resolution == option,
                                onClick = { resolution = option },
                                label = { Text("${option}p") },
                            )
                        }
                    }
                }
                Text("Latar belakang", style = MaterialTheme.typography.labelMedium)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for ((label, value) in BACKGROUNDS) {
                        FilterChip(selected = background == value, onClick = { background = value }, label = { Text(label) })
                    }
                }
                size?.let { (w, h) -> Text("$w×$h px", style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = size != null,
                onClick = {
                    size?.let { (w, h) ->
                        prefs.edit()
                            .putString("newRatio", ratio.first)
                            .putInt("newResolution", resolution)
                            .putString("newBackground", background)
                            .putString("newWidth", customWidth)
                            .putString("newHeight", customHeight)
                            .apply()
                        onCreate(name, w, h, background)
                    }
                },
            ) { Text("Buat") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Batal") } },
    )
}

@Composable
private fun SizeField(label: String, value: String, modifier: Modifier, onChange: (String) -> Unit) {
    OutlinedTextField(
        value = value,
        onValueChange = { onChange(it.filter(Char::isDigit).take(4)) },
        label = { Text(label) },
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
        singleLine = true,
        modifier = modifier,
    )
}
