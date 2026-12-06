import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { ProjectData } from './timelineTypes'

/**
 * Hook pengganti `useState<ProjectData>` polos di `Dashboard.tsx`: menambah
 * undo/redo multi-level dan autosave ke `localStorage`, tanpa mengubah
 * kontrak `onChange: (project: ProjectData) => void` yang SEMUA komponen
 * anak (`Timeline.tsx`, `TextEditor.tsx`, `ClipPropertiesPanel.tsx`,
 * `ImageImport.tsx`/`VideoImport.tsx`/`AudioImport.tsx`) sudah pakai --
 * migrasi di `Dashboard.tsx` cukup ganti ISI `onChange`, komponen anak sama
 * sekali tidak disentuh.
 *
 * ## Kenapa coalescing dibutuhkan (bukan cuma push tiap panggilan `update`)
 *
 * `Timeline.tsx::handlePointerMove` memanggil `onChange` di SETIAP event
 * `pointermove` selama drag clip -- puluhan kali per detik. Kalau tiap
 * panggilan itu jadi satu entry undo, satu klik "Undo" cuma mundur beberapa
 * pixel dan drag yang sama butuh puluhan kali undo untuk benar-benar
 * dibatalkan -- pengalaman yang sama sekali tidak berguna (sama kasusnya
 * dengan slider di `ClipPropertiesPanel.tsx`/`KeyframeEditor.tsx`).
 *
 * Solusinya: `update()` meng-coalesce panggilan yang beruntun dalam window
 * waktu pendek (`COALESCE_WINDOW_MS`) jadi SATU entry history -- selama
 * panggilan berikutnya datang sebelum window itu habis, `present` di-REPLACE
 * di tempat (bukan push ke `past`); begitu window habis (diam cukup lama,
 * atau drag/slider yang BEDA dimulai setelah jeda), panggilan berikutnya
 * baru membuka entry history baru. Ini pendekatan umum dipakai editor
 * berbasis undo-stack (mis. Figma) untuk aksi kontinu seperti drag --
 * dipilih dibanding alternatif "tunggu sinyal pointerup eksplisit dari tiap
 * komponen" supaya TIDAK PERLU mengubah `Timeline.tsx`/komponen lain sama
 * sekali untuk kasus pakai saat ini atau nanti (semua pola interaksi
 * kontinu, apapun bentuknya, otomatis tercakup oleh satu mekanisme ini).
 *
 * Konsekuensi: undo di tengah-tengah drag yang masih berlangsung (belum
 * diam `COALESCE_WINDOW_MS`) akan membatalkan SELURUH drag sejauh ini
 * sampai ke state SEBELUM drag dimulai, bukan mundur sedikit -- ini perilaku
 * yang diinginkan (satu drag = satu unit undo).
 */

const COALESCE_WINDOW_MS = 500
const MAX_HISTORY_ENTRIES = 100
const AUTOSAVE_DEBOUNCE_MS = 1000
const STORAGE_KEY = 'montela:project:autosave'

interface HistoryState {
  past: ProjectData[]
  present: ProjectData
  future: ProjectData[]
}

/** Baca project yang di-autosave dari `localStorage`, kalau ada & valid JSON. */
export function loadAutosavedProject(): ProjectData | null {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return null
    return JSON.parse(raw) as ProjectData
  } catch (err) {
    // localStorage bisa diblokir (private browsing ketat) atau isinya
    // corrupt (mis. format lama) -- bukan kegagalan fatal, cukup dianggap
    // tidak ada autosave, pemanggil (Dashboard.tsx) fallback ke demo project.
    console.error('Gagal membaca autosave dari localStorage:', err)
    return null
  }
}

export function useProjectHistory(initialProject: ProjectData) {
  const [state, setState] = useState<HistoryState>({ past: [], present: initialProject, future: [] })
  const lastUpdateAtRef = useRef(0)

  const update = useCallback((next: ProjectData) => {
    const now = Date.now()
    setState((prev) => {
      const withinCoalesceWindow = now - lastUpdateAtRef.current < COALESCE_WINDOW_MS
      if (withinCoalesceWindow) {
        // Masih dalam window drag/slider yang sama -- replace `present` di
        // tempat, `past`/`future` tidak berubah sama sekali.
        return { ...prev, present: next }
      }
      // Window sudah habis (atau ini panggilan `update` pertama) -- buka
      // entry history baru: `present` lama masuk ke `past`, `future`
      // dikosongkan (standar semantik undo/redo: aksi baru menghapus
      // "redo" yang masih tersisa dari undo sebelumnya).
      const nextPast = [...prev.past, prev.present]
      if (nextPast.length > MAX_HISTORY_ENTRIES) nextPast.shift()
      return { past: nextPast, present: next, future: [] }
    })
    lastUpdateAtRef.current = now
  }, [])

  const undo = useCallback(() => {
    setState((prev) => {
      if (prev.past.length === 0) return prev
      const previous = prev.past[prev.past.length - 1]
      return {
        past: prev.past.slice(0, -1),
        present: previous,
        future: [prev.present, ...prev.future],
      }
    })
    // Undo/redo sendiri dianggap "aksi baru" yang menutup window coalescing
    // -- panggilan `update` berikutnya (mis. drag baru) tidak boleh
    // ter-coalesce dengan apapun yang terjadi sebelum undo ini.
    lastUpdateAtRef.current = 0
  }, [])

  const redo = useCallback(() => {
    setState((prev) => {
      if (prev.future.length === 0) return prev
      const next = prev.future[0]
      return {
        past: [...prev.past, prev.present],
        present: next,
        future: prev.future.slice(1),
      }
    })
    lastUpdateAtRef.current = 0
  }, [])

  // Autosave ke localStorage, di-debounce supaya tidak menulis tiap
  // pointermove selama drag (yang juga membebani serialisasi JSON project
  // besar berulang kali) -- cukup tulis setelah project "diam" sejenak.
  useEffect(() => {
    const timer = setTimeout(() => {
      try {
        localStorage.setItem(STORAGE_KEY, JSON.stringify(state.present))
      } catch (err) {
        // Kuota localStorage penuh atau diblokir -- autosave best-effort,
        // tidak menghentikan aplikasi, cukup dicatat ke console.
        console.error('Gagal autosave project ke localStorage:', err)
      }
    }, AUTOSAVE_DEBOUNCE_MS)
    return () => clearTimeout(timer)
  }, [state.present])

  return useMemo(
    () => ({
      project: state.present,
      update,
      undo,
      redo,
      canUndo: state.past.length > 0,
      canRedo: state.future.length > 0,
    }),
    [state.present, update, undo, redo, state.past.length, state.future.length],
  )
}
