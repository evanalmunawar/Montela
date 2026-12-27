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
import androidx.compose.material3.AssistChip
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.roundToInt

const val MAX_BORDERS = 3

/** Angka yang bisa ditandai keyframe; [keys] kosong = tetap [value]. */
data class UiParam(val value: Float, val keys: List<ProgressKey> = emptyList()) {
    fun at(atUs: Long): Float {
        if (keys.isEmpty()) return value
        val next = keys.indexOfFirst { it.atUs > atUs }
        if (next == 0) return keys.first().value
        if (next < 0) return keys.last().value
        val a = keys[next - 1]
        val b = keys[next]
        val t = a.curve.apply((atUs - a.atUs).toDouble() / (b.atUs - a.atUs))
        return a.value + (b.value - a.value) * t.toFloat()
    }

    private fun upsert(atUs: Long, to: Float): List<ProgressKey> {
        // Penanda baru memakai kurva rentang yang dibelahnya.
        val curve = keys.lastOrNull { it.atUs <= atUs + KEY_SNAP_US }?.curve ?: Curve.LINEAR
        return (keys.filter { abs(it.atUs - atUs) > KEY_SNAP_US } + ProgressKey(atUs, to, curve)).sortedBy { it.atUs }
    }

    fun withCurve(atUs: Long?, curve: Curve) = copy(keys = keys.withCurve(atUs, curve))

    /** Ubah nilai; kalau sudah punya penanda, penanda di [atUs] yang diubah. */
    fun set(atUs: Long, to: Float) = if (keys.isEmpty()) copy(value = to) else copy(keys = upsert(atUs, to))

    fun mark(atUs: Long) = copy(keys = upsert(atUs, at(atUs)))

    fun unmark(atUs: Long): UiParam {
        val rest = keys.filter { abs(it.atUs - atUs) > KEY_SNAP_US }
        return UiParam(if (rest.isEmpty()) at(atUs) else value, rest)
    }

    fun map(change: (Float) -> Float) = UiParam(change(value), keys.map { it.copy(value = change(it.value)) })

    fun shifted(offsetUs: Long) = if (keys.isEmpty()) {
        this
    } else {
        UiParam(value, listOf(ProgressKey(0L, at(offsetUs), keys.lastOrNull { it.atUs <= offsetUs }?.curve ?: Curve.LINEAR)) + keys.filter { it.atUs > offsetUs }.map { it.copy(atUs = it.atUs - offsetUs) })
    }
}

/** [position]: "Inside" / "Center" / "Outside"; [width] dalam pixel output. */
data class UiBorder(val position: String = "Outside", val color: Int = 0xFFFFFFFF.toInt(), val width: UiParam)

/** [blur], [x], [y] dalam pixel output; [alpha] 0..1. */
data class UiShadow(
    val color: Int = 0xFF000000.toInt(),
    val blur: UiParam,
    val alpha: UiParam = UiParam(0.7f),
    val x: UiParam,
    val y: UiParam,
)

data class UiLayerStyle(val borders: List<UiBorder> = emptyList(), val shadow: UiShadow? = null) {
    val isEmpty get() = borders.isEmpty() && shadow == null

    private val params get() = borders.map { it.width } + listOfNotNull(shadow).flatMap { listOf(it.blur, it.alpha, it.x, it.y) }

    val keyTimes get() = params.flatMap { p -> p.keys.map { it.atUs } }.distinct().sorted()

    fun mapParams(change: (UiParam) -> UiParam) = UiLayerStyle(
        borders.map { it.copy(width = change(it.width)) },
        shadow?.let { it.copy(blur = change(it.blur), alpha = change(it.alpha), x = change(it.x), y = change(it.y)) },
    )

    fun shifted(offsetUs: Long) = mapParams { it.shifted(offsetUs) }

    fun curveAt(atUs: Long): Curve =
        params.firstNotNullOfOrNull { p -> p.keys.find { it.atUs == atUs }?.curve } ?: Curve.LINEAR

    /** Ukuran pixel ikut membesar/mengecil (dipakai saat ukuran huruf berubah). */
    fun resized(factor: Float) = UiLayerStyle(
        borders.map { b -> b.copy(width = b.width.map { it * factor }) },
        shadow?.let { s -> s.copy(blur = s.blur.map { it * factor }, x = s.x.map { it * factor }, y = s.y.map { it * factor }) },
    )
}

