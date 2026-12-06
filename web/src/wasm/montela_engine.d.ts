/**
 * Deklarasi tipe untuk binding WASM hasil `wasm-pack build`
 * (lihat `package.json` script `build:wasm`).
 *
 * File `.js`/`.wasm` nyata di-generate ke folder ini oleh wasm-pack dan
 * TIDAK dicommit ke git (lihat `.gitignore` root) -- itu build artifact.
 * File `.d.ts` INI dicommit (dikecualikan lewat negation pattern di
 * `.gitignore`), supaya TypeScript/editor tidak gagal resolve modul
 * `./wasm/montela_engine` sebelum `npm run build:wasm` pernah dijalankan
 * sama sekali (termasuk saat `npm run dev` pertama kali, atau saat editor
 * membuka project ini) -- `moduleResolution: "bundler"` + ambient
 * `declare module` dengan path relatif ternyata tidak reliable diresolve
 * TypeScript untuk dynamic import, jadi file nyata di path ini yang
 * dipakai.
 *
 * wasm-pack akan MENIMPA file ini dengan versi yang lebih akurat setiap
 * kali `build:wasm` dijalankan (keduanya mendeskripsikan API yang sama,
 * cuma hasil wasm-pack auto-generated dan lebih detail soal memory/ptr).
 * Kalau API `#[wasm_bindgen]` di `wasm_api.rs` berubah, sinkronkan juga
 * bentuk kelas `Engine` di bawah ini secara manual.
 */

// Target wasm-pack yang dipakai adalah "bundler" -- tidak ada fungsi
// init()/default export, modul dianggap siap pakai begitu diimpor (loading
// .wasm ditangani otomatis oleh bundler).
export class Engine {
  constructor(name: string, outputWidth: number, outputHeight: number)
  loadProjectJson(projectJson: string): void
  projectJson(): string
  splitClip(trackId: string, clipId: string, splitAtAbsoluteUs: number, newRightClipId: string): string
  registerSource(sourceId: string, extension: string, bytes: Uint8Array): void
  registerRawRgba(sourceId: string, width: number, height: number, rgba: Uint8Array): void
  renderAt(positionUs: number): Uint8Array
  outputWidth(): number
  outputHeight(): number
  duration(): number
  free(): void
}
