package my.id.montela.app

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.AssistChip
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalDensity
import kotlinx.coroutines.launch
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
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import java.util.Locale
import kotlin.math.roundToInt

/** Yang dipilih di strip: titik ke-[node], atau salah satu gagangnya. */
data class Part(val node: Int, val kind: Int) {
    companion object {
        const val IN = -1
        const val POINT = 0
        const val OUT = 1
    }
}

/**
 * Gambar yang sedang dibuat, atau bentuk yang sedang diedit ([original]).
 * Semua koordinat dalam pixel output video.
 */
class Drawing(
    val pen: Boolean,
    val width: Int,
    val height: Int,
    val editingId: String? = null,
    val original: UiShape? = null,
    /** Tebal garis bentuk yang diedit, dalam pixel output. */
    private val originalLine: Float = 0f,
    /** Posisi klip yang diedit; titik disimpan di koordinat frame-nya. */
    val view: Pose = Pose(),
) {
    val strokes = mutableStateListOf<List<Offset>>()
    var current by mutableStateOf<List<Offset>>(emptyList())
    val nodes = mutableStateListOf<Node>()
    var cursor by mutableStateOf(Offset(width / 2f, height / 2f))
    var curved by mutableStateOf(false)
    var closed by mutableStateOf(false)
    var color by mutableStateOf(0xFFFFFFFF.toInt())

    /** true: trackpad menaruh titik; false: menggeser yang dipilih di strip. */
    var adding by mutableStateOf(true)
    var selected by mutableStateOf(Part(0, Part.POINT))

    /** Dinaikkan kalau strip perlu digulir ke [selected]. */
    var jump by mutableStateOf(0)
        private set

    /** Tebal garis, fraksi sisi terpendek kanvas. */
    var thickness by mutableStateOf(0.012f)

    private val side get() = minOf(width, height).toFloat()

    val isEmpty: Boolean get() = if (pen) nodes.size < 2 else strokes.isEmpty()

    val filled: Boolean get() = if (original != null) original.fill != null else pen && closed && nodes.size > 2
    val stroked: Boolean get() = if (original != null) original.stroke != null else !filled
    val lineWidth: Float get() = if (original != null) originalLine else thickness * side

    /** Isi strip: tiap titik beserta gagangnya, berurutan sepanjang path. */
    fun parts(): List<Part> = nodes.indices.flatMap { i ->
        listOfNotNull(
            Part(i, Part.IN).takeIf { closed || i > 0 },
            Part(i, Part.POINT),
            Part(i, Part.OUT).takeIf { closed || i < nodes.lastIndex },
        )
    }

    fun select(part: Part) {
        selected = part
        jump++
    }

    private fun neighbour(i: Int): Offset? =
        if (closed && nodes.size > 2) nodes[i.mod(nodes.size)].at else nodes.getOrNull(i)?.at

    private fun refreshAuto() {
        for (i in nodes.indices) {
            if (nodes[i].auto) nodes[i] = smoothed(nodes[i], neighbour(i - 1), neighbour(i + 1))
        }
    }

    fun addAtCursor() {
        if (closed) return
        nodes.add(Node(cursor, type = if (curved) NodeType.SMOOTH else NodeType.CUSP, auto = curved))
        refreshAuto()
    }

    fun toggleClosed() {
        closed = !closed
        refreshAuto()
    }

    /** Geser titik atau gagang terpilih. */
    fun drag(screenDelta: Offset) {
        // Geseran layar dibawa ke koordinat frame (balik putaran dan ukuran klip).
        val angle = Math.toRadians(-view.rotation)
        val cos = kotlin.math.cos(angle).toFloat()
        val sin = kotlin.math.sin(angle).toFloat()
        val delta = Offset(
            screenDelta.x * cos - screenDelta.y * sin,
            screenDelta.x * sin + screenDelta.y * cos,
        ) / view.scale.toFloat()
        val (i, kind) = selected
        val node = nodes.getOrNull(i) ?: return
        nodes[i] = when (kind) {
            Part.POINT -> node.moveTo(node.at + delta)
            Part.OUT -> node.moveHandle(true, node.outHandle + delta)
            else -> node.moveHandle(false, node.inHandle + delta)
        }
        if (kind == Part.POINT) refreshAuto()
    }

    fun setType(type: NodeType) {
        val i = selected.node
        var node = nodes.getOrNull(i) ?: return
        if (type != NodeType.CUSP) {
            node = if (node.inHandle == node.at && node.outHandle == node.at) {
                smoothed(node, neighbour(i - 1), neighbour(i + 1))
            } else {
                // Sejajarkan kedua gagang mengikuti arah gagang keluar.
                val useOut = node.outHandle != node.at
                val arm = if (useOut) node.outHandle - node.at else node.at - node.inHandle
                val unit = arm / arm.getDistance()
                var before = (node.inHandle - node.at).getDistance()
                var after = (node.outHandle - node.at).getDistance()
                if (type == NodeType.SYMMETRIC) {
                    before = (before + after) / 2f
                    after = before
                }
                node.copy(inHandle = node.at - unit * before, outHandle = node.at + unit * after)
            }
        }
        nodes[i] = node.copy(type = type, auto = false)
    }

    /** Luruskan garis di kedua sisi titik terpilih. */
    fun straighten() {
        val i = selected.node
        val node = nodes.getOrNull(i) ?: return
        nodes[i] = Node(node.at)
        // Gagang tetangga yang menghadap titik ini ikut dilipat.
        fun index(k: Int) = if (closed) k.mod(nodes.size) else k
        nodes.getOrNull(index(i - 1))?.let { nodes[index(i - 1)] = it.copy(outHandle = it.at, type = NodeType.CUSP, auto = false) }
        nodes.getOrNull(index(i + 1))?.let { nodes[index(i + 1)] = it.copy(inHandle = it.at, type = NodeType.CUSP, auto = false) }
    }

    /** Tambah titik di tengah garis sesudah titik terpilih. */
    fun insert() {
        if (nodes.size < 2) return
        var i = selected.node.coerceIn(0, nodes.lastIndex)
        if (!closed && i == nodes.lastIndex) i--
        val j = (i + 1) % nodes.size
        val (a, middle, b) = splitSegment(nodes[i], nodes[j])
        nodes[i] = a
        nodes[j] = b
        nodes.add(i + 1, middle)
        select(Part(i + 1, Part.POINT))
    }

    fun remove() {
        val i = selected.node
        if (i !in nodes.indices) return
        nodes.removeAt(i)
        if (nodes.size < 3) closed = false
        refreshAuto()
        select(Part(i.coerceAtMost(nodes.lastIndex).coerceAtLeast(0), Part.POINT))
    }

    fun load(loaded: List<Node>, isClosed: Boolean) {
        nodes.addAll(loaded)
        closed = isClosed
        adding = false
    }

    private fun segments(): List<Pair<Node, Node>> =
        nodes.zipWithNext() + if (closed && nodes.size > 2) listOf(nodes.last() to nodes.first()) else emptyList()

    /** Data path (`M L C Q Z`), tiap titik dipetakan lewat [map]. */
    fun path(map: (Offset) -> Offset): String {
        fun p(o: Offset) = map(o).let { String.format(Locale.US, "%.2f %.2f", it.x, it.y) }
        val out = StringBuilder()
        if (pen) {
            if (nodes.isEmpty()) return ""
            out.append("M ").append(p(nodes[0].at))
            for ((a, b) in segments()) {
                if (a.outHandle == a.at && b.inHandle == b.at) {
                    out.append(" L ").append(p(b.at))
                } else {
                    out.append(" C ").append(p(a.outHandle)).append(' ').append(p(b.inHandle)).append(' ').append(p(b.at))
                }
            }
            if (closed && nodes.size > 2) out.append(" Z")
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
        val all = if (pen) nodes.flatMap { listOf(it.at, it.inHandle, it.outHandle) } else strokes.flatten()
        val minX = all.minOf { it.x }
        val maxX = all.maxOf { it.x }
        val minY = all.minOf { it.y }
        val maxY = all.maxOf { it.y }
        // Garis lurus tidak punya tinggi/lebar; beri ukuran minimal.
        val w = maxOf(maxX - minX, side * 0.03f)
        val h = maxOf(maxY - minY, side * 0.03f)
        val center = Offset((minX + maxX) / 2f, (minY + maxY) / 2f)
        val data = path { Offset((it.x - center.x) / w * 100f + 50f, (it.y - center.y) / h * 100f + 50f) }
        val base = original ?: UiShape(
            path = data,
            fill = if (filled) color else null,
            stroke = if (filled) null else color,
        )
        val shape = base.copy(
            path = data,
            size = h / side,
            stretch = w / h,
            rotation = 0f,
            strokeWidth = lineWidth / h,
        )
        return Triple(shape, (center.x - width / 2f).toDouble(), (center.y - height / 2f).toDouble())
    }
}

/**
 * Siapkan edit titik untuk klip bentuk, pada posisinya di [offsetUs]. null
 * kalau bentuknya tidak bisa diedit (coretan).
 */
fun editDrawing(clip: UiClip, width: Int, height: Int, offsetUs: Long): Drawing? {
    val shape = clip.shape ?: return null
    val box = shape.size * minOf(width, height)
    val angle = Math.toRadians(shape.rotation.toDouble())
    val cos = kotlin.math.cos(angle).toFloat()
    val sin = kotlin.math.sin(angle).toFloat()
    val center = Offset(width / 2f, height / 2f)
    val parsed = parseNodes(shape.path) {
        val x = (it.x - 50f) * box * shape.stretch / 100f
        val y = (it.y - 50f) * box / 100f
        center + Offset(x * cos - y * sin, x * sin + y * cos)
    } ?: return null
    if (parsed.first.size > 60) return null
    return Drawing(true, width, height, clip.id, shape, shape.strokeWidth * box, clip.poseAt(offsetUs)).apply {
        load(parsed.first, parsed.second)
        color = shape.fill ?: shape.stroke ?: color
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
        val data = drawing.path { it }
        val original = drawing.original
        val view = drawing.view
        val zoom = view.scale.toFloat()
        withTransform({
            scale(ratio, ratio, pivot = Offset.Zero)
            translate(view.x.toFloat(), view.y.toFloat())
            scale(zoom, zoom, pivot = Offset.Zero)
            rotate(view.rotation.toFloat(), pivot = Offset(drawing.width / 2f, drawing.height / 2f))
        }) {
            if (data.isNotEmpty()) {
                val path = PathParser().parsePathString(data).toPath()
                if (drawing.filled) drawPath(path, Color(original?.fill ?: drawing.color))
                if (drawing.stroked) {
                    val line = Stroke(width = drawing.lineWidth, cap = StrokeCap.Round, join = StrokeJoin.Round)
                    drawPath(path, Color(original?.stroke ?: drawing.color), style = line)
                }
            }
            if (drawing.pen) {
                val dot = 4.dp.toPx() / (ratio * zoom)
                val thin = 1.5.dp.toPx() / (ratio * zoom)
                drawing.nodes.forEach { drawCircle(Accent, dot, it.at) }
                if (!drawing.adding) {
                    val (i, kind) = drawing.selected
                    drawing.nodes.getOrNull(i)?.let { node ->
                        for ((handle, mine) in listOf(node.inHandle to Part.IN, node.outHandle to Part.OUT)) {
                            drawLine(Teal, node.at, handle, thin)
                            val half = if (kind == mine) dot * 1.6f else dot
                            drawRect(Teal, handle - Offset(half, half), Size(half * 2, half * 2))
                        }
                        if (kind == Part.POINT) drawCircle(Teal, dot * 1.8f, node.at)
                    }
                } else if (!drawing.closed) {
                    val c = drawing.cursor
                    drawing.nodes.lastOrNull()?.let { drawLine(Accent, it.at, c, thin) }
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
                if (drawing.original != null) "Edit titik" else if (drawing.pen) "Pen" else "Gambar di preview",
                style = MaterialTheme.typography.labelLarge,
                modifier = Modifier.weight(1f).padding(start = 8.dp),
            )
            Button(onClick = { onDone(drawing.build()) }, enabled = !drawing.isEmpty) { Text("Selesai") }
        }
        // Warna dan tebal hanya saat membuat; bentuk lama diatur lewat menu Bentuk.
        if (drawing.original == null && drawing.adding) {
            ChipLine {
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
        }
        if (!drawing.pen) {
            ChipLine {
                Action("Urungkan coretan", drawing.strokes.isNotEmpty()) { drawing.strokes.removeAt(drawing.strokes.lastIndex) }
            }
        } else {
            ChipLine {
                if (drawing.original == null) {
                    FilterChip(selected = drawing.adding, onClick = { drawing.adding = true }, label = { Text("Taruh titik") })
                    FilterChip(
                        selected = !drawing.adding,
                        enabled = drawing.nodes.isNotEmpty(),
                        onClick = {
                            drawing.adding = false
                            drawing.select(Part(drawing.nodes.lastIndex, Part.POINT))
                        },
                        label = { Text("Atur titik") },
                    )
                }
                FilterChip(
                    selected = drawing.closed,
                    enabled = drawing.nodes.size > 2,
                    onClick = { drawing.toggleClosed() },
                    label = { Text(if (drawing.original == null) "Tutup & isi" else "Tutup") },
                )
            }
            ChipLine {
                if (drawing.adding) {
                    FilterChip(selected = !drawing.curved, onClick = { drawing.curved = false }, label = { Text("Tajam") })
                    FilterChip(selected = drawing.curved, onClick = { drawing.curved = true }, label = { Text("Lengkung") })
                    Action("Hapus titik", drawing.nodes.isNotEmpty()) {
                        drawing.select(Part(drawing.nodes.lastIndex, Part.POINT))
                        drawing.remove()
                    }
                } else {
                    val type = drawing.nodes.getOrNull(drawing.selected.node)?.type
                    for ((value, label) in NODE_TYPES) {
                        FilterChip(selected = type == value, onClick = { drawing.setType(value) }, label = { Text(label) })
                    }
                    Action("Lurus", true) { drawing.straighten() }
                    Action("+ Titik", drawing.nodes.size > 1) { drawing.insert() }
                    Action("− Titik", drawing.nodes.size > 2) { drawing.remove() }
                }
            }
            Row(
                modifier = Modifier.fillMaxWidth().weight(1f).padding(bottom = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Trackpad(drawing, Modifier.weight(1f).fillMaxHeight())
                if (!drawing.adding) PartStrip(drawing, Modifier.width(76.dp).fillMaxHeight())
            }
        }
    }
}

private val NODE_TYPES = listOf(NodeType.CUSP to "Tajam", NodeType.SMOOTH to "Halus", NodeType.SYMMETRIC to "Simetris")

@Composable
private fun ChipLine(content: @Composable () -> Unit) {
    Row(
        modifier = Modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) { content() }
}

@Composable
private fun Action(label: String, enabled: Boolean, onClick: () -> Unit) {
    AssistChip(onClick = onClick, enabled = enabled, label = { Text(label) })
}

private val PART_HEIGHT = 36.dp

/** Daftar titik dan gagang; yang berada di tengah strip = yang dipilih. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun PartStrip(drawing: Drawing, modifier: Modifier) {
    val parts = drawing.parts()
    val state = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val itemPx = with(LocalDensity.current) { PART_HEIGHT.toPx() }

    LaunchedEffect(drawing.jump) {
        state.scrollToItem(drawing.parts().indexOf(drawing.selected).coerceAtLeast(0))
    }
    LaunchedEffect(state) {
        // Hanya gerakan gulir yang mengubah pilihan, bukan perubahan isi daftar.
        snapshotFlow {
            if (state.isScrollInProgress) {
                state.firstVisibleItemIndex + if (state.firstVisibleItemScrollOffset > itemPx / 2) 1 else 0
            } else {
                null
            }
        }.collect { index -> index?.let { drawing.parts().getOrNull(it) }?.let { drawing.selected = it } }
    }

    BoxWithConstraints(modifier.background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(16.dp))) {
        val edge = ((maxHeight - PART_HEIGHT) / 2).coerceAtLeast(0.dp)
        LazyColumn(
            state = state,
            flingBehavior = rememberSnapFlingBehavior(state),
            contentPadding = PaddingValues(vertical = edge),
            modifier = Modifier.fillMaxSize(),
        ) {
            itemsIndexed(parts) { index, part ->
                val chosen = part == drawing.selected
                val label = when (part.kind) {
                    Part.IN -> "◁ □"
                    Part.OUT -> "□ ▷"
                    else -> "● ${part.node + 1}"
                }
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(PART_HEIGHT)
                        .padding(horizontal = 6.dp, vertical = 2.dp)
                        .background(if (chosen) Teal else Color.Transparent, CircleShape)
                        .clickable {
                            drawing.selected = part
                            scope.launch { state.animateScrollToItem(index) }
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        label,
                        style = MaterialTheme.typography.labelMedium,
                        color = if (chosen) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface,
                    )
                }
            }
        }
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
                    val move = drag * (drawing.width.toFloat() / size.width)
                    if (!drawing.adding) {
                        drawing.drag(move)
                        return@detectDragGestures
                    }
                    val next = drawing.cursor + move
                    drawing.cursor = Offset(
                        next.x.coerceIn(0f, drawing.width.toFloat()),
                        next.y.coerceIn(0f, drawing.height.toFloat()),
                    )
                }
            }
            .pointerInput(drawing) {
                detectTapGestures {
                    if (drawing.adding) drawing.addAtCursor()
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            if (drawing.adding) "Geser untuk membidik, ketuk untuk menaruh titik" else "Geser untuk memindahkan yang dipilih",
            style = MaterialTheme.typography.labelSmall,
            color = Color.Gray,
            modifier = Modifier.fillMaxSize().padding(12.dp),
        )
    }
}
