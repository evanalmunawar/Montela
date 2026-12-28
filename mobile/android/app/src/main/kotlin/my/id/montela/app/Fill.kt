package my.id.montela.app

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AssistChip
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.roundToInt

private const val MAX_STOPS = 5

/** Warna ARGB yang tiap channelnya bisa ditandai keyframe (0..255). */
data class UiColor(val r: UiParam, val g: UiParam, val b: UiParam, val a: UiParam) {
    fun at(atUs: Long): Int {
        fun channel(p: UiParam) = p.at(atUs).roundToInt().coerceIn(0, 255)
        return (channel(a) shl 24) or (channel(r) shl 16) or (channel(g) shl 8) or channel(b)
    }

    fun set(atUs: Long, argb: Int) = UiColor(
        r.set(atUs, ((argb shr 16) and 255).toFloat()),
        g.set(atUs, ((argb shr 8) and 255).toFloat()),
        b.set(atUs, (argb and 255).toFloat()),
        a.set(atUs, ((argb ushr 24) and 255).toFloat()),
    )

    fun map(change: (UiParam) -> UiParam) = UiColor(change(r), change(g), change(b), change(a))

    val params get() = listOf(r, g, b, a)

    companion object {
        fun of(argb: Int) = UiColor(
            UiParam(((argb shr 16) and 255).toFloat()),
            UiParam(((argb shr 8) and 255).toFloat()),
            UiParam((argb and 255).toFloat()),
            UiParam(((argb ushr 24) and 255).toFloat()),
        )
    }
}

data class UiStop(val pos: UiParam, val color: UiColor)

/** Foto/video pengisi; [x]/[y] 0..1 = bagian berlebih yang ditampilkan (0.5 = tengah). */
data class UiFillMedia(
    val sourceId: String,
    val startUs: Long = 0L,
    val zoom: UiParam = UiParam(1f),
    val x: UiParam = UiParam(0.5f),
    val y: UiParam = UiParam(0.5f),
) {
    val params get() = listOf(zoom, x, y)

    fun map(change: (UiParam) -> UiParam) = copy(zoom = change(zoom), x = change(x), y = change(y))
}

/** [kind]: "None" / "Solid" / "Linear" / "Radial" / "Sweep" / "Media" (`FillKind` Rust). */
data class UiFill(
    val kind: String,
    val stops: List<UiStop>,
    /** Derajat. */
    val angle: UiParam = UiParam(0f),
    val opacity: UiParam = UiParam(1f),
    val media: UiFillMedia? = null,
) {
    private val params
        get() = stops.flatMap { listOf(it.pos) + it.color.params } + angle + opacity + media?.params.orEmpty()

    val keyTimes get() = params.flatMap { p -> p.keys.map { it.atUs } }.distinct().sorted()

    fun mapParams(change: (UiParam) -> UiParam) = UiFill(
        kind,
        stops.map { UiStop(change(it.pos), it.color.map(change)) },
        change(angle),
        change(opacity),
        media?.map(change),
    )

    /** Untuk bagian kanan klip yang dipotong: video pengisi ikut lanjut. */
    fun shifted(offsetUs: Long): UiFill {
        val moved = mapParams { it.shifted(offsetUs) }
        return moved.copy(media = moved.media?.let { it.copy(startUs = it.startUs + offsetUs) })
    }

    fun curveAt(atUs: Long): Curve =
        params.firstNotNullOfOrNull { p -> p.keys.find { it.atUs == atUs }?.curve } ?: Curve.LINEAR

    companion object {
        fun of(kind: String, color: Int, opacity: Float = 1f) = UiFill(
            kind,
            listOf(
                UiStop(UiParam(0f), UiColor.of(color)),
                UiStop(UiParam(1f), UiColor.of(0xFF2DD4BF.toInt())),
            ),
            opacity = UiParam(opacity),
        )
    }
}

/** Bentuk yang dibaca engine (`Fill`). */
internal fun fillToEngine(fill: UiFill): JSONObject {
    fun curve(p: UiParam) =
        JSONObject().put("keyframes", progressFrames(p.keys.ifEmpty { listOf(ProgressKey(0L, p.value)) }))
    val stops = JSONArray()
    fill.stops.forEach {
        stops.put(
            JSONObject().put("pos", curve(it.pos)).put("r", curve(it.color.r)).put("g", curve(it.color.g))
                .put("b", curve(it.color.b)).put("a", curve(it.color.a)),
        )
    }
    val json = JSONObject().put("kind", fill.kind).put("stops", stops).put("angle", curve(fill.angle)).put("opacity", curve(fill.opacity))
    fill.media?.let {
        json.put(
            "media",
            JSONObject().put("source_id", it.sourceId).put("start_at", it.startUs)
                .put("zoom", curve(it.zoom)).put("x", curve(it.x)).put("y", curve(it.y)),
        )
    }
    return json
}

