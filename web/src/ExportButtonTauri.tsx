import { useState } from 'react'
import type { ProjectData } from './timelineTypes'
import { projectDurationUs } from './timelineTypes'
import { createEngineClient } from './engineClient'
import { createRedPng1x1 } from './engineDemoSource'
import { registerAllImageSourcesTo } from './imageSources'

/**
 * Implementasi export untuk DESKTOP (Tauri) -- dipilih otomatis oleh router
 * `ExportButton.tsx` saat berjalan di dalam Tauri. BEDA TOTAL dari
 * `ExportButtonWeb.tsx` (browser): di sana SELURUH kerja (render-per-frame
 * DAN encode) terjadi di sisi JS/browser lewat WebCodecs/Mediabunny; di
 * sini, cukup satu panggilan `engine.exportToFile(...)` (lihat
 * `EngineClient.exportToFile`, `engineClientTauri.ts`) -- render-per-frame,
 * mixdown audio, encode, DAN mux semuanya dilakukan NATIVE di backend Rust
 * (`export.rs` di engine-core, lewat `ffmpeg-next`), karena
 * WebCodecs/Mediabunny tidak tersedia di webview Tauri (bukan browser
 * penuh), dan tidak ada akses filesystem native dari JS untuk menulis file
 * besar langsung ke disk.
 *
 * Alur: (1) buka native save-file dialog (`@tauri-apps/plugin-dialog`) biar
 * user pilih lokasi & nama file, (2) siapkan sesi engine sama seperti
 * preview biasa (register source, load project), (3) panggil
 * `engine.exportToFile`, yang di baliknya cuma SATU command Tauri
 * (`engine_export`) -- backend Rust yang melakukan seluruh loop
 * render+mixdown+encode+mux secara mandiri, progress dilaporkan balik
 * lewat Tauri event (bukan di-poll).
 *
 * Scope MVP (sama seperti `ExportButtonWeb.tsx`): selalu MP4 (H.264+AAC) --
 * `export.rs` belum punya pilihan container/codec lain (lihat
 * `docs/decisions.md` 2026-12-14, "container tunggal dulu"). Pilihan
 * resolusi & aspect ratio disediakan sama seperti web untuk konsistensi UX,
 * tapi pilihan FORMAT tidak ditampilkan (hanya MP4) karena memang cuma itu
 * yang didukung native saat ini.
 */

const FPS = 30

interface AspectRatioPreset {
  label: string
  ratio: number | null
}

const ASPECT_RATIO_PRESETS: AspectRatioPreset[] = [
  { label: '16:9 (YouTube, landscape)', ratio: 16 / 9 },
  { label: '9:16 (TikTok/Reels/Shorts)', ratio: 9 / 16 },
  { label: '1:1 (Instagram feed)', ratio: 1 },
  { label: 'Custom', ratio: null },
]

interface ResolutionPreset {
  label: string
  longestSide: number
}

const RESOLUTION_PRESETS: ResolutionPreset[] = [
  { label: '720p', longestSide: 1280 },
  { label: '1080p', longestSide: 1920 },
  { label: '4K', longestSide: 3840 },
]

// Sama persis logic `resolutionForPreset` di `ExportButtonWeb.tsx` --
// disalin, bukan di-share lewat import, supaya dua implementasi export
// (web vs Tauri) tetap independen total dan bisa berubah terpisah tanpa
// saling pengaruh (satu-satunya "kesamaan" yang disengaja adalah preset
// aspect ratio/resolusi, demi konsistensi UX, bukan logic export itu sendiri).
function resolutionForPreset(preset: ResolutionPreset, ratio: number): { width: number; height: number } {
  const toEven = (n: number) => Math.max(2, Math.round(n / 2) * 2)
  if (ratio >= 1) {
    const width = preset.longestSide
    const height = toEven(width / ratio)
    return { width, height }
  }
  const height = preset.longestSide
  const width = toEven(height * ratio)
  return { width, height }
}

interface ExportButtonTauriProps {
  project: ProjectData
}

