package my.id.montela.app

import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.DropdownMenu
import androidx.compose.foundation.layout.Box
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
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin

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

/** Penanda animasi; [atUs] dihitung dari awal klip. [curve]: kecepatan menuju penanda berikutnya. */
data class UiKey(val atUs: Long, val pose: Pose, val curve: Curve = Curve.SMOOTH)

private fun mix(a: Double, b: Double, t: Double) = a + (b - a) * t

/** Posisi pada [offsetUs], dengan rumus yang sama seperti engine (`keyframe.rs`). */
fun UiClip.poseAt(offsetUs: Long): Pose {
    if (keys.isEmpty()) return Pose(transformPositionX, transformPositionY, transformScale, rotation, opacity)
    val next = keys.indexOfFirst { it.atUs > offsetUs }
    if (next == 0) return keys.first().pose
    if (next < 0) return keys.last().pose
    val a = keys[next - 1]
    val b = keys[next]
    val t = a.curve.apply((offsetUs - a.atUs).toDouble() / (b.atUs - a.atUs))
    return Pose(
        mix(a.pose.x, b.pose.x, t),
        mix(a.pose.y, b.pose.y, t),
        mix(a.pose.scale, b.pose.scale, t).coerceAtLeast(0.0),
        mix(a.pose.rotation, b.pose.rotation, t),
        mix(a.pose.opacity, b.pose.opacity, t).coerceIn(0.0, 1.0),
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
                .put("rotation", key.pose.rotation).put("opacity", key.pose.opacity).put("curve", key.curve.toString()),
        )
    }
}

internal fun keysFromJson(array: JSONArray?): List<UiKey> = List(array?.length() ?: 0) { i ->
    val k = array!!.getJSONObject(i)
    val pose = Pose(
        k.getDouble("x"), k.getDouble("y"), k.getDouble("scale"),
        k.getDouble("rotation"), k.getDouble("opacity"),
    )
    // Proyek lama hanya menyimpan "halus" atau tidak.
    val curve = if (k.has("curve")) Curve.parse(k.getString("curve")) else if (k.optBoolean("smooth")) Curve.SMOOTH else Curve.LINEAR
    UiKey(k.getLong("at"), pose, curve)
}

