package my.id.montela.app

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.PI
import kotlin.math.floor
import kotlin.math.pow
import kotlin.math.sin

private const val STEPS = 4
private const val SAMPLE_US = 33_333L

/** [easing]: nama `Easing` engine kalau rumusnya sama persis; null = dicuplik. */
enum class CurveType(val label: String, val easing: String?) {
    LINEAR("Rata", "Linear"),
    EASE_IN("Pelan di awal", "EaseIn"),
    EASE_OUT("Pelan di akhir", "EaseOut"),
    SMOOTH("Halus", "EaseInOut"),
    BOUNCE("Pantul", null),
    ELASTIC("Lentur", null),
    STEPS_CURVE("Bertahap", null),
    CUSTOM("Atur sendiri", null),
}

/** Dua pegangan kurva Bezier: (x1, y1) dan (x2, y2). */
data class Handles(val x1: Float, val y1: Float, val x2: Float, val y2: Float) {
    fun mirrored() = Handles(1 - x2, 1 - y2, 1 - x1, 1 - y1)
}

/**
 * Kecepatan gerak dari satu penanda ke penanda berikutnya.
 * [reversed]: kurvanya dibalik (awal jadi akhir).
 */
data class Curve(
    val type: CurveType = CurveType.LINEAR,
    val custom: Handles = Handles(0.33f, 0.33f, 0.67f, 0.67f),
    val reversed: Boolean = false,
) {
    fun apply(t: Double): Double {
        if (t <= 0.0) return 0.0
        if (t >= 1.0) return 1.0
        return if (reversed) 1 - forward(1 - t) else forward(t)
    }

    private fun forward(t: Double): Double = when (type) {
        CurveType.LINEAR -> t
        CurveType.EASE_IN -> t * t
        CurveType.EASE_OUT -> 1 - (1 - t) * (1 - t)
        CurveType.SMOOTH -> if (t < 0.5) 2 * t * t else 1 - (-2 * t + 2).pow(2) / 2
        CurveType.BOUNCE -> bounceOut(t)
        CurveType.ELASTIC -> 2.0.pow(-10 * t) * sin((t * 10 - 0.75) * 2 * PI / 3) + 1
        CurveType.STEPS_CURVE -> floor(t * STEPS) / STEPS
        CurveType.CUSTOM -> bezier(t, custom)
    }

    /** Pegangan yang ditampilkan di editor; null untuk bentuk yang bukan Bezier. */
    fun handles(): Handles? {
        val base = when (type) {
            CurveType.LINEAR -> Handles(0.33f, 0.33f, 0.67f, 0.67f)
            CurveType.EASE_IN -> Handles(0.42f, 0f, 1f, 1f)
            CurveType.EASE_OUT -> Handles(0f, 0f, 0.58f, 1f)
            CurveType.SMOOTH -> Handles(0.45f, 0f, 0.55f, 1f)
            CurveType.CUSTOM -> custom
            else -> return null
        }
        return if (reversed) base.mirrored() else base
    }

    override fun toString(): String {
        val points = if (type == CurveType.CUSTOM) ":${custom.x1},${custom.y1},${custom.x2},${custom.y2}" else ""
        return type.name + points + if (reversed) "!" else ""
    }

    companion object {
        val SMOOTH = Curve(CurveType.SMOOTH)
        val LINEAR = Curve()

        fun parse(text: String): Curve {
            val body = text.removeSuffix("!")
            val type = CurveType.entries.find { it.name == body.substringBefore(':') } ?: return LINEAR
            val values = body.substringAfter(':', "").split(',').mapNotNull { it.toFloatOrNull() }
            val custom = if (values.size == 4) Handles(values[0], values[1], values[2], values[3]) else LINEAR.custom
            return Curve(type, custom, text.endsWith("!"))
        }
    }
}

/** Sama seperti `cubic-bezier()` CSS: cari parameter untuk x = [x], ambil y-nya. */
private fun bezier(x: Double, h: Handles): Double {
    fun at(u: Double, a: Float, b: Float): Double {
        val rest = 1 - u
        return 3 * rest * rest * u * a + 3 * rest * u * u * b + u * u * u
    }
    var low = 0.0
    var high = 1.0
    repeat(24) {
        val middle = (low + high) / 2
        if (at(middle, h.x1, h.x2) < x) low = middle else high = middle
    }
    return at((low + high) / 2, h.y1, h.y2)
}

