import { useCallback, useRef, useState } from 'react'
import type { ProjectData, TimeUs, TrackData, TrackKind } from './timelineTypes'
import { clampClipStartAt } from './timelineTypes'

/**
 * UI timeline: menampilkan track & clip dari `ProjectData`, mendukung:
 * - drag horizontal untuk menggeser `start_at` sebuah clip di dalam track
 *   yang sama (snap presisi ke tepi clip tetangga, lihat `clampClipStartAt`)
 * - drag vertikal untuk MEMINDAHKAN clip ke track lain (lihat
 *   `findTrackIdAtPointerY` & penanganannya di `handlePointerMove`)
 * - tambah track baru (pilih kind Video/Audio/Text) dan hapus track
 *
 * Pakai Pointer Events (bukan native HTML5 Drag and Drop API) supaya lebih
 * mudah mengontrol posisi kontinu dalam piksel dan konversinya ke
 * microseconds, tanpa keterbatasan ghost-image/drop-target bawaan HTML5 DnD.
 */

const PIXELS_PER_SECOND = 60
const TRACK_HEIGHT = 56

function usToPx(us: TimeUs): number {
  return (us / 1_000_000) * PIXELS_PER_SECOND
}

function pxToUs(px: number): TimeUs {
  return Math.round((px / PIXELS_PER_SECOND) * 1_000_000)
}

interface DragState {
  originTrackId: string
  clipId: string
  pointerId: number
  startPointerX: number
  originalStartAt: TimeUs
}

interface TimelineProps {
  project: ProjectData
  onChange: (project: ProjectData) => void
}

let nextTrackSeq = 1