/** Field JSON `transform` Rust: satu kurva per properti dari penanda yang sama. */
internal fun transformToJson(clip: UiClip): JSONObject {
    val source = clip.keys.ifEmpty { listOf(UiKey(0L, clip.poseAt(0L), Curve.LINEAR)) }
    // Kurva yang tidak dikenal engine dipecah jadi penanda lurus yang rapat.
    val keys = source.flatMapIndexed { index, key ->
        val next = source.getOrNull(index + 1)
        if (next == null || (key.curve.type.easing != null && !key.curve.reversed) || key.pose == next.pose) {
            listOf(key)
        } else {
            curveTimes(key.atUs, next.atUs, key.curve).dropLast(1).map { UiKey(it, clip.poseAt(it), Curve.LINEAR) }
        }
    }
    fun curve(value: (Pose) -> Double): JSONObject {
        val frames = JSONArray()
        for (key in keys) {
            val easing = key.curve.type.easing.takeUnless { key.curve.reversed } ?: "Linear"
            frames.put(JSONObject().put("at", key.atUs).put("value", value(key.pose)).put("easing", easing))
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

/** Kurva untuk penanda gerak/opacity. */
@Composable
private fun PoseCurveChip(viewModel: EditorViewModel, clip: UiClip, atUs: Long) {
    CurveChip(
        times = clip.keys.map { it.atUs },
        atUs = atUs,
        curveAt = { at -> clip.keys.find { it.atUs == at }?.curve ?: Curve.SMOOTH },
        onChange = { at, curve -> viewModel.setKeyCurve(clip.id, at, curve) },
    )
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
                PoseCurveChip(viewModel, clip, local)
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
    }
}

/**
 * [loop]: berulang selama klip tampil, durasinya jadi satu putaran.
 * [anchors]: titik (0..1) yang jadi penanda saat animasi masuk/keluar dipecah.
 */
enum class AnimType(
    val label: String,
    val loop: Boolean = false,
    val defaultUs: Long = 500_000L,
    val anchors: List<Double> = listOf(0.0, 0.25, 0.5, 1.0),
) {
    FADE("Pudar"),
    LEFT("Geser kiri"),
    RIGHT("Geser kanan"),
    TOP("Geser atas"),
    BOTTOM("Geser bawah"),
    ZOOM_IN("Zoom besar"),
    ZOOM_OUT("Zoom kecil"),
    SPIN("Putar"),
    BOUNCE("Pantul"),
    POP("Pop", defaultUs = 800_000L, anchors = listOf(0.0, 0.15, 0.3, 0.45, 0.6, 1.0)),
    DROP("Jatuh pantul", defaultUs = 1_000_000L, anchors = listOf(0.0, 0.364, 0.545, 0.727, 0.818, 0.909, 1.0)),
    SLIDE("Geser halus"),
    PULSE("Denyut", loop = true, defaultUs = 1_000_000L),
    SHAKE("Goyang", loop = true, defaultUs = 300_000L),
    FLOAT("Melayang", loop = true, defaultUs = 2_000_000L),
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

internal fun bounceOut(p: Double): Double {
    val n = 7.5625
    return when {
        p < 1 / 2.75 -> n * p * p
        p < 2 / 2.75 -> (p - 1.5 / 2.75).let { n * it * it + 0.75 }
        p < 2.5 / 2.75 -> (p - 2.25 / 2.75).let { n * it * it + 0.9375 }
        else -> (p - 2.625 / 2.75).let { n * it * it + 0.984375 }
    }
}

/** Pose pada [atUs] dari animasi berulang dengan satu putaran [periodUs]. */
private fun Pose.looped(type: AnimType, atUs: Long, periodUs: Long, width: Double, height: Double, outH: Double): Pose {
    val wave = sin(2 * PI * atUs / periodUs)
    return when (type) {
        AnimType.PULSE -> scaled(scale * (1 + 0.08 * wave), width, height)
        AnimType.SHAKE -> copy(rotation = rotation + 5 * wave)
        AnimType.FLOAT -> copy(y = y + 0.02 * outH * wave)
        else -> this
    }
}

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
        AnimType.POP -> {
            val elastic = if (p <= 0.0) 0.0 else 2.0.pow(-10 * p) * sin((p * 10 - 0.75) * 2 * PI / 3) + 1
            sized(elastic).copy(opacity = opacity * (p * 4).coerceIn(0.0, 1.0))
        }
        AnimType.DROP -> copy(y = y - (1 - bounceOut(p)) * outH * 0.6, opacity = opacity * (p * 4).coerceIn(0.0, 1.0))
        AnimType.SLIDE -> copy(x = x - rest * outW * 0.15, opacity = opacity * p)
        AnimType.PULSE, AnimType.SHAKE, AnimType.FLOAT -> this
        AnimType.BOUNCE -> {
            val t = p - 1
            sized(1 + 2.70158 * t * t * t + 1.70158 * t * t).copy(opacity = opacity * (p * 3).coerceIn(0.0, 1.0))
        }
    }
}

/**
 * Klip dengan animasi dilebur jadi penanda. Animasinya menumpang di atas posisi
 * (dan penanda buatan pengguna) yang sudah ada. [editable]: penanda sedikit dan
 * halus supaya enak diatur ulang; kalau tidak, dicuplik rapat seperti aslinya.
 */
fun UiClip.baked(
    width: Double,
    height: Double,
    outW: Double,
    outH: Double,
    editable: Boolean = false,
): UiClip {
    val enter = animIn?.let { it.type to animLength(it) }
    val exit = animOut?.let { it.type to animLength(it) }
    val loop = animLoop
    if (enter == null && exit == null && loop == null) return this
    val times = sortedSetOf<Long>()
    fun sample(from: Long, to: Long) {
        var t = from
        while (t < to) {
            times.add(t)
            t += ANIM_STEP_US
        }
        times.add(to)
    }
    if (editable) {
        times.add(0L)
        times.add(durationUs)
        enter?.let { (type, length) -> type.anchors.forEach { times.add((it * length).toLong()) } }
        exit?.let { (type, length) -> type.anchors.forEach { times.add(durationUs - (it * length).toLong()) } }
        loop?.let {
            // Penanda di tiap puncak gelombang.
            var t = it.durationUs / 4
            while (t < durationUs) {
                times.add(t)
                t += maxOf(it.durationUs / 2, ANIM_STEP_US)
            }
        }
    } else {
        if (loop != null) sample(0L, durationUs)
        enter?.let { sample(0L, it.second) }
        exit?.let { sample(durationUs - it.second, durationUs) }
        // Penanda halus dicuplik rapat supaya lengkung geraknya tidak berubah.
        keys.zipWithNext().forEach { (a, b) ->
            if (a.curve != Curve.LINEAR && a.pose != b.pose) times.addAll(curveTimes(a.atUs, b.atUs, a.curve))
        }
    }
    keys.forEach { times.add(it.atUs) }
    val result = times.map { t ->
        var pose = poseAt(t)
        loop?.let { pose = pose.looped(it.type, t, it.durationUs, width, height, outH) }
        enter?.let { (type, length) ->
            if (t < length) pose = pose.animated(type, t.coerceAtLeast(0L).toDouble() / length, width, height, outW, outH)
        }
        exit?.let { (type, length) ->
            val left = durationUs - t
            if (left < length) pose = pose.animated(type, left.coerceAtLeast(0L).toDouble() / length, width, height, outW, outH)
        }
        val own = keys.find { it.atUs == t }?.curve
        UiKey(t, pose, if (editable) own ?: Curve.SMOOTH else Curve.LINEAR)
    }
    return copy(keys = result, animIn = null, animOut = null, animLoop = null)
}

/** Animasi per huruf; [engine] = nama `RevealKind` di Rust. */
enum class TextAnimType(val label: String, val engine: String, val defaultUs: Long, val loop: Boolean = false) {
    TYPEWRITER("Mesin ketik", "Typewriter", 1_500_000L),
    RISE("Huruf naik", "Rise", 1_200_000L),
    WAVE("Gelombang", "Wave", 1_000_000L, loop = true),
    WORDS("Kata per kata", "Words", 1_500_000L),
}

data class ProgressKey(val atUs: Long, val value: Float, val curve: Curve = Curve.LINEAR)

/**
 * [durationUs]: lama sampai teks tampil penuh, atau satu gelombang.
 * [keys]: penanda Progres buatan pengguna; kosong = naik rata 0..1 otomatis.
 */
data class UiTextAnim(
    val type: TextAnimType,
    val durationUs: Long = type.defaultUs,
    val keys: List<ProgressKey> = emptyList(),
) {
    fun effectiveKeys(clipUs: Long): List<ProgressKey> = keys.ifEmpty {
        listOf(ProgressKey(0L, 0f), ProgressKey(minOf(durationUs, clipUs).coerceAtLeast(1L), 1f))
    }

    fun progressAt(atUs: Long, clipUs: Long): Float {
        val list = effectiveKeys(clipUs)
        val next = list.indexOfFirst { it.atUs > atUs }
        if (next == 0) return list.first().value
        if (next < 0) return list.last().value
        val a = list[next - 1]
        val b = list[next]
        val t = a.curve.apply((atUs - a.atUs).toDouble() / (b.atUs - a.atUs))
        return (a.value + (b.value - a.value) * t.toFloat()).coerceIn(0f, 1f)
    }

    fun withKey(atUs: Long, value: Float, clipUs: Long): UiTextAnim {
        val list = effectiveKeys(clipUs)
        val curve = list.lastOrNull { it.atUs <= atUs + KEY_SNAP_US }?.curve ?: Curve.LINEAR
        val others = list.filter { abs(it.atUs - atUs) > KEY_SNAP_US }
        return copy(keys = (others + ProgressKey(atUs, value, curve)).sortedBy { it.atUs })
    }

    /** Untuk bagian kanan klip yang dipotong di [offsetUs]. */
    fun shifted(offsetUs: Long, clipUs: Long): UiTextAnim? {
        if (type.loop) return this
        if (keys.isEmpty()) return null
        val start = ProgressKey(0L, progressAt(offsetUs, clipUs), keys.lastOrNull { it.atUs <= offsetUs }?.curve ?: Curve.LINEAR)
        return copy(keys = listOf(start) + keys.filter { it.atUs > offsetUs }.map { it.copy(atUs = it.atUs - offsetUs) })
    }
}

/** Disimpan di proyek supaya bisa diedit lagi. */
internal fun textAnimToJson(anim: UiTextAnim): JSONObject = JSONObject()
    .put("type", anim.type.name)
    .put("duration", anim.durationUs)
    .put("keys", progressKeysToJson(anim.keys))

internal fun textAnimFromJson(json: JSONObject?): UiTextAnim? {
    if (json == null) return null
    val type = TextAnimType.entries.find { it.name == json.optString("type") } ?: return null
    val keys = progressKeysFromJson(json.optJSONArray("keys"))
    return UiTextAnim(type, json.optLong("duration", type.defaultUs), keys)
}

/** Bentuk yang dibaca engine (`TextReveal`). */
internal fun revealToJson(anim: UiTextAnim, clipUs: Long): JSONObject {
    val frames = progressFrames(anim.effectiveKeys(clipUs))
    return JSONObject().put("kind", anim.type.engine)
        .put("progress", JSONObject().put("keyframes", frames))
        .put("period", anim.durationUs)
}

@Composable
private fun TextAnimPanel(viewModel: EditorViewModel, clip: UiClip) {
    val anim = clip.textAnim
    Row(
        modifier = Modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        FilterChip(selected = anim == null, onClick = { viewModel.setTextAnim(clip.id, null) }, label = { Text("Tanpa") })
        for (type in TextAnimType.entries) {
            FilterChip(
                selected = anim?.type == type,
                onClick = {
                    val next = if (anim?.type == type) anim else UiTextAnim(type, keys = emptyList())
                    viewModel.setTextAnim(clip.id, next)
                },
                label = { Text(type.label) },
            )
        }
    }
    if (anim == null) return
    val seconds = anim.durationUs / 1_000_000f
    if (anim.type.loop) {
        LabeledSlider("Tiap", seconds, 0.3f..4f, "%.1f dtk".format(seconds)) { v ->
            viewModel.setTextAnimValue(clip.id, anim.copy(durationUs = (v * 1_000_000L).toLong()))
        }
        return
    }
    if (anim.keys.isEmpty()) {
        LabeledSlider("Durasi", seconds, 0.3f..5f, "%.1f dtk".format(seconds)) { v ->
            viewModel.setTextAnimValue(clip.id, anim.copy(durationUs = (v * 1_000_000L).toLong()))
        }
    }
    val offset = viewModel.playheadUs - clip.startAtUs
    val local = offset.coerceIn(0L, clip.durationUs)
    val progress = anim.progressAt(local, clip.durationUs)
    // Menggeser slider menaruh penanda di posisi playhead.
    LabeledSlider("Progres", progress, 0f..1f, "${(progress * 100).roundToInt()}%") { v ->
        if (offset in 0L..clip.durationUs) {
            viewModel.setTextAnimValue(clip.id, anim.withKey(local, v, clip.durationUs))
        }
    }
    if (anim.keys.isEmpty()) {
        Text("Geser Progres untuk menaruh penanda di playhead.")
    } else {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("◆ ${anim.keys.size} penanda")
            CurveChip(
                times = anim.keys.map { it.atUs },
                atUs = local,
                curveAt = { at -> anim.keys.find { it.atUs == at }?.curve ?: Curve.LINEAR },
                onChange = { at, curve -> viewModel.setTextAnimValue(clip.id, anim.copy(keys = anim.keys.withCurve(at, curve))) },
            )
            AssistChip(
                onClick = { viewModel.setTextAnimValue(clip.id, anim.copy(keys = emptyList())) },
                label = { Text("Hapus penanda") },
            )
        }
    }
}