/** Disimpan di proyek supaya bisa diedit lagi. */
internal fun fillToJson(fill: UiFill): JSONObject {
    fun param(p: UiParam) = JSONObject().put("value", p.value.toDouble()).put("keys", progressKeysToJson(p.keys))
    val stops = JSONArray()
    fill.stops.forEach {
        stops.put(
            JSONObject().put("pos", param(it.pos)).put("r", param(it.color.r)).put("g", param(it.color.g))
                .put("b", param(it.color.b)).put("a", param(it.color.a)),
        )
    }
    val json = JSONObject().put("kind", fill.kind).put("stops", stops).put("angle", param(fill.angle)).put("opacity", param(fill.opacity))
    fill.media?.let {
        json.put(
            "media",
            JSONObject().put("sourceId", it.sourceId).put("startUs", it.startUs)
                .put("zoom", param(it.zoom)).put("x", param(it.x)).put("y", param(it.y)),
        )
    }
    return json
}

internal fun fillFromJson(json: JSONObject?): UiFill? {
    if (json == null) return null
    fun param(o: JSONObject) = UiParam(o.getDouble("value").toFloat(), progressKeysFromJson(o.getJSONArray("keys")))
    val array = json.getJSONArray("stops")
    val stops = List(array.length()) { i ->
        val s = array.getJSONObject(i)
        fun channel(name: String) = param(s.getJSONObject(name))
        UiStop(channel("pos"), UiColor(channel("r"), channel("g"), channel("b"), channel("a")))
    }
    val media = json.optJSONObject("media")?.let {
        UiFillMedia(
            it.getString("sourceId"),
            it.getLong("startUs"),
            param(it.getJSONObject("zoom")),
            param(it.getJSONObject("x")),
            param(it.getJSONObject("y")),
        )
    }
    return UiFill(json.getString("kind"), stops, param(json.getJSONObject("angle")), param(json.getJSONObject("opacity")), media)
}

private val PALETTE = listOf(
    0xFFFF4D4D, 0xFFFF8A34, 0xFFFFD23F, 0xFF3DDC5A, 0xFF2DD4BF, 0xFF3B82F6, 0xFF8B5CF6,
    0xFFFFFFFF, 0xFFC4C4C4, 0xFF8A8A8A, 0xFF454545, 0xFF000000, 0xFFFF4FA3, 0xFF9BC89B,
).map { it.toInt() }

/** Palet, penggeser HSV, kode HEX, dan pipet. */
@Composable
private fun ColorEditor(color: Int, onPipette: () -> Unit, onChange: (Int) -> Unit) {
    for (row in PALETTE.chunked(7)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(vertical = 3.dp)) {
            for (swatch in row) {
                Box(
                    Modifier.size(32.dp)
                        .background(Color(swatch), RoundedCornerShape(6.dp))
                        .border(
                            if (swatch == color) 3.dp else 1.dp,
                            if (swatch == color) MaterialTheme.colorScheme.primary else Color.Gray,
                            RoundedCornerShape(6.dp),
                        )
                        .clickable { onChange(swatch) },
                )
            }
        }
    }
    val hsv = FloatArray(3).also { android.graphics.Color.colorToHSV(color, it) }
    fun hsvColor(h: Float, s: Float, v: Float) =
        android.graphics.Color.HSVToColor((color ushr 24) and 255, floatArrayOf(h, s, v))
    val hex = "%06X".format(color and 0xFFFFFF)
    var typed by remember(hex) { mutableStateOf(hex) }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.size(36.dp).background(Color(color), RoundedCornerShape(6.dp)))
        OutlinedTextField(
            value = typed,
            onValueChange = { input ->
                typed = input.removePrefix("#").take(6).uppercase()
                val rgb = typed.toIntOrNull(16)
                if (typed.length == 6 && rgb != null) onChange((color and 0xFF000000.toInt()) or rgb)
            },
            prefix = { Text("#") },
            singleLine = true,
            modifier = Modifier.width(140.dp),
        )
        AssistChip(onClick = onPipette, label = { Text("Pipet") })
    }
    LabeledSlider("Warna", hsv[0], 0f..359f, "${hsv[0].roundToInt()}°") {
        // Abu-abu tidak punya corak: pekatkan supaya perubahannya kelihatan.
        onChange(hsvColor(it, if (hsv[1] == 0f) 1f else hsv[1], if (hsv[2] == 0f) 1f else hsv[2]))
    }
    LabeledSlider("Pekat", hsv[1], 0f..1f, "${(hsv[1] * 100).roundToInt()}%") { onChange(hsvColor(hsv[0], it, hsv[2])) }
    LabeledSlider("Terang", hsv[2], 0f..1f, "${(hsv[2] * 100).roundToInt()}%") { onChange(hsvColor(hsv[0], hsv[1], it)) }
}

