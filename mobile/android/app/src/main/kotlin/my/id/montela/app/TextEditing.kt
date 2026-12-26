package my.id.montela.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

private val COLORS = listOf(
    0xFFFFFFFF, 0xFF000000, 0xFFFF3B30, 0xFFFF9500, 0xFFFFCC00, 0xFF34C759,
    0xFF2DD4BF, 0xFF007AFF, 0xFF8B5CF6, 0xFFFF2D92,
).map { it.toInt() }

/** Latar teks punya tambahan hitam dan putih tembus pandang. */
private val BACKGROUNDS = listOf(0x99000000.toInt(), 0x99FFFFFF.toInt()) + COLORS

@Composable
fun TextInputDialog(title: String, initial: String, onDismiss: () -> Unit, onConfirm: (String) -> Unit) {
    var value by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { OutlinedTextField(value = value, onValueChange = { value = it }, maxLines = 5) },
        confirmButton = {
            TextButton(onClick = { onConfirm(value.trim()) }, enabled = value.isNotBlank()) { Text("OK") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Batal") } },
    )
}

/** Deretan warna; [allowNone] menambah pilihan "tidak ada" (null). */
@Composable
private fun ColorRow(
    label: String,
    selected: Int?,
    allowNone: Boolean,
    colors: List<Int> = COLORS,
    onPick: (Int?) -> Unit,
) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(vertical = 4.dp)) {
        Text(label, style = MaterialTheme.typography.labelSmall, modifier = Modifier.width(56.dp))
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val choices: List<Int?> = if (allowNone) listOf<Int?>(null) + colors else colors
            for (color in choices) {
                Box(
                    modifier = Modifier
                        .size(28.dp)
                        .background(color?.let { Color(it) } ?: Color.Transparent, CircleShape)
                        .border(
                            if (color == selected) 3.dp else 1.dp,
                            if (color == selected) MaterialTheme.colorScheme.primary else Color.Gray,
                            CircleShape,
                        )
                        .clickable { onPick(color) },
                    contentAlignment = Alignment.Center,
                ) {
                    if (color == null) Text("✕", style = MaterialTheme.typography.labelSmall)
                }
            }
        }
    }
}

/** Gaya sekali ketuk; isi, ukuran, dan font tidak diubah. */
private val TEXT_PRESETS: List<Pair<String, (UiText) -> UiText>> = listOf(
    "Polos" to { t -> t.plain() },
    "Judul tebal" to { t -> t.plain().copy(bold = true, outlineColor = 0xFF000000.toInt(), outlineWidth = 0.08f) },
    "Subtitle" to { t -> t.plain().copy(bold = false, background = 0x99000000.toInt()) },
    "Neon" to { t ->
        t.plain().copy(shadowColor = 0xFF2DD4BF.toInt(), shadowDistance = 0f, shadowBlur = 0.18f)
    },
    "Pop" to { t ->
        t.plain().copy(
            color = 0xFFFFCC00.toInt(), bold = true, outlineColor = 0xFF000000.toInt(), outlineWidth = 0.06f,
            shadowColor = 0xFFFF2D92.toInt(), shadowDistance = 0.1f, shadowBlur = 0f,
        )
    },
)

private fun UiText.plain() = copy(color = 0xFFFFFFFF.toInt(), outlineColor = null, shadowColor = null, background = null)

private val ALIGNMENTS = listOf("Left" to "Kiri", "Center" to "Tengah", "Right" to "Kanan")

private fun percent(value: Float) = "${(value * 100).roundToInt()}%"

@Composable
private fun PanelColumn(content: @Composable () -> Unit) {
    Column(
        modifier = Modifier.fillMaxWidth().heightIn(max = 220.dp).verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) { content() }
}

@Composable
private fun ChipRow(content: @Composable () -> Unit) {
    Row(
        modifier = Modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) { content() }
}

@Composable
fun TextStylePanel(
    text: UiText,
    sizeRange: ClosedFloatingPointRange<Float>,
    onPickFont: () -> Unit,
    onChange: ((UiText) -> UiText) -> Unit,
) {
    PanelColumn {
        ChipRow {
            for ((name, preset) in TEXT_PRESETS) {
                AssistChip(onClick = { onChange(preset) }, label = { Text(name) })
            }
        }
        ChipRow {
            AssistChip(onClick = onPickFont, label = { Text(text.font ?: "Font", maxLines = 1) })
            FilterChip(selected = text.bold, onClick = { onChange { it.copy(bold = !it.bold) } }, label = { Text("Tebal") })
            for ((value, label) in ALIGNMENTS) {
                FilterChip(selected = text.align == value, onClick = { onChange { it.copy(align = value) } }, label = { Text(label) })
            }
        }
        LabeledSlider("Ukuran", text.size, sizeRange, text.size.roundToInt().toString()) { v ->
            onChange { it.copy(size = v) }
        }
        LabeledSlider("Jarak huruf", text.spacing, -0.05f..0.4f, percent(text.spacing)) { v ->
            onChange { it.copy(spacing = v) }
        }
        ColorRow("Warna", text.color, allowNone = false) { c -> if (c != null) onChange { it.copy(color = c) } }
        ColorRow("Garis", text.outlineColor, allowNone = true) { c -> onChange { it.copy(outlineColor = c) } }
        if (text.outlineColor != null) {
            LabeledSlider("Tebal garis", text.outlineWidth, 0.01f..0.2f, percent(text.outlineWidth)) { v ->
                onChange { it.copy(outlineWidth = v) }
            }
        }
        ColorRow("Bayang", text.shadowColor, allowNone = true) { c -> onChange { it.copy(shadowColor = c) } }
        if (text.shadowColor != null) {
            LabeledSlider("Jarak", text.shadowDistance, 0f..0.3f, percent(text.shadowDistance)) { v ->
                onChange { it.copy(shadowDistance = v) }
            }
            LabeledSlider("Lembut", text.shadowBlur, 0f..0.3f, percent(text.shadowBlur)) { v ->
                onChange { it.copy(shadowBlur = v) }
            }
        }
        ColorRow("Latar", text.background, allowNone = true, colors = BACKGROUNDS) { c ->
            onChange { it.copy(background = c) }
        }
    }
}

@Composable
fun ShapePanel(shape: UiShape, onChange: ((UiShape) -> UiShape) -> Unit) {
    PanelColumn {
        ChipRow {
            ShapeStrip { preset -> onChange { it.copy(path = preset.path, stretch = preset.stretch) } }
        }
        ColorRow("Isi", shape.fill, allowNone = true) { c -> onChange { it.copy(fill = c) } }
        ColorRow("Garis", shape.stroke, allowNone = true) { c -> onChange { it.copy(stroke = c) } }
        if (shape.stroke != null) {
            LabeledSlider("Tebal garis", shape.strokeWidth, 0.005f..maxOf(0.2f, shape.strokeWidth), percent(shape.strokeWidth)) { v ->
                onChange { it.copy(strokeWidth = v) }
            }
        }
        LabeledSlider("Ukuran", shape.size, minOf(0.03f, shape.size)..maxOf(1.5f, shape.size), percent(shape.size)) { v -> onChange { it.copy(size = v) } }
        LabeledSlider("Lebar", shape.stretch, minOf(0.2f, shape.stretch)..maxOf(6f, shape.stretch), percent(shape.stretch)) { v -> onChange { it.copy(stretch = v) } }
        LabeledSlider("Putar", shape.rotation, -180f..180f, "${shape.rotation.roundToInt()}°") { v ->
            onChange { it.copy(rotation = v) }
        }
    }
}