/** Panel animasi sekali ketuk. */
@Composable
fun AnimPanel(viewModel: EditorViewModel, clip: UiClip) {
    // 0 = masuk, 1 = keluar, 2 = berulang, 3 = per huruf (khusus teks).
    var tab by remember { mutableIntStateOf(0) }
    val current = when (tab) {
        0 -> clip.animIn
        1 -> clip.animOut
        else -> clip.animLoop
    }
    Column(
        modifier = Modifier.fillMaxWidth().heightIn(max = 230.dp).verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val tabs = listOf("Masuk", "Keluar", "Berulang") + if (clip.text != null) listOf("Huruf") else emptyList()
            tabs.forEachIndexed { index, label ->
                FilterChip(selected = tab == index, onClick = { tab = index }, label = { Text(label) })
            }
        }
        if (tab == 3 && clip.text != null) {
            TextAnimPanel(viewModel, clip)
            return@Column
        }
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilterChip(
                selected = current == null,
                onClick = { viewModel.setAnim(clip.id, tab, null) },
                label = { Text("Tanpa") },
            )
            for (type in AnimType.entries.filter { it.loop == (tab == 2) }) {
                FilterChip(
                    selected = current?.type == type,
                    onClick = {
                        // Ganti jenis memakai durasi bawaannya.
                        val duration = if (current?.type == type) current.durationUs else type.defaultUs
                        viewModel.setAnim(clip.id, tab, UiAnim(type, duration))
                    },
                    label = { Text(type.label) },
                )
            }
        }
        if (current != null) {
            val seconds = current.durationUs / 1_000_000f
            val range = if (tab == 2) 0.2f..4f else 0.1f..2f
            LabeledSlider(if (tab == 2) "Tiap" else "Durasi", seconds, range, "%.1f dtk".format(seconds)) { v ->
                viewModel.setAnimDuration(clip.id, tab, (v * 1_000_000L).toLong())
            }
        }
        if (clip.animIn != null || clip.animOut != null || clip.animLoop != null) {
            AssistChip(onClick = { viewModel.bakeAnim(clip.id) }, label = { Text("Jadikan penanda") })
        }
    }
}

