package my.id.montela.app

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

/**
 * Bentuk bawaan. Path ada di kotak 100x100 dan hanya memakai `M L C Q Z`
 * absolut yang dipisah spasi (syarat engine, lihat `media/shape.rs`).
 */
/** [line]: garis terbuka, digambar pakai stroke saja. */
data class ShapePreset(val name: String, val path: String, val stretch: Float = 1f, val line: Boolean = false)

private const val CIRCLE = "M 50 0 C 77.6 0 100 22.4 100 50 C 100 77.6 77.6 100 50 100 " +
    "C 22.4 100 0 77.6 0 50 C 0 22.4 22.4 0 50 0 Z"
private const val SQUARE = "M 0 0 L 100 0 L 100 100 L 0 100 Z"
private const val ROUNDED = "M 18 0 L 82 0 Q 100 0 100 18 L 100 82 Q 100 100 82 100 " +
    "L 18 100 Q 0 100 0 82 L 0 18 Q 0 0 18 0 Z"

val SHAPES = listOf(
    ShapePreset("Lingkaran", CIRCLE),
    ShapePreset("Kotak", SQUARE),
    ShapePreset("Kotak tumpul", ROUNDED),
    ShapePreset("Segitiga", "M 50 5 L 98 90 L 2 90 Z"),
    ShapePreset("Belah ketupat", "M 50 0 L 95 50 L 50 100 L 5 50 Z"),
    ShapePreset("Segi lima", "M 50 2 L 98 37 L 80 95 L 20 95 L 2 37 Z"),
    ShapePreset("Segi enam", "M 50 0 L 93 25 L 93 75 L 50 100 L 7 75 L 7 25 Z"),
    ShapePreset("Bintang", "M 50 2 L 61 36 L 98 36 L 68 58 L 79 93 L 50 72 L 21 93 L 32 58 L 2 36 L 39 36 Z"),
    ShapePreset("Hati", "M 50 92 C 20 70 2 52 2 31 C 2 16 14 6 27 6 C 37 6 45 12 50 21 " +
        "C 55 12 63 6 73 6 C 86 6 98 16 98 31 C 98 52 80 70 50 92 Z"),
    ShapePreset("Plus", "M 35 0 L 65 0 L 65 35 L 100 35 L 100 65 L 65 65 L 65 100 L 35 100 L 35 65 L 0 65 L 0 35 L 35 35 Z"),
    ShapePreset("Panah", "M 0 35 L 55 35 L 55 12 L 100 50 L 55 88 L 55 65 L 0 65 Z"),
    ShapePreset("Garis lurus", "M 0 50 L 100 50", 3f, line = true),
    ShapePreset("Garis lengkung", "M 0 80 C 25 0 75 0 100 80", 2f, line = true),
    ShapePreset("Garis", "M 0 46 L 100 46 L 100 54 L 0 54 Z", 3f),
    ShapePreset("Balon chat", "M 12 5 L 88 5 Q 100 5 100 17 L 100 63 Q 100 75 88 75 L 45 75 L 22 96 " +
        "L 26 75 L 12 75 Q 0 75 0 63 L 0 17 Q 0 5 12 5 Z"),
    ShapePreset("Petir", "M 60 0 L 15 58 L 45 58 L 35 100 L 85 38 L 54 38 Z"),
    ShapePreset("Tetes", "M 50 0 C 62 22 85 42 85 65 C 85 84 69 100 50 100 C 31 100 15 84 15 65 C 15 42 38 22 50 0 Z"),
    ShapePreset("Bulan", "M 70 4 C 40 0 8 18 8 50 C 8 82 40 100 70 96 C 48 84 38 68 38 50 C 38 32 48 16 70 4 Z"),
    ShapePreset("Perisai", "M 50 0 Q 70 10 95 10 L 95 50 Q 92 80 50 100 Q 8 80 5 50 L 5 10 Q 30 10 50 0 Z"),
    ShapePreset("Awan", "M 24 80 C 0 80 0 47 24 46 C 24 18 62 10 72 36 C 104 34 108 80 78 80 Z"),
    ShapePreset("Pita", SQUARE, 3f),
    ShapePreset("Kapsul", "M 20 0 L 80 0 C 93 0 100 22 100 50 C 100 78 93 100 80 100 L 20 100 " +
        "C 7 100 0 78 0 50 C 0 22 7 0 20 0 Z", 2.5f),
)

