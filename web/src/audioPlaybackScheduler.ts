import { getAudioSource, getSharedAudioContext } from './audioSources'
import type { ProjectData, TimeUs } from './timelineTypes'
import { isTrackAudible, sortedKeyframes } from './timelineTypes'
import { scheduleVolumeGain } from './audioMixdown'

/**
 * Scheduler audio untuk preview: menjadwalkan `AudioBufferSourceNode` untuk
 * setiap clip di track Audio yang relevan terhadap satu window playback,
 * lewat Web Audio API (`AudioContext.currentTime`-based scheduling, bukan
 * lewat loop/rAF, supaya timing audio presisi sample-accurate mengikuti
 * clock AudioContext, bukan clock rAF yang lebih kasar).
 *
 * Pola MVP ini menjadwalkan SEKALI di awal play (bukan terus di-reschedule
 * tiap frame): semua clip audio yang start_at-nya >= posisi play (atau
 * sedang berjalan di posisi play, di-trim pakai `offset`) dijadwalkan
 * sekaligus dengan `source.start(when, offset)`. Asumsi: antar clip di satu
 * track Audio tidak overlap (dijamin constraint timeline, lihat
 * `clampClipStartAt`), sehingga tiap clip bisa dipetakan 1:1 ke satu
 * AudioBufferSourceNode tanpa perlu mixing manual node-ke-node di sini --
 * Web Audio API sendiri yang mencampur (summing) semua node yang terhubung
 * ke `destination`.
 */

export interface ScheduledAudioHandle {
  stop(): void
}

export function scheduleAudioPlayback(project: ProjectData, startPositionUs: TimeUs): ScheduledAudioHandle {
  const ctx = getSharedAudioContext()
  const contextStartTime = ctx.currentTime
  const sources: AudioBufferSourceNode[] = []

  for (const track of project.tracks) {
    if (track.kind !== 'Audio') continue
    // Track dibisukan, atau ada track lain yang di-solo sementara track ini
    // tidak -- di-skip seluruhnya dari playback. Lihat `isTrackAudible()`.
    if (!isTrackAudible(track, project.tracks)) continue

    for (const clip of track.clips) {
      const clipEnd = clip.start_at + clip.duration
      if (clipEnd <= startPositionUs) continue // clip sudah lewat, skip

      const buffer = getAudioSource(clip.source_id)
      if (!buffer) continue // source belum/gagal di-decode, skip diam-diam

      const source = ctx.createBufferSource()
      source.buffer = buffer

      let whenSeconds: number
      let offsetSeconds: number
      // elapsedIntoClipUs: berapa microdetik dari AWAL CLIP (relatif clip
      // ini sendiri, BUKAN source) yang sudah lewat saat `whenSeconds` --
      // dipakai sebagai offsetUs ke scheduleVolumeGain supaya kurva volume
      // (fade in/out) tetap akurat walau playback dimulai di tengah clip
      // (mis. setelah user men-scrub playhead).
      let elapsedIntoClipUs: TimeUs
      if (clip.start_at >= startPositionUs) {
        // Clip mulai di masa depan relatif posisi play: jadwalkan mulai
        // nanti, offset 0 (dari awal source, dikurangi source_in trim).
        whenSeconds = contextStartTime + (clip.start_at - startPositionUs) / 1_000_000
        offsetSeconds = clip.source_in / 1_000_000
        elapsedIntoClipUs = 0
      } else {
        // Clip sudah berjalan saat posisi play dimulai: mulai sekarang,
        // offset maju sejauh posisi play sudah masuk ke tengah clip ini.
        whenSeconds = contextStartTime
        elapsedIntoClipUs = startPositionUs - clip.start_at
        offsetSeconds = (clip.source_in + elapsedIntoClipUs) / 1_000_000
      }

      const durationSeconds = clip.duration / 1_000_000
      try {
        // GainNode untuk volume/fade in-out (clip.volume) -- lihat
        // scheduleVolumeGain di audioMixdown.ts (dipakai bersama mixdown
        // export supaya logic kurva volume tidak terduplikasi).
        const gain = ctx.createGain()
        scheduleVolumeGain(gain, sortedKeyframes(clip.volume), whenSeconds, elapsedIntoClipUs)
        source.connect(gain)
        gain.connect(ctx.destination)
        source.start(whenSeconds, offsetSeconds, durationSeconds)
        sources.push(source)
      } catch (err) {
        // Offset/duration di luar jangkauan buffer (mis. source_in salah) --
        // skip clip ini, jangan sampai menghentikan clip lain yang valid.
        console.error('Gagal menjadwalkan clip audio', clip.id, err)
      }
    }
  }

  return {
    stop() {
      for (const source of sources) {
        try {
          source.stop()
        } catch {
          // Sudah berhenti sendiri (durasi habis) -- aman diabaikan.
        }
      }
    },
  }
}
