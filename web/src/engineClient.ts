/**
 * `EngineClient`: lapisan abstraksi di atas engine Rust, supaya UI React
 * yang sama (komponen di `web/src/`) bisa dipakai baik di web (engine lewat
 * WASM, lihat `engineClientWasm.ts`) maupun di desktop (engine lewat Tauri
 * IPC command, lihat `engineClientTauri.ts` -- keputusan arsitektur: native
 * Rust via Tauri command, BUKAN reuse WASM di dalam webview, demi performa
 * export yang berat).
 *
 * Semua method di sini ASYNC (`Promise`), walau implementasi WASM-nya
 * sendiri sinkron (`Engine` WASM punya method yang langsung `return`,
 * bukan `Promise`) -- ini keputusan sadar: IPC Tauri (`invoke()`) SELALU
 * async, jadi interface bersama harus mengikuti sisi yang lebih ketat
 * (async) supaya satu interface bisa diimplementasikan benar oleh KEDUA
 * sisi tanpa trik (mis. melempar error di jalur sinkron). Pemanggil yang
 * sudah terbiasa `await importWasm()` sebelumnya (semua pemanggil saat ini
 * memang begitu) tidak perlu berubah pola, cuma menambah `await` di depan
 * tiap panggilan method.
 *
 * Method yang TIDAK dimasukkan ke interface ini: `projectJson()`,
 * `outputWidth()`, `outputHeight()` -- dicek lewat grep di seluruh
 * `web/src/`, tidak ada satu pun pemanggil yang memakainya saat ini. Kalau
 * nanti dibutuhkan, tinggal ditambahkan ke interface + kedua implementasi.
 *
 * Lifecycle: `free()` WAJIB dipanggil setelah selesai pakai instance,
 * persis seperti WASM `Engine` (reclaim WASM linear memory di sisi web; di
 * sisi Tauri, `free()` memberi tahu backend Rust untuk membuang instance
 * dari registry-nya supaya tidak bocor memori lintas pemanggilan).
 */
export interface EngineClient {
  loadProjectJson(projectJson: string): Promise<void>
  splitClip(trackId: string, clipId: string, splitAtAbsoluteUs: number, newRightClipId: string): Promise<string>
  registerSource(sourceId: string, extension: string, bytes: Uint8Array): Promise<void>
  registerRawRgba(sourceId: string, width: number, height: number, rgba: Uint8Array): Promise<void>
  renderAt(positionUs: number): Promise<Uint8Array>
  free(): Promise<void>

  /**
   * Export project jadi satu file MP4 (H.264+AAC) lewat encoder NATIVE
   * (`export.rs` di engine-core, via `ffmpeg-next`) -- Fase 6. HANYA
   * tersedia di implementasi Tauri (`engineClientTauri.ts`); OPSIONAL
   * (`?`) karena WASM (`engineClientWasm.ts`) tidak mengimplementasikannya
   * sama sekali -- jalur web punya export-nya sendiri lewat
   * Mediabunny/WebCodecs (`ExportButtonWeb.tsx`, tidak lewat
   * `EngineClient` sama sekali, karena encode-nya terjadi di luar engine
   * Rust). `onProgress` dipanggil tiap satu frame video selesai di-encode
   * (lihat `ProgressCallback` di `export.rs`); boleh di-skip sama sekali.
   */
  exportToFile?(outputPath: string, width: number, height: number, fps: number, onProgress?: (frame: number, totalFrames: number) => void): Promise<void>
}

/**
 * Factory satu pintu untuk bikin `EngineClient` baru, dipanggil persis di
 * tempat yang dulu memanggil `new wasm.Engine(name, outputWidth,
 * outputHeight)`. Pemilihan implementasi berdasarkan runtime: kalau
 * `window.__TAURI_INTERNALS__` ada (disuntik otomatis oleh Tauri ke webview
 * desktop), pakai `TauriEngineClient`; kalau tidak, pakai `WasmEngineClient`
 * (browser biasa / dev server web).
 */
export async function createEngineClient(name: string, outputWidth: number, outputHeight: number): Promise<EngineClient> {
  if (isTauriRuntime()) {
    const { createTauriEngineClient } = await import('./engineClientTauri')
    return createTauriEngineClient(name, outputWidth, outputHeight)
  }
  const { createWasmEngineClient } = await import('./engineClientWasm')
  return createWasmEngineClient(name, outputWidth, outputHeight)
}

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}
