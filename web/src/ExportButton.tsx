import { lazy, Suspense } from 'react'
import type { ProjectData } from './timelineTypes'

/**
 * Router kecil: pilih implementasi export sesuai runtime, SAMA pola seperti
 * `engineClient.ts::createEngineClient` (deteksi `__TAURI_INTERNALS__`).
 * Dua implementasi (`ExportButtonWeb.tsx`/`ExportButtonTauri.tsx`) sengaja
 * TOTAL terpisah, bukan satu komponen dengan banyak `if` di dalamnya --
 * `ExportButtonWeb.tsx` mengimpor `mediabunny` (dependency besar, browser
 * only) yang tidak relevan sama sekali di Tauri, dan sebaliknya
 * `ExportButtonTauri.tsx` memakai `@tauri-apps/plugin-dialog` yang tidak
 * ada gunanya di web biasa -- `lazy()` + deteksi runtime di sini memastikan
 * HANYA satu dari keduanya yang benar-benar di-bundle/dieksekusi pada satu
 * waktu di satu platform (code-splitting otomatis lewat dynamic import).
 */

const ExportButtonWeb = lazy(() => import('./ExportButtonWeb'))
const ExportButtonTauri = lazy(() => import('./ExportButtonTauri'))

interface ExportButtonProps {
  project: ProjectData
}

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

export default function ExportButton({ project }: ExportButtonProps) {
  const Impl = isTauriRuntime() ? ExportButtonTauri : ExportButtonWeb
  return (
    <Suspense fallback={null}>
      <Impl project={project} />
    </Suspense>
  )
}
