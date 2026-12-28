package my.id.montela.app

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.ContentPaste
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.DoneAll
import androidx.compose.material.icons.filled.FormatPaint
import androidx.compose.material.icons.filled.LibraryAdd
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp

/** Bagian gaya yang bisa ditempel dari klip yang disalin ke klip lain. */
enum class StylePart(val label: String) {
    TRANSFORM("Posisi, ukuran, putaran, transparansi"),
    ANIMATION("Animasi"),
    EFFECTS("Efek dan filter"),
    LAYER("Border dan bayangan"),
    FILL("Warna dan isi"),
    BLEND("Blending"),
    CHROMA("Chroma key"),
    TEXT("Gaya teks");

    /** Apakah [clip] punya bagian ini. */
    fun fits(clip: UiClip, kind: MediaKind): Boolean = when (this) {
        TEXT -> clip.text != null
        CHROMA -> kind == MediaKind.VIDEO || kind == MediaKind.IMAGE
        else -> kind != MediaKind.AUDIO
    }

    fun apply(from: UiClip, to: UiClip): UiClip = when (this) {
        TRANSFORM -> to.copy(
            transformPositionX = from.transformPositionX,
            transformPositionY = from.transformPositionY,
            transformScale = from.transformScale,
            rotation = from.rotation,
            opacity = from.opacity,
        )
        ANIMATION -> to.copy(
            keys = from.keys.filter { it.atUs <= to.durationUs },
            animIn = from.animIn,
            animOut = from.animOut,
            animLoop = from.animLoop,
            textAnim = if (to.text != null) from.textAnim else null,
        )
        EFFECTS -> to.copy(effects = from.effects)
        LAYER -> to.copy(style = from.style)
        FILL -> to.copy(fill = from.fill)
        BLEND -> to.copy(blend = from.blend)
        CHROMA -> to.copy(chroma = from.chroma)
        TEXT -> from.text?.let { style -> to.copy(text = style.copy(content = to.text!!.content)) } ?: to
    }
}

/** Menu salin/tempel; muncul dari bawah. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ClipMenu(viewModel: EditorViewModel, onDismiss: () -> Unit) {
    val targets = viewModel.targetIds().size
    val copied = viewModel.clipboardSize
    val parts = viewModel.pasteableStyles()
    var choosing by remember { mutableStateOf(false) }
    var chosen by remember { mutableStateOf(parts.toSet()) }

    fun run(action: () -> Unit) {
        action()
        onDismiss()
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 20.dp, end = 20.dp, bottom = 24.dp)) {
            if (choosing) {
                Text("Tempel gaya", style = MaterialTheme.typography.titleMedium)
                for (part in parts) {
                    fun toggle() {
                        chosen = if (part in chosen) chosen - part else chosen + part
                    }
                    Row(Modifier.fillMaxWidth().clickable { toggle() }, verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = part in chosen, onCheckedChange = { toggle() })
                        Text(part.label)
                    }
                }
                TextButton(
                    enabled = chosen.isNotEmpty(),
                    onClick = { run { viewModel.pasteStyle(chosen) } },
                    modifier = Modifier.align(Alignment.End),
                ) { Text("Tempel") }
            } else {
                val count = if (targets > 1) " $targets klip" else ""
                Action("Duplikat$count", Icons.Filled.LibraryAdd, targets > 0) { run { viewModel.duplicateSelection() } }
                Action("Salin$count", Icons.Filled.ContentCopy, targets > 0) { run { viewModel.copySelection() } }
                Action(
                    if (copied > 0) "Tempel $copied klip di playhead" else "Tempel",
                    Icons.Filled.ContentPaste, copied > 0,
                ) { run { viewModel.paste() } }
                Action("Tempel gaya", Icons.Filled.FormatPaint, parts.isNotEmpty()) { choosing = true }
                Action("Pilih semua", Icons.Filled.DoneAll, viewModel.tracks.isNotEmpty()) { run { viewModel.selectAll() } }
                Action("Batal pilih", Icons.Filled.Close, targets > 0) { run { viewModel.clearSelection() } }
                Action("Hapus$count", Icons.Filled.Delete, targets > 0) { run { viewModel.deleteSelection() } }
            }
        }
    }
}

@Composable
private fun Action(label: String, icon: ImageVector, enabled: Boolean, onClick: () -> Unit) {
    val color = MaterialTheme.colorScheme.onSurface.copy(alpha = if (enabled) 1f else 0.35f)
    Row(
        modifier = Modifier.fillMaxWidth().clickable(enabled = enabled, onClick = onClick).padding(vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = color)
        Text(label, color = color, modifier = Modifier.padding(start = 16.dp))
    }
}
