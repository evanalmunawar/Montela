import { useRef, useState } from 'react'
import { AudioBufferSource, BufferTarget, CanvasSource, Output, Quality, WebMOutputFormat } from 'mediabunny'
import type { ProjectData } from './timelineTypes'
import { projectDurationUs } from './timelineTypes'
import { importWasm, createRedPng1x1 } from './engineDemoSource'
import { isExportSupported } from './webCodecsSupport'
import { mixdownProjectAudio } from './audioMixdown'

/**
 * Export video (+ audio kalau ada): render SELURUH durasi `project`
 * frame-by-frame lewat engine WASM (reuse pola yang sama seperti
 * EnginePreview: Engine -> renderAt -> RGBA -> canvas) untuk video, dan
 * mixdown semua track Audio jadi satu AudioBuffer (lihat
 * `audioMixdown.ts`) untuk audio, lalu encode jadi satu file WebM
 * (VP9 + Opus) lewat Mediabunny (wrapper di atas WebCodecs API browser)
 * dan trigger download. Kalau tidak ada clip audio sama sekali, audio
 * track di-skip -- export tetap video-only seperti sebelumnya.
 *
 * Kenapa WebM + Mediabunny (bukan ffmpeg.wasm): WebCodecs adalah encoder
 * NATIVE browser (tidak perlu download library encoder ~20-30MB seperti
 * ffmpeg.wasm, dan bisa hardware-accelerated) -- sesuai prinsip "library
 * sendiri dulu" di docs/architecture.md, Mediabunny di sini HANYA berperan
 * sebagai muxer (pembungkus container WebM di atas chunk yang di-encode
 * WebCodecs), bukan encoder/decoder itu sendiri. Konsekuensinya: browser
 * yang tidak mendukung WebCodecs (Safari/Firefox versi lama) tidak bisa
 * export -- dicek lewat `window.VideoEncoder` sebelum mulai, lihat
 * `isExportSupported`.
 *
 * Scope MVP: satu Engine terpisah dibuat khusus untuk export (bukan reuse
 * instance dari EnginePreview) supaya render-semua-frame yang berat/lama
 * tidak bentrok dengan render preview real-time yang jalan di komponen
 * lain. Source yang didaftarkan masih demo ('demo-red') sampai ada UI
 * import media sungguhan.
 */

const FPS = 30
const WIDTH = 64
const HEIGHT = 64

interface ExportButtonProps {
  project: ProjectData
}

function ExportButton({ project }: ExportButtonProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null)
  const [state, setState] = useState<'idle' | 'exporting' | 'error'>('idle')
  const [progress, setProgress] = useState(0)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  async function handleExport() {
    setState('exporting')
    setProgress(0)
    setErrorMessage(null)

    try {
      const wasm = await importWasm()
      const engine = new wasm.Engine(project.name, WIDTH, HEIGHT)
      const redPng = createRedPng1x1()
      engine.registerSource('demo-red', 'png', redPng)
      engine.loadProjectJson(JSON.stringify(project))

      // Dihitung dari data project (projectDurationUs), bukan engine.duration()
      // -- satu sumber kebenaran yang sama dipakai juga oleh PlaybackTransport,
      // dan tidak terikat instance Engine WASM tertentu.
      const durationUs = projectDurationUs(project)
      if (durationUs <= 0) {
        throw new Error('Project kosong (durasi 0), tidak ada yang bisa di-export')
      }

      if (!canvasRef.current) {
        canvasRef.current = document.createElement('canvas')
      }
      const canvas = canvasRef.current
      canvas.width = WIDTH
      canvas.height = HEIGHT
      const ctx = canvas.getContext('2d')
      if (!ctx) throw new Error('canvas 2d context tidak tersedia')

      // Mixdown audio SEBELUM output dibuat: kalau tidak ada clip audio sama
      // sekali (atau semua source belum ter-decode), audioBuffer bernilai
      // null dan audio track di-skip -- export tetap jalan video-only,
      // sama seperti sebelum fitur audio ada.
      const audioBuffer = await mixdownProjectAudio(project, durationUs)

      const output = new Output({
        format: new WebMOutputFormat(),
        target: new BufferTarget(),
      })
      const videoSource = new CanvasSource(canvas, {
        codec: 'vp9',
        quality: new Quality('medium'),
      })
      output.addVideoTrack(videoSource)

      let audioSource: AudioBufferSource | null = null
      if (audioBuffer) {
        audioSource = new AudioBufferSource({ codec: 'opus', quality: new Quality('medium') })
        output.addAudioTrack(audioSource)
      }

      await output.start()

      if (audioSource && audioBuffer) {
        await audioSource.add(audioBuffer)
        audioSource.close()
      }

      const frameDurationUs = 1_000_000 / FPS
      const totalFrames = Math.max(1, Math.ceil(durationUs / frameDurationUs))

      for (let frameIndex = 0; frameIndex < totalFrames; frameIndex++) {
        const positionUs = frameIndex * frameDurationUs
        const rgba = engine.renderAt(positionUs)
        const imageData = new ImageData(new Uint8ClampedArray(rgba), WIDTH, HEIGHT)
        ctx.putImageData(imageData, 0, 0)

        await videoSource.add(frameIndex / FPS, 1 / FPS)
        setProgress((frameIndex + 1) / totalFrames)
      }

      await output.finalize()

      const buffer = output.target.buffer
      if (!buffer) throw new Error('Gagal finalize video (buffer kosong)')

      const blob = new Blob([buffer], { type: output.format.mimeType })
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = `${project.name || 'montela-export'}.webm`
      a.click()
      URL.revokeObjectURL(url)

      setState('idle')
    } catch (err) {
      console.error(err)
      setErrorMessage(err instanceof Error ? err.message : String(err))
      setState('error')
    }
  }

  if (!isExportSupported()) {
    return (
      <p className="export-button__unsupported">
        Export video belum didukung di browser ini (butuh WebCodecs API -- coba Chrome/Edge terbaru).
      </p>
    )
  }

  return (
    <div className="export-button">
      <button onClick={handleExport} disabled={state === 'exporting'} className="export-button__trigger">
        {state === 'exporting' ? `Exporting... ${Math.round(progress * 100)}%` : 'Export Video (.webm)'}
      </button>
      {state === 'error' && <p className="export-button__error">Gagal export: {errorMessage}</p>}
    </div>
  )
}

export default ExportButton
