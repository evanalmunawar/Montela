package my.id.montela.app

import androidx.compose.material.icons.automirrored.filled.Redo
import androidx.compose.material.icons.automirrored.filled.Undo
import androidx.activity.compose.setContent
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Animation
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.FolderOpen
import androidx.compose.material.icons.filled.Image
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Movie
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.RestartAlt
import androidx.compose.material.icons.filled.Save
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel

/** Kontrol pemutaran: awal, play/pause, akhir, dan waktu. */
@Composable
fun TransportBar(viewModel: EditorViewModel) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Row {
            IconButton(onClick = { viewModel.undo() }, enabled = viewModel.canUndo && !viewModel.isBusy) {
                Icon(Icons.AutoMirrored.Filled.Undo, contentDescription = "Urungkan")
            }
            IconButton(onClick = { viewModel.redo() }, enabled = viewModel.canRedo && !viewModel.isBusy) {
                Icon(Icons.AutoMirrored.Filled.Redo, contentDescription = "Ulangi")
            }
        }
        Row {
            IconButton(onClick = { viewModel.seekTo(0L) }) {
                Icon(Icons.Filled.SkipPrevious, contentDescription = "Ke awal")
            }
            IconButton(onClick = { viewModel.togglePlay() }) {
                Icon(
                    if (viewModel.isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                    contentDescription = if (viewModel.isPlaying) "Jeda" else "Putar",
                )
            }
            IconButton(onClick = { viewModel.seekTo(viewModel.durationUs) }) {
                Icon(Icons.Filled.SkipNext, contentDescription = "Ke akhir")
            }
        }
        Text(
            formatUs(viewModel.playheadUs) + "\n" + formatUs(viewModel.durationUs),
            style = MaterialTheme.typography.labelSmall,
        )
    }
}

@Composable
fun ToolButton(icon: ImageVector, label: String, enabled: Boolean = true, onClick: () -> Unit) {
    val tint = if (enabled) MaterialTheme.colorScheme.onSurface else Color.Gray
    Column(
        modifier = Modifier.clickable(enabled = enabled, onClick = onClick).padding(horizontal = 18.dp, vertical = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(icon, contentDescription = null, tint = tint)
        Text(label, style = MaterialTheme.typography.labelSmall, color = tint)
    }
}

@Composable
fun TransitionPanel(
    clip: UiClip,
    onSetTransitionIn: (TransitionInKind?) -> Unit,
    onSetTransitionOut: (TransitionOutKind?) -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp)) {
        Text("Transisi masuk", style = MaterialTheme.typography.labelSmall)
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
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
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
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
internal fun formatUs(us: Long): String {
    val totalSeconds = us / 1_000_000
    return "%d:%02d.%d".format(totalSeconds / 60, totalSeconds % 60, (us / 100_000) % 10)
}
