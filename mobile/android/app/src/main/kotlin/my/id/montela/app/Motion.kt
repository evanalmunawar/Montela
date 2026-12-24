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
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.roundToInt

/** Penanda yang jaraknya sedekat ini dianggap di posisi yang sama. */
const val KEY_SNAP_US = 50_000L

/**
 * Posisi klip pada satu waktu. [x], [y]: pojok kiri-atas frame (sebelum
 * diputar) dalam pixel output; putaran mengelilingi pusat frame.
 */
data class Pose(
    val x: Double = 0.0,
    val y: Double = 0.0,
    val scale: Double = 1.0,
    val rotation: Double = 0.0,
    val opacity: Double = 1.0,
) {
    /** Ganti ukuran dengan pusat tetap, untuk frame [width] x [height]. */
    fun scaled(to: Double, width: Double, height: Double) =
        copy(x = x - (to - scale) * width / 2, y = y - (to - scale) * height / 2, scale = to)
}

/** Penanda animasi; [atUs] dihitung dari awal klip. [smooth]: gerak ke penanda berikutnya diperhalus. */
data class UiKey(val atUs: Long, val pose: Pose, val smooth: Boolean = true)

private fun mix(a: Double, b: Double, t: Double) = a + (b - a) * t

/** Posisi pada [offsetUs], dengan rumus yang sama seperti engine (`keyframe.rs`). */
fun UiClip.poseAt(offsetUs: Long): Pose {
    if (keys.isEmpty()) return Pose(transformPositionX, transformPositionY, transformScale, rotation, opacity)
    val next = keys.indexOfFirst { it.atUs > offsetUs }
    if (next == 0) return keys.first().pose
    if (next < 0) return keys.last().pose
    val a = keys[next - 1]
    val b = keys[next]
    var t = (offsetUs - a.atUs).toDouble() / (b.atUs - a.atUs)
    if (a.smooth) t = if (t < 0.5) 2 * t * t else 1 - (-2 * t + 2) * (-2 * t + 2) / 2
    return Pose(
        mix(a.pose.x, b.pose.x, t),
        mix(a.pose.y, b.pose.y, t),
        mix(a.pose.scale, b.pose.scale, t),
        mix(a.pose.rotation, b.pose.rotation, t),
        mix(a.pose.opacity, b.pose.opacity, t),
    )
}

fun UiClip.keyIndexAt(offsetUs: Long): Int = keys.indexOfFirst { abs(it.atUs - offsetUs) <= KEY_SNAP_US }

private fun UiClip.withBase(pose: Pose) = copy(
    transformPositionX = pose.x,
    transformPositionY = pose.y,
    transformScale = pose.scale,
    rotation = pose.rotation,
    opacity = pose.opacity,
)

private fun UiClip.withKey(offsetUs: Long, pose: Pose): UiClip {
    val index = keyIndexAt(offsetUs)
    val updated = if (index >= 0) {
        keys.mapIndexed { i, key -> if (i == index) key.copy(pose = pose) else key }
    } else {
        (keys + UiKey(offsetUs, pose)).sortedBy { it.atUs }
    }
    return copy(keys = updated)
}

/** Ubah posisi di [offsetUs]. Klip yang sudah beranimasi otomatis mendapat penanda di situ. */
fun UiClip.withPose(offsetUs: Long, pose: Pose): UiClip =
    if (keys.isEmpty()) withBase(pose) else withKey(offsetUs, pose)

fun UiClip.toggleKey(offsetUs: Long): UiClip {
    val index = keyIndexAt(offsetUs)
    if (index < 0) return withKey(offsetUs, poseAt(offsetUs))
    // Penanda terakhir dihapus: klip tetap di posisi itu.
    val removed = keys[index]
    val rest = keys - removed
    return if (rest.isEmpty()) withBase(removed.pose).copy(keys = rest) else copy(keys = rest)
}

fun UiClip.mapPoses(change: (Pose) -> Pose): UiClip =
    withBase(change(Pose(transformPositionX, transformPositionY, transformScale, rotation, opacity)))
        .copy(keys = keys.map { it.copy(pose = change(it.pose)) })

/** Penanda ikut bergeser kalau awal klip digeser [deltaUs] (belah, trim kiri). */
fun List<UiKey>.shifted(deltaUs: Long): List<UiKey> = map { it.copy(atUs = it.atUs - deltaUs) }

internal fun keysToJson(keys: List<UiKey>): JSONArray = JSONArray().also { array ->
    for (key in keys) {
        array.put(
            JSONObject().put("at", key.atUs).put("x", key.pose.x).put("y", key.pose.y).put("scale", key.pose.scale)
                .put("rotation", key.pose.rotation).put("opacity", key.pose.opacity).put("smooth", key.smooth),
        )
    }
}

