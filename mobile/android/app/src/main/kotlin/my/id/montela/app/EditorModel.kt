package my.id.montela.app


/**
 * Model timeline sisi Kotlin untuk editor Android -- state yang dipegang
 * [EditorViewModel] dan dirender [TimelineView].
 *
 * SENGAJA model sederhana sendiri (bukan langsung pakai kelas hasil
 * deserialize JSON Rust) -- [MontelaEngine] (mobile/rust/) hanya menerima
 * timeline sebagai STRING JSON lewat `loadProjectJson`/`projectJson()`
 * (lihat dokumentasi `lib.rs`: format `ProjectData` yang sama dengan web
 * `timelineTypes.ts`), tidak ada kelas data Kotlin yang di-generate uniffi
 * untuk `Project`/`Track`/`Clip` -- jadi sisi Kotlin butuh representasi
 * sendiri yang gampang dipakai UI (drag/resize di [TimelineView]), lalu
 * diserialize manual ke JSON itu (lihat [EditorViewModel.toProjectJson])
 * tiap kali mau di-render/export, PERSIS cara `Timeline.tsx` web memegang
 * state React-nya sendiri dan membangun `ProjectData` saat dibutuhkan.
 *
 * Field DIBATASI ke yang dibutuhkan editor paling inti (import + susun
 * clip di timeline + preview) -- fitur lanjutan (transform/keyframe/efek/
 * transisi) di `engine-core` TIDAK diekspos di sini dulu (lihat
 * `timeline.rs::Clip` untuk field lengkapnya); semua field itu punya
 * `#[serde(default)]` di sisi Rust, jadi JSON minimal dari sini tetap valid
 * di-load `loadProjectJson` tanpa field tersebut.
 */

/** Satu source media yang sudah di-import & didaftarkan ke [MontelaEngine]. */
data class ImportedMedia(
    val sourceId: String,
    val displayName: String,
    val extension: String,
    /** Durasi asli media (microseconds) -- dipakai sebagai durasi default clip baru. */
    val durationUs: Long,
    val kind: MediaKind,
    /** Salinan lokal file; dibaca FFmpeg di engine dan MediaPlayer. */
    val localPath: String? = null,
    /** Ukuran frame mentah (tanpa rotasi), sama dengan yang di-decode engine. */
    val width: Int = 0,
    val height: Int = 0,
)

enum class MediaKind { VIDEO, IMAGE, AUDIO, TEXT, SHAPE }

/** Efek gambar klip -- field JSON `effects` Rust (`effects.rs::Effects`). */
data class UiEffects(
    val brightness: Float = 0f,
    val contrast: Float = 1f,
    val saturation: Float = 1f,
    val blur: Float = 0f,
)

private fun constantValue(value: Double): org.json.JSONObject = animated(listOf(0L to value))

/** `AnimatedValue` Rust dari pasangan (waktu relatif klip, nilai) yang sudah urut. */
private fun animated(points: List<Pair<Long, Double>>): org.json.JSONObject {
    val keyframes = org.json.JSONArray()
    for ((at, value) in points) {
        keyframes.put(org.json.JSONObject().put("at", at).put("value", value).put("easing", "Linear"))
    }
    return org.json.JSONObject().put("keyframes", keyframes)
}

internal fun effectsToJson(e: UiEffects): org.json.JSONObject = org.json.JSONObject()
    .put("brightness", constantValue(e.brightness.toDouble()))
    .put("contrast", constantValue(e.contrast.toDouble()))
    .put("saturation", constantValue(e.saturation.toDouble()))
    .put("grayscale", constantValue(0.0))
    .put("blur", constantValue(e.blur.toDouble()))

internal fun effectsFromJson(json: org.json.JSONObject?): UiEffects {
    if (json == null) return UiEffects()
    fun value(key: String, default: Float) =
        json.optJSONObject(key)?.optJSONArray("keyframes")?.optJSONObject(0)
            ?.optDouble("value", default.toDouble())?.toFloat() ?: default
    return UiEffects(value("brightness", 0f), value("contrast", 1f), value("saturation", 1f), value("blur", 0f))
}