function ExportButtonTauri({ project }: ExportButtonTauriProps) {
  const [state, setState] = useState<'idle' | 'exporting' | 'error'>('idle')
  const [progress, setProgress] = useState(0)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const [aspectRatioIndex, setAspectRatioIndex] = useState(0)
  const [presetIndex, setPresetIndex] = useState(1)
  const [customWidth, setCustomWidth] = useState(1920)
  const [customHeight, setCustomHeight] = useState(1080)
  const isCustomResolution = presetIndex === -1
  const aspectRatio = ASPECT_RATIO_PRESETS[aspectRatioIndex]

  const { width, height } =
    isCustomResolution || aspectRatio.ratio === null
      ? { width: customWidth, height: customHeight }
      : resolutionForPreset(RESOLUTION_PRESETS[presetIndex], aspectRatio.ratio)

  async function handleExport() {
    setState('exporting')
    setProgress(0)
    setErrorMessage(null)

    try {
      if (width <= 0 || height <= 0) {
        throw new Error('Resolusi tidak valid (width/height harus lebih dari 0)')
      }

      const durationUs = projectDurationUs(project)
      if (durationUs <= 0) {
        throw new Error('Project kosong (durasi 0), tidak ada yang bisa di-export')
      }

      // Dialog save-file NATIVE (bukan trigger <a download> seperti web --
      // tidak ada konsep itu di webview Tauri/filesystem OS) lewat plugin
      // resmi Tauri. User bisa cancel (outputPath null) -- tidak dianggap
      // error, cukup kembali ke idle tanpa pesan.
      const { save } = await import('@tauri-apps/plugin-dialog')
      const outputPath = await save({
        defaultPath: `${project.name || 'montela-export'}.mp4`,
        filters: [{ name: 'Video MP4', extensions: ['mp4'] }],
      })
      if (!outputPath) {
        setState('idle')
        return
      }

      // Satu instance EngineClient, dipakai untuk persiapan (register
      // source, load project) DAN export itu sendiri lewat
      // `exportToFile` -- tidak ada handle kedua.
      const engine = await createEngineClient(project.name, width, height)
      try {
        const redPng = createRedPng1x1()
        await engine.registerSource('demo-red', 'png', redPng)
        await registerAllImageSourcesTo(engine)
        // BEDA dari ExportButtonWeb.tsx: tidak ada loop registerActiveVideoFrames
        // per-frame di sini -- source video (kalau ada) didaftarkan lewat
        // path file asli dalam project JSON, dan `FfmpegVideoDecoder`
        // native yang men-decode frame yang tepat per posisi waktu SENDIRI
        // di dalam Rust (lihat `export.rs`), bukan dikirim satu-satu dari JS.
        await engine.loadProjectJson(JSON.stringify(project))

        if (!engine.exportToFile) {
          throw new Error('exportToFile tidak tersedia di runtime ini (seharusnya tidak mungkin terjadi di Tauri)')
        }

        await engine.exportToFile(outputPath, width, height, FPS, (frame, totalFrames) => {
          if (totalFrames > 0) {
            setProgress(frame / totalFrames)
          }
        })
      } finally {
        await engine.free()
      }

      setProgress(1)
      setState('idle')
    } catch (err) {
      console.error(err)
      setErrorMessage(err instanceof Error ? err.message : String(err))
      setState('error')
    }
  }

  return (
    <div className="export-button">
      <div className="export-button__options">
        <label>
          <span>Format</span>
          <select value="mp4" disabled>
            <option value="mp4">MP4 (H.264 + AAC)</option>
          </select>
        </label>

        <label>
          <span>Aspect ratio</span>
          <select
            value={aspectRatioIndex}
            onChange={(e) => setAspectRatioIndex(Number(e.target.value))}
            disabled={state === 'exporting'}
          >
            {ASPECT_RATIO_PRESETS.map((preset, i) => (
              <option key={preset.label} value={i}>
                {preset.label}
              </option>
            ))}
          </select>
        </label>

        <label>
          <span>Resolusi</span>
          <select
            value={presetIndex}
            onChange={(e) => setPresetIndex(Number(e.target.value))}
            disabled={state === 'exporting' || aspectRatio.ratio === null}
          >
            {RESOLUTION_PRESETS.map((preset, i) => {
              const { width: w, height: h } = resolutionForPreset(preset, aspectRatio.ratio ?? 16 / 9)
              return (
                <option key={preset.label} value={i}>
                  {preset.label} ({w}x{h})
                </option>
              )
            })}
            <option value={-1}>Custom...</option>
          </select>
        </label>

        {(isCustomResolution || aspectRatio.ratio === null) && (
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
        {state === 'exporting' ? `Exporting... ${Math.round(progress * 100)}%` : 'Export Video (.mp4)'}
      </button>
      {state === 'error' && <p className="export-button__error">Gagal export: {errorMessage}</p>}
    </div>
  )
}

export default ExportButtonTauri
