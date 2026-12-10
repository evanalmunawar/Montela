/**
 * Tipe TypeScript yang merefleksikan model data `engine-core/src/timeline.rs`
 * (`Project`/`Track`/`Clip`), sejauh yang dibutuhkan UI timeline MVP ini.
 *
 * SENGAJA tidak mencakup seluruh field Rust (speed/mask) -- field-field itu
 * di-skip di sini dan TIDAK ditulis ulang oleh UI, supaya project JSON yang
 * sudah punya data itu (dari file lama atau dari fitur lain) tidak rusak saat
 * di-roundtrip lewat UI timeline (field tak dikenal tetap ikut lewat index
 * signature `[key: string]: unknown` di `ClipData`). (`transform` dan
 * `effects`/`group_id` KINI dideklarasikan eksplisit -- lihat `ClipData` --
 * karena UI transform/effects/group butuh membaca & menulisnya type-safe.)
 *
 * Satuan waktu: microseconds (`TimeUs`), sama seperti di Rust.
 */

export type TimeUs = number

export type TrackKind = 'Video' | 'Audio' | 'Text'

export type TextAlign = 'Left' | 'Center' | 'Right'

/**
 * Mirror `TextLayer` di `timeline.rs`. Berbeda dari field lain yang
 * sengaja tidak dideklarasikan (lihat catatan di atas), `text` DIDEKLARASIKAN
 * eksplisit di sini karena UI (`TextEditor.tsx`) perlu membaca & menulis
 * field-field ini secara type-safe -- bukan sekadar dipertahankan apa adanya
 * seperti transform/speed/mask/group_id yang UI ini tidak sentuh sama sekali.
 */
export interface TextLayerData {
  content: string
  font_size: number
  color: [number, number, number, number]
  align: TextAlign
  bold: boolean
  italic: boolean
}

/**
 * Mirror `Keyframe<T>` di `keyframe.rs`. UI keyframe editor di sini hanya
 * mengekspos easing `Linear` (paling umum dipakai) -- `EaseIn`/`EaseOut`/
 * `EaseInOut`/`CubicBezier` tetap valid untuk DIBACA (project lama atau
 * dibuat fitur lain) tapi tidak ada kontrol UI untuk menulisnya di sini.
 */
export interface KeyframeData {
  at: TimeUs
  value: number
  easing: 'Linear' | 'EaseIn' | 'EaseOut' | 'EaseInOut' | { CubicBezier: [number, number, number, number] }
}

/** Mirror `AnimatedValue<f64>` di `keyframe.rs` -- field `keyframes` privat
 * di Rust tapi tetap ikut serialize apa adanya lewat derive serde standar. */
export interface AnimatedValueData {
  keyframes: KeyframeData[]
}

export function constantAnimatedValue(value: number): AnimatedValueData {
  return { keyframes: [{ at: 0, value, easing: 'Linear' }] }
}

/** Nilai `AnimatedValueData` pada satu waktu tertentu, mirror `AnimatedValue::value_at`
 * di Rust (clamp ke keyframe pertama/terakhir di luar rentang, interpolasi
 * LINEAR SAJA di antaranya -- gaya easing lain tidak dihitung ulang di UI
 * preview, cukup didiamkan nanti mengikuti compositor Rust yang sebenarnya). */
export function animatedValueAt(animated: AnimatedValueData | undefined, defaultValue: number, time: TimeUs): number {
  const kfs = animated?.keyframes
  if (!kfs || kfs.length === 0) return defaultValue
  if (kfs.length === 1) return kfs[0].value
  if (time <= kfs[0].at) return kfs[0].value
  const last = kfs[kfs.length - 1]
  if (time >= last.at) return last.value
  for (let i = 0; i < kfs.length - 1; i++) {
    const a = kfs[i]
    const b = kfs[i + 1]
    if (time >= a.at && time <= b.at) {
      const t = b.at === a.at ? 0 : (time - a.at) / (b.at - a.at)
      return a.value + (b.value - a.value) * t
    }
  }
  return last.value
}

