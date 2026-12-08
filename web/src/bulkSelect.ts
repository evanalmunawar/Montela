import type { ProjectData, TimeUs } from './timelineTypes'
import { deleteClip, rippleDeleteClip } from './timelineTypes'

/**
 * Operasi massal untuk clip yang dipilih lewat "Mode Pilih Banyak" (lihat
 * `Timeline.tsx`/`Dashboard.tsx`) -- BEDA dari `groupClips.ts`: grup itu
 * permanen (disimpan di data lewat `group_id`, bertahan lintas sesi), bulk
 * selection ini murni state UI SEMENTARA (hanya hidup selama user memilih
 * sebelum menekan satu tombol aksi), tidak pernah ditulis ke `ProjectData`.
 *
 * Refs di sini berupa pasangan `(trackId, clipId)` sama seperti
 * `ClipRef` di `groupClips.ts` -- reuse tipe yang sama supaya kedua modul
 * konsisten (lihat import di `Dashboard.tsx`).
 */

export interface ClipRef {
  trackId: string
  clipId: string
}

/** Hapus ("lift", sisakan gap) SEMUA clip di `refs` sekaligus. Mirror `deleteClip` tapi untuk banyak clip. */
export function bulkDeleteClips(project: ProjectData, refs: ClipRef[]): ProjectData {
  let next = project
  for (const ref of refs) {
    next = deleteClip(next, ref.trackId, ref.clipId)
  }
  return next
}

/**
 * Ripple delete SEMUA clip di `refs` sekaligus. Diterapkan SATU PER SATU
 * (bukan dihitung sekaligus di awal) supaya pergeseran akibat penghapusan
 * clip sebelumnya ikut diperhitungkan saat menghapus clip berikutnya di
 * track yang sama -- persis seperti menekan tombol "Ripple Delete" berkali-
 * kali secara manual, cuma dilakukan otomatis untuk seluruh seleksi.
 */
export function bulkRippleDeleteClips(project: ProjectData, refs: ClipRef[]): ProjectData {
  let next = project
  for (const ref of refs) {
    next = rippleDeleteClip(next, ref.trackId, ref.clipId)
  }
  return next
}

/**
 * Geser SEMUA clip di `refs` sebesar `delta` microseconds sekaligus --
 * ATOMIK (semua anggota divalidasi dulu sebelum ada yang digeser), mirror
 * `moveGroup` di `groupClips.ts` tapi untuk seleksi SEMENTARA (refs
 * sembarang), bukan grup permanen (`group_id`). Anggota seleksi BOLEH saling
 * overlap satu sama lain (sama seperti grup), tapi menolak kalau ada
 * anggota yang hasil geserannya overlap clip LAIN yang bukan anggota
 * seleksi ini. Mengembalikan `project` APA ADANYA kalau delta membuat
 * posisi negatif atau overlap non-anggota.
 */
export function moveBulkSelection(project: ProjectData, refs: ClipRef[], delta: TimeUs): ProjectData {
  if (refs.length === 0) return project
  const memberClipIds = new Set(refs.map((r) => r.clipId))

  // Validasi dulu (atomik): semua anggota harus valid sebelum ada yang digeser.
  for (const track of project.tracks) {
    for (const clip of track.clips) {
      if (!memberClipIds.has(clip.id)) continue
      const newStart = clip.start_at + delta
      if (newStart < 0) return project
      const newEnd = newStart + clip.duration
      const overlapsNonMember = track.clips.some((other) => {
        if (other.id === clip.id || memberClipIds.has(other.id)) return false
        const otherEnd = other.start_at + other.duration
        return newStart < otherEnd && other.start_at < newEnd
      })
      if (overlapsNonMember) return project
    }
  }

  return {
    ...project,
    tracks: project.tracks.map((track) => ({
      ...track,
      clips: track.clips.map((clip) => (memberClipIds.has(clip.id) ? { ...clip, start_at: clip.start_at + delta } : clip)),
    })),
  }
}
