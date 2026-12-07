import type { ProjectData, TimeUs } from './timelineTypes'

/**
 * Padanan TypeScript untuk `group_clips`/`ungroup`/`move_group` di
 * `timeline.rs` (Fase 0, Rust) -- operasinya sesederhana membaca/menulis
 * field `group_id` dan menggeser `start_at`, TIDAK ADA keyframe yang perlu
 * direindex (beda dari split clip), jadi diimplementasikan murni di
 * TypeScript, konsisten dengan pola `deleteClip`/`rippleDeleteClip` di
 * `timelineTypes.ts`, bukan lewat WASM.
 *
 * `refs` berupa pasangan `(trackId, clipId)` -- clip bisa lintas track
 * (mis. video + audio yang mau digabung jadi satu grup, supaya kalau salah
 * satunya digeser di `Timeline.tsx`, yang lain ikut geser otomatis).
 */

export interface ClipRef {
  trackId: string
  clipId: string
}

/** Cari semua `ClipRef` yang jadi anggota `groupId` di seluruh project, mirror `Project::group_members`. */
export function groupMembers(project: ProjectData, groupId: string): ClipRef[] {
  const members: ClipRef[] = []
  for (const track of project.tracks) {
    for (const clip of track.clips) {
      if (clip.group_id === groupId) members.push({ trackId: track.id, clipId: clip.id })
    }
  }
  return members
}

/**
 * Gabungkan `refs` (minimal 2) jadi satu grup ber-`groupId` -- SEMUA clip di
 * `refs` harus ada di project, dan `groupId` TIDAK BOLEH sudah dipakai grup
 * lain yang masih ada (mirror validasi `GroupIdAlreadyExists`/clip hilang di
 * Rust). Mengembalikan `project` APA ADANYA (tanpa perubahan) kalau validasi
 * gagal -- pemanggil (`Dashboard.tsx`) yang menampilkan pesan errornya.
 */
export function groupClips(project: ProjectData, groupId: string, refs: ClipRef[]): { project: ProjectData; error: string | null } {
  if (refs.length < 2) {
    return { project, error: 'Pilih minimal 2 clip untuk digabung jadi grup.' }
  }
  const alreadyUsed = project.tracks.some((t) => t.clips.some((c) => c.group_id === groupId))
  if (alreadyUsed) {
    return { project, error: `ID grup "${groupId}" sudah dipakai grup lain yang masih ada.` }
  }
  const refKeys = new Set(refs.map((r) => `${r.trackId}:${r.clipId}`))
  const allFound = refs.every((r) => project.tracks.some((t) => t.id === r.trackId && t.clips.some((c) => c.id === r.clipId)))
  if (!allFound) {
    return { project, error: 'Salah satu clip yang dipilih tidak ditemukan.' }
  }

  return {
    error: null,
    project: {
      ...project,
      tracks: project.tracks.map((track) => ({
        ...track,
        clips: track.clips.map((clip) => (refKeys.has(`${track.id}:${clip.id}`) ? { ...clip, group_id: groupId } : clip)),
      })),
    },
  }
}

/** Lepaskan semua anggota `groupId` dari grup (set `group_id` jadi `null`), mirror `Project::ungroup`. */
export function ungroupClips(project: ProjectData, groupId: string): ProjectData {
  return {
    ...project,
    tracks: project.tracks.map((track) => ({
      ...track,
      clips: track.clips.map((clip) => (clip.group_id === groupId ? { ...clip, group_id: null } : clip)),
    })),
  }
}

/**
 * Geser SEMUA anggota `groupId` sebesar `delta` microseconds, mirror
 * `Project::move_group`: ATOMIK (semua anggota divalidasi dulu sebelum ada
 * satupun yang digeser) dan menolak kalau ada anggota yang hasil geseran-nya
 * akan overlap clip LAIN yang BUKAN anggota grup yang sama (anggota grup
 * sendiri boleh saling overlap, sama seperti Rust). Mengembalikan `project`
 * APA ADANYA kalau delta akan membuat posisi negatif atau overlap non-anggota.
 */
export function moveGroup(project: ProjectData, groupId: string, delta: TimeUs): ProjectData {
  const members = groupMembers(project, groupId)
  if (members.length === 0) return project
  const memberClipIds = new Set(members.map((m) => m.clipId))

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