/** Keyframe `AnimatedValueData`, diurutkan ascending by `at`, mengabaikan
 * easing selain Linear (dijamin oleh `audioFade.ts` yang menulis field ini --
 * lihat batasan yang sama di `animatedValueAt`). Dipakai untuk menjadwalkan
 * `GainNode` (Web Audio API) di `audioMixdown.ts`/`audioPlaybackScheduler.ts`:
 * `AudioParam.linearRampToValueAtTime` butuh titik-titik terurut waktu naik. */
export function sortedKeyframes(animated: AnimatedValueData | undefined): KeyframeData[] {
  const kfs = animated?.keyframes
  if (!kfs || kfs.length === 0) return []
  return [...kfs].sort((a, b) => a.at - b.at)
}

export type TransitionInData =
  | { Crossfade: { duration: TimeUs } }
  | { FadeFromBlack: { duration: TimeUs } }

export type TransitionOutData = { FadeToBlack: { duration: TimeUs } }

/** Mirror `Effects` di `effects.rs`: 5 parameter efek, semua `AnimatedValueData`. */
export interface EffectsData {
  brightness: AnimatedValueData
  contrast: AnimatedValueData
  saturation: AnimatedValueData
  grayscale: AnimatedValueData
  blur: AnimatedValueData
}

export function identityEffects(): EffectsData {
  return {
    brightness: constantAnimatedValue(0.0),
    contrast: constantAnimatedValue(1.0),
    saturation: constantAnimatedValue(1.0),
    grayscale: constantAnimatedValue(0.0),
    blur: constantAnimatedValue(0.0),
  }
}

/**
 * Mirror `Transform` di `timeline.rs`: posisi/scale/opacity (sejak Fase 0)
 * PLUS rotasi & anchor point custom (Fase 3.2). Didasar DIDEKLARASIKAN
 * eksplisit di sini (beda dari sebelumnya yang lewat index signature `Clip`),
 * sama seperti `EffectsData`, supaya `ClipPropertiesPanel.tsx` bisa
 * membaca/menulisnya secara type-safe lewat UI transform baru.
 */
export interface TransformData {
  opacity: AnimatedValueData
  position_x: AnimatedValueData
  position_y: AnimatedValueData
  scale: AnimatedValueData
  /** Derajat, searah jarum jam. Mirror `Transform::rotation` di Rust. */
  rotation: AnimatedValueData
  /** Fraksi 0.0..=1.0 dari lebar frame -- BUKAN pixel, lihat dokumentasi
   * `Transform::anchor_x` di timeline.rs untuk kenapa default 0.0 (pojok
   * kiri-atas), bukan 0.5 (tengah) -- demi kompatibilitas mundur. */
  anchor_x: AnimatedValueData
  anchor_y: AnimatedValueData
}

/** Transform netral: identik perilakunya dengan sebelum field rotation/anchor
 * ada (rotation=0, anchor di pojok kiri-atas) -- mirror `Transform::identity()`
 * di Rust persis, termasuk anchor default (0,0) BUKAN (0.5,0.5). */
export function identityTransform(): TransformData {
  return {
    opacity: constantAnimatedValue(1.0),
    position_x: constantAnimatedValue(0.0),
    position_y: constantAnimatedValue(0.0),
    scale: constantAnimatedValue(1.0),
    rotation: constantAnimatedValue(0.0),
    anchor_x: constantAnimatedValue(0.0),
    anchor_y: constantAnimatedValue(0.0),
  }
}

