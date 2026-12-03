import { useCallback, useRef, useState } from 'react'
import type { ProjectData, TimeUs } from './timelineTypes'
import { clampClipStartAt } from './timelineTypes'

/**
 * UI timeline dasar: menampilkan track & clip dari `ProjectData`, dan
 * mendukung drag horizontal untuk menggeser `start_at` sebuah clip DI DALAM
 * track yang sama (belum mendukung pindah antar track -- lihat
 * `docs/roadmap.md` Fase 1).
 *
 * Drag dibatasi (clamped) supaya clip tidak bisa ditumpuk dengan clip lain
 * di track yang sama, dan tidak bisa ke `start_at` < 0 -- lihat
 * `clampClipStartAt` di `timelineTypes.ts` untuk alasan dipakai clamp-ke-tepi
 * (bukan sekadar tolak pergerakan) supaya drag terasa menempel presisi ke
 * batas clip tetangga, bukan "macet"/melompat. Mengikuti aturan
 * `Clip::overlaps` yang sama persis dengan Rust.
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
  trackId: string
  clipId: string
  pointerId: number
  startPointerX: number
  originalStartAt: TimeUs
}

interface TimelineProps {
  project: ProjectData
  onChange: (project: ProjectData) => void
}

function Timeline({ project, onChange }: TimelineProps) {
  const dragRef = useRef<DragState | null>(null)
  const [draggingClipId, setDraggingClipId] = useState<string | null>(null)

  const handlePointerDown = useCallback(
    (trackId: string, clipId: string, startAt: TimeUs) => (event: React.PointerEvent<HTMLDivElement>) => {
      event.currentTarget.setPointerCapture(event.pointerId)
      dragRef.current = {
        trackId,
        clipId,
        pointerId: event.pointerId,
        startPointerX: event.clientX,
        originalStartAt: startAt,
      }
      setDraggingClipId(clipId)
    },
    [],
  )

  const handlePointerMove = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      const drag = dragRef.current
      if (!drag || drag.pointerId !== event.pointerId) return

      const deltaPx = event.clientX - drag.startPointerX
      const deltaUs = pxToUs(deltaPx)
      const desiredStartAt = Math.max(0, drag.originalStartAt + deltaUs)

      const track = project.tracks.find((t) => t.id === drag.trackId)
      if (!track) return

      const candidateStartAt = clampClipStartAt(track, drag.clipId, desiredStartAt)

      const nextProject: ProjectData = {
        ...project,
        tracks: project.tracks.map((t) =>
          t.id !== drag.trackId
            ? t
            : {
                ...t,
                clips: t.clips.map((c) => (c.id === drag.clipId ? { ...c, start_at: candidateStartAt } : c)),
              },
        ),
      }
      onChange(nextProject)
    },
    [project, onChange],
  )

  const handlePointerUp = useCallback((event: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current
    if (drag && drag.pointerId === event.pointerId) {
      dragRef.current = null
      setDraggingClipId(null)
    }
  }, [])

  return (
    <div className="timeline">
      {project.tracks.map((track) => (
        <div key={track.id} className="timeline__track" style={{ height: TRACK_HEIGHT }}>
          <div className="timeline__track-label">{track.name}</div>
          <div className="timeline__track-lane">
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
                  className={`timeline__clip${draggingClipId === clip.id ? ' timeline__clip--dragging' : ''}`}
                >
                  {clip.source_id}
                </div>
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  )
}

export default Timeline