/** Volume + fade sebagai kurva `volume` engine. */
internal fun volumeToJson(clip: UiClip): org.json.JSONObject {
    val volume = clip.volume.toDouble()
    val fadeIn = clip.fadeInUs.coerceAtMost(clip.durationUs / 2)
    val fadeOut = clip.fadeOutUs.coerceAtMost(clip.durationUs / 2)
    val points = linkedMapOf<Long, Double>()
    points[0L] = if (fadeIn > 0) 0.0 else volume
    if (fadeIn > 0) points[fadeIn] = volume
    if (fadeOut > 0) {
        points[clip.durationUs - fadeOut] = volume
        points[clip.durationUs] = 0.0
    }
    return animated(points.map { it.key to it.value })
}

/** Isi & gaya klip teks -- field JSON `text` Rust (`timeline.rs::TextLayer`). */
data class UiText(
    val content: String,
    /** Tinggi huruf dalam pixel output. */
    val size: Float,
    /** Warna ARGB. */
    val color: Int = 0xFFFFFFFF.toInt(),
    val bold: Boolean = true,
    /** Nama keluarga font yang terdaftar di engine; null = bawaan. */
    val font: String? = null,
    /** "Left" / "Center" / "Right" (`TextAlign` Rust). */
    val align: String = "Center",
    /** Jarak antar huruf, garis tepi, dan bayangan: fraksi dari [size]. */
    val spacing: Float = 0f,
    val outlineColor: Int? = null,
    val outlineWidth: Float = 0.06f,
    val shadowColor: Int? = null,
    val shadowDistance: Float = 0.06f,
    val shadowBlur: Float = 0.04f,
    val background: Int? = null,
)

internal fun textToJson(text: UiText): org.json.JSONObject {
    val nothing = org.json.JSONObject.NULL
    val shadow = text.shadowColor?.let {
        org.json.JSONObject()
            .put("color", colorToJson(it))
            .put("dx", text.shadowDistance.toDouble())
            .put("dy", text.shadowDistance.toDouble())
            .put("blur", text.shadowBlur.toDouble())
    }
    return org.json.JSONObject()
        .put("content", text.content)
        .put("font_size", text.size.toDouble())
        .put("color", colorToJson(text.color))
        .put("align", text.align)
        .put("bold", text.bold)
        .put("italic", false)
        .put("font", text.font ?: nothing)
        .put("letter_spacing", text.spacing.toDouble())
        .put("outline", text.outlineColor?.let { strokeToJson(it, text.outlineWidth) } ?: nothing)
        .put("shadow", shadow ?: nothing)
        .put("background", text.background?.let { colorToJson(it) } ?: nothing)
        .put("block", true)
}

internal fun textFromJson(json: org.json.JSONObject?): UiText? {
    if (json == null) return null
    val outline = json.optJSONObject("outline")
    val shadow = json.optJSONObject("shadow")
    val plain = UiText("", 0f)
    return UiText(
        content = json.getString("content"),
        size = json.getDouble("font_size").toFloat(),
        color = colorFromJson(json.getJSONArray("color")) ?: plain.color,
        bold = json.optBoolean("bold"),
        font = if (json.isNull("font")) null else json.getString("font"),
        align = json.optString("align", "Center"),
        spacing = json.optDouble("letter_spacing", 0.0).toFloat(),
        outlineColor = colorFromJson(outline?.optJSONArray("color")),
        outlineWidth = outline?.optDouble("width")?.toFloat() ?: plain.outlineWidth,
        shadowColor = colorFromJson(shadow?.optJSONArray("color")),
        shadowDistance = shadow?.optDouble("dx")?.toFloat() ?: plain.shadowDistance,
        shadowBlur = shadow?.optDouble("blur")?.toFloat() ?: plain.shadowBlur,
        background = colorFromJson(json.optJSONArray("background")),
    )
}

