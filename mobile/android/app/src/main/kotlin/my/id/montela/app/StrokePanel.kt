package my.id.montela.app

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AssistChip
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.roundToInt

private val CAPS = listOf("Butt" to "Rata", "Round" to "Bulat", "Square" to "Kotak")
private val JOINS = listOf("Bevel" to "Miring", "Round" to "Bulat", "Miter" to "Lancip")
private val ENDS = listOf(
    "None" to "Tanpa", "Arrow" to "▶ Panah", "Circle" to "● Bulatan",
    "Square" to "■ Kotak", "Diamond" to "◆ Wajik", "Bar" to "┃ Palang",
)

@Composable
private fun Choices(label: String, choices: List<Pair<String, String>>, selected: String, onPick: (String) -> Unit) {
    Row(
        modifier = Modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label)
        for ((value, name) in choices) {
            FilterChip(selected = selected == value, onClick = { onPick(value) }, label = { Text(name) })
        }
    }
}

@Composable
private fun EndPicker(label: String, selected: String, onPick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        AssistChip(
            onClick = { open = true },
            label = { Text("$label: ${ENDS.find { it.first == selected }?.second ?: "Tanpa"} ▾") },
        )
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            for ((value, name) in ENDS) {
                DropdownMenuItem(text = { Text(name) }, onClick = { onPick(value); open = false })
            }
        }
    }
}

/** Garis klip bentuk: warna, tebal (bisa ditandai), ujung, sudut, hiasan awal dan akhir. */
@Composable
fun StrokePanel(viewModel: EditorViewModel, clip: UiClip) {
    val shape = clip.shape ?: return
    val offset = viewModel.playheadUs - clip.startAtUs
    val inside = offset in 0L..clip.durationUs
    val local = offset.coerceIn(0L, clip.durationUs)
    val side = minOf(viewModel.outputWidth, viewModel.outputHeight).toFloat()
    // Tebal disimpan relatif ke tinggi bentuk; slider memakai pixel video.
    val unit = (shape.size * side).coerceAtLeast(1f)
    val marked = shape.widthKeys.any { abs(it.atUs - local) <= KEY_SNAP_US }

    fun save(next: UiShape) = viewModel.updateShape { next }
    fun saveWidth(width: UiParam) = save(shape.copy(strokeWidth = width.value, widthKeys = width.keys))

    Column(
        modifier = Modifier.fillMaxWidth().heightIn(max = 250.dp).verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text("Stroke")
            Switch(
                checked = shape.stroke != null,
                onCheckedChange = { on -> save(shape.copy(stroke = if (on) 0xFF000000.toInt() else null)) },
            )
            if (shape.stroke != null) {
                AssistChip(
                    enabled = inside,
                    onClick = { saveWidth(if (marked) shape.width.unmark(local) else shape.width.mark(local)) },
                    label = { Text(if (marked) "◆ Hapus penanda" else "◇ Tambah penanda") },
                )
                CurveChip(
                    times = shape.widthKeys.map { it.atUs },
                    atUs = local,
                    curveAt = { at -> shape.widthKeys.find { it.atUs == at }?.curve ?: Curve.LINEAR },
                    onChange = { at, curve -> saveWidth(shape.width.withCurve(at, curve)) },
                )
            }
        }
        val color = shape.stroke ?: return@Column
        ColorRow("Warna", color, allowNone = false) { c -> if (c != null) save(shape.copy(stroke = c)) }
        val pixels = shape.width.at(local) * unit
        LabeledSlider("Tebal", pixels, 0f..maxOf(side * 0.08f, pixels), pixels.roundToInt().toString()) { v ->
            saveWidth(shape.width.set(local, v / unit))
        }
        Choices("Ujung", CAPS, shape.cap) { save(shape.copy(cap = it)) }
        Choices("Sudut", JOINS, shape.join) { save(shape.copy(join = it)) }
        // Hiasan hanya muncul di garis terbuka.
        if (shape.path.split("M").any { it.isNotBlank() && !it.contains("Z") }) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                EndPicker("Start", shape.startEnd) { save(shape.copy(startEnd = it)) }
                EndPicker("End", shape.endEnd) { save(shape.copy(endEnd = it)) }
            }
        } else {
            Text("Start dan End hanya untuk garis terbuka.")
        }
    }
}