/** Batang gradasi: ketuk titik untuk memilih, tarik untuk menggeser. */
@Composable
private fun GradientBar(stops: List<Pair<Float, Int>>, selected: Int, onSelect: (Int) -> Unit, onMove: (Int, Float) -> Unit) {
    val latest by rememberUpdatedState(stops)
    val select by rememberUpdatedState(onSelect)
    val move by rememberUpdatedState(onMove)
    val accent = MaterialTheme.colorScheme.primary
    Canvas(
        Modifier.fillMaxWidth().height(44.dp).padding(horizontal = 12.dp).pointerInput(Unit) {
            awaitEachGesture {
                val down = awaitFirstDown()
                val index = latest.indices.minByOrNull { abs(latest[it].first * size.width - down.position.x) } ?: return@awaitEachGesture
                down.consume()
                select(index)
                drag(down.id) { change ->
                    change.consume()
                    move(index, (change.position.x / size.width).coerceIn(0f, 1f))
                }
            }
        },
    ) {
        val sorted = stops.sortedBy { it.first }.map { it.first to Color(it.second) }
        drawRoundRect(
            Brush.horizontalGradient(*sorted.toTypedArray()),
            topLeft = Offset(0f, size.height * 0.25f),
            size = Size(size.width, size.height * 0.5f),
            cornerRadius = CornerRadius(8f),
        )
        stops.forEachIndexed { i, (pos, color) ->
            val width = size.height * 0.5f
            val corner = Offset(pos * size.width - width / 2, size.height * 0.1f)
            val box = Size(width, size.height * 0.8f)
            drawRoundRect(Color(color), corner, box, CornerRadius(8f))
            drawRoundRect(if (i == selected) accent else Color.White, corner, box, CornerRadius(8f), style = Stroke(if (i == selected) 7f else 3f))
        }
    }
}

private val GRADIENTS = listOf("Linear" to "Lurus", "Radial" to "Bulat", "Sweep" to "Putar")