/** Grup mode campur: judul lalu (nama di engine, label). */
private val BLEND_GROUPS = listOf(
    "Darken" to listOf(
        "Multiply" to "Multiply", "Darken" to "Darken", "DarkerColor" to "Darker Color",
        "ColorBurn" to "Color Burn", "LinearBurn" to "Linear Burn",
    ),
    "Lighten" to listOf(
        "Screen" to "Screen", "Lighten" to "Lighten", "LighterColor" to "Lighter Color",
        "ColorDodge" to "Color Dodge", "Add" to "Linear Dodge",
    ),
    "Contrast" to listOf(
        "Overlay" to "Overlay", "SoftLight" to "Soft Light", "HardLight" to "Hard Light",
        "SoftOverlay" to "Soft Overlay", "VividLight" to "Vivid Light", "LinearLight" to "Linear Light",
        "PinLight" to "Pin Light",
    ),
    "Difference" to listOf(
        "Difference" to "Difference", "Exclusion" to "Exclusion", "Subtract" to "Subtract", "Divide" to "Divide",
    ),
    "Color" to listOf("Hue" to "Hue", "Saturation" to "Saturation", "Color" to "Color", "Luminosity" to "Luminance"),
    "Mask" to listOf("Mask" to "Mask", "Exclude" to "Exclude"),
)

