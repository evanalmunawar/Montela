import { useCallback, useEffect, useRef, useState } from 'react'
import { scheduleAudioPlayback, type ScheduledAudioHandle } from './audioPlaybackScheduler'
import { projectDurationUs } from './timelineTypes'
import type { ProjectData, TimeUs } from './timelineTypes'

/**
 * Transport play/pause untuk preview: memegang `positionUs` (posisi
 * playhead) dan memajukannya otomatis lewat `requestAnimationFrame` saat
 * `isPlaying`, berhenti sendiri di akhir durasi project.
 *
 * Saat play ditekan, audio (lihat `audioPlaybackScheduler.ts`) dijadwalkan
 * SEKALI untuk seluruh sisa durasi dari posisi play saat itu -- posisi
 * video (`positionUs`, dipakai `EnginePreview.renderAt`) dan audio
 * (dijadwalkan lewat `AudioContext.currentTime`) berjalan dari referensi
 * waktu yang sama (`performance.now()` vs `ctx.currentTime`, keduanya mulai
 * dari momen play ditekan), sehingga sinkron cukup dekat untuk preview --
 * BUKAN sample-accurate sinkron permanen (rAF bisa drift sedikit dari
 * waktu nyata dibanding clock AudioContext yang presisi, terutama untuk
 * durasi play yang panjang). Cukup untuk MVP; lihat `docs/roadmap.md`.
 */
interface PlaybackTransportProps {
  project: ProjectData
  positionUs: TimeUs
  onPositionChange: (positionUs: TimeUs) => void
}

function formatSeconds(us: TimeUs): string {
  return (us / 1_000_000).toFixed(1)
}

function PlaybackTransport({ project, positionUs, onPositionChange }: PlaybackTransportProps) {
  const [isPlaying, setIsPlaying] = useState(false)
  const rafRef = useRef<number | null>(null)
  const audioHandleRef = useRef<ScheduledAudioHandle | null>(null)
  const playStartWallMsRef = useRef(0)
  const playStartPositionUsRef = useRef(0)

  const durationUs = projectDurationUs(project)

  const stopAudio = useCallback(() => {
    audioHandleRef.current?.stop()
    audioHandleRef.current = null
  }, [])

  const handlePause = useCallback(() => {
    setIsPlaying(false)
    if (rafRef.current !== null) {
      cancelAnimationFrame(rafRef.current)
      rafRef.current = null
    }
    stopAudio()
  }, [stopAudio])

  const handlePlay = useCallback(() => {
    if (durationUs <= 0) return
    // Kalau sudah di akhir, mulai ulang dari 0 alih-alih diam di posisi akhir.
    const startPositionUs = positionUs >= durationUs ? 0 : positionUs
    if (startPositionUs !== positionUs) onPositionChange(startPositionUs)

    playStartWallMsRef.current = performance.now()
    playStartPositionUsRef.current = startPositionUs
    audioHandleRef.current = scheduleAudioPlayback(project, startPositionUs)
    setIsPlaying(true)
  }, [durationUs, positionUs, onPositionChange, project])

  // Loop rAF: aktif hanya selama isPlaying. Dependensi sengaja tidak
  // menyertakan `positionUs` (yang di-update sendiri oleh loop ini) supaya
  // tidak restart loop tiap frame -- posisi awal diambil dari ref yang
  // di-set sekali saat handlePlay dipanggil.
  useEffect(() => {
    if (!isPlaying) return

    function tick() {
      const elapsedUs = (performance.now() - playStartWallMsRef.current) * 1000
      const nextPositionUs = playStartPositionUsRef.current + elapsedUs

      if (nextPositionUs >= durationUs) {
        onPositionChange(durationUs)
        handlePause()
        return
      }

      onPositionChange(nextPositionUs)
      rafRef.current = requestAnimationFrame(tick)
    }

    rafRef.current = requestAnimationFrame(tick)
    return () => {
      if (rafRef.current !== null) cancelAnimationFrame(rafRef.current)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- handlePause/onPositionChange stabil secara semantik untuk loop ini, durationUs cukup sebagai dependency utama
  }, [isPlaying, durationUs])

  // Cleanup saat unmount: pastikan audio yang masih terjadwal dihentikan.
  useEffect(() => stopAudio, [stopAudio])

  return (
    <div className="playback-transport">
      <button type="button" onClick={isPlaying ? handlePause : handlePlay} disabled={durationUs <= 0}>
        {isPlaying ? 'Pause' : 'Play'}
      </button>
      <span className="playback-transport__time">
        {formatSeconds(positionUs)}s / {formatSeconds(durationUs)}s
      </span>
    </div>
  )
}

export default PlaybackTransport
