import { useEffect, useRef, useState } from 'react'
import type { ProjectData, TimeUs } from './timelineTypes'
import type { EngineClient } from './engineClient'
import { createEngineClient } from './engineClient'
import { createRedPng1x1 } from './engineDemoSource'
import { registerAllImageSourcesTo } from './imageSources'
import { registerActiveVideoFrames } from './videoFrameRegistration'

/**
 * Render satu frame dari `project` (model timeline, lihat `timelineTypes.ts`)
 * lewat engine WASM, gambar hasilnya ke <canvas>.
 *
 * Awalnya ini cuma proof-of-concept dengan project JSON hardcoded internal
 * -- sekarang menerima `project` dari luar (App.tsx) supaya bisa dipakai
 * bersama `Timeline.tsx`: user geser clip di timeline, `project` berubah,
 * komponen ini re-render frame di posisi playhead saat ini.
 *
 * Instance `EngineClient` (WASM di web, Tauri command di desktop -- lihat
 * `engineClient.ts`) & source yang sudah didaftarkan disimpan lewat ref
 * supaya tidak perlu registerSource ulang/buat engine baru tiap kali
 * `project` berubah (register source cuma perlu sekali, render ulang tiap
 * perubahan project/posisi cukup lewat loadProjectJson + renderAt).
 */
interface EnginePreviewProps {
  project: ProjectData
  positionUs: TimeUs
}

function EnginePreview({ project, positionUs }: EnginePreviewProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const engineRef = useRef<EngineClient | null>(null)
  const [status, setStatus] = useState<'loading' | 'ready' | 'error'>('loading')
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  const width = 64
  const height = 64

  // Setup sekali: buat EngineClient, daftarkan source demo.
  useEffect(() => {
    let cancelled = false

    async function setup() {
      try {
        const engine = await createEngineClient(project.name, width, height)
        if (cancelled) return

        const redPng = createRedPng1x1()
        await engine.registerSource('demo-red', 'png', redPng)
        engineRef.current = engine

        setStatus('ready')
      } catch (err) {
        if (cancelled) return
        console.error(err)
        setErrorMessage(err instanceof Error ? err.message : String(err))
        setStatus('error')
      }
    }

    void setup()
    return () => {
      cancelled = true
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- setup Engine sekali saja, tidak perlu ulang tiap project berubah
  }, [])

  // Render ulang tiap kali project (mis. posisi clip digeser di timeline)
  // atau posisi playhead berubah.
  useEffect(() => {
    const engine = engineRef.current
    const canvas = canvasRef.current
    if (!engine || !canvas || status !== 'ready') return

    let cancelled = false

    async function renderFrame() {
      if (!engine || !canvas) return
      try {
        // Register ulang semua source gambar yang sudah di-upload
        // (idempotent) -- source baru bisa muncul kapan saja lewat
        // ImageImport.tsx SETELAH setup awal Engine ini selesai, jadi tidak
        // cukup register sekali saja di effect setup di atas.
        await registerAllImageSourcesTo(engine)
        // Sama untuk video: ambil frame yang tepat dari file video asli
        // untuk clip yang aktif di `positionUs`, lalu register ke Engine
        // lewat registerRawRgba SEBELUM render -- lihat videoFrameRegistration.ts.
        await registerActiveVideoFrames(engine, project, positionUs)
        if (cancelled) return

        await engine.loadProjectJson(JSON.stringify(project))
        const rgba = await engine.renderAt(positionUs)

        canvas.width = width
        canvas.height = height
        const ctx = canvas.getContext('2d')
        if (!ctx) throw new Error('canvas 2d context tidak tersedia')

        const imageData = new ImageData(new Uint8ClampedArray(rgba), width, height)
        ctx.putImageData(imageData, 0, 0)
      } catch (err) {
        if (cancelled) return
        console.error(err)
        setErrorMessage(err instanceof Error ? err.message : String(err))
        setStatus('error')
      }
    }

    void renderFrame()
    return () => {
      cancelled = true
    }
  }, [project, positionUs, status])

  return (
    <div className="engine-preview">
      <canvas ref={canvasRef} className="engine-preview__canvas" />
      {status === 'loading' && <p>Memuat engine...</p>}
      {status === 'error' && <p className="engine-preview__error">Gagal render: {errorMessage}</p>}
    </div>
  )
}

export default EnginePreview
