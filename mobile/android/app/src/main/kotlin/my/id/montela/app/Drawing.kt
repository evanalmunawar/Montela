package my.id.montela.app

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import java.util.Locale
import kotlin.math.roundToInt

/** Titik pen tool; [smooth] = garisnya melengkung lewat titik ini. */
data class Anchor(val at: Offset, val smooth: Boolean)

/** Gambar yang sedang dibuat. Semua koordinat dalam pixel output video. */
class Drawing(val pen: Boolean, val width: Int, val height: Int) {
    val strokes = mutableStateListOf<List<Offset>>()
    var current by mutableStateOf<List<Offset>>(emptyList())
    val anchors = mutableStateListOf<Anchor>()
    var cursor by mutableStateOf(Offset(width / 2f, height / 2f))
    var smooth by mutableStateOf(false)
    var closed by mutableStateOf(false)
    var color by mutableStateOf(0xFFFFFFFF.toInt())

    /** Tebal garis, fraksi sisi terpendek kanvas. */
    var thickness by mutableStateOf(0.012f)

    private val side get() = minOf(width, height).toFloat()

    val isEmpty: Boolean get() = if (pen) anchors.size < 2 else strokes.isEmpty()

    private fun points(): List<Offset> =
        if (pen) anchors.map { it.at } + controls() else strokes.flatten()

    /** Titik kontrol kurva antara anchor [i] dan [j] (Catmull-Rom). */
    private fun control(i: Int, j: Int): Pair<Offset, Offset> {
        fun at(k: Int) = anchors[if (closed) k.mod(anchors.size) else k.coerceIn(0, anchors.lastIndex)].at
        val a = anchors[i]
        val b = anchors[j]
        val c1 = if (a.smooth) a.at + (b.at - at(i - 1)) / 6f else a.at
        val c2 = if (b.smooth) b.at - (at(i + 2) - a.at) / 6f else b.at
        return c1 to c2
    }

    private fun segments(): List<Pair<Int, Int>> =
        (0 until anchors.lastIndex).map { it to it + 1 } +
            if (closed && anchors.size > 2) listOf(anchors.lastIndex to 0) else emptyList()

    private fun controls(): List<Offset> = segments().flatMap { (i, j) -> control(i, j).toList() }

    /** Data path (`M L C Q Z`), tiap titik dipetakan lewat [map]. */
    fun path(map: (Offset) -> Offset): String {
        fun p(o: Offset) = map(o).let { String.format(Locale.US, "%.2f %.2f", it.x, it.y) }
        val out = StringBuilder()
        if (pen) {
            if (anchors.isEmpty()) return ""
            out.append("M ").append(p(anchors[0].at))
            for ((i, j) in segments()) {
                val a = anchors[i]
                val b = anchors[j]
                if (!a.smooth && !b.smooth) {
                    out.append(" L ").append(p(b.at))
                } else {
                    val (c1, c2) = control(i, j)
                    out.append(" C ").append(p(c1)).append(' ').append(p(c2)).append(' ').append(p(b.at))
                }
            }
            if (closed && anchors.size > 2) out.append(" Z")
        } else {
            // Coretan dihaluskan: kurva lewat titik tengah antar sampel jari.
            for (stroke in strokes + listOf(current)) {
                if (stroke.isEmpty()) continue
                out.append(" M ").append(p(stroke[0]))
                for (k in 1 until stroke.lastIndex) {
                    out.append(" Q ").append(p(stroke[k])).append(' ').append(p((stroke[k] + stroke[k + 1]) / 2f))
                }
                // Ketukan tanpa geser tetap jadi titik.
                val end = if (stroke.size == 1) stroke[0] + Offset(1f, 0f) else stroke.last()
                out.append(" L ").append(p(end))
            }
        }
        return out.toString().trim()
    }

    /** Hasil jadi: bentuk (path di kotak 100x100) dan posisinya di kanvas. */
    fun build(): Triple<UiShape, Double, Double>? {
        if (isEmpty) return null
        val all = points()
        val minX = all.minOf { it.x }
        val maxX = all.maxOf { it.x }
        val minY = all.minOf { it.y }
        val maxY = all.maxOf { it.y }
        // Garis lurus tidak punya tinggi/lebar; beri ukuran minimal.
        val w = maxOf(maxX - minX, side * 0.03f)
        val h = maxOf(maxY - minY, side * 0.03f)
        val center = Offset((minX + maxX) / 2f, (minY + maxY) / 2f)
        val data = path { Offset((it.x - center.x) / w * 100f + 50f, (it.y - center.y) / h * 100f + 50f) }
        val filled = pen && closed && anchors.size > 2
        val shape = UiShape(
            path = data,
            size = h / side,
            stretch = w / h,
            fill = if (filled) color else null,
            stroke = if (filled) null else color,
            strokeWidth = thickness * side / h,
        )
        return Triple(shape, (center.x - width / 2f).toDouble(), (center.y - height / 2f).toDouble())
    }
}

