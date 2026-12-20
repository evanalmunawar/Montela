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
)

enum class MediaKind { VIDEO, IMAGE, AUDIO }

/** Satu clip di timeline UI -- posisi & panjangnya di track, bukan state media. */
data class UiClip(
    val id: String,
    val sourceId: String,
    val startAtUs: Long,
    val durationUs: Long,
    val sourceInUs: Long = 0L,
)

/** Satu track (jalur horizontal) di timeline. */
data class UiTrack(
    val id: String,
    val kind: MediaKind,
    val name: String,
    val clips: List<UiClip> = emptyList(),
)
