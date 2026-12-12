import type { EngineClient } from './engineClient'
import { importWasm } from './engineDemoSource'

/**
 * Implementasi `EngineClient` untuk web: bungkus tipis di atas instance
 * `Engine` WASM yang sudah ada (lihat `wasm/montela_engine.d.ts`). Method
 * WASM aslinya sinkron; di sini dibungkus jadi `Promise` yang langsung
 * resolve (lihat komentar di `engineClient.ts` kenapa interface bersama
 * harus async) -- tidak ada perubahan perilaku nyata, cuma bentuk return
 * value.
 */
export async function createWasmEngineClient(name: string, outputWidth: number, outputHeight: number): Promise<EngineClient> {
  const wasm = await importWasm()
  const engine = new wasm.Engine(name, outputWidth, outputHeight)

  return {
    loadProjectJson: async (projectJson) => engine.loadProjectJson(projectJson),
    splitClip: async (trackId, clipId, splitAtAbsoluteUs, newRightClipId) =>
      engine.splitClip(trackId, clipId, splitAtAbsoluteUs, newRightClipId),
    registerSource: async (sourceId, extension, bytes) => engine.registerSource(sourceId, extension, bytes),
    registerRawRgba: async (sourceId, width, height, rgba) => engine.registerRawRgba(sourceId, width, height, rgba),
    renderAt: async (positionUs) => engine.renderAt(positionUs),
    free: async () => engine.free(),
  }
}