/** Waktu cuplikan di antara dua penanda untuk kurva yang tidak dikenal engine. */
internal fun curveTimes(fromUs: Long, toUs: Long, curve: Curve): List<Long> {
    val times = sortedSetOf(fromUs, toUs)
    var t = fromUs + SAMPLE_US
    while (t < toUs) {
        times.add(t)
        t += SAMPLE_US
    }
    // Loncatan kurva bertahap harus tetap tajam.
    if (curve.type == CurveType.STEPS_CURVE) {
        for (step in 1 until STEPS) {
            val edge = fromUs + (toUs - fromUs) * step / STEPS
            times.addAll(listOf(edge - 1, edge, edge + 1))
        }
    }
    return times.toList()
}

private fun frame(atUs: Long, value: Float, easing: String) =
    JSONObject().put("at", atUs).put("value", value.toDouble()).put("easing", easing)

/** Penanda angka tunggal jadi `keyframes` engine. */
internal fun progressFrames(keys: List<ProgressKey>): JSONArray {
    val frames = JSONArray()
    keys.forEachIndexed { index, key ->
        val next = keys.getOrNull(index + 1)
        val easing = key.curve.type.easing
        if (next == null) {
            frames.put(frame(key.atUs, key.value, "Linear"))
        } else if (easing != null && !key.curve.reversed) {
            frames.put(frame(key.atUs, key.value, easing))
        } else {
            curveTimes(key.atUs, next.atUs, key.curve).dropLast(1).forEach { t ->
                val x = (t - key.atUs).toDouble() / (next.atUs - key.atUs)
                val value = key.value + (next.value - key.value) * key.curve.apply(x).toFloat()
                frames.put(frame(t, value, "Linear"))
            }
        }
    }
    return frames
}

internal fun progressKeysToJson(keys: List<ProgressKey>): JSONArray = JSONArray().also { array ->
    keys.forEach { array.put(JSONObject().put("at", it.atUs).put("value", it.value.toDouble()).put("curve", it.curve.toString())) }
}

internal fun progressKeysFromJson(array: JSONArray?): List<ProgressKey> = List(array?.length() ?: 0) { i ->
    val k = array!!.getJSONObject(i)
    ProgressKey(k.getLong("at"), k.getDouble("value").toFloat(), Curve.parse(k.optString("curve")))
}

/** Penanda yang memulai rentang tempat [atUs] berada. */
internal fun segmentStart(times: List<Long>, atUs: Long): Long? {
    val index = times.indexOfLast { it <= atUs + KEY_SNAP_US }
    return if (index >= 0 && index < times.lastIndex) times[index] else null
}

/** Ganti kurva penanda yang memulai rentang di [atUs] (atau semuanya kalau null). */
internal fun List<ProgressKey>.withCurve(atUs: Long?, curve: Curve): List<ProgressKey> {
    val start = atUs?.let { at -> indexOfLast { it.atUs <= at + KEY_SNAP_US } }
    return mapIndexed { i, key -> if (start == null || i == start) key.copy(curve = curve) else key }
}

private var curveClipboard by mutableStateOf<Curve?>(null)

/**
 * Tombol "Kurva" untuk rentang penanda di [atUs]. [onChange] dipanggil dengan
 * waktu awal rentang, atau null untuk semua penanda.
 */
@Composable
fun CurveChip(times: List<Long>, atUs: Long, curveAt: (Long) -> Curve, onChange: (Long?, Curve) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val start = segmentStart(times, atUs)
    if (times.size < 2) return
    AssistChip(enabled = start != null, onClick = { open = true }, label = { Text("∿ Kurva") })
    if (open && start != null) {
        CurveDialog(curveAt(start), onDismiss = { open = false }, onAll = { onChange(null, it) }) { onChange(start, it) }
    }
}