/** Putar, balik, potong tepi -- field JSON `framing` Rust (`timeline.rs::Framing`). */
data class UiFraming(
    /** Putaran searah jarum jam dalam kelipatan 90°. */
    val turns: Int = 0,
    val flipHorizontal: Boolean = false,
    val flipVertical: Boolean = false,
    /** Fraksi yang dibuang dari tiap tepi gambar yang terlihat. */
    val left: Float = 0f,
    val top: Float = 0f,
    val right: Float = 0f,
    val bottom: Float = 0f,
) {
    /** Ukuran frame [width] x [height] sesudah diputar dan dipotong. */
    fun sizeOf(width: Int, height: Int): Pair<Double, Double> {
        val (w, h) = if (turns % 2 != 0) height to width else width to height
        return w * (1.0 - left - right) to h * (1.0 - top - bottom)
    }
}

internal fun framingToJson(f: UiFraming): org.json.JSONObject = org.json.JSONObject()
    .put("quarter_turns", f.turns)
    .put("flip_horizontal", f.flipHorizontal)
    .put("flip_vertical", f.flipVertical)
    .put("crop_left", f.left.toDouble())
    .put("crop_top", f.top.toDouble())
    .put("crop_right", f.right.toDouble())
    .put("crop_bottom", f.bottom.toDouble())

internal fun framingFromJson(json: org.json.JSONObject?): UiFraming {
    if (json == null) return UiFraming()
    fun crop(key: String) = json.optDouble(key, 0.0).toFloat()
    return UiFraming(
        turns = json.optInt("quarter_turns"),
        flipHorizontal = json.optBoolean("flip_horizontal"),
        flipVertical = json.optBoolean("flip_vertical"),
        left = crop("crop_left"),
        top = crop("crop_top"),
        right = crop("crop_right"),
        bottom = crop("crop_bottom"),
    )
}

internal fun speedToJson(speed: Float): org.json.JSONObject = constantValue(speed.toDouble())

internal fun speedFromJson(json: org.json.JSONObject?): Float =
    json?.optJSONArray("keyframes")?.optJSONObject(0)?.optDouble("value", 1.0)?.toFloat() ?: 1f

/** Satu clip di timeline UI -- posisi & panjangnya di track, bukan state media. */
data class UiClip(
    val id: String,
    val sourceId: String,
    val startAtUs: Long,
    val durationUs: Long,
    val sourceInUs: Long = 0L,
    /** Transisi di awal clip -- field JSON `transition_in` Rust (lihat
     * `transition.rs::TransitionIn`), null berarti potongan langsung (cut)
     * tanpa transisi, serde default di sisi Rust. */
    val transitionIn: TransitionInKind? = null,
    /** Transisi di akhir clip -- field JSON `transition_out` Rust. */
    val transitionOut: TransitionOutKind? = null,
    /**
     * Transform visual dasar clip ini -- mirror SEBAGIAN `timeline.rs::Transform`
     * (hanya `position_x`/`position_y`/`scale`, BUKAN opacity/rotation/anchor
     * custom/keyframe animasi -- lihat dokumentasi [transformToJson]). Nilai
     * default (0, 0, 1.0) identik dengan `Transform::identity()` Rust, jadi
     * clip yang belum pernah di-transform aman dikirim TANPA field `transform`
     * sama sekali (serde default di sisi Rust, lihat `Clip::transform`).
     */
    val transformPositionX: Double = 0.0,
    val transformPositionY: Double = 0.0,
    val transformScale: Double = 1.0,
    /** Diisi untuk klip teks saja. */
    val text: UiText? = null,
    /** 0..1. */
    val volume: Float = 1f,
    val fadeInUs: Long = 0L,
    val fadeOutUs: Long = 0L,
    val effects: UiEffects = UiEffects(),
    /** Kecepatan putar 0.25..4; [durationUs] sudah panjang di timeline. */
    val speed: Float = 1f,
    val framing: UiFraming = UiFraming(),
    /** Diisi untuk klip bentuk saja. */
    val shape: UiShape? = null,
) {
    /** Panjang bagian file asli yang terpakai oleh [timelineUs] di timeline. */
    fun toSourceUs(timelineUs: Long): Long = (timelineUs * speed.toDouble()).toLong()

    val hasCustomVolume: Boolean
        get() = volume != 1f || fadeInUs > 0L || fadeOutUs > 0L

    /** Volume yang terdengar pada posisi [offsetUs] dari awal klip. */
    fun gainAt(offsetUs: Long): Float {
        val fadeIn = fadeInUs.coerceAtMost(durationUs / 2)
        val fadeOut = fadeOutUs.coerceAtMost(durationUs / 2)
        var gain = volume
        if (fadeIn > 0 && offsetUs < fadeIn) gain *= offsetUs.toFloat() / fadeIn
        val left = durationUs - offsetUs
        if (fadeOut > 0 && left < fadeOut) gain *= left.toFloat() / fadeOut
        return gain.coerceIn(0f, 1f)
    }

    /** True kalau transform masih identity (sama seperti `Transform::identity()`
     * Rust) -- dipakai [EditorViewModel.toProjectJson] untuk memutuskan apakah
     * field `transform` perlu ditulis sama sekali ke JSON. */
    val hasCustomTransform: Boolean
        get() = transformPositionX != 0.0 || transformPositionY != 0.0 || transformScale != 1.0
}

