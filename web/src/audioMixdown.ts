import { getAudioSource, getSharedAudioContext } from './audioSources'
import type { ProjectData, TimeUs } from './timelineTypes'

/**
 * Mixdown SELURUH track Audio di `project` jadi satu `AudioBuffer` utuh,
 * dipakai untuk export (lihat `ExportButton.tsx`) -- berbeda dari
 * `audioPlaybackScheduler.ts` yang menjadwalkan playback REAL-TIME
 * (AudioContext biasa, berjalan mengikuti jam asli). Mixdown di sini pakai
 * `OfflineAudioContext`: "diputar" lebih cepat dari real-time (secepat CPU
 * sanggup render), menghasilkan buffer PCM utuh dari awal sampai
 * `durationUs`, siap di-encode (lihat `ExportButton.tsx` -> Mediabunny
 * `AudioBufferSource`).
 *
 * Mengembalikan `null` kalau tidak ada clip audio sama sekali yang bisa
 * di-mixdown (tidak ada track Audio, atau semua source belum/gagal
 * di-decode) -- pemanggil cukup skip audio track di export, tetap export
 * video saja.
 */
export async function mixdownProjectAudio(project: ProjectData, durationUs: TimeUs): Promise<AudioBuffer | null> {
  const liveCtx = getSharedAudioContext()
  const sampleRate = liveCtx.sampleRate
  const numberOfChannels = 2
  const lengthSamples = Math.max(1, Math.ceil((durationUs / 1_000_000) * sampleRate))

  const offlineCtx = new OfflineAudioContext(numberOfChannels, lengthSamples, sampleRate)

  let hasAnyClip = false

  for (const track of project.tracks) {
    if (track.kind !== 'Audio') continue
    if (track.muted) continue // Track dibisukan -- di-skip seluruhnya dari mixdown.

    for (const clip of track.clips) {
      const buffer = getAudioSource(clip.source_id)
      if (!buffer) continue // source belum/gagal di-decode, skip diam-diam

      const source = offlineCtx.createBufferSource()
      source.buffer = buffer

      const whenSeconds = clip.start_at / 1_000_000
      const offsetSeconds = clip.source_in / 1_000_000
      const durationSeconds = clip.duration / 1_000_000

      try {
        source.connect(offlineCtx.destination)
        source.start(whenSeconds, offsetSeconds, durationSeconds)
        hasAnyClip = true
      } catch (err) {
        console.error('Gagal menjadwalkan clip audio untuk mixdown', clip.id, err)
      }
    }
  }

  if (!hasAnyClip) return null

  return offlineCtx.startRendering()
}
