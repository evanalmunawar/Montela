/**
 * Helper bersama untuk demo/proof-of-concept engine WASM: import dinamis
 * modul WASM, dan source gambar demo (PNG 1x1 merah) yang dipakai baik oleh
 * `EnginePreview` (render ke canvas) maupun `ExportButton` (render semua
 * frame untuk export video) -- supaya project demo yang sama ("demo-red")
 * bisa dipakai konsisten di kedua tempat tanpa duplikasi.
 *
 * Akan diganti/dihapus saat ada UI import media sungguhan (lihat
 * docs/roadmap.md Fase 2).
 */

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
export function importWasm() {
  return import('./wasm/montela_engine')
}

/**
 * PNG 1x1 merah solid (RGBA), di-hardcode sebagai bytes valid untuk demo.
 * Digenerate & diverifikasi round-trip (bukan ditulis manual) dengan:
 *   Pillow: Image.new('RGBA', (1,1), (255,0,0,255)).save(...)
 */
export function createRedPng1x1(): Uint8Array {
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