/** Lapisan di atas preview: gambar sementara, dan menangkap coretan jari. */
@Composable
fun DrawingOverlay(drawing: Drawing, modifier: Modifier = Modifier) {
    val input = if (drawing.pen) {
        Modifier
    } else {
        Modifier.pointerInput(drawing) {
            awaitEachGesture {
                val scale = drawing.width.toFloat() / size.width
                val down = awaitFirstDown()
                down.consume()
                var points = listOf(down.position * scale)
                drawing.current = points
                while (true) {
                    val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                    if (!change.pressed) break
                    change.consume()
                    val next = change.position * scale
                    // Sampel yang terlalu rapat cuma bikin garis bergetar.
                    if ((next - points.last()).getDistance() > 4f * scale) {
                        points = points + next
                        drawing.current = points
                    }
                }
                drawing.strokes.add(points)
                drawing.current = emptyList()
            }
        }
    }
    Canvas(modifier.then(input)) {
        val ratio = size.width / drawing.width
        val color = Color(drawing.color)
        val line = Stroke(
            width = drawing.thickness * minOf(drawing.width, drawing.height),
            cap = StrokeCap.Round,
            join = StrokeJoin.Round,
        )
        val data = drawing.path { it }
        scale(ratio, pivot = Offset.Zero) {
            if (data.isNotEmpty()) {
                val path = PathParser().parsePathString(data).toPath()
                if (drawing.pen && drawing.closed) drawPath(path, color) else drawPath(path, color, style = line)
            }
            if (drawing.pen) {
                val dot = 4.dp.toPx() / ratio
                val thin = 1.5.dp.toPx() / ratio
                drawing.anchors.forEach { drawCircle(Accent, dot, it.at) }
                val c = drawing.cursor
                if (!drawing.closed) {
                    drawing.anchors.lastOrNull()?.let { drawLine(Accent, it.at, c, thin) }
                    drawLine(Accent, c - Offset(dot * 3, 0f), c + Offset(dot * 3, 0f), thin)
                    drawLine(Accent, c - Offset(0f, dot * 3), c + Offset(0f, dot * 3), thin)
                }
            }
        }
    }
}

private val INK = listOf(
    0xFFFFFFFF, 0xFF000000, 0xFFFF3B30, 0xFFFF9500, 0xFFFFCC00, 0xFF34C759,
    0xFF2DD4BF, 0xFF007AFF, 0xFF8B5CF6, 0xFFFF2D92,
).map { it.toInt() }

/** Alat gambar / pen di bawah preview. [onDone] menerima null kalau dibatalkan. */
@Composable
fun DrawingPanel(drawing: Drawing, onDone: (Triple<UiShape, Double, Double>?) -> Unit, modifier: Modifier = Modifier) {
    Column(modifier = modifier.padding(horizontal = 12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = { onDone(null) }) { Text("Batal") }
            Text(
                if (drawing.pen) "Pen" else "Gambar di preview",
                style = MaterialTheme.typography.labelLarge,
                modifier = Modifier.weight(1f).padding(start = 8.dp),
            )
            Button(onClick = { onDone(drawing.build()) }, enabled = !drawing.isEmpty) { Text("Selesai") }
        }
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            for (color in INK) {
                Box(
                    Modifier
                        .size(28.dp)
                        .background(Color(color), CircleShape)
                        .border(
                            if (color == drawing.color) 3.dp else 1.dp,
                            if (color == drawing.color) MaterialTheme.colorScheme.primary else Color.Gray,
                            CircleShape,
                        )
                        .clickable { drawing.color = color },
                )
            }
        }
        LabeledSlider("Tebal", drawing.thickness, 0.003f..0.08f, "${(drawing.thickness * 1000).roundToInt()}") {
            drawing.thickness = it
        }
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (drawing.pen) {
                FilterChip(selected = !drawing.smooth, onClick = { drawing.smooth = false }, label = { Text("Tajam") })
                FilterChip(selected = drawing.smooth, onClick = { drawing.smooth = true }, label = { Text("Lengkung") })
                FilterChip(
                    selected = drawing.closed,
                    enabled = drawing.anchors.size > 2,
                    onClick = { drawing.closed = !drawing.closed },
                    label = { Text("Tutup & isi") },
                )
                FilterChip(
                    selected = false,
                    enabled = drawing.anchors.isNotEmpty(),
                    onClick = {
                        drawing.anchors.removeAt(drawing.anchors.lastIndex)
                        if (drawing.anchors.size < 3) drawing.closed = false
                    },
                    label = { Text("Hapus titik") },
                )
            } else {
                FilterChip(
                    selected = false,
                    enabled = drawing.strokes.isNotEmpty(),
                    onClick = { drawing.strokes.removeAt(drawing.strokes.lastIndex) },
                    label = { Text("Urungkan coretan") },
                )
            }
        }
        if (drawing.pen) Trackpad(drawing, Modifier.fillMaxWidth().weight(1f).padding(bottom = 8.dp))
    }
}

/** Geser untuk menggerakkan bidikan, ketuk untuk menaruh titik. */
@Composable
private fun Trackpad(drawing: Drawing, modifier: Modifier) {
    Box(
        modifier = modifier
            .background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(16.dp))
            .pointerInput(drawing) {
                detectDragGestures { change, drag ->
                    change.consume()
                    // Selebar trackpad = selebar kanvas.
                    val next = drawing.cursor + drag * (drawing.width.toFloat() / size.width)
                    drawing.cursor = Offset(
                        next.x.coerceIn(0f, drawing.width.toFloat()),
                        next.y.coerceIn(0f, drawing.height.toFloat()),
                    )
                }
            }
            .pointerInput(drawing) {
                detectTapGestures {
                    if (!drawing.closed) drawing.anchors.add(Anchor(drawing.cursor, drawing.smooth))
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            "Geser untuk membidik, ketuk untuk menaruh titik",
            style = MaterialTheme.typography.labelSmall,
            color = Color.Gray,
            modifier = Modifier.fillMaxSize().padding(12.dp),
        )
    }
}