/** Mirror `transition.rs::TransitionIn` -- [durationUs] default 500ms kalau
 * pengguna belum pernah menyesuaikan (nilai yang masuk akal untuk fade
 * singkat, sama seperti kebanyakan preset transisi di software lain). */
sealed class TransitionInKind(val durationUs: Long) {
    class Crossfade(durationUs: Long = 500_000L) : TransitionInKind(durationUs)
    class FadeFromBlack(durationUs: Long = 500_000L) : TransitionInKind(durationUs)
}

/** Mirror `transition.rs::TransitionOut`. */
sealed class TransitionOutKind(val durationUs: Long) {
    class FadeToBlack(durationUs: Long = 500_000L) : TransitionOutKind(durationUs)
}

/**
 * Serde default Rust untuk enum struct-variant TANPA atribut `#[serde(tag=...)]`
 * adalah "externally tagged": `{"<NamaVarian>": {<field variannya>}}` --
 * dikonfirmasi lewat test sementara `cargo test` langsung terhadap
 * `transition.rs` (`TransitionIn::Crossfade{duration:500000}` ->
 * `{"Crossfade":{"duration":500000}}`), BUKAN diasumsikan dari membaca kode
 * saja, karena format enum serde gampang salah tebak (adjacently-tagged vs
 * externally vs internally tagged semua terlihat masuk akal tanpa diverifikasi).
 */
internal fun transitionInToJson(kind: TransitionInKind): org.json.JSONObject {
    val variant = when (kind) {
        is TransitionInKind.Crossfade -> "Crossfade"
        is TransitionInKind.FadeFromBlack -> "FadeFromBlack"
    }
    val inner = org.json.JSONObject().put("duration", kind.durationUs)
    return org.json.JSONObject().put(variant, inner)
}

internal fun transitionOutToJson(kind: TransitionOutKind): org.json.JSONObject {
    val variant = when (kind) {
        is TransitionOutKind.FadeToBlack -> "FadeToBlack"
    }
    val inner = org.json.JSONObject().put("duration", kind.durationUs)
    return org.json.JSONObject().put(variant, inner)
}

internal fun transitionInFromJson(json: org.json.JSONObject?): TransitionInKind? {
    if (json == null) return null
    json.optJSONObject("Crossfade")?.let { return TransitionInKind.Crossfade(it.optLong("duration", 500_000L)) }
    json.optJSONObject("FadeFromBlack")?.let { return TransitionInKind.FadeFromBlack(it.optLong("duration", 500_000L)) }
    return null
}

