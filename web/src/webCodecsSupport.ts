/**
 * Cek dukungan WebCodecs API di browser ini. Dipisah ke file sendiri (bukan
 * di dalam ExportButton.tsx) supaya ExportButton.tsx cuma meng-export
 * komponen React -- menjaga React Fast Refresh tetap optimal (lint
 * react/only-export-components).
 */
export function isExportSupported(): boolean {
  return typeof window !== 'undefined' && 'VideoEncoder' in window
}
