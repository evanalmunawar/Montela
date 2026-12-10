import { getAudioSource, getSharedAudioContext } from './audioSources'
import type { ProjectData, TimeUs } from './timelineTypes'
import { isTrackAudible, sortedKeyframes } from './timelineTypes'

/**
 * Jadwalkan kurva volume (`GainNode.gain`) sebuah clip mengikuti keyframe
 * `clip.volume` -- dipakai BAIK oleh mixdown (`OfflineAudioContext`, di sini)
 * MAUPUN scheduler realtime (`audioPlaybackScheduler.ts`), karena keduanya
 * sama-sama butuh logic ini (diekstrak di sini, diimpor oleh scheduler, untuk
 * menghindari duplikasi). `anchorTime` adalah waktu AudioContext (detik) yang
 * berkorespondensi dengan posisi `at=0` milik keyframe (relatif AWAL CLIP,
 * bukan source_in/start_at), `offsetUs` adalah berapa microdetik dari awal
 * clip yang SUDAH dilewati sebelum titik anchor ini (0 untuk mixdown yang
 * selalu mulai dari awal clip, bisa > 0 untuk scheduler realtime yang
 * mungkin mulai di tengah clip -- lihat pemanggilan di
 * `audioPlaybackScheduler.ts`).
 */
export function scheduleVolumeGain(
  gain: GainNode,
  volume: ReturnType<typeof sortedKeyframes>,
  anchorTime: number,
  offsetUs: TimeUs,
): void {
  if (volume.length === 0) {
    gain.gain.setValueAtTime(1.0, anchorTime)
    return
  }
  if (volume.length === 1) {
    gain.gain.setValueAtTime(volume[0].value, anchorTime)
    return
  }
  // Set nilai awal ke posisi offsetUs (bisa di tengah dua keyframe kalau
  // scheduler realtime mulai dari tengah clip), lalu ramp linear ke tiap
  // keyframe berikutnya yang masih di depan offsetUs.
  let startValue = volume[0].value
  for (let i = 0; i < volume.length - 1; i++) {
    const a = volume[i]
    const b = volume[i + 1]
    if (offsetUs >= a.at && offsetUs <= b.at) {
      const t = b.at === a.at ? 0 : (offsetUs - a.at) / (b.at - a.at)
      startValue = a.value + (b.value - a.value) * t
      break
    }
    if (offsetUs > b.at) startValue = b.value
  }
  gain.gain.setValueAtTime(startValue, anchorTime)
  for (const kf of volume) {
    if (kf.at <= offsetUs) continue
    const timeSeconds = anchorTime + (kf.at - offsetUs) / 1_000_000
    gain.gain.linearRampToValueAtTime(kf.value, timeSeconds)
  }
}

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
    // Track dibisukan, atau ada track lain yang di-solo sementara track ini
    // tidak -- di-skip seluruhnya dari mixdown. Lihat `isTrackAudible()`.
    if (!isTrackAudible(track, project.tracks)) continue

    for (const clip of track.clips) {
      const buffer = getAudioSource(clip.source_id)
      if (!buffer) continue // source belum/gagal di-decode, skip diam-diam

      const source = offlineCtx.createBufferSource()
      source.buffer = buffer

      const whenSeconds = clip.start_at / 1_000_000
      const offsetSeconds = clip.source_in / 1_000_000
      const durationSeconds = clip.duration / 1_000_000

      try {
        // GainNode disisipkan antara source & destination untuk menerapkan
        // volume/fade in-out (clip.volume, lihat dokumentasi ClipData.volume)
        // -- mixdown mulai dari AWAL clip selalu, jadi offsetUs ke
        // scheduleVolumeGain selalu 0 (beda dari scheduler realtime yang
        // bisa mulai di tengah clip).
        const gain = offlineCtx.createGain()
        scheduleVolumeGain(gain, sortedKeyframes(clip.volume), whenSeconds, 0)
        source.connect(gain)
        gain.connect(offlineCtx.destination)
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
