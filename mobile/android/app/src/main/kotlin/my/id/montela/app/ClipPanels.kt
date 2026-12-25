package my.id.montela.app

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

@Composable
fun EffectsPanel(effects: UiEffects, onChange: (UiEffects) -> Unit) {
    Column(
        modifier = Modifier.fillMaxWidth().heightIn(max = 180.dp).verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            for ((name, preset) in PRESETS) {
                // Blur diatur terpisah, jadi ganti filter tidak menghapusnya.
                FilterChip(
                    selected = effects.copy(blur = 0f) == preset,
                    onClick = { onChange(preset.copy(blur = effects.blur)) },
                    label = { Text(name) },
                )
            }
        }
        LabeledSlider("Kecerahan", effects.brightness, -0.5f..0.5f, percent(effects.brightness)) {
            onChange(effects.copy(brightness = it))
        }
        LabeledSlider("Kontras", effects.contrast, 0.5f..1.5f, percent(effects.contrast)) {
            onChange(effects.copy(contrast = it))
        }
        LabeledSlider("Saturasi", effects.saturation, 0f..2f, percent(effects.saturation)) {
            onChange(effects.copy(saturation = it))
        }
        LabeledSlider("Suhu", effects.temperature, -1f..1f, "${(effects.temperature * 100).roundToInt()}") {
            onChange(effects.copy(temperature = it))
        }
        LabeledSlider("Angkat hitam", effects.fade, 0f..1f, "${(effects.fade * 100).roundToInt()}%") {
            onChange(effects.copy(fade = it))
        }
        LabeledSlider("Vinyet", effects.vignette, 0f..1f, "${(effects.vignette * 100).roundToInt()}%") {
            onChange(effects.copy(vignette = it))
        }
        LabeledSlider("Blur", effects.blur, 0f..40f, effects.blur.roundToInt().toString()) {
            onChange(effects.copy(blur = it))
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
