package my.id.montela.app

import android.net.Uri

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
    /** URI `content://` asal file ini -- disimpan supaya [EditorViewModel.saveProject]
     * bisa membaca ulang bytes-nya kapan saja (lihat dokumentasi [ProjectStorage]),
     * tanpa perlu menahan seluruh isi file di memori sejak awal import. Null untuk
     * media yang di-load KEMBALI dari project tersimpan (lihat [ProjectStorage.loadProject])
     * -- bytes-nya sudah ada di folder `sources/` project, tidak ada URI
     * `content://` asli lagi untuk dibaca ulang (save berikutnya memakai file
     * yang sudah tersimpan itu, lihat `mediaBytesProvider` di [ProjectStorage.saveProject]
     * yang hanya dipanggil untuk file yang belum ada). */
    val sourceUri: Uri? = null,
)

enum class MediaKind { VIDEO, IMAGE, AUDIO }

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
)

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

/** Satu track (jalur horizontal) di timeline. */
data class UiTrack(
    val id: String,
    val kind: MediaKind,
    val name: String,
    val clips: List<UiClip> = emptyList(),
)
