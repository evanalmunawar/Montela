package my.id.montela.app

import androidx.compose.ui.geometry.Offset
import kotlin.math.abs

/** Tipe titik seperti Shape tool: gagang bebas, segaris, atau segaris sama panjang. */
enum class NodeType { CUSP, SMOOTH, SYMMETRIC }

/**
 * Titik path dengan dua gagang ([inHandle], [outHandle], posisi absolut). Gagang
 * yang menumpuk di titiknya berarti sisi itu lurus. [auto]: gagang masih
 * dihitung otomatis dari titik tetangga.
 */
data class Node(
    val at: Offset,
    val inHandle: Offset = at,
    val outHandle: Offset = at,
    val type: NodeType = NodeType.CUSP,
    val auto: Boolean = false,
) {
    fun moveTo(to: Offset) = copy(at = to, inHandle = inHandle + (to - at), outHandle = outHandle + (to - at))

    /** Pindahkan satu gagang; gagang seberang mengikuti sesuai [type]. */
    fun moveHandle(out: Boolean, to: Offset): Node {
        val other = if (out) inHandle else outHandle
        val arm = to - at
        val length = arm.getDistance()
        val mirrored = when {
            type == NodeType.CUSP || length < 0.01f -> other
            type == NodeType.SYMMETRIC -> at - arm
            else -> at - arm / length * (other - at).getDistance()
        }
        return if (out) copy(outHandle = to, inHandle = mirrored, auto = false)
        else copy(inHandle = to, outHandle = mirrored, auto = false)
    }
}

/** Gagang otomatis (Catmull-Rom) untuk titik lengkung di antara [before] dan [after]. */
fun smoothed(node: Node, before: Offset?, after: Offset?): Node {
    val arm = ((after ?: node.at) - (before ?: node.at)) / 6f
    return node.copy(inHandle = node.at - arm, outHandle = node.at + arm, type = NodeType.SMOOTH)
}

/** Titik baru di tengah kurva [a]-[b] tanpa mengubah bentuknya (de Casteljau). */
fun splitSegment(a: Node, b: Node): Triple<Node, Node, Node> {
    if (a.outHandle == a.at && b.inHandle == b.at) return Triple(a, Node((a.at + b.at) / 2f), b)
    val p01 = (a.at + a.outHandle) / 2f
    val p12 = (a.outHandle + b.inHandle) / 2f
    val p23 = (b.inHandle + b.at) / 2f
    val left = (p01 + p12) / 2f
    val right = (p12 + p23) / 2f
    val middle = Node((left + right) / 2f, left, right, NodeType.SMOOTH)
    return Triple(a.copy(outHandle = p01, auto = false), middle, b.copy(inHandle = p23, auto = false))
}

private fun typeOf(at: Offset, inHandle: Offset, outHandle: Offset): NodeType {
    val a = inHandle - at
    val b = outHandle - at
    val la = a.getDistance()
    val lb = b.getDistance()
    if (la < 0.01f || lb < 0.01f) return NodeType.CUSP
    val opposite = a.x * b.x + a.y * b.y < 0f && abs(a.x * b.y - a.y * b.x) / (la * lb) < 0.03f
    return when {
        !opposite -> NodeType.CUSP
        abs(la - lb) < 0.03f * (la + lb) -> NodeType.SYMMETRIC
        else -> NodeType.SMOOTH
    }
}

/**
 * Baca path `M L C Q Z` satu rangkaian jadi titik-titik (dan apakah tertutup),
 * tiap koordinat dipetakan lewat [map]. null kalau lebih dari satu rangkaian.
 */
fun parseNodes(path: String, map: (Offset) -> Offset): Pair<List<Node>, Boolean>? {
    val tokens = path.split(' ').filter { it.isNotEmpty() }
    val nodes = mutableListOf<Node>()
    var closed = false
    var i = 0
    fun point(): Offset {
        val p = Offset(tokens[i].toFloat(), tokens[i + 1].toFloat())
        i += 2
        return map(p)
    }
    while (i < tokens.size) {
        when (tokens[i++]) {
            "M" -> {
                if (nodes.isNotEmpty()) return null
                nodes += Node(point())
            }
            "L" -> nodes += Node(point())
            "C" -> {
                val c1 = point()
                val c2 = point()
                val end = point()
                nodes[nodes.lastIndex] = nodes.last().copy(outHandle = c1)
                nodes += Node(end, inHandle = c2)
            }
            "Q" -> {
                val c = point()
                val end = point()
                val from = nodes.last()
                nodes[nodes.lastIndex] = from.copy(outHandle = from.at + (c - from.at) * (2f / 3f))
                nodes += Node(end, inHandle = end + (c - end) * (2f / 3f))
            }
            "Z" -> closed = true
            else -> return null
        }
    }
    // Kurva penutup yang kembali ke titik awal: satukan dengan titik pertama.
    if (closed && nodes.size > 2 && (nodes.last().at - nodes.first().at).getDistance() < 0.5f) {
        val last = nodes.removeAt(nodes.lastIndex)
        nodes[0] = nodes[0].copy(inHandle = last.inHandle)
    }
    return nodes.map { it.copy(type = typeOf(it.at, it.inHandle, it.outHandle)) } to closed
}
