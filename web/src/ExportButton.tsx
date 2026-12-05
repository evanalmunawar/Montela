import { useState } from 'react'
import {
  AudioBufferSource,
  BufferTarget,
  CanvasSource,
  Mp4OutputFormat,
  Output,
  Quality,
  WebMOutputFormat,
  type OutputFormat,
} from 'mediabunny'
import type { ProjectData } from './timelineTypes'
import { projectDurationUs } from './timelineTypes'
import { importWasm, createRedPng1x1 } from './engineDemoSource'
import { registerAllImageSourcesTo } from './imageSources'
import { registerActiveVideoFrames } from './videoFrameRegistration'
import { isExportSupported } from './webCodecsSupport'
import { mixdownProjectAudio } from './audioMixdown'

/**
 * Export video (+ audio kalau ada): render SELURUH durasi `project`
 * frame-by-frame lewat engine WASM (reuse pola yang sama seperti
 * EnginePreview: Engine -> renderAt -> RGBA -> canvas) untuk video, dan
 * mixdown semua track Audio jadi satu AudioBuffer (lihat
 * `audioMixdown.ts`) untuk audio, lalu encode jadi satu file lewat
 * Mediabunny (wrapper di atas WebCodecs API browser) dan trigger download.
 * Kalau tidak ada clip audio sama sekali, audio track di-skip -- export
 * tetap video-only seperti sebelumnya.
 *
 * Kenapa Mediabunny (bukan ffmpeg.wasm): WebCodecs adalah encoder NATIVE
 * browser (tidak perlu download library encoder ~20-30MB seperti
 * ffmpeg.wasm, dan bisa hardware-accelerated) -- sesuai prinsip "library
 * sendiri dulu" di docs/architecture.md, Mediabunny di sini HANYA berperan
 * sebagai muxer (pembungkus container di atas chunk yang di-encode
 * WebCodecs), bukan encoder/decoder itu sendiri. Konsekuensinya: browser
 * yang tidak mendukung WebCodecs (Safari/Firefox versi lama) tidak bisa
 * export -- dicek lewat `window.VideoEncoder` sebelum mulai, lihat
 * `isExportSupported`.
 *
 * Format & resolusi (sebelumnya hardcoded WebM/VP9 64x64): user memilih
 * container (MP4 H.264 atau WebM VP9 -- keduanya didukung Mediabunny tanpa
 * dependency baru, lihat `EXPORT_FORMATS`) dan resolusi (preset 720p/1080p/
 * 4K atau custom, lihat `RESOLUTION_PRESETS`). MP4 pakai codec `avc`+`aac`,
 * WebM pakai `vp9`+`opus` (kombinasi paling kompatibel untuk tiap container,
 * bukan berarti container lain tidak bisa pakai codec lain). Resolusi
 * dikirim langsung ke konstruktor `Engine` WASM (`new Engine(name, width,
 * height)`) yang sudah menerima width/height sebagai parameter -- tidak
 * perlu perubahan apapun di sisi Rust untuk ini.
 *
 * Scope MVP: satu Engine terpisah dibuat khusus untuk export (bukan reuse
 * instance dari EnginePreview) supaya render-semua-frame yang berat/lama
 * tidak bentrok dengan render preview real-time yang jalan di komponen
 * lain. Source yang didaftarkan masih demo ('demo-red') sampai ada UI
 * import media sungguhan.
 */

const FPS = 30

type ExportFormatId = 'mp4' | 'webm'

interface ExportFormatOption {
  id: ExportFormatId
  label: string
  fileExtension: string
  videoCodec: 'avc' | 'vp9'
  audioCodec: 'aac' | 'opus'
  createFormat: () => OutputFormat
}

const EXPORT_FORMATS: ExportFormatOption[] = [
  { id: 'mp4', label: 'MP4 (H.264)', fileExtension: 'mp4', videoCodec: 'avc', audioCodec: 'aac', createFormat: () => new Mp4OutputFormat() },
  { id: 'webm', label: 'WebM (VP9)', fileExtension: 'webm', videoCodec: 'vp9', audioCodec: 'opus', createFormat: () => new WebMOutputFormat() },
]

interface ResolutionPreset {
  label: string
  width: number
  height: number
}

const RESOLUTION_PRESETS: ResolutionPreset[] = [
  { label: '720p (1280x720)', width: 1280, height: 720 },
  { label: '1080p (1920x1080)', width: 1920, height: 1080 },
  { label: '4K (3840x2160)', width: 3840, height: 2160 },
]

interface ExportButtonProps {
  project: ProjectData
}

