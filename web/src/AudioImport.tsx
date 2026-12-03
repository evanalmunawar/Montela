import { useRef, useState } from 'react'
import { registerAudioSource } from './audioSources'
import type { ProjectData } from './timelineTypes'

/**
 * Upload file audio: decode (lihat `audioSources.ts`), lalu tambahkan
 * sebagai clip baru di track Audio PERTAMA yang ada di project (track Audio
 * harus sudah dibuat dulu lewat tombol "+ Audio" di Timeline -- lihat
 * `Timeline.tsx`). Clip baru ditaruh di akhir track (setelah clip terakhir),
 * supaya tidak overlap otomatis.
 *
 * `source_id` dipakai juga sebagai key nama file original (disimpan di
 * field tambahan clip, `source_name`) semata untuk ditampilkan di UI
 * timeline -- BUKAN dipakai Rust/WASM (lihat `ClipData` di timelineTypes.ts,
 * field selain yang dideklarasikan eksplisit dipertahankan apa adanya).
 */
interface AudioImportProps {
  project: ProjectData
  onChange: (project: ProjectData) => void
}

let nextAudioSourceSeq = 1

function AudioImport({ project, onChange }: AudioImportProps) {
  const inputRef = useRef<HTMLInputElement>(null)
  const [status, setStatus] = useState<'idle' | 'decoding' | 'error'>('idle')
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  const audioTrack = project.tracks.find((t) => t.kind === 'Audio')

  async function handleFileChange(event: React.ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0]
    event.target.value = '' // supaya bisa pilih file yang sama lagi nanti
    if (!file || !audioTrack) return

    setStatus('decoding')
    setErrorMessage(null)

    try {
      const sourceId = `audio-${nextAudioSourceSeq++}`
      const audioBuffer = await registerAudioSource(sourceId, file)
      const durationUs = Math.round(audioBuffer.duration * 1_000_000)

      const lastClipEnd = audioTrack.clips.reduce(
        (max, clip) => Math.max(max, clip.start_at + clip.duration),
        0,
      )

      const nextProject: ProjectData = {
        ...project,
        tracks: project.tracks.map((t) =>
          t.id !== audioTrack.id
            ? t
            : {
                ...t,
                clips: [
                  ...t.clips,
                  {
                    id: sourceId,
                    source_id: sourceId,
                    start_at: lastClipEnd,
                    duration: durationUs,
                    source_in: 0,
                    source_name: file.name,
                  },
                ],
              },
        ),
      }
      onChange(nextProject)
      setStatus('idle')
    } catch (err) {
      console.error(err)
      setErrorMessage(err instanceof Error ? err.message : String(err))
      setStatus('error')
    }
  }

  if (!audioTrack) {
    return <p className="audio-import__hint">Tambah track Audio dulu (tombol "+ Audio" di timeline) untuk import audio.</p>
  }

  return (
    <div className="audio-import">
      <button type="button" onClick={() => inputRef.current?.click()} disabled={status === 'decoding'}>
        {status === 'decoding' ? 'Mendecode audio...' : 'Import Audio'}
      </button>
      <input ref={inputRef} type="file" accept="audio/*" onChange={handleFileChange} hidden />
      {status === 'error' && <p className="audio-import__error">Gagal import audio: {errorMessage}</p>}
    </div>
  )
}

export default AudioImport
