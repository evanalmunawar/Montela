import { createEngineClient } from './engineClient'
import type { ProjectData } from './timelineTypes'

/**
 * Potong clip `clipId` di track `trackId` jadi dua clip, pada posisi
 * playhead absolut `splitAtAbsoluteUs` -- lewat `EngineClient.splitClip`
 * (lihat `wasm_api.rs::split_clip`, dan padanannya di sisi Tauri), supaya
 * logic reindex keyframe transform/speed/efek & reset transisi di titik
 * potong (yang cukup rumit, lihat `timeline.rs::Clip::split_at`) hanya ada
 * SATU implementasi di Rust, tidak diduplikasi di TypeScript.
 *
 * Operasi ini murni manipulasi metadata timeline (posisi/durasi/keyframe),
 * TIDAK butuh render atau source media apa pun -- jadi dibuat
 * `EngineClient` sekali-pakai di sini (bukan reuse instance milik
 * `EnginePreview.tsx`) yang cuma hidup selama panggilan ini, tanpa
 * `registerSource` sama sekali.
 *
 * Melempar `Error` berbahasa Indonesia yang siap ditampilkan ke user kalau
 * titik potong di luar rentang clip, clip/track tidak ditemukan, dst (lihat
 * `TimelineError` di Rust, yang diserialize jadi string Debug lewat
 * `split_clip`'s `map_err`).
 */
export async function splitClipAtPosition(
  project: ProjectData,
  trackId: string,
  clipId: string,
  splitAtAbsoluteUs: number,
  newRightClipId: string,
): Promise<ProjectData> {
  const engine = await createEngineClient(project.name, 1, 1)
  try {
    await engine.loadProjectJson(JSON.stringify(project))
    const updatedJson = await engine.splitClip(trackId, clipId, splitAtAbsoluteUs, newRightClipId)
    return JSON.parse(updatedJson) as ProjectData
  } catch (err) {
    throw new Error(describeSplitError(err))
  } finally {
    await engine.free()
  }
}

function describeSplitError(err: unknown): string {
  const raw = err instanceof Error ? err.message : String(err)
  if (raw.includes('SplitPointOutsideClip')) {
    return 'Posisi playhead harus berada di DALAM clip (tidak persis di tepi awal/akhir) untuk memotongnya.'
  }
  if (raw.includes('ClipNotFound') || raw.includes('TrackNotFound')) {
    return 'Clip yang dipilih tidak ditemukan -- coba pilih ulang clip-nya.'
  }
  return `Gagal memotong clip: ${raw}`
}
