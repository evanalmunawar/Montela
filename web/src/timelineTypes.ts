/**
 * Tipe TypeScript yang merefleksikan model data `engine-core/src/timeline.rs`
 * (`Project`/`Track`/`Clip`), sejauh yang dibutuhkan UI timeline MVP ini.
 *
 * SENGAJA tidak mencakup seluruh field Rust (transform/speed/mask/group_id)
 * -- field-field itu di-skip di sini dan TIDAK ditulis ulang oleh UI, supaya
 * project JSON yang sudah punya data itu (dari file lama atau dari fitur lain)
 * tidak rusak saat di-roundtrip lewat UI timeline. Lihat `cloneProjectJson`.
 *
 * Satuan waktu: microseconds (`TimeUs`), sama seperti di Rust.
 */

export type TimeUs = number

export type TrackKind = 'Video' | 'Audio' | 'Text'

export interface ClipData {
  id: string
  source_id: string
  start_at: TimeUs
  duration: TimeUs
  source_in: TimeUs
  // Field lain (transform, speed, mask, group_id) sengaja tidak dideklarasikan
  // di sini -- lihat catatan di atas. Dipertahankan apa adanya lewat index
  // signature saat project di-parse dari JSON mentah.
  [key: string]: unknown
}

export interface TrackData {
  id: string
  kind: TrackKind
  name: string
  clips: ClipData[]
}

export interface ProjectData {
  name: string
  tracks: TrackData[]
}

/** Cek apakah dua clip bertumpuk waktu (sama persis dengan `Clip::overlaps` di Rust). */
export function clipsOverlap(a: ClipData, b: ClipData): boolean {
  const aEnd = a.start_at + a.duration
  const bEnd = b.start_at + b.duration
  return a.start_at < bEnd && b.start_at < aEnd
}

/**
 * Cek apakah `clip` boleh ditempatkan di `start_at` baru pada `track` tanpa
 * bertumpuk dengan clip LAIN (selain dirinya sendiri) di track yang sama.
 * Dipakai UI untuk memvalidasi posisi sebelum commit drag, menghindari
 * round-trip ke engine Rust/WASM hanya untuk cek constraint ini.
 */
export function canPlaceClipAt(track: TrackData, clipId: string, newStartAt: TimeUs): boolean {
  const clip = track.clips.find((c) => c.id === clipId)
  if (!clip) return false
  if (newStartAt < 0) return false
  const moved: ClipData = { ...clip, start_at: newStartAt }
  return !track.clips.some((other) => other.id !== clipId && clipsOverlap(moved, other))
}