function ExportButton({ project }: ExportButtonProps) {
  const [state, setState] = useState<'idle' | 'exporting' | 'error'>('idle')
  const [progress, setProgress] = useState(0)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const [formatId, setFormatId] = useState<ExportFormatId>('mp4')
  const [presetIndex, setPresetIndex] = useState(1) // default 1080p
  const [customWidth, setCustomWidth] = useState(1920)
  const [customHeight, setCustomHeight] = useState(1080)
  const isCustomResolution = presetIndex === -1

  const width = isCustomResolution ? customWidth : RESOLUTION_PRESETS[presetIndex].width
  const height = isCustomResolution ? customHeight : RESOLUTION_PRESETS[presetIndex].height

  async function handleExport() {
    setState('exporting')
    setProgress(0)
    setErrorMessage(null)

    try {
      const format = EXPORT_FORMATS.find((f) => f.id === formatId) ?? EXPORT_FORMATS[0]

      if (width <= 0 || height <= 0) {
        throw new Error('Resolusi tidak valid (width/height harus lebih dari 0)')
      }

      const wasm = await importWasm()
      const engine = new wasm.Engine(project.name, width, height)
      const redPng = createRedPng1x1()
      engine.registerSource('demo-red', 'png', redPng)
      registerAllImageSourcesTo(engine)
      engine.loadProjectJson(JSON.stringify(project))

      // Dihitung dari data project (projectDurationUs), bukan engine.duration()
      // -- satu sumber kebenaran yang sama dipakai juga oleh PlaybackTransport,
      // dan tidak terikat instance Engine WASM tertentu.
      const durationUs = projectDurationUs(project)
      if (durationUs <= 0) {
        throw new Error('Project kosong (durasi 0), tidak ada yang bisa di-export')
      }

      // Canvas dibuat baru tiap export (bukan disimpan di ref) supaya selalu
      // cocok dengan resolusi yang dipilih saat ini -- resolusi bisa beda
      // antar klik export, jadi canvas lama ukuran berbeda tidak di-reuse.
      const canvas = document.createElement('canvas')
      canvas.width = width
      canvas.height = height
      const ctx = canvas.getContext('2d')
      if (!ctx) throw new Error('canvas 2d context tidak tersedia')

      // Mixdown audio SEBELUM output dibuat: kalau tidak ada clip audio sama
      // sekali (atau semua source belum ter-decode), audioBuffer bernilai
      // null dan audio track di-skip -- export tetap jalan video-only,
      // sama seperti sebelum fitur audio ada.
      const audioBuffer = await mixdownProjectAudio(project, durationUs)

      const output = new Output({
        format: format.createFormat(),
        target: new BufferTarget(),
      })
      const videoSource = new CanvasSource(canvas, {
        codec: format.videoCodec,
        quality: new Quality('medium'),
      })
      output.addVideoTrack(videoSource)

      let audioSource: AudioBufferSource | null = null
      if (audioBuffer) {
        audioSource = new AudioBufferSource({ codec: format.audioCodec, quality: new Quality('medium') })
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
        // Ambil frame video yang tepat untuk posisi ini dari file video asli
        // dan register ke Engine SEBELUM renderAt -- lihat videoFrameRegistration.ts.
        // Dipanggil tiap frame (beda dari loadProjectJson/registerAllImageSourcesTo
        // yang cukup sekali di atas) karena video, beda dari gambar statis,
        // frame-nya memang berubah tiap posisi waktu.
        await registerActiveVideoFrames(engine, project, positionUs)
        const rgba = engine.renderAt(positionUs)
        const imageData = new ImageData(new Uint8ClampedArray(rgba), width, height)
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
      a.download = `${project.name || 'montela-export'}.${format.fileExtension}`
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
      <div className="export-button__options">
        <label>
          <span>Format</span>
          <select value={formatId} onChange={(e) => setFormatId(e.target.value as ExportFormatId)} disabled={state === 'exporting'}>
            {EXPORT_FORMATS.map((f) => (
              <option key={f.id} value={f.id}>
                {f.label}
              </option>
            ))}
          </select>
        </label>

        <label>
          <span>Resolusi</span>
          <select
            value={presetIndex}
            onChange={(e) => setPresetIndex(Number(e.target.value))}
            disabled={state === 'exporting'}
          >
            {RESOLUTION_PRESETS.map((preset, i) => (
              <option key={preset.label} value={i}>
                {preset.label}
              </option>
            ))}
            <option value={-1}>Custom...</option>
          </select>
        </label>

        {isCustomResolution && (
          <div className="export-button__custom-resolution">
            <label>
              <span>Width</span>
              <input
                type="number"
                min={1}
                value={customWidth}
                onChange={(e) => setCustomWidth(Number(e.target.value) || 1)}
                disabled={state === 'exporting'}
              />
            </label>
            <label>
              <span>Height</span>
              <input
                type="number"
                min={1}
                value={customHeight}
                onChange={(e) => setCustomHeight(Number(e.target.value) || 1)}
                disabled={state === 'exporting'}
              />
            </label>
          </div>
        )}
      </div>

      <button onClick={handleExport} disabled={state === 'exporting'} className="export-button__trigger">
        {state === 'exporting' ? `Exporting... ${Math.round(progress * 100)}%` : `Export Video (.${EXPORT_FORMATS.find((f) => f.id === formatId)?.fileExtension})`}
      </button>
      {state === 'error' && <p className="export-button__error">Gagal export: {errorMessage}</p>}
    </div>
  )
}

export default ExportButton
