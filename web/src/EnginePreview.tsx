import { useEffect, useRef, useState } from 'react'
import type { ProjectData, TimeUs } from './timelineTypes'
import type { Engine } from './wasm/montela_engine'

/**
 * Import dinamis: paket WASM adalah build artifact (lihat package.json
 * `build:wasm`), tidak ada di source control, jadi tidak boleh ada import
 * statis yang bisa gagal resolve sebelum build itu dijalankan.
 *
 * Target wasm-pack yang dipakai adalah "bundler" (lihat package.json), yang
 * tidak punya fungsi init()/default export -- modul WASM-nya dianggap sudah
 * siap pakai begitu diimpor, loading .wasm ditangani otomatis oleh bundler
 * (Vite/Rollup).
 */
function importWasm() {
  return import('./wasm/montela_engine')
}

/**
 * Render satu frame dari `project` (model timeline, lihat `timelineTypes.ts`)
 * lewat engine WASM, gambar hasilnya ke <canvas>.
 *
 * Awalnya ini cuma proof-of-concept dengan project JSON hardcoded internal
 * -- sekarang menerima `project` dari luar (App.tsx) supaya bisa dipakai
 * bersama `Timeline.tsx`: user geser clip di timeline, `project` berubah,
 * komponen ini re-render frame di posisi playhead saat ini.
 *
 * Instance `Engine` WASM & source yang sudah didaftarkan disimpan lewat ref
 * supaya tidak perlu registerSource ulang/buat Engine baru tiap kali
 * `project` berubah (register source cuma perlu sekali, render ulang tiap
 * perubahan project/posisi cukup lewat loadProjectJson + renderAt).
 */
interface EnginePreviewProps {
  project: ProjectData
  positionUs: TimeUs
}

function EnginePreview({ project, positionUs }: EnginePreviewProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const engineRef = useRef<Engine | null>(null)
  const [status, setStatus] = useState<'loading' | 'ready' | 'error'>('loading')
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  const width = 64
  const height = 64

  // Setup sekali: load WASM, buat Engine, daftarkan source demo.
  useEffect(() => {
    let cancelled = false

    async function setup() {
      try {
        const wasm = await importWasm()
        if (cancelled) return

        const engine = new wasm.Engine(project.name, width, height)
        const redPng = createRedPng1x1()
        engine.registerSource('demo-red', 'png', redPng)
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

    try {
      engine.loadProjectJson(JSON.stringify(project))
      const rgba = engine.renderAt(positionUs)

      canvas.width = width
      canvas.height = height
      const ctx = canvas.getContext('2d')
      if (!ctx) throw new Error('canvas 2d context tidak tersedia')

      const imageData = new ImageData(new Uint8ClampedArray(rgba), width, height)
      ctx.putImageData(imageData, 0, 0)
    } catch (err) {
      console.error(err)
      setErrorMessage(err instanceof Error ? err.message : String(err))
      setStatus('error')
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

/**
 * PNG 1x1 merah solid (RGBA), di-hardcode sebagai bytes valid untuk demo.
 * Digenerate & diverifikasi round-trip (bukan ditulis manual) dengan:
 *   Pillow: Image.new('RGBA', (1,1), (255,0,0,255)).save(...)
 */
function createRedPng1x1(): Uint8Array {
  // prettier-ignore
  return new Uint8Array([
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d,
    0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00,
    0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x5e, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x35, 0x06, 0x7b, 0x92, 0x00, 0x00,
    0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
  ])
}

export default EnginePreview
