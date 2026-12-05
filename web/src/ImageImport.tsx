import { useRef, useState } from 'react'
import { registerImageSource } from './imageSources'
import type { ProjectData } from './timelineTypes'

/**
 * Upload file gambar (PNG/JPG/WebP/GIF/BMP/SVG): simpan bytes-nya di registry
 * (lihat `imageSources.ts` -- decode sesungguhnya terjadi di Rust/WASM, JS
 * hanya membaca bytes mentah), lalu tambahkan sebagai clip baru di track
 * Video PERTAMA yang ada di project (track Video harus sudah ada -- di
 * `createDemoProject` di `Dashboard.tsx` sudah otomatis ada 2, atau lewat
 * tombol "+ Video" di Timeline). Clip baru ditaruh di akhir track (setelah
 * clip terakhir), supaya tidak overlap otomatis. Mirip pola `AudioImport.tsx`.
 *
 * Durasi default: 3 detik (gambar statis tidak punya durasi "alami" seperti
 * audio/video, beda dari `AudioImport.tsx` yang durasinya dari
 * `audioBuffer.duration`) -- bisa digeser/diresize lewat timeline nanti.
 */
interface ImageImportProps {
  project: ProjectData
  onChange: (project: ProjectData) => void
}

const DEFAULT_IMAGE_DURATION_US = 3_000_000

let nextImageSourceSeq = 1

function ImageImport({ project, onChange }: ImageImportProps) {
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
      const sourceId = `image-${nextImageSourceSeq++}`
      await registerImageSource(sourceId, file)

      const lastClipEnd = videoTrack.clips.reduce(
        (max, clip) => Math.max(max, clip.start_at + clip.duration),
        0,
      )

      const nextProject: ProjectData = {
        ...project,
        tracks: project.tracks.map((t) =>
          t.id !== videoTrack.id
            ? t
            : {
                ...t,
                clips: [
                  ...t.clips,
                  {
                    id: sourceId,
                    source_id: sourceId,
                    start_at: lastClipEnd,
                    duration: DEFAULT_IMAGE_DURATION_US,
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

  if (!videoTrack) {
    return <p className="image-import__hint">Tambah track Video dulu (tombol "+ Video" di timeline) untuk import gambar.</p>
  }

  return (
    <div className="image-import">
      <button type="button" onClick={() => inputRef.current?.click()} disabled={status === 'loading'}>
        {status === 'loading' ? 'Memuat gambar...' : 'Import Gambar'}
      </button>
      <input ref={inputRef} type="file" accept="image/png,image/jpeg,image/webp,image/gif,image/bmp,image/svg+xml" onChange={handleFileChange} hidden />
      {status === 'error' && <p className="image-import__error">Gagal import gambar: {errorMessage}</p>}
    </div>
  )
}

export default ImageImport
