import type { EngineClient } from './engineClient'

/**
 * Implementasi `EngineClient` untuk desktop: tiap method memanggil
 * `#[tauri::command]` di Rust lewat `invoke()` (lihat rencana
 * `desktop/src-tauri/src/engine_commands.rs`, akan dibuat menyusul).
 *
 * Engine Rust di sisi Tauri TIDAK bisa dikirim lewat IPC sebagai objek JS
 * biasa (beda dengan WASM yang hidup di linear memory yang sama dengan JS),
 * jadi instance-nya disimpan di backend dalam sebuah registry
 * (`State<Mutex<HashMap<u32, MontelaEngine>>>` atau serupa), dan sisi web
 * cuma pegang `handle: number` (id numerik) untuk merujuk ke instance itu
 * di panggilan-panggilan berikutnya -- mirip pola "handle" lazim pada
 * FFI/IPC lintas proses.
 *
 * `renderAt` mengembalikan `Uint8Array` RGBA mentah lewat
 * `tauri::ipc::Response::new(bytes)` di sisi Rust (BUKAN `Vec<u8>` biasa
 * yang akan di-serialize jadi JSON array of numbers oleh serde -- lambat
 * untuk frame besar, lihat riset Tauri v2 IPC binary response), supaya
 * transfer frame (bisa beberapa MB) tetap efisien; `invoke()` di sisi JS
 * menerima `ArrayBuffer` untuk response jenis ini.
 *
 * `registerSource`/`registerRawRgba` mengirim bytes sebagai `number[]`
 * biasa (lewat serde JSON) -- bukan optimal untuk file besar, tapi
 * konsisten dengan performa yang "cukup baik" dulu sebelum dioptimasi lebih
 * lanjut; revisi berikutnya bisa pakai `ipc::Request` dengan raw bytes
 * kalau terbukti jadi bottleneck nyata (prinsip yang sama dipakai di
 * keputusan "armeabi-v7a ditunggu sampai ada data user nyata").
 */

interface InvokeFn {
  <T>(cmd: string, args?: Record<string, unknown>): Promise<T>
}

async function getInvoke(): Promise<InvokeFn> {
  const mod = await import('@tauri-apps/api/core')
  return mod.invoke as InvokeFn
}

export async function createTauriEngineClient(name: string, outputWidth: number, outputHeight: number): Promise<EngineClient> {
  const invoke = await getInvoke()
  const handle = await invoke<number>('engine_new', { name, outputWidth, outputHeight })

  return {
    loadProjectJson: (projectJson) => invoke<void>('engine_load_project_json', { handle, projectJson }),

    splitClip: (trackId, clipId, splitAtAbsoluteUs, newRightClipId) =>
      invoke<string>('engine_split_clip', { handle, trackId, clipId, splitAtAbsoluteUs, newRightClipId }),

    registerSource: (sourceId, extension, bytes) =>
      invoke<void>('engine_register_source', { handle, sourceId, extension, bytes: Array.from(bytes) }),

    registerRawRgba: (sourceId, width, height, rgba) =>
      invoke<void>('engine_register_raw_rgba', { handle, sourceId, width, height, rgba: Array.from(rgba) }),

    renderAt: async (positionUs) => {
      const buffer = await invoke<ArrayBuffer>('engine_render_at', { handle, positionUs })
      return new Uint8Array(buffer)
    },

    free: () => invoke<void>('engine_free', { handle }),

    exportToFile: async (outputPath, width, height, fps, onProgress) => {
      // `handle` dari closure di atas (sama instance yang dipakai method
      // lain) -- TIDAK perlu bikin instance Engine kedua, beda dari
      // pendekatan awal yang sempat dicoba (lihat riwayat commit), yang
      // malah bikin dua handle terpisah hanya karena method ini tidak ada
      // di interface `EngineClient` saat itu.
      let unlisten: (() => void) | null = null
      if (onProgress) {
        const { listen } = await import('@tauri-apps/api/event')
        unlisten = await listen<{ handle: number; frame: number; total_frames: number }>('export-progress', (event) => {
          if (event.payload.handle !== handle) return
          onProgress(event.payload.frame, event.payload.total_frames)
        })
      }
      try {
        await invoke<void>('engine_export', { handle, outputPath, width, height, fps })
      } finally {
        unlisten?.()
      }
    },
  }
}
