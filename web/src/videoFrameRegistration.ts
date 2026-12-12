import { getVideoFrameRgba, hasVideoSource } from './videoSources'
import type { ProjectData, TimeUs } from './timelineTypes'

/**
 * Untuk SEMUA clip video (source_id yang terdaftar di `videoSources.ts`) di
 * `project` yang aktif pada `positionUs` di timeline (di track mana pun,
 * tidak cuma yang pertama), ambil frame RGBA yang tepat dari file video
 * aslinya lalu daftarkan ke `engine` lewat `registerRawRgba` -- dipanggil
 * SEBELUM `engine.renderAt(positionUs)`, oleh `EnginePreview.tsx` (tiap
 * render ulang) dan `ExportButton.tsx` (tiap frame saat render-semua-frame).
 *
 * Konversi waktu timeline -> waktu di dalam file video: `relativeUs =
 * positionUs - clip.start_at`, lalu `sourceTimeSec = (relativeUs +
 * clip.source_in) / 1_000_000` -- sama pola dengan `FrameDecoder::decode_at`
 * di Rust (posisi RELATIF ke awal source, sudah memperhitungkan trim/offset
 * lewat `source_in`).
 *
 * Clip video yang TIDAK aktif di `positionUs` (di luar rentang
 * `start_at..start_at+duration`) di-skip -- tidak perlu registrasi ulang
 * untuk source yang sedang tidak dirender, menghemat kerja decode video yang
 * relatif berat dibanding sumber visual lain.
 */
export async function registerActiveVideoFrames(
  engine: { registerRawRgba: (sourceId: string, width: number, height: number, rgba: Uint8Array) => Promise<void> },
  project: ProjectData,
  positionUs: TimeUs,
): Promise<void> {
  const activeVideoClips = project.tracks
    .filter((track) => track.kind === 'Video')
    .flatMap((track) => track.clips)
    .filter((clip) => hasVideoSource(clip.source_id))
    .filter((clip) => positionUs >= clip.start_at && positionUs < clip.start_at + clip.duration)

  await Promise.all(
    activeVideoClips.map(async (clip) => {
      const relativeUs = positionUs - clip.start_at
      const sourceTimeSec = (relativeUs + clip.source_in) / 1_000_000

      const frame = await getVideoFrameRgba(clip.source_id, sourceTimeSec)
      if (!frame) return

      await engine.registerRawRgba(clip.source_id, frame.width, frame.height, frame.rgba)
    }),
  )
}