/** Isi & gaya klip bentuk -- field JSON `shape` Rust (`timeline.rs::ShapeLayer`). */
data class UiShape(
    val path: String,
    /** Tinggi bentuk, fraksi dari sisi terpendek kanvas. */
    val size: Float = 0.35f,
    val stretch: Float = 1f,
    val rotation: Float = 0f,
    val fill: Int? = 0xFFFFFFFF.toInt(),
    val stroke: Int? = null,
    val strokeWidth: Float = 0.04f,
    /** Penanda keyframe tebal garis; kosong = tetap [strokeWidth]. */
    val widthKeys: List<ProgressKey> = emptyList(),
    /** "Butt" / "Round" / "Square" (`LineCap` Rust). */
    val cap: String = "Round",
    /** "Bevel" / "Round" / "Miter". */
    val join: String = "Round",
    /** Hiasan ujung garis terbuka (`LineEnd`). */
    val startEnd: String = "None",
    val endEnd: String = "None",
) {
    val width get() = UiParam(strokeWidth, widthKeys)

    val name: String get() = SHAPES.find { it.path == path }?.name ?: "Bentuk"
}

internal fun colorToJson(c: Int): JSONArray =
    JSONArray(listOf((c shr 16) and 255, (c shr 8) and 255, c and 255, (c shr 24) and 255))

internal fun colorFromJson(c: JSONArray?): Int? = c?.let {
    (it.getInt(3) shl 24) or (it.getInt(0) shl 16) or (it.getInt(1) shl 8) or it.getInt(2)
}

internal fun strokeToJson(color: Int, width: Float): JSONObject =
    JSONObject().put("color", colorToJson(color)).put("width", width.toDouble())

internal fun shapeToJson(s: UiShape): JSONObject = JSONObject()
    .put("path", s.path)
    .put("size", s.size.toDouble())
    .put("stretch", s.stretch.toDouble())
    .put("rotation", s.rotation.toDouble())
    .put("fill", s.fill?.let { colorToJson(it) } ?: JSONObject.NULL)
    .put("stroke", s.stroke?.let { strokeToJson(it, s.strokeWidth) } ?: JSONObject.NULL)
    .put("cap", s.cap)
    .put("join", s.join)
    .put("start_end", s.startEnd)
    .put("end_end", s.endEnd)
    .apply {
        if (s.widthKeys.isEmpty()) return@apply
        val frames = JSONArray()
        s.widthKeys.forEach { frames.put(JSONObject().put("at", it.atUs).put("value", it.value.toDouble()).put("easing", "Linear")) }
        put("stroke_width", JSONObject().put("keyframes", frames))
    }

internal fun shapeFromJson(json: JSONObject?): UiShape? {
    if (json == null) return null
    val stroke = json.optJSONObject("stroke")
    return UiShape(
        path = json.getString("path"),
        size = json.getDouble("size").toFloat(),
        stretch = json.getDouble("stretch").toFloat(),
        rotation = json.optDouble("rotation", 0.0).toFloat(),
        fill = colorFromJson(json.optJSONArray("fill")),
        stroke = colorFromJson(stroke?.optJSONArray("color")),
        strokeWidth = stroke?.optDouble("width", 0.04)?.toFloat() ?: 0.04f,
        widthKeys = json.optJSONObject("stroke_width")?.getJSONArray("keyframes").let { array ->
            List(array?.length() ?: 0) { i ->
                val k = array!!.getJSONObject(i)
                ProgressKey(k.getLong("at"), k.getDouble("value").toFloat())
            }
        },
        cap = json.optString("cap", "Round"),
        join = json.optString("join", "Round"),
        startEnd = json.optString("start_end", "None"),
        endEnd = json.optString("end_end", "None"),
    )
}

@Composable
fun ShapeIcon(path: String, modifier: Modifier = Modifier) {
    val color = MaterialTheme.colorScheme.onSurface
    val outline = remember(path) { PathParser().parsePathString(path).toPath() }
    Canvas(modifier) {
        scale(size.width / 100f, size.height / 100f, pivot = androidx.compose.ui.geometry.Offset.Zero) {
            if (path.endsWith("Z")) drawPath(outline, color) else drawPath(outline, color, style = androidx.compose.ui.graphics.drawscope.Stroke(12f))
        }
    }
}

@Composable
fun ShapePickerDialog(onDismiss: () -> Unit, onPick: (ShapePreset) -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Pilih bentuk") },
        text = {
            LazyVerticalGrid(columns = GridCells.Fixed(4), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                items(SHAPES) { preset ->
                    Column(
                        modifier = Modifier.fillMaxWidth().clickable { onPick(preset) }.padding(vertical = 6.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        ShapeIcon(preset.path, Modifier.size(36.dp))
                        Text(preset.name, style = MaterialTheme.typography.labelSmall, maxLines = 1)
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Tutup") } },
    )
}

/** Deretan bentuk untuk mengganti bentuk klip yang sudah ada. */
@Composable
fun ShapeStrip(onPick: (ShapePreset) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        for (preset in SHAPES) {
            ShapeIcon(preset.path, Modifier.size(30.dp).clickable { onPick(preset) })
        }
    }
}