/** Panel "Warna & Isi" untuk semua klip yang kelihatan. */
@Composable
fun FillPanel(viewModel: EditorViewModel, clip: UiClip) {
    // Bentuk dan teks diganti isinya; video dan gambar diberi lapisan di atasnya.
    val overlay = clip.shape == null && clip.text == null
    val original = clip.shape?.fill ?: clip.text?.color
    val fill = clip.fill ?: when {
        original != null -> UiFill.of("Solid", original)
        else -> UiFill.of("None", 0xFFFF4D4D.toInt(), if (overlay) 0.5f else 1f)
    }
    val offset = viewModel.playheadUs - clip.startAtUs
    val inside = offset in 0L..clip.durationUs
    val local = offset.coerceIn(0L, clip.durationUs)
    var selected by remember(clip.id) { mutableIntStateOf(0) }
    val index = selected.coerceIn(0, fill.stops.lastIndex)
    val gradient = GRADIENTS.any { it.first == fill.kind }
    val marked = fill.keyTimes.any { abs(it - local) <= KEY_SNAP_US }

    fun save(next: UiFill) = viewModel.updateSelected {
        // Video/gambar tanpa isi kembali seperti semula.
        it.copy(fill = next.takeUnless { f -> overlay && f.kind == "None" })
    }
    fun changeStop(i: Int, change: (UiStop) -> UiStop) =
        save(fill.copy(stops = fill.stops.mapIndexed { n, s -> if (n == i) change(s) else s }))
    fun pipette(i: Int) {
        viewModel.pipette = { picked -> changeStop(i) { it.copy(color = it.color.set(local, picked)) } }
    }
    val photoPicker = rememberMediaPickerLauncher("image/*") { viewModel.importFillMedia(it, clip.id, fill) }
    val videoPicker = rememberMediaPickerLauncher("video/*") { viewModel.importFillMedia(it, clip.id, fill) }
    val filling = fill.media
    if (filling != null && viewModel.cropping == clip.id) {
        FillCropDialog(viewModel, clip.id, filling, local, onDismiss = { viewModel.cropping = null }) { zoom, x, y ->
            save(
                fill.copy(
                    media = filling.copy(
                        zoom = filling.zoom.set(local, zoom),
                        x = filling.x.set(local, x),
                        y = filling.y.set(local, y),
                    ),
                ),
            )
            viewModel.cropping = null
        }
    }

    Column(
        modifier = Modifier.fillMaxWidth().heightIn(max = 270.dp).verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilterChip(selected = fill.kind == "None", onClick = { save(fill.copy(kind = "None")) }, label = { Text("Tanpa") })
            FilterChip(selected = fill.kind == "Solid", onClick = { save(fill.copy(kind = "Solid")) }, label = { Text("Warna") })
            FilterChip(selected = gradient, onClick = { if (!gradient) save(fill.copy(kind = "Linear")) }, label = { Text("Gradasi") })
            if (!overlay) {
                FilterChip(selected = fill.kind == "Media", onClick = { save(fill.copy(kind = "Media")) }, label = { Text("Media") })
            }
        }
        if (fill.kind == "None") return@Column
        if (overlay) Text("Lapisan warna di atas video/gambar.", style = MaterialTheme.typography.labelSmall)
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            AssistChip(
                enabled = inside,
                onClick = { save(fill.mapParams { if (marked) it.unmark(local) else it.mark(local) }) },
                label = { Text(if (marked) "◆ Hapus penanda" else "◇ Tambah penanda") },
            )
            CurveChip(
                times = fill.keyTimes,
                atUs = local,
                curveAt = { at -> fill.curveAt(at) },
                onChange = { at, curve -> save(fill.mapParams { it.withCurve(at, curve) }) },
            )
        }
        val opacity = fill.opacity.at(local)
        LabeledSlider("Transparansi", opacity, 0f..1f, "${(opacity * 100).roundToInt()}%") {
            save(fill.copy(opacity = fill.opacity.set(local, it)))
        }
        if (fill.kind == "Media") {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                AssistChip(onClick = photoPicker, label = { Text("Pilih foto") })
                AssistChip(onClick = videoPicker, label = { Text("Pilih video") })
                if (filling != null) AssistChip(onClick = { viewModel.cropping = clip.id }, label = { Text("Atur crop") })
            }
            if (filling == null) {
                Text("Pilih foto atau video untuk mengisi klip ini.", style = MaterialTheme.typography.labelSmall)
                return@Column
            }
            fun move(change: (UiFillMedia) -> UiFillMedia) = save(fill.copy(media = change(filling)))
            val zoom = filling.zoom.at(local)
            LabeledSlider("Zoom", zoom, 1f..5f, "${(zoom * 100).roundToInt()}%") { v ->
                move { it.copy(zoom = it.zoom.set(local, v)) }
            }
            val x = filling.x.at(local)
            LabeledSlider("Geser X", x, 0f..1f, "${(x * 100).roundToInt()}%") { v -> move { it.copy(x = it.x.set(local, v)) } }
            val y = filling.y.at(local)
            LabeledSlider("Geser Y", y, 0f..1f, "${(y * 100).roundToInt()}%") { v -> move { it.copy(y = it.y.set(local, v)) } }
            return@Column
        }
        if (gradient) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((value, label) in GRADIENTS) {
                    FilterChip(selected = fill.kind == value, onClick = { save(fill.copy(kind = value)) }, label = { Text(label) })
                }
            }
            GradientBar(
                stops = fill.stops.map { it.pos.at(local) to (it.color.at(local) or 0xFF000000.toInt()) },
                selected = index,
                onSelect = { selected = it },
                onMove = { i, pos -> changeStop(i) { it.copy(pos = it.pos.set(local, pos)) } },
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                AssistChip(
                    enabled = fill.stops.size < MAX_STOPS,
                    onClick = {
                        // Titik baru di tengah, warnanya mengikuti titik terpilih.
                        val added = UiStop(UiParam(0.5f), UiColor.of(fill.stops[index].color.at(local)))
                        selected = fill.stops.size
                        save(fill.copy(stops = fill.stops + added))
                    },
                    label = { Text("+ Titik") },
                )
                AssistChip(
                    enabled = fill.stops.size > 2,
                    onClick = {
                        selected = 0
                        save(fill.copy(stops = fill.stops.filterIndexed { i, _ -> i != index }))
                    },
                    label = { Text("Hapus titik") },
                )
            }
            if (fill.kind != "Radial") {
                val angle = fill.angle.at(local)
                LabeledSlider("Sudut", angle, 0f..360f, "${angle.roundToInt()}°") {
                    save(fill.copy(angle = fill.angle.set(local, it)))
                }
            }
        }
        val target = if (gradient) index else 0
        ColorEditor(fill.stops[target].color.at(local), onPipette = { pipette(target) }) { picked ->
            changeStop(target) { it.copy(color = it.color.set(local, picked)) }
        }
    }
}