@Composable
private fun CurveDialog(curve: Curve, onDismiss: () -> Unit, onAll: (Curve) -> Unit, onChange: (Curve) -> Unit) {
    var overshoot by remember {
        mutableStateOf(curve.handles()?.let { it.y1 < 0f || it.y1 > 1f || it.y2 < 0f || it.y2 > 1f } ?: false)
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Kurva kecepatan") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                CurveGraph(curve, overshoot, onChange)
                Row(
                    modifier = Modifier.horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    for (type in CurveType.entries) {
                        FilterChip(
                            selected = curve.type == type,
                            onClick = {
                                val custom = curve.handles() ?: curve.custom
                                onChange(if (type == CurveType.CUSTOM) Curve(type, custom) else Curve(type))
                            },
                            label = { Text(type.label) },
                        )
                    }
                }
                Row(
                    modifier = Modifier.horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    AssistChip(onClick = { onChange(curve.copy(reversed = !curve.reversed)) }, label = { Text("⇄ Balik") })
                    AssistChip(onClick = { curveClipboard = curve }, label = { Text("Salin") })
                    AssistChip(
                        enabled = curveClipboard != null,
                        onClick = { curveClipboard?.let(onChange) },
                        label = { Text("Tempel") },
                    )
                    AssistChip(onClick = { onAll(curve) }, label = { Text("Pakai di semua") })
                    FilterChip(selected = overshoot, onClick = { overshoot = !overshoot }, label = { Text("Overshoot") })
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Selesai") } },
    )
}

/** Grafik waktu (mendatar) terhadap kemajuan (tegak); pegangannya bisa ditarik. */
@Composable
private fun CurveGraph(curve: Curve, overshoot: Boolean, onChange: (Curve) -> Unit) {
    val latest by rememberUpdatedState(curve)
    val free by rememberUpdatedState(overshoot)
    val change by rememberUpdatedState(onChange)
    val accent = MaterialTheme.colorScheme.primary
    val line = MaterialTheme.colorScheme.onSurface
    // Tinggi grafik memuat -0.4 .. 1.4 supaya overshoot kelihatan.
    fun point(x: Float, y: Float, width: Float, height: Float) = Offset(x * width, (1.4f - y) / 1.8f * height)
    Canvas(
        modifier = Modifier.fillMaxWidth().height(200.dp).pointerInput(Unit) {
            var first = true
            var spot = Offset.Zero
            detectDragGestures(
                onDragStart = { at ->
                    val h = latest.handles() ?: latest.custom
                    val w = size.width.toFloat()
                    val t = size.height.toFloat()
                    first = (at - point(h.x1, h.y1, w, t)).getDistance() <= (at - point(h.x2, h.y2, w, t)).getDistance()
                    spot = if (first) point(h.x1, h.y1, w, t) else point(h.x2, h.y2, w, t)
                },
            ) { event, drag ->
                event.consume()
                spot += drag
                val x = (spot.x / size.width).coerceIn(0f, 1f)
                val raw = 1.4f - spot.y / size.height * 1.8f
                val y = if (free) raw.coerceIn(-0.4f, 1.4f) else raw.coerceIn(0f, 1f)
                val h = latest.handles() ?: latest.custom
                val next = if (first) h.copy(x1 = x, y1 = y) else h.copy(x2 = x, y2 = y)
                change(Curve(CurveType.CUSTOM, next))
            }
        },
    ) {
        val w = size.width
        val h = size.height
        for (level in listOf(0f, 1f)) {
            drawLine(Color.Gray, point(0f, level, w, h), point(1f, level, w, h), 2f)
        }
        val path = Path()
        for (i in 0..100) {
            val p = point(i / 100f, curve.apply(i / 100.0).toFloat(), w, h)
            if (i == 0) path.moveTo(p.x, p.y) else path.lineTo(p.x, p.y)
        }
        drawPath(path, accent, style = Stroke(6f))
        curve.handles()?.let {
            val start = point(0f, 0f, w, h)
            val end = point(1f, 1f, w, h)
            val one = point(it.x1, it.y1, w, h)
            val two = point(it.x2, it.y2, w, h)
            drawLine(line, start, one, 3f)
            drawLine(line, end, two, 3f)
            drawCircle(line, 22f, one)
            drawCircle(line, 22f, two)
        }
    }
}
