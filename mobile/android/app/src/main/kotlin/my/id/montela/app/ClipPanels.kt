package my.id.montela.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.BlurOn
import androidx.compose.material.icons.filled.Contrast
import androidx.compose.material.icons.filled.Gradient
import androidx.compose.material.icons.filled.LightMode
import androidx.compose.material.icons.filled.Palette
import androidx.compose.material.icons.filled.Thermostat
import androidx.compose.material.icons.filled.Vignette
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AssistChip
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

@Composable
internal fun LabeledSlider(
    label: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    shown: String,
    onChange: (Float) -> Unit,
) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(label, style = MaterialTheme.typography.labelSmall, modifier = Modifier.width(76.dp))
        Slider(value = value, onValueChange = onChange, valueRange = range, modifier = Modifier.weight(1f))
        Text(shown, style = MaterialTheme.typography.labelSmall, modifier = Modifier.width(44.dp).padding(start = 8.dp))
    }
}

private fun percent(value: Float) = "${(value * 100).roundToInt()}%"

private fun seconds(us: Long) = "%.1fs".format(us / 1_000_000f)

@Composable
fun VolumePanel(clip: UiClip, onChange: ((UiClip) -> UiClip) -> Unit) {
    // Fade paling lama 5 detik, dan tidak lebih dari setengah klip.
    val maxFade = (clip.durationUs / 2).coerceAtMost(5_000_000L) / 1_000_000f
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp)) {
        LabeledSlider("Volume", clip.volume, 0f..1f, percent(clip.volume)) { v -> onChange { it.copy(volume = v) } }
        LabeledSlider("Fade masuk", clip.fadeInUs / 1_000_000f, 0f..maxFade, seconds(clip.fadeInUs)) { v ->
            onChange { it.copy(fadeInUs = (v * 1_000_000L).toLong()) }
        }
        LabeledSlider("Fade keluar", clip.fadeOutUs / 1_000_000f, 0f..maxFade, seconds(clip.fadeOutUs)) { v ->
            onChange { it.copy(fadeOutUs = (v * 1_000_000L).toLong()) }
        }
    }
}

private val PRESETS = listOf(
    "Asli" to UiEffects(),
    "Sinematik" to UiEffects(contrast = 1.15f, saturation = 0.85f, temperature = -0.2f, vignette = 0.45f),
    "Hangat" to UiEffects(brightness = 0.02f, saturation = 1.1f, temperature = 0.5f),
    "Dingin" to UiEffects(contrast = 1.05f, temperature = -0.5f),
    "Vintage" to UiEffects(contrast = 0.92f, saturation = 0.7f, temperature = 0.35f, fade = 0.6f, vignette = 0.35f),
    "Senja" to UiEffects(contrast = 1.1f, saturation = 1.25f, temperature = 0.75f, vignette = 0.2f),
    "Cerah" to UiEffects(brightness = 0.08f, contrast = 1.1f, saturation = 1.15f),
    "Tegas" to UiEffects(contrast = 1.3f, saturation = 1.1f),
    "Pudar" to UiEffects(brightness = 0.06f, contrast = 0.85f, saturation = 0.8f),
    "Hitam Putih" to UiEffects(contrast = 1.1f, saturation = 0f),
    "Noir" to UiEffects(contrast = 1.35f, saturation = 0f, vignette = 0.6f),
)

/** Satu pengaturan manual: kartu di halaman efek, slidernya dibuka satu per satu. */
private class Adjustment(
    val label: String,
    val icon: ImageVector,
    val range: ClosedFloatingPointRange<Float>,
    val get: (UiEffects) -> Float,
    val set: (UiEffects, Float) -> UiEffects,
    val shown: (Float) -> String,
)

private val ADJUSTMENTS = listOf(
    Adjustment("Kecerahan", Icons.Filled.LightMode, -0.5f..0.5f, { it.brightness }, { e, v -> e.copy(brightness = v) }, ::percent),
    Adjustment("Kontras", Icons.Filled.Contrast, 0.5f..1.5f, { it.contrast }, { e, v -> e.copy(contrast = v) }, ::percent),
    Adjustment("Saturasi", Icons.Filled.Palette, 0f..2f, { it.saturation }, { e, v -> e.copy(saturation = v) }, ::percent),
    Adjustment("Suhu", Icons.Filled.Thermostat, -1f..1f, { it.temperature }, { e, v -> e.copy(temperature = v) }) {
        "${(it * 100).roundToInt()}"
    },
    Adjustment("Angkat hitam", Icons.Filled.Gradient, 0f..1f, { it.fade }, { e, v -> e.copy(fade = v) }, ::percent),
    Adjustment("Vinyet", Icons.Filled.Vignette, 0f..1f, { it.vignette }, { e, v -> e.copy(vignette = v) }, ::percent),
    Adjustment("Blur", Icons.Filled.BlurOn, 0f..40f, { it.blur }, { e, v -> e.copy(blur = v) }) {
        it.roundToInt().toString()
    },
)

/** Warna khas kartu filter (belum thumbnail dari klip). */
private val PRESET_COLORS = listOf(
    0xFF5A5F6E, 0xFF1F4E66, 0xFFB5652B, 0xFF2D6CA8, 0xFF8A6B45, 0xFFB0475A,
    0xFF2E9C8F, 0xFF4B3F8F, 0xFF8C8F9C, 0xFF3A3A3A, 0xFF141414,
)