internal fun keysFromJson(array: JSONArray?): List<UiKey> = List(array?.length() ?: 0) { i ->
    val k = array!!.getJSONObject(i)
    val pose = Pose(
        k.getDouble("x"), k.getDouble("y"), k.getDouble("scale"),
        k.getDouble("rotation"), k.getDouble("opacity"),
    )
    UiKey(k.getLong("at"), pose, k.getBoolean("smooth"))
}

/** Field JSON `transform` Rust: satu kurva per properti dari penanda yang sama. */
internal fun transformToJson(clip: UiClip): JSONObject {
    val keys = clip.keys.ifEmpty { listOf(UiKey(0L, clip.poseAt(0L), smooth = false)) }
    fun curve(value: (Pose) -> Double): JSONObject {
        val frames = JSONArray()
        for (key in keys) {
            frames.put(
                JSONObject().put("at", key.atUs).put("value", value(key.pose))
                    .put("easing", if (key.smooth) "EaseInOut" else "Linear"),
            )
        }
        return JSONObject().put("keyframes", frames)
    }
    fun zero() = JSONObject().put("keyframes", JSONArray().put(JSONObject().put("at", 0L).put("value", 0.0).put("easing", "Linear")))
    return JSONObject()
        .put("position_x", curve { it.x })
        .put("position_y", curve { it.y })
        .put("scale", curve { it.scale })
        .put("rotation", curve { it.rotation })
        .put("opacity", curve { it.opacity })
        .put("anchor_x", zero())
        .put("anchor_y", zero())
        .put("center_pivot", true)
}

/** Panel "Gerak & posisi": penanda animasi di playhead dan nilai posisi. */
@Composable
fun MotionPanel(viewModel: EditorViewModel, clip: UiClip) {
    val offset = viewModel.playheadUs - clip.startAtUs
    val inside = offset in 0L..clip.durationUs
    val local = offset.coerceIn(0L, clip.durationUs)
    val pose = clip.poseAt(local)
    val here = clip.keyIndexAt(local)
    val (width, height) = viewModel.frameSize(clip)
    val outW = viewModel.outputWidth.toFloat()
    val outH = viewModel.outputHeight.toFloat()
    val centerX = (pose.x + pose.scale * width / 2 - outW / 2).toFloat()
    val centerY = (pose.y + pose.scale * height / 2 - outH / 2).toFloat()

    fun range(value: Float, low: Float, high: Float) = minOf(low, value)..maxOf(high, value)

    Column(
        modifier = Modifier.fillMaxWidth().heightIn(max = 230.dp).verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilterChip(
                selected = here >= 0,
                enabled = inside,
                onClick = { viewModel.toggleKey(clip.id) },
                label = { Text(if (here >= 0) "◆ Hapus penanda" else "◇ Tambah penanda") },
            )
            if (clip.keys.isNotEmpty()) {
                AssistChip(onClick = { viewModel.jumpKey(clip.id, forward = false) }, label = { Text("◀ ◆") })
                AssistChip(onClick = { viewModel.jumpKey(clip.id, forward = true) }, label = { Text("◆ ▶") })
                if (here >= 0) {
                    val smooth = clip.keys[here].smooth
                    FilterChip(selected = smooth, onClick = { viewModel.setKeySmooth(clip.id, !smooth) }, label = { Text("Halus") })
                }
            }
            AssistChip(onClick = { viewModel.resetClipTransform(clip.id) }, label = { Text("Reset") })
        }
        if (!inside) Text("Geser playhead ke dalam klip untuk menaruh penanda.")
        LabeledSlider("Kiri-kanan", centerX, range(centerX, -outW, outW), centerX.roundToInt().toString()) { v ->
            viewModel.setPose(clip.id) { it.copy(x = it.x + (v - centerX)) }
        }
        LabeledSlider("Atas-bawah", centerY, range(centerY, -outH, outH), centerY.roundToInt().toString()) { v ->
            viewModel.setPose(clip.id) { it.copy(y = it.y + (v - centerY)) }
        }
        val scale = pose.scale.toFloat()
        LabeledSlider("Ukuran", scale, range(scale, 0.02f, 4f), "${(scale * 100).roundToInt()}%") { v ->
            viewModel.setPose(clip.id) { it.scaled(v.toDouble(), width, height) }
        }
        val rotation = pose.rotation.toFloat()
        LabeledSlider("Putar", rotation, range(rotation, -360f, 360f), "${rotation.roundToInt()}°") { v ->
            viewModel.setPose(clip.id) { it.copy(rotation = v.toDouble()) }
        }
        val opacity = pose.opacity.toFloat()
        LabeledSlider("Opasitas", opacity, 0f..1f, "${(opacity * 100).roundToInt()}%") { v ->
            viewModel.setPose(clip.id) { it.copy(opacity = v.toDouble()) }
        }
    }
}
