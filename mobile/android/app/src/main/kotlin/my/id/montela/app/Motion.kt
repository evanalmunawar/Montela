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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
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

enum class AnimType(val label: String) {
    FADE("Pudar"),
    LEFT("Geser kiri"),
    RIGHT("Geser kanan"),
    TOP("Geser atas"),
    BOTTOM("Geser bawah"),
    ZOOM_IN("Zoom besar"),
    ZOOM_OUT("Zoom kecil"),
    SPIN("Putar"),
    BOUNCE("Pantul"),
}

data class UiAnim(val type: AnimType, val durationUs: Long = 500_000L)

internal fun animToJson(anim: UiAnim): JSONObject = JSONObject().put("type", anim.type.name).put("duration", anim.durationUs)

internal fun animFromJson(json: JSONObject?): UiAnim? {
    val type = AnimType.entries.find { it.name == json?.optString("type") } ?: return null
    return UiAnim(type, json!!.getLong("duration"))
}

/** Masuk dan keluar masing-masing paling lama setengah klip. */
fun UiClip.animLength(anim: UiAnim): Long = anim.durationUs.coerceIn(1L, maxOf(1L, durationUs / 2))

private const val ANIM_STEP_US = 33_333L

/** [p] 0 = keadaan tersembunyi, 1 = posisi asli klip. */
private fun Pose.animated(type: AnimType, p: Double, width: Double, height: Double, outW: Double, outH: Double): Pose {
    if (p >= 1.0) return this
    val rest = (1 - p) * (1 - p) * (1 - p)
    val e = 1 - rest
    val appear = (p * 2).coerceIn(0.0, 1.0)
    fun sized(factor: Double) = scaled(scale * factor.coerceAtLeast(0.01), width, height)
    return when (type) {
        AnimType.FADE -> copy(opacity = opacity * p)
        AnimType.LEFT -> copy(x = x - rest * outW)
        AnimType.RIGHT -> copy(x = x + rest * outW)
        AnimType.TOP -> copy(y = y - rest * outH)
        AnimType.BOTTOM -> copy(y = y + rest * outH)
        AnimType.ZOOM_IN -> sized(0.3 + 0.7 * e).copy(opacity = opacity * appear)
        AnimType.ZOOM_OUT -> sized(1.7 - 0.7 * e).copy(opacity = opacity * appear)
        AnimType.SPIN -> sized(0.5 + 0.5 * e).copy(rotation = rotation - rest * 180, opacity = opacity * appear)
        AnimType.BOUNCE -> {
            val t = p - 1
            sized(1 + 2.70158 * t * t * t + 1.70158 * t * t).copy(opacity = opacity * (p * 3).coerceIn(0.0, 1.0))
        }
    }
}

/**
 * Klip dengan animasi masuk/keluar dilebur jadi penanda. Animasinya menumpang
 * di atas posisi (dan penanda buatan pengguna) yang sudah ada.
 */
fun UiClip.baked(width: Double, height: Double, outW: Double, outH: Double): UiClip {
    val enter = animIn?.let { it.type to animLength(it) }
    val exit = animOut?.let { it.type to animLength(it) }
    if (enter == null && exit == null) return this
    val times = sortedSetOf<Long>()
    fun sample(from: Long, to: Long) {
        var t = from
        while (t < to) {
            times.add(t)
            t += ANIM_STEP_US
        }
        times.add(to)
    }
    enter?.let { sample(0L, it.second) }
    exit?.let { sample(durationUs - it.second, durationUs) }
    keys.forEach { times.add(it.atUs) }
    // Penanda halus dicuplik rapat supaya lengkung geraknya tidak berubah.
    keys.zipWithNext().forEach { (a, b) -> if (a.smooth && a.pose != b.pose) sample(a.atUs, b.atUs) }
    val result = times.map { t ->
        var pose = poseAt(t)
        enter?.let { (type, length) ->
            if (t < length) pose = pose.animated(type, t.coerceAtLeast(0L).toDouble() / length, width, height, outW, outH)
        }
        exit?.let { (type, length) ->
            val left = durationUs - t
            if (left < length) pose = pose.animated(type, left.coerceAtLeast(0L).toDouble() / length, width, height, outW, outH)
        }
        UiKey(t, pose, smooth = false)
    }
    return copy(keys = result, animIn = null, animOut = null)
}

/** Panel animasi sekali ketuk. */
@Composable
fun AnimPanel(viewModel: EditorViewModel, clip: UiClip) {
    var entering by remember { mutableStateOf(true) }
    val current = if (entering) clip.animIn else clip.animOut
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(selected = entering, onClick = { entering = true }, label = { Text("Masuk") })
            FilterChip(selected = !entering, onClick = { entering = false }, label = { Text("Keluar") })
        }
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilterChip(
                selected = current == null,
                onClick = { viewModel.setAnim(clip.id, entering, null) },
                label = { Text("Tanpa") },
            )
            for (type in AnimType.entries) {
                FilterChip(
                    selected = current?.type == type,
                    onClick = {
                        viewModel.setAnim(clip.id, entering, UiAnim(type, current?.durationUs ?: 500_000L))
                    },
                    label = { Text(type.label) },
                )
            }
        }
        if (current != null) {
            val seconds = current.durationUs / 1_000_000f
            LabeledSlider("Durasi", seconds, 0.1f..2f, "%.1f dtk".format(seconds)) { v ->
                viewModel.setAnimDuration(clip.id, entering, (v * 1_000_000L).toLong())
            }
            AssistChip(onClick = { viewModel.bakeAnim(clip.id) }, label = { Text("Jadikan penanda") })
        }
    }
}

private val BLEND_MODES = listOf(
    "Normal" to "Normal", "Multiply" to "Multiply", "Screen" to "Screen", "Overlay" to "Overlay",
    "Add" to "Add", "Darken" to "Darken", "Lighten" to "Lighten", "SoftLight" to "Soft Light",
    "Difference" to "Difference",
)

@Composable
fun BlendPanel(selected: String, onSelect: (String) -> Unit) {
    Row(
        modifier = Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        for ((value, label) in BLEND_MODES) {
            FilterChip(selected = selected == value, onClick = { onSelect(value) }, label = { Text(label) })
        }
    }
}