/** Opacity (bisa ditandai keyframe) dan mode campur. */
@Composable
fun BlendPanel(viewModel: EditorViewModel, clip: UiClip) {
    val offset = viewModel.playheadUs - clip.startAtUs
    val inside = offset in 0L..clip.durationUs
    val local = offset.coerceIn(0L, clip.durationUs)
    val opacity = clip.poseAt(local).opacity.toFloat()
    val here = clip.keyIndexAt(local)
    var open by remember { mutableStateOf<String?>(null) }

    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp)) {
        LabeledSlider("Opacity", opacity, 0f..1f, "${(opacity * 100).roundToInt()}%") { v ->
            viewModel.setPose(clip.id) { it.copy(opacity = v.toDouble()) }
        }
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
                PoseCurveChip(viewModel, clip, local)
            }
        }
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            fun select(mode: String) {
                viewModel.updateSelected { it.copy(blend = mode) }
                open = null
            }
            FilterChip(selected = clip.blend == "Normal", onClick = { select("Normal") }, label = { Text("Normal") })
            for ((group, modes) in BLEND_GROUPS) {
                val active = modes.find { it.first == clip.blend }
                Box {
                    FilterChip(
                        selected = active != null,
                        onClick = { open = group },
                        // Grup yang aktif menampilkan nama modenya.
                        label = { Text("${active?.second ?: group} ▾") },
                    )
                    DropdownMenu(expanded = open == group, onDismissRequest = { open = null }) {
                        for ((value, label) in modes) {
                            DropdownMenuItem(
                                text = { Text(if (value == clip.blend) "✓ $label" else label) },
                                onClick = { select(value) },
                            )
                        }
                    }
                }
            }
        }
    }
}
