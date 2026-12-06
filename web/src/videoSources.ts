import { ALL_FORMATS, AudioBufferSink, BlobSource, CanvasSink, Input } from 'mediabunny'
import { getSharedAudioContext, registerPrebuiltAudioBuffer } from './audioSources'

/**
 * Registry in-memory untuk source VIDEO, dipakai oleh clip di track Video
 * yang isinya file video sungguhan (bukan gambar statis, lihat
 * `imageSources.ts`) -- lihat `VideoImport.tsx` untuk UI upload-nya.
 *
 * Kenapa video TIDAK didaftarkan ke `Engine.registerSource` seperti gambar:
 * decoder video satu-satunya di engine Rust adalah FFmpeg
 * (`media/video.rs`), dan FFmpeg tidak bisa dikompilasi ke
 * `wasm32-unknown-unknown` -- tidak ada jalan untuk decode video DI DALAM
 * WASM sama sekali. Jalan keluarnya: decode video di sisi JS lewat
 * Mediabunny (`Input` + `CanvasSink`, wrapper di atas WebCodecs
 * `VideoDecoder` browser, sama seperti yang sudah dipakai `ExportButton.tsx`
 * untuk ENCODE) untuk frame VISUAL, lalu hasil satu frame RGBA pada posisi
 * waktu yang diminta dikirim ke engine Rust lewat API WASM baru
 * `registerRawRgba` (lihat `media/rawframe.rs`, `wasm_api.rs`) -- supaya
 * clip video tetap dapat SEMUA fitur compositor Rust (mask, transform,
 * transisi, efek keyframe) alih-alih harus reimplementasi semuanya di JS.
 * Lihat `EnginePreview.tsx`/`ExportButton.tsx` untuk pemanggilan
 * `registerRawRgba` ini tiap frame.
 *
 * Audio di dalam file video (kalau ada track audio-nya) di-extract terpisah
 * dan digabung ke registry AUDIO yang sudah ada (`audioSources.ts`) lewat
 * `registerAudioFromVideoFile` -- supaya clip video dengan suara ikut
 * terdengar di preview/export TANPA perlu jalur audio baru: begitu
 * ter-registrasi di `audioSources.ts`, source_id itu dipakai sebagai clip di
 * track Audio biasa (lihat `VideoImport.tsx`), jadi mixdown/playback yang
 * sudah ada (`audioMixdown.ts`/`audioPlaybackScheduler.ts`) otomatis ikut
 * memprosesnya tanpa perubahan apapun di sana.
 */

interface RegisteredVideoSource {
  canvasSink: CanvasSink
  durationSec: number
  /** Bytes file asli + ekstensinya -- disimpan HANYA untuk dibundel ulang ke
   * file .montela saat export (lihat `projectFile.ts`), tidak dipakai untuk
   * ekstraksi frame (itu lewat `canvasSink`). */
  originalBytes: Uint8Array
  extension: string
}

const videoSources = new Map<string, RegisteredVideoSource>()

export const VIDEO_EXTENSIONS = new Set(['mp4', 'mov', 'webm', 'mkv'])

export function isSupportedVideoExtension(extension: string): boolean {
  return VIDEO_EXTENSIONS.has(extension)
}

/**
 * Baca `file` video, siapkan `CanvasSink` untuk ekstraksi frame per posisi
 * waktu, simpan di registry dengan key `sourceId`. Mengembalikan durasi
 * video dalam detik (dipakai `VideoImport.tsx` untuk menentukan durasi clip
 * default).
 */
export async function registerVideoSource(sourceId: string, file: File): Promise<number> {
  const input = new Input({
    formats: ALL_FORMATS,
    source: new BlobSource(file),
  })

  const videoTrack = await input.getPrimaryVideoTrack()
  if (!videoTrack) {
    throw new Error(`File "${file.name}" tidak punya track video yang bisa dibaca`)
  }

  const canvasSink = new CanvasSink(videoTrack)
  const durationSec = await input.computeDuration()
  const originalBytes = new Uint8Array(await file.arrayBuffer())
  const extension = extensionFromFileName(file.name) || 'mp4'

  videoSources.set(sourceId, { canvasSink, durationSec, originalBytes, extension })
  return durationSec
}

/**
 * Daftarkan ulang source video dari bytes file asli (dipakai saat IMPORT
 * file .montela, bukan dari upload `<input type="file">` baru). Harus
 * `async` karena `CanvasSink` butuh parsing header video dulu lewat
 * Mediabunny, sama seperti `registerVideoSource`.
 *
 * Mengembalikan `File` yang baru dibuat (bukan cuma durasi) supaya pemanggil
 * (`projectFile.ts`) bisa memakai `File` yang SAMA untuk
 * `registerAudioFromVideoFile` kalau video ini punya track audio yang perlu
 * di-extract ulang, tanpa harus membangun `File` dua kali dari bytes yang
 * sama.
 */
export async function registerVideoSourceFromBytes(
  sourceId: string,
  extension: string,
  bytes: Uint8Array,
): Promise<{ durationSec: number; file: File }> {
  const file = new File([new Uint8Array(bytes)], `${sourceId}.${extension}`)
  const durationSec = await registerVideoSource(sourceId, file)
  return { durationSec, file }
}