export interface ClipData {
  id: string
  source_id: string
  start_at: TimeUs
  duration: TimeUs
  source_in: TimeUs
  text?: TextLayerData
  transition_in?: TransitionInData
  transition_out?: TransitionOutData
  effects?: EffectsData
  /** Mirror `Clip::transform` di `timeline.rs`. DIDEKLARASIKAN eksplisit
   * (beda dari field lain yang sengaja tidak, lihat catatan di atas) --
   * sama seperti `effects`, supaya UI panel transform (`ClipPropertiesPanel.tsx`)
   * bisa membaca/menulisnya type-safe. `undefined` berarti clip belum
   * punya transform eksplisit (mirror `Clip::new` yang mengisi
   * `Transform::identity()` di Rust -- di UI diperlakukan sama seperti
   * `identityTransform()` lewat `clip.transform ?? identityTransform()`). */
  transform?: TransformData
  /** Mirror `Clip::group_id` di `timeline.rs`. Berbeda dari field lain yang
   * sengaja tidak dideklarasikan (lihat catatan di atas), `group_id`
   * DIDEKLARASIKAN eksplisit di sini karena UI group/ungroup
   * (`Dashboard.tsx`/`groupClips.ts`) perlu membaca & menulisnya secara
   * type-safe, bukan sekadar dipertahankan apa adanya. `null`/`undefined`
   * berarti clip tidak tergabung grup manapun (mirror `Option::None` Rust). */
  group_id?: string | null
  /** Mirror `Clip::volume` di `timeline.rs` (Fase 3.3). DIDEKLARASIKAN
   * eksplisit (sama pola seperti `transform`/`effects`) supaya UI volume +
   * fade in/out (`ClipPropertiesPanel.tsx`/`audioFade.ts`/`Timeline.tsx`)
   * bisa membaca/menulisnya type-safe. Keyframeable: fade in/out
   * direpresentasikan sebagai 2 keyframe (naik dari 0 di awal / turun ke 0
   * di akhir), BUKAN field durasi terpisah -- lihat `audioFade.ts`.
   * `undefined` berarti volume normal (mirror `default_volume()` di Rust,
   * identik `constantAnimatedValue(1.0)`). */
  volume?: AnimatedValueData
  // Field lain (speed, mask) sengaja tidak dideklarasikan di sini -- lihat
  // catatan di atas. Dipertahankan apa adanya lewat index signature saat
  // project di-parse dari JSON mentah.
  [key: string]: unknown
}

export interface TrackData {
  id: string
  kind: TrackKind
  name: string
  /** Mirror `Track::locked` di Rust. Murni UI: mencegah clip di track ini
   * dipindah/diedit lewat drag di `Timeline.tsx`. Tidak memengaruhi render
   * sama sekali. `undefined`/`false` berarti tidak terkunci. */
  locked?: boolean
  /** Mirror `Track::muted` di Rust. Dicek di `audioMixdown.ts` (export) dan
   * `audioPlaybackScheduler.ts` (preview realtime) untuk skip audio track
   * ini -- TIDAK memengaruhi visual sama sekali. `undefined`/`false` berarti
   * tidak dibisukan. */
  muted?: boolean
  /** Mirror `Track::solo` di Rust. Ketika ADA SATU ATAU LEBIH track di
   * project dengan `solo === true`, hanya track yang di-solo yang ikut
   * dicampur ke output suara -- semua track lain dibungkam sementara,
   * terlepas dari `muted` masing-masing. Dicek lewat helper
   * `isTrackAudible()` di bawah, dipakai oleh `audioMixdown.ts` dan
   * `audioPlaybackScheduler.ts`. TIDAK memengaruhi visual sama sekali.
   * `undefined`/`false` berarti tidak di-solo. */
  solo?: boolean
  /** Mirror `Track::hidden` di Rust. Dicek di `compositor.rs::render_at`
   * (lewat WASM) untuk skip track ini dari compositing visual (preview
   * MAUPUN export). `undefined`/`false` berarti track terlihat. */
  hidden?: boolean
  clips: ClipData[]
}

/** Apakah audio track ini akan terdengar, dengan mempertimbangkan `muted`
 * DAN `solo` dari seluruh track di project. Aturan: jika ada satu atau
 * lebih track dengan `solo === true` di `allTracks`, hanya track yang
 * `solo === true` yang audible (mute per-track diabaikan untuk track yang
 * di-solo, tapi tidak relevan karena track yang di-solo biasanya tidak
 * muted). Jika tidak ada track yang di-solo sama sekali, berlaku aturan
 * lama: audible kecuali `muted === true`. */