/**
 * Garis dan bayangan bawaan teks (dari gaya siap pakai atau proyek lama)
 * dipindah jadi [UiLayerStyle] supaya diatur di satu panel.
 */
fun UiClip.liftTextStyle(): UiClip {
    val t = text ?: return this
    if (t.outlineColor == null && t.shadowColor == null) return this
    val current = style ?: UiLayerStyle()
    val borders = t.outlineColor?.let { listOf(UiBorder("Outside", it, UiParam(t.outlineWidth * t.size))) }
    val shadow = t.shadowColor?.let {
        UiShadow(
            it, UiParam(t.shadowBlur * t.size * 2), UiParam(1f),
            UiParam(t.shadowDistance * t.size), UiParam(t.shadowDistance * t.size),
        )
    }
    return copy(
        text = t.copy(outlineColor = null, shadowColor = null),
        style = current.copy(borders = borders ?: current.borders, shadow = shadow ?: current.shadow),
    )
}

private fun constantCurve(p: UiParam): JSONObject =
    JSONObject().put("keyframes", progressFrames(p.keys.ifEmpty { listOf(ProgressKey(0L, p.value)) }))

/** Bentuk yang dibaca engine (`LayerStyle`). */
internal fun styleToEngine(style: UiLayerStyle): JSONObject {
    val borders = JSONArray()
    style.borders.forEach {
        borders.put(JSONObject().put("position", it.position).put("color", colorToJson(it.color)).put("width", constantCurve(it.width)))
    }
    val shadow = style.shadow?.let {
        JSONObject().put("color", colorToJson(it.color)).put("blur", constantCurve(it.blur))
            .put("alpha", constantCurve(it.alpha)).put("x", constantCurve(it.x)).put("y", constantCurve(it.y))
    }
    return JSONObject().put("borders", borders).put("shadow", shadow ?: JSONObject.NULL)
}

private fun paramToJson(p: UiParam): JSONObject =
    JSONObject().put("value", p.value.toDouble()).put("keys", progressKeysToJson(p.keys))

private fun paramFromJson(json: JSONObject): UiParam =
    UiParam(json.getDouble("value").toFloat(), progressKeysFromJson(json.getJSONArray("keys")))

/** Disimpan di proyek supaya bisa diedit lagi. */
internal fun styleToJson(style: UiLayerStyle): JSONObject {
    val borders = JSONArray()
    style.borders.forEach {
        borders.put(JSONObject().put("position", it.position).put("color", it.color).put("width", paramToJson(it.width)))
    }
    val json = JSONObject().put("borders", borders)
    style.shadow?.let {
        json.put(
            "shadow",
            JSONObject().put("color", it.color).put("blur", paramToJson(it.blur)).put("alpha", paramToJson(it.alpha))
                .put("x", paramToJson(it.x)).put("y", paramToJson(it.y)),
        )
    }
    return json
}

internal fun styleFromJson(json: JSONObject?): UiLayerStyle? {
    if (json == null) return null
    val array = json.optJSONArray("borders")
    val borders = List(array?.length() ?: 0) { i ->
        val b = array!!.getJSONObject(i)
        UiBorder(b.getString("position"), b.getInt("color"), paramFromJson(b.getJSONObject("width")))
    }
    val shadow = json.optJSONObject("shadow")?.let {
        fun param(name: String) = paramFromJson(it.getJSONObject(name))
        UiShadow(it.getInt("color"), param("blur"), param("alpha"), param("x"), param("y"))
    }
    return UiLayerStyle(borders, shadow)
}

private val POSITIONS = listOf("Inside" to "Dalam", "Center" to "Tengah", "Outside" to "Luar")

