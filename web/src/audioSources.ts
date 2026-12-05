/**
 * Registry in-memory untuk source AUDIO yang sudah di-decode, dipakai oleh
 * track berjenis 'Audio' di timeline (lihat `timelineTypes.ts::TrackKind`).
 *
 * Decode pakai Web Audio API (`AudioContext.decodeAudioData`), BUKAN
 * engine Rust/WASM -- berbeda dari source video/gambar yang didaftarkan ke
 * `Engine.registerSource` (lihat `engineDemoSource.ts`, `wasm_api.rs`).
 * Alasan: engine Rust baru punya decoder visual (image/vector/video via
 * FFmpeg, FFmpeg sendiri tidak bisa dikompilasi ke WASM) -- belum ada
 * decoder audio sama sekali, lihat `docs/roadmap.md` Fase 2. decodeAudioData
 * adalah decoder audio NATIVE browser (MP3/WAV/AAC/OGG dst tergantung
 * dukungan codec browser), jadi dipakai dulu untuk jalur web sebelum ada
 * decoder audio di sisi Rust (untuk native/desktop nanti).
 *
 * Registry ini disimpan terpisah dari `Engine` WASM karena `AudioBuffer`
 * adalah tipe Web Audio API murni (tidak bisa/perlu dikirim ke WASM) --
 * dipakai langsung oleh `AudioPreviewPlayer` (lihat task playback) dan
 * mixing export (lihat task export) di sisi JS.
 */

let sharedAudioContext: AudioContext | null = null

/**
 * Satu AudioContext dipakai bersama untuk semua decode & playback dalam
 * sesi ini, bukan dibuat baru tiap kali -- browser membatasi jumlah
 * AudioContext aktif, dan AudioContext baru biasanya mulai dalam keadaan
 * 'suspended' sampai ada interaksi user (autoplay policy), jadi reuse satu
 * instance lebih aman & konsisten.
 */
export function getSharedAudioContext(): AudioContext {
  if (!sharedAudioContext) {
    sharedAudioContext = new AudioContext()
  }
  return sharedAudioContext
}

const audioBuffers = new Map<string, AudioBuffer>()

/**
 * Decode `file` (hasil input upload) jadi `AudioBuffer` lewat
 * `decodeAudioData`, simpan di registry dengan key `sourceId`.
 * `sourceId` dipakai sebagai `Clip.source_id` di track Audio, sama seperti
 * pola `registerSource` di Engine WASM untuk source visual.
 */
export async function registerAudioSource(sourceId: string, file: File): Promise<AudioBuffer> {
  const arrayBuffer = await file.arrayBuffer()
  const ctx = getSharedAudioContext()
  // decodeAudioData men-detach/consume ArrayBuffer yang diberikan di
  // sebagian implementasi, tapi karena kita baru saja membuatnya dari
  // file.arrayBuffer() di atas, tidak ada referensi lain yang perlu dijaga.
  const audioBuffer = await ctx.decodeAudioData(arrayBuffer)
  audioBuffers.set(sourceId, audioBuffer)
  return audioBuffer
}

/**
 * Daftarkan `AudioBuffer` yang SUDAH JADI (bukan hasil decode langsung dari
 * `File` lewat `decodeAudioData`) ke registry ini. Dipakai `videoSources.ts`
 * untuk mendaftarkan audio yang di-extract dari track audio file video
 * (dirakit dari beberapa `WrappedAudioBuffer` Mediabunny jadi satu buffer
 * utuh di sana) -- tanpa fungsi ini, `videoSources.ts` perlu akses langsung
 * ke `Map` privat `audioBuffers` atau duplikasi registry terpisah.
 */
export function registerPrebuiltAudioBuffer(sourceId: string, audioBuffer: AudioBuffer): void {
  audioBuffers.set(sourceId, audioBuffer)
}

export function getAudioSource(sourceId: string): AudioBuffer | undefined {
  return audioBuffers.get(sourceId)
}

export function hasAudioSource(sourceId: string): boolean {
  return audioBuffers.has(sourceId)
}

/** Semua source id audio yang sudah terdaftar, untuk UI/debug. */
export function listAudioSourceIds(): string[] {
  return Array.from(audioBuffers.keys())
}
