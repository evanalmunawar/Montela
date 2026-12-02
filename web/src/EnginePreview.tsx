import { useEffect, useRef, useState } from 'react'

/**
 * Proof-of-concept end-to-end: load engine WASM, render satu frame lewat
 * compositor, gambar hasilnya ke <canvas>.
 *
 * Ini bukan UI editor sungguhan (belum ada timeline/drag-drop, lihat
 * roadmap Fase 1) -- cuma pembuktian bahwa rantai
 * Rust (wasm_api.rs) -> wasm-pack -> import JS -> <canvas> benar-benar
 * jalan, sebelum UI timeline dibangun di atasnya.
 */
function EnginePreview() {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const [status, setStatus] = useState<'loading' | 'ready' | 'error'>('loading')
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  useEffect(() => {
    let cancelled = false

    async function run() {
      try {
        // Import dinamis: paket WASM adalah build artifact (lihat
        // package.json `build:wasm`), tidak ada di source control, jadi
        // tidak boleh ada import statis yang bisa gagal resolve sebelum
        // build itu dijalankan.
        //
        // Target wasm-pack yang dipakai adalah "bundler" (lihat
        // package.json), yang tidak punya fungsi init()/default export --
        // modul WASM-nya dianggap sudah siap pakai begitu diimpor, loading
        // .wasm ditangani otomatis oleh bundler (Vite/Rollup).
        const wasm = await import('./wasm/montela_engine')

        if (cancelled) return

        const width = 64
        const height = 64
        const engine = new wasm.Engine('Preview Test', width, height)

        // Gambar 1x1 merah di-generate langsung sebagai bytes PNG minimal,
        // didaftarkan sebagai source, lalu dipasang jadi satu clip supaya
        // ada sesuatu yang bisa dirender (bukan cuma frame transparan kosong).
        const redPng = createRedPng1x1()
        engine.registerSource('demo-red', 'png', redPng)

        const projectJson = JSON.stringify({
          name: 'Preview Test',
          tracks: [
            {
              id: 'v1',
              kind: 'Video',
              name: 'Video 1',
              clips: [{ id: 'c1', source_id: 'demo-red', start_at: 0, duration: 1_000_000, source_in: 0 }],
            },
          ],
        })
        engine.loadProjectJson(projectJson)

        const rgba = engine.renderAt(0)

        const canvas = canvasRef.current
        if (!canvas) return
        canvas.width = width
        canvas.height = height
        const ctx = canvas.getContext('2d')
        if (!ctx) throw new Error('canvas 2d context tidak tersedia')

        const imageData = new ImageData(new Uint8ClampedArray(rgba), width, height)
        ctx.putImageData(imageData, 0, 0)

        setStatus('ready')
      } catch (err) {
        if (cancelled) return
        console.error(err)
        setErrorMessage(err instanceof Error ? err.message : String(err))
        setStatus('error')
      }
    }

    void run()
    return () => {
      cancelled = true
    }
  }, [])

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