@Composable
fun EffectsPanel(effects: UiEffects, onChange: (UiEffects) -> Unit) {
    var open by remember { mutableStateOf<Adjustment?>(null) }
    val adjustment = open
    Column(
        modifier = Modifier.fillMaxWidth().heightIn(max = 260.dp).verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (adjustment != null) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { open = null }) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Kembali ke daftar efek")
                }
                Text(adjustment.label, modifier = Modifier.weight(1f))
                TextButton(onClick = { onChange(adjustment.set(effects, adjustment.get(UiEffects()))) }) { Text("Reset") }
            }
            val value = adjustment.get(effects)
            LabeledSlider(adjustment.label, value, adjustment.range, adjustment.shown(value)) {
                onChange(adjustment.set(effects, it))
            }
            return@Column
        }

        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Filter", style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f))
            TextButton(enabled = effects != UiEffects(), onClick = { onChange(UiEffects()) }) { Text("Reset semua") }
        }
        Grid(PRESETS.size) { index ->
            val (name, preset) = PRESETS[index]
            // Blur diatur terpisah, jadi ganti filter tidak menghapusnya.
            val selected = effects.copy(blur = 0f) == preset
            Box(
                modifier = Modifier.fillMaxWidth().height(52.dp).clip(RoundedCornerShape(12.dp))
                    .background(Color(PRESET_COLORS[index % PRESET_COLORS.size]))
                    .border(2.dp, if (selected) MaterialTheme.colorScheme.primary else Color.Transparent, RoundedCornerShape(12.dp))
                    .clickable { onChange(preset.copy(blur = effects.blur)) },
                contentAlignment = Alignment.Center,
            ) {
                Text(name, color = Color.White, style = MaterialTheme.typography.labelMedium)
            }
        }
        Text("Atur manual", style = MaterialTheme.typography.labelLarge)
        Grid(ADJUSTMENTS.size) { index ->
            val item = ADJUSTMENTS[index]
            val changed = item.get(effects) != item.get(UiEffects())
            val tint = if (changed) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface
            Column(
                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp))
                    .background(MaterialTheme.colorScheme.surfaceVariant)
                    .clickable { open = item }
                    .padding(vertical = 8.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(item.icon, contentDescription = null, tint = tint)
                Text(if (changed) "${item.label} •" else item.label, color = tint, style = MaterialTheme.typography.labelSmall)
            }
        }
    }
}

/** Grid tiga kolom di dalam kolom yang sudah bisa digulir. */
@Composable
private fun Grid(count: Int, cell: @Composable (Int) -> Unit) {
    for (row in (0 until count).chunked(3)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (index in row) Box(Modifier.weight(1f)) { cell(index) }
            repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
        }
    }
}

private val SPEEDS = listOf(0.25f, 0.5f, 0.75f, 1f, 1.5f, 2f, 3f, 4f)

@Composable
fun SpeedPanel(clip: UiClip, onSpeed: (Float) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(seconds(clip.durationUs), style = MaterialTheme.typography.labelSmall)
        for (speed in SPEEDS) {
            FilterChip(
                selected = clip.speed == speed,
                onClick = { onSpeed(speed) },
                label = { Text(speed.toString().removeSuffix(".0") + "x") },
            )
        }
    }
}

@Composable
fun FramePanel(framing: UiFraming, onChange: (UiFraming) -> Unit) {
    Column(
        modifier = Modifier.fillMaxWidth().heightIn(max = 180.dp).verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            AssistChip(
                // Tepi potongan ikut berputar bersama gambarnya.
                onClick = {
                    onChange(
                        framing.copy(
                            // Sumbu balik ikut berputar (engine: putar dulu, baru balik).
                            turns = (framing.turns + 1) % 4,
                            flipHorizontal = framing.flipVertical,
                            flipVertical = framing.flipHorizontal,
                            left = framing.bottom,
                            top = framing.left,
                            right = framing.top,
                            bottom = framing.right,
                        ),
                    )
                },
                label = { Text("Putar 90°") },
            )
            FilterChip(
                selected = framing.flipHorizontal,
                onClick = {
                    onChange(framing.copy(flipHorizontal = !framing.flipHorizontal, left = framing.right, right = framing.left))
                },
                label = { Text("Balik kiri-kanan") },
            )
            FilterChip(
                selected = framing.flipVertical,
                onClick = {
                    onChange(framing.copy(flipVertical = !framing.flipVertical, top = framing.bottom, bottom = framing.top))
                },
                label = { Text("Balik atas-bawah") },
            )
            AssistChip(onClick = { onChange(UiFraming()) }, label = { Text("Reset") })
        }
        val crop = 0f..0.45f
        LabeledSlider("Potong kiri", framing.left, crop, percent(framing.left)) { onChange(framing.copy(left = it)) }
        LabeledSlider("Potong kanan", framing.right, crop, percent(framing.right)) { onChange(framing.copy(right = it)) }
        LabeledSlider("Potong atas", framing.top, crop, percent(framing.top)) { onChange(framing.copy(top = it)) }
        LabeledSlider("Potong bawah", framing.bottom, crop, percent(framing.bottom)) { onChange(framing.copy(bottom = it)) }
    }
}