@Composable
fun LayerStylePanel(viewModel: EditorViewModel, clip: UiClip) {
    var tab by remember { mutableIntStateOf(0) }
    val style = clip.style ?: UiLayerStyle()
    val offset = viewModel.playheadUs - clip.startAtUs
    val inside = offset in 0L..clip.durationUs
    val local = offset.coerceIn(0L, clip.durationUs)
    // Ukuran slider mengikuti sisi terpendek video.
    val side = minOf(viewModel.outputWidth, viewModel.outputHeight).toFloat()
    val marked = style.keyTimes.any { abs(it - local) <= KEY_SNAP_US }

    fun save(next: UiLayerStyle) = viewModel.updateSelected { it.copy(style = next.takeUnless { s -> s.isEmpty }) }

    @Composable
    fun pixels(label: String, param: UiParam, range: ClosedFloatingPointRange<Float>, onChange: (UiParam) -> Unit) {
        val value = param.at(local)
        LabeledSlider(label, value, minOf(range.start, value)..maxOf(range.endInclusive, value), value.roundToInt().toString()) { v ->
            onChange(param.set(local, v))
        }
    }

    Column(
        modifier = Modifier.fillMaxWidth().heightIn(max = 250.dp).verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilterChip(selected = tab == 0, onClick = { tab = 0 }, label = { Text("Border") })
            FilterChip(selected = tab == 1, onClick = { tab = 1 }, label = { Text("Bayangan") })
            if (!style.isEmpty) {
                AssistChip(
                    enabled = inside,
                    onClick = { save(style.mapParams { if (marked) it.unmark(local) else it.mark(local) }) },
                    label = { Text(if (marked) "◆ Hapus penanda" else "◇ Tambah penanda") },
                )
                CurveChip(
                    times = style.keyTimes,
                    atUs = local,
                    curveAt = { at -> style.curveAt(at) },
                    onChange = { at, curve -> save(style.mapParams { it.withCurve(at, curve) }) },
                )
            }
        }
        if (tab == 0) {
            style.borders.forEachIndexed { index, border ->
                fun change(next: UiBorder) = save(style.copy(borders = style.borders.mapIndexed { i, b -> if (i == index) next else b }))
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Border ${index + 1}", style = MaterialTheme.typography.titleSmall)
                    TextButton(onClick = { save(style.copy(borders = style.borders.filterIndexed { i, _ -> i != index })) }) {
                        Text("Hapus")
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for ((value, label) in POSITIONS) {
                        FilterChip(selected = border.position == value, onClick = { change(border.copy(position = value)) }, label = { Text(label) })
                    }
                }
                ColorRow("Warna", border.color, allowNone = false) { c -> if (c != null) change(border.copy(color = c)) }
                pixels("Tebal", border.width, 0f..side * 0.05f) { change(border.copy(width = it)) }
            }
            if (style.borders.size < MAX_BORDERS) {
                AssistChip(
                    onClick = {
                        val colors = listOf(0xFFFFFFFF, 0xFF000000, 0xFF2DD4BF).map { it.toInt() }
                        val added = UiBorder(color = colors[style.borders.size], width = UiParam(side * 0.01f))
                        save(style.copy(borders = style.borders + added))
                    },
                    label = { Text("+ Tambah border") },
                )
            }
        } else {
            val shadow = style.shadow
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Bayangan")
                Switch(
                    checked = shadow != null,
                    onCheckedChange = { on ->
                        val added = UiShadow(blur = UiParam(side * 0.015f), x = UiParam(side * 0.01f), y = UiParam(side * 0.01f))
                        save(style.copy(shadow = if (on) added else null))
                    },
                )
            }
            if (shadow != null) {
                fun change(next: UiShadow) = save(style.copy(shadow = next))
                ColorRow("Warna", shadow.color, allowNone = false) { c -> if (c != null) change(shadow.copy(color = c)) }
                pixels("Blur", shadow.blur, 0f..side * 0.08f) { change(shadow.copy(blur = it)) }
                val alpha = shadow.alpha.at(local)
                LabeledSlider("Alpha", alpha, 0f..1f, "${(alpha * 100).roundToInt()}%") { v ->
                    change(shadow.copy(alpha = shadow.alpha.set(local, v)))
                }
                pixels("Posisi X", shadow.x, -side * 0.08f..side * 0.08f) { change(shadow.copy(x = it)) }
                pixels("Posisi Y", shadow.y, -side * 0.08f..side * 0.08f) { change(shadow.copy(y = it)) }
            }
        }
    }
}
