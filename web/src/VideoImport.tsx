import { useRef, useState } from 'react'
import { registerVideoSource, registerAudioFromVideoFile } from './videoSources'
import type { ProjectData } from './timelineTypes'

/**
 * Upload file video (MP4/MOV/WebM/MKV): decode di sisi JS lewat Mediabunny
 * (lihat `videoSources.ts` -- FFmpeg/Rust tidak bisa decode video di WASM),
 * lalu tambahkan sebagai clip baru di track Video PERTAMA. Kalau file-nya
 * punya track audio, audio-nya di-extract juga dan ditambahkan sebagai clip
 * terpisah di track Audio PERTAMA (dibuat otomatis kalau belum ada) --
 * keduanya diberi `start_at` yang SAMA supaya tetap sinkron di timeline.
 *
 * Durasi clip = durasi asli file video (beda dari `ImageImport.tsx` yang
 * pakai durasi default tetap, karena video punya durasi "alami" sendiri,
 * sama seperti `AudioImport.tsx`).
 */
interface VideoImportProps {
  project: ProjectData
  onChange: (project: ProjectData) => void
}

let nextVideoSourceSeq = 1

function secondsToUs(seconds: number): number {
  return Math.round(seconds * 1_000_000)
}

function VideoImport({ project, onChange }: VideoImportProps) {
  const inputRef = useRef<HTMLInputElement>(null)
  const [status, setStatus] = useState<'idle' | 'loading' | 'error'>('idle')
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  const videoTrack = project.tracks.find((t) => t.kind === 'Video')

  async function handleFileChange(event: React.ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0]
    event.target.value = '' // supaya bisa pilih file yang sama lagi nanti
    if (!file || !videoTrack) return

    setStatus('loading')
    setErrorMessage(null)

    try {
      const seq = nextVideoSourceSeq++
      const videoSourceId = `video-${seq}`
      const durationSec = await registerVideoSource(videoSourceId, file)
      const durationUs = secondsToUs(durationSec)

      const lastVideoClipEnd = videoTrack.clips.reduce(
        (max, clip) => Math.max(max, clip.start_at + clip.duration),
        0,
      )

      // Audio di-extract dari file YANG SAMA (bukan upload terpisah) --
      // register_audio dicoba dulu sebelum project diubah, supaya kalau
      // gagal di tengah jalan, project tidak berubah separuh.
      const audioSourceId = `video-${seq}-audio`
      const hasAudio = await registerAudioFromVideoFile(audioSourceId, file)

      let audioTrack = project.tracks.find((t) => t.kind === 'Audio')
      const nextTracks = project.tracks.map((t) =>
        t.id !== videoTrack.id
          ? t
          : {
              ...t,
              clips: [
                ...t.clips,
                {
                  id: videoSourceId,
                  source_id: videoSourceId,
                  start_at: lastVideoClipEnd,
                  duration: durationUs,
                  source_in: 0,
                  source_name: file.name,
                },
              ],
            },
      )

      if (hasAudio) {
        if (!audioTrack) {
          audioTrack = { id: `audio-${seq}`, kind: 'Audio', name: 'Audio dari video', clips: [] }
          nextTracks.push(audioTrack)
        }
        const targetAudioTrackId = audioTrack.id
        const finalTracks = nextTracks.map((t) =>
          t.id !== targetAudioTrackId
            ? t
            : {
                ...t,
                clips: [
                  ...t.clips,
                  {
                    id: audioSourceId,
                    source_id: audioSourceId,
                    start_at: lastVideoClipEnd,
                    duration: durationUs,
                    source_in: 0,
                    source_name: `${file.name} (audio)`,
                  },
                ],
              },
        )
        onChange({ ...project, tracks: finalTracks })
      } else {
        onChange({ ...project, tracks: nextTracks })
      }

      setStatus('idle')
    } catch (err) {
      console.error(err)
      setErrorMessage(err instanceof Error ? err.message : String(err))
      setStatus('error')
    }
  }

  if (!videoTrack) {
    return <p className="video-import__hint">Tambah track Video dulu (tombol "+ Video" di timeline) untuk import video.</p>
  }

  return (
    <div className="video-import">
      <button type="button" onClick={() => inputRef.current?.click()} disabled={status === 'loading'}>
        {status === 'loading' ? 'Memuat video...' : 'Import Video'}
      </button>
      <input ref={inputRef} type="file" accept="video/mp4,video/quicktime,video/webm,video/x-matroska" onChange={handleFileChange} hidden />
      {status === 'error' && <p className="video-import__error">Gagal import video: {errorMessage}</p>}
    </div>
  )
}

export default VideoImport