internal fun transitionOutFromJson(json: org.json.JSONObject?): TransitionOutKind? {
    if (json == null) return null
    json.optJSONObject("FadeToBlack")?.let { return TransitionOutKind.FadeToBlack(it.optLong("duration", 500_000L)) }
    return null
}

/**
 * Bangun field JSON `transform` (lihat `timeline.rs::Transform`) dari nilai
 * posisi/scale dasar [UiClip] -- opacity/rotation/anchor TIDAK diekspos UI
 * mobile dasar ini, jadi dikirim sebagai `AnimatedValue` konstan dengan nilai
 * identity (opacity 1.0, rotation 0.0, anchor 0.0) persis seperti
 * `Transform::identity()` Rust, supaya field itu tidak hilang/berubah kalau
 * project yang sama nanti dibuka di web/desktop (yang MUNGKIN sudah
 * menambahkan rotation/opacity custom -- tapi ini editor mobile dasar belum
 * membaca kembali nilai itu dari JSON saat load, lihat [parseTracksFromProjectJson],
 * jadi SEMENTARA rotation/opacity/anchor custom dari platform lain akan
 * TERTIMPA identity kalau clip itu di-drag/scale lagi di mobile -- batasan
 * yang disengaja untuk scope "dasar", bukan bug).
 *
 * `AnimatedValue<T>` Rust (lihat `keyframe.rs`) selalu berbentuk
 * `{"keyframes": [{"at": TimeUs, "value": T, "easing": "Linear"|...}]}` --
 * satu keyframe konstan di `at: 0` setara "tidak dianimasikan", sama seperti
 * `AnimatedValue::constant(value)` Rust.
 */
internal fun transformToJson(clip: UiClip): org.json.JSONObject {
    fun constantAnimated(value: Double): org.json.JSONObject {
        val keyframe = org.json.JSONObject()
            .put("at", 0L)
            .put("value", value)
            .put("easing", "Linear")
        return org.json.JSONObject().put("keyframes", org.json.JSONArray().put(keyframe))
    }
    return org.json.JSONObject()
        .put("opacity", constantAnimated(1.0))
        .put("position_x", constantAnimated(clip.transformPositionX))
        .put("position_y", constantAnimated(clip.transformPositionY))
        .put("scale", constantAnimated(clip.transformScale))
        .put("rotation", constantAnimated(0.0))
        .put("anchor_x", constantAnimated(0.0))
        .put("anchor_y", constantAnimated(0.0))
}

/** Baca balik nilai konstan pertama sebuah `AnimatedValue` JSON -- cukup
 * untuk editor dasar ini (yang hanya pernah MENULIS keyframe tunggal di
 * `at: 0`, lihat [transformToJson]); kalau project datang dari platform lain
 * dengan BENAR-BENAR dianimasikan (banyak keyframe), ini sengaja hanya
 * mengambil keyframe PERTAMA (nilai di awal clip) -- preview mobile dasar
 * belum memvisualisasikan animasi transform itu sendiri. */
private fun firstKeyframeValue(animatedJson: org.json.JSONObject?, default: Double): Double {
    val keyframes = animatedJson?.optJSONArray("keyframes") ?: return default
    if (keyframes.length() == 0) return default
    return keyframes.getJSONObject(0).optDouble("value", default)
}

internal fun transformFromJson(json: org.json.JSONObject?): Triple<Double, Double, Double> {
    if (json == null) return Triple(0.0, 0.0, 1.0)
    val px = firstKeyframeValue(json.optJSONObject("position_x"), 0.0)
    val py = firstKeyframeValue(json.optJSONObject("position_y"), 0.0)
    val scale = firstKeyframeValue(json.optJSONObject("scale"), 1.0)
    return Triple(px, py, scale)
}

/** Satu track (jalur horizontal) di timeline. */
data class UiTrack(
    val id: String,
    val kind: MediaKind,
    val name: String,
    val clips: List<UiClip> = emptyList(),
)