function Timeline({ project, onChange }: TimelineProps) {
  const dragRef = useRef<DragState | null>(null)
  const [draggingClipId, setDraggingClipId] = useState<string | null>(null)
  // Posisi track lane (id -> bounding rect) dikumpulkan tiap pointer move
  // lewat ref callback, dipakai untuk menentukan track mana yang ada di
  // bawah kursor saat drag vertikal (pindah track) -- lihat
  // `findTrackIdAtPointerY`.
  const laneRectsRef = useRef<Map<string, DOMRect>>(new Map())

  const registerLaneRef = useCallback(
    (trackId: string) => (el: HTMLDivElement | null) => {
      if (el) {
        laneRectsRef.current.set(trackId, el.getBoundingClientRect())
      } else {
        laneRectsRef.current.delete(trackId)
      }
    },
    [],
  )

  const findTrackIdAtPointerY = useCallback((clientY: number): string | null => {
    for (const [trackId, rect] of laneRectsRef.current) {
      if (clientY >= rect.top && clientY <= rect.bottom) return trackId
    }
    return null
  }, [])

  const handlePointerDown = useCallback(
    (trackId: string, clipId: string, startAt: TimeUs) => (event: React.PointerEvent<HTMLDivElement>) => {
      event.currentTarget.setPointerCapture(event.pointerId)
      // Refresh posisi semua lane di awal drag (bisa berubah kalau timeline
      // baru di-scroll/track ditambah sejak render terakhir).
      for (const trackId of project.tracks.map((t) => t.id)) {
        const el = document.querySelector<HTMLDivElement>(`[data-track-lane="${trackId}"]`)
        if (el) laneRectsRef.current.set(trackId, el.getBoundingClientRect())
      }
      dragRef.current = {
        originTrackId: trackId,
        clipId,
        pointerId: event.pointerId,
        startPointerX: event.clientX,
        originalStartAt: startAt,
      }
      setDraggingClipId(clipId)
    },
    [project.tracks],
  )

  const handlePointerMove = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      const drag = dragRef.current
      if (!drag || drag.pointerId !== event.pointerId) return

      const sourceTrack = project.tracks.find((t) => t.id === drag.originTrackId)
      const clip = sourceTrack?.clips.find((c) => c.id === drag.clipId)
      if (!sourceTrack || !clip) return

      const deltaPx = event.clientX - drag.startPointerX
      const deltaUs = pxToUs(deltaPx)
      const desiredStartAt = Math.max(0, drag.originalStartAt + deltaUs)

      // Track tujuan: track yang ada di bawah kursor saat ini, kalau tidak
      // ketemu (kursor di luar semua lane) tetap pakai track asal clip
      // (drag.originTrackId), BUKAN track tempat clip berada sekarang
      // (which, setelah pindah, sudah berubah) -- supaya kalau kursor
      // kembali ke track asal, clip juga kembali, bukan nyangkut di track
      // yang terakhir sempat disinggahi.
      const targetTrackId = findTrackIdAtPointerY(event.clientY) ?? drag.originTrackId
      const targetTrack = project.tracks.find((t) => t.id === targetTrackId) ?? sourceTrack

      const isSameTrack = targetTrack.id === sourceTrack.id
      // Saat mengevaluasi constraint overlap di track tujuan: kalau pindah
      // track, clip ini belum ada di sana sama sekali, jadi tidak perlu
      // exclude id-nya sendiri (clampClipStartAt sudah menangani "exclude
      // by id" dengan aman walau id tidak ditemukan di track tujuan).
      const candidateStartAt = clampClipStartAt(targetTrack, clip.id, desiredStartAt)

      const nextProject: ProjectData = {
        ...project,
        tracks: project.tracks.map((t) => {
          if (isSameTrack) {
            if (t.id !== sourceTrack.id) return t
            return {
              ...t,
              clips: t.clips.map((c) => (c.id === clip.id ? { ...c, start_at: candidateStartAt } : c)),
            }
          }
          if (t.id === sourceTrack.id) {
            return { ...t, clips: t.clips.filter((c) => c.id !== clip.id) }
          }
          if (t.id === targetTrack.id) {
            return { ...t, clips: [...t.clips, { ...clip, start_at: candidateStartAt }] }
          }
          return t
        }),
      }
      onChange(nextProject)

      // Drag berikutnya harus dihitung dari track yang sekarang jadi rumah
      // clip ini, supaya delta horizontal tetap benar kalau clip sudah
      // pindah track.
      dragRef.current = {
        ...drag,
        originTrackId: targetTrack.id,
        startPointerX: event.clientX,
        originalStartAt: candidateStartAt,
      }
    },
    [project, onChange, findTrackIdAtPointerY],
  )

  const handlePointerUp = useCallback((event: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current
    if (drag && drag.pointerId === event.pointerId) {
      dragRef.current = null
      setDraggingClipId(null)
    }
  }, [])

  const handleAddTrack = useCallback(
    (kind: TrackKind) => {
      const id = `track-${nextTrackSeq++}`
      const newTrack: TrackData = { id, kind, name: `${kind} ${project.tracks.length + 1}`, clips: [] }
      onChange({ ...project, tracks: [...project.tracks, newTrack] })
    },
    [project, onChange],
  )

  const handleRemoveTrack = useCallback(
    (trackId: string) => {
      onChange({ ...project, tracks: project.tracks.filter((t) => t.id !== trackId) })
    },
    [project, onChange],
  )

  return (
    <div className="timeline">
      {project.tracks.map((track) => (
        <div key={track.id} className="timeline__track" style={{ height: TRACK_HEIGHT }}>
          <div className="timeline__track-label">
            <span>{track.name}</span>
            <button
              type="button"
              className="timeline__track-remove"
              onClick={() => handleRemoveTrack(track.id)}
              aria-label={`Hapus track ${track.name}`}
              title={`Hapus track ${track.name}`}
            >
              ×
            </button>
          </div>
          <div className="timeline__track-lane" data-track-lane={track.id} ref={registerLaneRef(track.id)}>
            {track.clips.map((clip) => (
              // Wrapper luar: hitbox drag & posisi sesungguhnya (left/width
              // persis dari data start_at/duration, TANPA inset) -- supaya
              // logic drag/snap (clampClipStartAt) selalu akurat terhadap
              // posisi data asli. Kotak visual (.timeline__clip, di dalam)
              // dikasih sedikit inset kiri-kanan supaya ada celah terlihat
              // antar clip yang menempel pas (start_at bersebelahan persis),
              // karena tanpa celah ini border dua clip yang numpuk jadi
              // kelihatan menyatu/overlap padahal datanya sudah benar.
              <div
                key={clip.id}
                className={`timeline__clip-hitbox${draggingClipId === clip.id ? ' timeline__clip-hitbox--dragging' : ''}`}
                style={{
                  left: usToPx(clip.start_at),
                  width: usToPx(clip.duration),
                }}
                onPointerDown={handlePointerDown(track.id, clip.id, clip.start_at)}
                onPointerMove={handlePointerMove}
                onPointerUp={handlePointerUp}
              >
                <div
                  className={`timeline__clip timeline__clip--${track.kind.toLowerCase()}${draggingClipId === clip.id ? ' timeline__clip--dragging' : ''}`}
                >
                  {typeof clip.source_name === 'string' ? clip.source_name : clip.source_id}
                </div>
              </div>
            ))}
          </div>
        </div>
      ))}

      <div className="timeline__add-track">
        <span>Tambah track:</span>
        <button type="button" onClick={() => handleAddTrack('Video')}>
          + Video
        </button>
        <button type="button" onClick={() => handleAddTrack('Audio')}>
          + Audio
        </button>
        <button type="button" onClick={() => handleAddTrack('Text')}>
          + Teks
        </button>
      </div>
    </div>
  )
}

export default Timeline