function extensionFromFileName(fileName: string): string {
  const dotIndex = fileName.lastIndexOf('.')
  return dotIndex === -1 ? '' : fileName.slice(dotIndex + 1).toLowerCase()
}

/**
 * Ekstrak audio track dari file video yang sama (kalau ada) jadi satu
 * `AudioBuffer` penuh, lalu daftarkan ke registry `audioSources.ts` dengan
 * key `audioSourceId` -- TERPISAH dari `sourceId` video (lihat
 * `VideoImport.tsx`: satu file video menghasilkan SATU clip visual di track
 * Video dan, kalau ada audionya, SATU clip audio tambahan di track Audio,
 * masing-masing dengan source_id sendiri).
 *
 * Mengembalikan `false` (tanpa error) kalau file tidak punya track audio --
 * video-only tetap valid, bukan kegagalan.
 */
export async function registerAudioFromVideoFile(audioSourceId: string, file: File): Promise<boolean> {
  const input = new Input({
    formats: ALL_FORMATS,
    source: new BlobSource(file),
  })

  const audioTrack = await input.getPrimaryAudioTrack()
  if (!audioTrack) return false

  const ctx = getSharedAudioContext()
  const sampleRate = ctx.sampleRate
  const numberOfChannels = Math.max(1, audioTrack.numberOfChannels)
  const durationSec = await input.computeDuration()
  const lengthSamples = Math.max(1, Math.ceil(durationSec * sampleRate))

  // OfflineAudioContext dipakai sebagai "wadah" untuk membangun satu
  // AudioBuffer utuh dari potongan-potongan WrappedAudioBuffer yang
  // dihasilkan Mediabunny (satu per packet audio, BUKAN satu untuk seluruh
  // track) -- sink-nya sendiri tidak dipakai untuk playback real-time di
  // sini, hanya sebagai cara termudah membuat AudioBuffer kosong dengan
  // sampleRate yang konsisten dengan `audioSources.ts`/`audioMixdown.ts`.
  const offlineCtx = new OfflineAudioContext(numberOfChannels, lengthSamples, sampleRate)
  const fullBuffer = offlineCtx.createBuffer(numberOfChannels, lengthSamples, sampleRate)

  const audioBufferSink = new AudioBufferSink(audioTrack)

  for await (const wrapped of audioBufferSink.buffers()) {
    const startSample = Math.round(wrapped.timestamp * sampleRate)
    for (let channel = 0; channel < numberOfChannels; channel++) {
      const sourceChannel = Math.min(channel, wrapped.buffer.numberOfChannels - 1)
      const channelData = wrapped.buffer.getChannelData(sourceChannel)
      fullBuffer.copyToChannel(channelData, channel, startSample)
    }
  }

  registerPrebuiltAudioBuffer(audioSourceId, fullBuffer)
  return true
}

/**
 * Ambil frame RGBA pada `timestampSec` (relatif ke awal file video, BUKAN
 * posisi di timeline project -- konversinya, yaitu mengurangi `clip.start_at`
 * lalu menambah `clip.source_in`, jadi tanggung jawab pemanggil, sama seperti
 * `FrameDecoder::decode_at` di Rust). Mengembalikan `null` kalau timestamp di
 * luar jangkauan frame pertama video.
 */
export async function getVideoFrameRgba(
  sourceId: string,
  timestampSec: number,
): Promise<{ width: number; height: number; rgba: Uint8Array } | null> {
  const source = videoSources.get(sourceId)
  if (!source) return null

  const clampedTimestamp = Math.max(0, Math.min(timestampSec, source.durationSec))
  const wrapped = await source.canvasSink.getCanvas(clampedTimestamp)
  if (!wrapped) return null

  const { canvas } = wrapped
  const width = canvas.width
  const height = canvas.height

  // `canvas` dari CanvasSink bisa berupa OffscreenCanvas (tergantung
  // dukungan browser) -- keduanya punya getContext('2d') yang sama-sama
  // mendukung getImageData, jadi diperlakukan sama di sini.
  const ctx = canvas.getContext('2d') as CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D | null
  if (!ctx) return null

  const imageData = ctx.getImageData(0, 0, width, height)
  return { width, height, rgba: new Uint8Array(imageData.data.buffer) }
}

export function hasVideoSource(sourceId: string): boolean {
  return videoSources.has(sourceId)
}

export function getVideoSourceDurationSec(sourceId: string): number | undefined {
  return videoSources.get(sourceId)?.durationSec
}

/**
 * Semua source video yang sudah terdaftar beserta bytes & ekstensi file
 * aslinya -- dipakai `projectFile.ts` untuk membundel file .montela.
 */
export function listVideoSourcesForExport(): Array<{ sourceId: string; extension: string; bytes: Uint8Array }> {
  return Array.from(videoSources, ([sourceId, source]) => ({
    sourceId,
    extension: source.extension,
    bytes: source.originalBytes,
  }))
}
