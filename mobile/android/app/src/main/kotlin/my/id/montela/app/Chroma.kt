package my.id.montela.app

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.roundToInt

private const val GREEN = 140f
private const val BLUE = 220f

/** [hue] warna latar dalam derajat; sisanya 0..1 kecuali disebut lain. */
data class UiChroma(
    val hue: Float = GREEN,
    val similarity: Float = 0.18f,
    val smoothness: Float = 0.1f,
    val spill: Float = 0.8f,
)

internal fun chromaToJson(c: UiChroma): JSONObject {
    val argb = android.graphics.Color.HSVToColor(floatArrayOf(c.hue, 1f, 0.75f))
    val color = JSONArray()
        .put(android.graphics.Color.red(argb))
        .put(android.graphics.Color.green(argb))
        .put(android.graphics.Color.blue(argb))
    return JSONObject()
        .put("color", color)
        .put("similarity", c.similarity.toDouble())
        .put("smoothness", c.smoothness.toDouble())
        .put("spill", c.spill.toDouble())
        // Dipakai UI saja; engine memakai `color`.
        .put("ui_hue", c.hue.toDouble())
}

internal fun chromaFromJson(json: JSONObject?): UiChroma? {
    if (json == null) return null
    return UiChroma(
        json.optDouble("ui_hue", GREEN.toDouble()).toFloat(),
        json.optDouble("similarity", 0.18).toFloat(),
        json.optDouble("smoothness", 0.1).toFloat(),
        json.optDouble("spill", 0.8).toFloat(),
    )
}

@Composable
fun ChromaPanel(chroma: UiChroma?, onChange: (UiChroma?) -> Unit) {
    Column(
        modifier = Modifier.fillMaxWidth().heightIn(max = 200.dp).verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilterChip(selected = chroma == null, onClick = { onChange(null) }, label = { Text("Mati") })
            FilterChip(
                selected = chroma?.hue == GREEN,
                onClick = { onChange((chroma ?: UiChroma()).copy(hue = GREEN)) },
                label = { Text("Layar hijau") },
            )
            FilterChip(
                selected = chroma?.hue == BLUE,
                onClick = { onChange((chroma ?: UiChroma()).copy(hue = BLUE)) },
                label = { Text("Layar biru") },
            )
        }
        if (chroma == null) return@Column
        val swatch = androidx.compose.ui.graphics.Color.hsv(chroma.hue, 1f, 0.75f)
        Text("■ Warna yang dihapus", color = swatch)
        LabeledSlider("Warna", chroma.hue, 0f..359f, "${chroma.hue.roundToInt()}°") {
            onChange(chroma.copy(hue = it))
        }
        LabeledSlider("Kekuatan", chroma.similarity, 0.02f..0.5f, "${(chroma.similarity * 100).roundToInt()}") {
            onChange(chroma.copy(similarity = it))
        }
        LabeledSlider("Halus tepi", chroma.smoothness, 0f..0.3f, "${(chroma.smoothness * 100).roundToInt()}") {
            onChange(chroma.copy(smoothness = it))
        }
        LabeledSlider("Buang pantulan", chroma.spill, 0f..1f, "${(chroma.spill * 100).roundToInt()}%") {
            onChange(chroma.copy(spill = it))
        }
    }
}