export function isTrackAudible(track: TrackData, allTracks: TrackData[]): boolean {
  const anySolo = allTracks.some((t) => t.solo)
  if (anySolo) {
    return track.solo === true
  }
  return track.muted !== true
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

/**
 * Posisi `start_at` terdekat ke `desiredStartAt` yang masih valid (tidak
 * overlap clip lain, tidak negatif) untuk `clip` di `track`.
 *
 * Dipakai supaya drag terasa "menempel" ke tepi clip tetangga alih-alih
 * macet di posisi valid terakhir: `canPlaceClipAt` saja bersifat
 * all-or-nothing (menolak seluruh pergerakan begitu kandidat overlap),
 * sehingga saat kursor terus bergerak melewati titik mentok, posisi clip
 * berhenti ter-update padahal kursor mouse sudah jauh dari situ -- begitu
 * user menggeser balik sedikit, clip terasa "melompat" karena delta
 * pointer tidak lagi sinkron dengan posisi clip yang sebenarnya. Dengan
 * clamp ke tepi terdekat di sini, posisi clip selalu sinkron dengan posisi
 * kursor (menempel pas di batas), bukan nyangkut di titik sembarang.
 */
export function clampClipStartAt(track: TrackData, clipId: string, desiredStartAt: TimeUs): TimeUs {
  const clip = track.clips.find((c) => c.id === clipId)
  if (!clip) return desiredStartAt

  let candidate = Math.max(0, desiredStartAt)

  for (const other of track.clips) {
    if (other.id === clipId) continue
    const otherEnd = other.start_at + other.duration
    const candidateEnd = candidate + clip.duration
    const overlapsOther = candidate < otherEnd && other.start_at < candidateEnd
    if (!overlapsOther) continue

    // Tempel ke sisi yang lebih dekat dengan arah gerak: kalau posisi yang
    // diinginkan ada di kiri other, tempel ke kiri other (candidateEnd =
    // other.start_at); kalau di kanan, tempel ke kanan other (candidate =
    // otherEnd). Dibandingkan posisi asal clip (bukan posisi yang diinginkan)
    // supaya arah "menempel"-nya konsisten dengan arah drag.
    if (desiredStartAt < clip.start_at) {
      // Menggeser ke kiri: tempel tepat di kanan `other`.
      candidate = Math.max(candidate, otherEnd)
    } else {
      // Menggeser ke kanan: tempel tepat di kiri `other`.
      candidate = Math.min(candidate, other.start_at - clip.duration)
    }
  }

  return Math.max(0, candidate)
}

/**
 * Hapus satu clip dari project tanpa menggeser clip lain ("lift" -- gap
 * bekas clip yang dihapus tetap ada, bukan tertutup). Ini perilaku delete
 * paling sederhana/aman: tidak mengubah posisi clip manapun selain yang
 * dihapus, jadi tidak ada risiko memindahkan clip di track LAIN yang
 * kebetulan ada di posisi waktu yang sama (beda dengan ripple delete di
 * bawah, yang sengaja dibatasi hanya menggeser clip SATU TRACK yang sama).
 *
 * Murni fungsi TypeScript (bukan lewat WASM `Engine`) karena operasinya
 * sesederhana filter array -- tidak ada keyframe atau field lain yang perlu
 * di-reindex (beda dengan `splitClip.ts` yang memang butuh logic Rust yang
 * kompleks), konsisten dengan pola `Timeline.tsx` yang membangun
 * `ProjectData` baru langsung di sisi JS untuk operasi timeline lain.
 */
export function deleteClip(project: ProjectData, trackId: string, clipId: string): ProjectData {
  return {
    ...project,
    tracks: project.tracks.map((track) =>
      track.id !== trackId ? track : { ...track, clips: track.clips.filter((c) => c.id !== clipId) },
    ),
  }
}

/**
 * Hapus satu clip DAN geser mundur ("ripple") semua clip LAIN di track yang
 * SAMA yang start_at-nya berada pada atau setelah akhir clip yang dihapus,
 * sejauh durasi clip yang dihapus -- menutup gap bekasnya seolah-olah clip
 * itu tidak pernah ada (bukan "angkat lalu sisakan gap" seperti
 * `deleteClip`/lift biasa).
 *
 * SENGAJA hanya menggeser clip di track yang SAMA (tidak ikut menggeser
 * clip di track lain yang kebetulan tumpang tindih waktu) -- ini perilaku
 * standar ripple delete di NLE populer (Premiere/Resolve/CapCut): ripple di
 * satu track tidak merusak sinkronisasi clip di track lain (mis. clip
 * video track atas digeser tapi musik di track bawah tidak ikut geser,
 * yang justru akan merusak sinkronisasi audio-video yang sudah pas).
 */
export function rippleDeleteClip(project: ProjectData, trackId: string, clipId: string): ProjectData {
  return {
    ...project,
    tracks: project.tracks.map((track) => {
      if (track.id !== trackId) return track
      const clipToDelete = track.clips.find((c) => c.id === clipId)
      if (!clipToDelete) return track
      const deletedEnd = clipToDelete.start_at + clipToDelete.duration
      return {
        ...track,
        clips: track.clips
          .filter((c) => c.id !== clipId)
          .map((c) => (c.start_at >= deletedEnd ? { ...c, start_at: c.start_at - clipToDelete.duration } : c)),
      }
    }),
  }
}

/**
 * Geser urutan satu track sejauh `direction` posisi (-1 = naik/ke atas,
 * +1 = turun/ke bawah) di dalam `project.tracks`. Urutan array `tracks`
 * MENENTUKAN urutan render compositor (`Project::tracks()` di Rust, dipakai
 * `compositor.rs::render_at`: index lebih tinggi di-render di ATAS index
 * lebih rendah) -- jadi reorder di sini LANGSUNG mengubah z-order/layer
 * depan-belakang tanpa perlu perubahan apapun di Rust/WASM: `track_index`
 * (cache lookup internal Rust) di-rebuild otomatis dari urutan `tracks`
 * setiap kali project JSON di-deserialize ulang (lihat `rebuild_index()` di
 * `timeline.rs`), jadi urutan baru dari sisi TypeScript ini aman dipakai
 * langsung tanpa round-trip ke WASM sama sekali -- konsisten dengan pola
 * operasi timeline sederhana lain (`deleteClip`/`groupClips`, dll).
 *
 * Mengembalikan `project` APA ADANYA kalau `trackId` tidak ditemukan atau
 * geseran akan keluar dari batas array (sudah paling atas/paling bawah).
 */
export function moveTrack(project: ProjectData, trackId: string, direction: -1 | 1): ProjectData {
  const index = project.tracks.findIndex((t) => t.id === trackId)
  if (index === -1) return project
  const targetIndex = index + direction
  if (targetIndex < 0 || targetIndex >= project.tracks.length) return project

  const tracks = [...project.tracks]
  const [moved] = tracks.splice(index, 1)
  tracks.splice(targetIndex, 0, moved)

  return { ...project, tracks }
}

/**
 * Total durasi project: posisi akhir clip paling jauh di seluruh track.
 * Mirror persis `Project::duration` di `timeline.rs`. Dihitung murni di
 * sisi JS (bukan lewat `Engine.duration()` WASM) supaya transport playback
 * (lihat `PlaybackTransport.tsx`) tidak terikat harus ada instance Engine
 * siap -- durasi project adalah properti data timeline murni, tidak perlu
 * render apapun untuk dihitung.
 */
export function projectDurationUs(project: ProjectData): TimeUs {
  let maxEnd = 0
  for (const track of project.tracks) {
    for (const clip of track.clips) {
      maxEnd = Math.max(maxEnd, clip.start_at + clip.duration)
    }
  }
  return maxEnd
}
