import { useCallback, useRef, useState } from 'react'
import type { ProjectData, TimeUs, TrackData, TrackKind } from './timelineTypes'
import { clampClipStartAt, moveTrack } from './timelineTypes'
import { moveGroup } from './groupClips'
import { moveBulkSelection } from './bulkSelect'
import { detectFadeInUs, detectFadeOutUs, setFadeIn, setFadeOut } from './audioFade'
import { animatedValueAt } from './timelineTypes'
import AudioWaveform from './AudioWaveform'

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
// Radius snap dalam piksel layar (bukan microseconds) -- supaya "terasa"
// konsisten di berbagai level zoom timeline nanti (saat ini zoom masih
// tetap/PIXELS_PER_SECOND konstan, tapi menghitung dari piksel tetap benar
// kalau zoom ditambahkan belakangan).
const SNAP_RADIUS_PX = 8

function snapRadiusUs(): TimeUs {
  return pxToUs(SNAP_RADIUS_PX)
}

function usToPx(us: TimeUs): number {
  return (us / 1_000_000) * PIXELS_PER_SECOND
}

function pxToUs(px: number): TimeUs {
  return Math.round((px / PIXELS_PER_SECOND) * 1_000_000)
}

/**
 * Semua titik waktu yang clip boleh "menempel" saat di-drag: tepi (start &
 * end) semua clip LAIN di seluruh project (lintas track -- supaya align
 * antar track terasa, bukan cuma dalam satu track), posisi playhead, dan
 * titik 0 (awal timeline). `excludeClipId` mengecualikan clip yang sedang
 * di-drag sendiri (tepinya sendiri bukan target snap yang berguna).
 */
function collectSnapTargets(project: ProjectData, positionUs: TimeUs, excludeClipId: string): TimeUs[] {
  const targets = new Set<TimeUs>([0, positionUs])
  for (const track of project.tracks) {
    for (const clip of track.clips) {
      if (clip.id === excludeClipId) continue
      targets.add(clip.start_at)
      targets.add(clip.start_at + clip.duration)
    }
  }
  return Array.from(targets)
}

/**
 * Cari titik snap terdekat (dalam `snapRadiusUs()`) untuk SALAH SATU dari
 * dua tepi clip (`candidateStart` atau `candidateStart + duration`), lalu
 * kembalikan `start_at` hasil snap -- supaya ujung AWAL maupun ujung AKHIR
 * clip yang di-drag sama-sama bisa "menempel" (user sering ingin ujung
 * akhir pas ke suatu titik, bukan cuma awalnya).
 *
 * Kalau kedua tepi punya kandidat snap dalam radius, pilih yang jaraknya
 * (dalam microseconds mentah terhadap posisi SEBELUM snap) paling dekat --
 * supaya tidak ambigu ujung mana yang "menang" ketika dua-duanya masuk
 * radius sekaligus (kasus langka, tapi tetap harus deterministik).
 */
function snapStartAt(candidateStart: TimeUs, duration: TimeUs, snapTargets: TimeUs[]): TimeUs {
  const radius = snapRadiusUs()
  const candidateEnd = candidateStart + duration

  let best: { startAt: TimeUs; distance: TimeUs } | null = null
  for (const target of snapTargets) {
    const distanceToStart = Math.abs(candidateStart - target)
    if (distanceToStart <= radius && (!best || distanceToStart < best.distance)) {
      best = { startAt: target, distance: distanceToStart }
    }
    const distanceToEnd = Math.abs(candidateEnd - target)
    if (distanceToEnd <= radius && (!best || distanceToEnd < best.distance)) {
      best = { startAt: target - duration, distance: distanceToEnd }
    }
  }
  return best ? best.startAt : candidateStart
}

interface DragState {
  originTrackId: string
  clipId: string
  pointerId: number
  startPointerX: number
  originalStartAt: TimeUs
  /** Ctrl/Cmd ditekan saat pointerdown -- dicek lagi di pointerup untuk
   * memutuskan apakah ini toggle seleksi grup (lihat
   * `onToggleGroupSelection`) alih-alih seleksi biasa (`onSelectClip`). */
  isGroupSelectModifier: boolean
}

/**
 * Drag bersama untuk seleksi massal ("Mode Pilih Banyak", lihat
 * `bulkSelectionMode` prop) -- state TERPISAH dari `DragState` single-clip di
 * atas, karena semantiknya beda: tidak ada pindah track/snapping (mirror
 * drag grup di `groupClips.ts`, cuma geser horizontal murni), dan yang
 * digeser adalah SELURUH `bulkSelection` sekaligus lewat `moveBulkSelection`,
 * bukan satu clip.
 */
interface BulkDragState {
  pointerId: number
  startPointerX: number
  /** `start_at` ASLI clip yang disentuh (anchor) saat drag dimulai -- dipakai
   * untuk menghitung delta yang konsisten tiap pointermove, sama seperti
   * `originalStartAt` di `DragState`. */
  anchorOriginalStartAt: TimeUs
  anchorClipId: string
}

/**
 * Drag handle fade in/out (Fase 3.3, hanya clip di track Audio) --
 * TERPISAH dari `DragState`/`BulkDragState` karena semantiknya beda total:
 * yang digeser bukan POSISI clip, melainkan LEBAR fade (durasi keyframe
 * volume naik/turun di ujung clip) -- lihat `audioFade.ts` untuk representasi
 * datanya (2 keyframe volume, bukan field durasi terpisah).
 */
interface FadeDragState {
  pointerId: number
  trackId: string
  clipId: string
  edge: 'in' | 'out'
  startPointerX: number
  /** Durasi fade ASLI (sebelum drag ini) dalam microdetik, dipakai sebagai
   * titik awal perhitungan delta tiap pointermove. */
  originalFadeUs: TimeUs
}

interface TimelineProps {
  project: ProjectData
  onChange: (project: ProjectData) => void
  /** Posisi playhead saat ini -- dipakai sebagai salah satu titik snap saat
   * drag clip (lihat `collectSnapTargets`), supaya clip bisa "menempel"
   * persis ke playhead, bukan cuma ke tepi clip lain. */
  positionUs: TimeUs
  /** Dipanggil saat user mengklik sebuah clip (tanpa menggesernya) -- dipakai
   * `Dashboard.tsx` untuk membuka panel edit `TextEditor.tsx` ketika clip
   * yang diklik ada di track Text. */
  onSelectClip?: (selection: { trackId: string; clipId: string }) => void
  /** Set clip id yang sedang dipilih untuk operasi Group (lihat
   * `Dashboard.tsx`/`groupClips.ts`) -- dirender dengan highlight beda dari
   * clip yang sudah jadi anggota grup (`clip.group_id`). */
  groupSelection?: Set<string>
  /** Ctrl/Cmd+klik sebuah clip memanggil ini (toggle masuk/keluar seleksi
   * grup) alih-alih `onSelectClip` biasa -- supaya memilih banyak clip untuk
   * digabung tidak bentrok dengan klik biasa (buka editor properti). */
  onToggleGroupSelection?: (selection: { trackId: string; clipId: string }) => void
  /** Mode "Pilih Banyak" aktif (toggle lewat tombol di `Dashboard.tsx`) --
   * selama aktif, klik/tap clip APAPUN langsung toggle masuk/keluar
   * `bulkSelection` (TIDAK membuka editor properti/Ctrl+klik grup), supaya
   * jalan tanpa modifier key sama sekali (perlu untuk mobile, yang tidak
   * punya Shift/Ctrl). */
  bulkSelectionMode?: boolean
  /** Set clip id yang sedang terpilih untuk operasi massal (hapus/ripple
   * delete/geser bersama, lihat `bulkSelect.ts`) -- seleksi SEMENTARA murni
   * UI, tidak pernah ditulis ke `ProjectData` (beda dari `group_id` yang
   * permanen). */
  bulkSelection?: Set<string>
  /** Dipanggil saat clip di-klik/tap selagi `bulkSelectionMode` aktif. */
  onToggleBulkSelection?: (selection: { trackId: string; clipId: string }) => void
}

let nextTrackSeq = 1

function Timeline({
  project,
  onChange,
  positionUs,
  onSelectClip,
  groupSelection,
  onToggleGroupSelection,
  bulkSelectionMode,
  bulkSelection,
  onToggleBulkSelection,
}: TimelineProps) {
  const dragRef = useRef<DragState | null>(null)
  const bulkDragRef = useRef<BulkDragState | null>(null)
  const fadeDragRef = useRef<FadeDragState | null>(null)
  const [draggingClipId, setDraggingClipId] = useState<string | null>(null)
  // Dipakai untuk membedakan klik (pilih clip) vs drag (geser clip) --
  // pointerdown selalu terjadi duluan untuk keduanya, jadi klik murni hanya
  // diketahui dari TIDAK adanya pergerakan signifikan sebelum pointerup.
  const pointerMovedRef = useRef(false)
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
      // Track terkunci: tidak menangkap pointer sama sekali, supaya tidak
      // ada drag yang bisa dimulai -- klik untuk membuka editor properti
      // (onSelectClip) TETAP jalan lewat onClick biasa di bawah (lihat
      // render), hanya geser yang diblokir.
      const track = project.tracks.find((t) => t.id === trackId)
      if (track?.locked) return

      event.currentTarget.setPointerCapture(event.pointerId)

      // Mode "Pilih Banyak" aktif: tidak pernah masuk jalur drag single-clip
      // biasa di bawah ini. Kalau clip yang disentuh SUDAH ada di
      // bulkSelection, mulai geser SELURUH seleksi bersama (BulkDragState);
      // kalau belum (bukan anggota), biarkan tanpa drag state sama sekali --
      // pointerup-nya nanti cukup toggle clip ini masuk seleksi (lihat
      // handlePointerUp), tanpa menggesernya.
      if (bulkSelectionMode) {
        pointerMovedRef.current = false
        if (bulkSelection?.has(clipId)) {
          bulkDragRef.current = {
            pointerId: event.pointerId,
            startPointerX: event.clientX,
            anchorOriginalStartAt: startAt,
            anchorClipId: clipId,
          }
          setDraggingClipId(clipId)
        }
        return
      }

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
        isGroupSelectModifier: event.ctrlKey || event.metaKey,
      }
      pointerMovedRef.current = false
      setDraggingClipId(clipId)
    },
    [project.tracks, bulkSelectionMode, bulkSelection],
  )

  // Drag handle fade in/out (Fase 3.3) -- lihat dokumentasi `FadeDragState`.
  // Dipasang di elemen handle TERPISAH (bukan di hitbox drag clip), jadi
  // event-nya tidak bentrok dengan geser clip biasa: `stopPropagation` di
  // pointerdown mencegah drag clip ikut terpicu.
  const handleFadeHandlePointerDown = useCallback(
    (trackId: string, clipId: string, edge: 'in' | 'out', originalFadeUs: TimeUs) =>
      (event: React.PointerEvent<HTMLDivElement>) => {
        event.stopPropagation()
        event.currentTarget.setPointerCapture(event.pointerId)
        fadeDragRef.current = {
          pointerId: event.pointerId,
          trackId,
          clipId,
          edge,
          startPointerX: event.clientX,
          originalFadeUs,
        }
      },
    [],
  )

  const handleFadeHandlePointerMove = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      event.stopPropagation()
      const fadeDrag = fadeDragRef.current
      if (!fadeDrag || fadeDrag.pointerId !== event.pointerId) return

      const track = project.tracks.find((t) => t.id === fadeDrag.trackId)
      const clip = track?.clips.find((c) => c.id === fadeDrag.clipId)
      if (!clip) return

      // Fade in digeser ke KANAN memperbesar durasi fade (delta positif),
      // fade out digeser ke KIRI memperbesar durasi fade (delta NEGATIF jadi
      // dibalik) -- supaya kedua handle terasa "ditarik menjauh dari tepi
      // clip = fade makin panjang" secara intuitif.
      const deltaPx = event.clientX - fadeDrag.startPointerX
      const deltaUs = pxToUs(deltaPx) * (fadeDrag.edge === 'in' ? 1 : -1)
      const nextFadeUs = Math.max(0, Math.min(clip.duration, fadeDrag.originalFadeUs + deltaUs))

      if (fadeDrag.edge === 'in') {
        const targetVolume = animatedValueAt(clip.volume, 1.0, nextFadeUs)
        const nextVolume = setFadeIn(clip.volume, nextFadeUs, targetVolume)
        onChange({
          ...project,
          tracks: project.tracks.map((t) =>
            t.id !== fadeDrag.trackId
              ? t
              : { ...t, clips: t.clips.map((c) => (c.id === fadeDrag.clipId ? { ...c, volume: nextVolume } : c)) },
          ),
        })
      } else {
        const targetVolume = animatedValueAt(clip.volume, 1.0, clip.duration - nextFadeUs)
        const nextVolume = setFadeOut(clip.volume, clip.duration, nextFadeUs, targetVolume)
        onChange({
          ...project,
          tracks: project.tracks.map((t) =>
            t.id !== fadeDrag.trackId
              ? t
              : { ...t, clips: t.clips.map((c) => (c.id === fadeDrag.clipId ? { ...c, volume: nextVolume } : c)) },
          ),
        })
      }
    },
    [project, onChange],
  )

  const handleFadeHandlePointerUp = useCallback((event: React.PointerEvent<HTMLDivElement>) => {
    event.stopPropagation()
    fadeDragRef.current = null
  }, [])

  const handlePointerMove = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      const bulkDrag = bulkDragRef.current
      if (bulkDrag && bulkDrag.pointerId === event.pointerId) {
        const deltaPx = event.clientX - bulkDrag.startPointerX
        if (Math.abs(deltaPx) > 3) pointerMovedRef.current = true
        const deltaUs = pxToUs(deltaPx)
        const desiredStartAt = Math.max(0, bulkDrag.anchorOriginalStartAt + deltaUs)
        const anchorClip = project.tracks.flatMap((t) => t.clips).find((c) => c.id === bulkDrag.anchorClipId)
        if (anchorClip) {
          const delta = desiredStartAt - anchorClip.start_at
          if (delta !== 0 && bulkSelection) {
            const refs = project.tracks.flatMap((t) =>
              t.clips.filter((c) => bulkSelection.has(c.id)).map((c) => ({ trackId: t.id, clipId: c.id })),
            )
            onChange(moveBulkSelection(project, refs, delta))
          }
        }
        bulkDragRef.current = { ...bulkDrag, startPointerX: event.clientX, anchorOriginalStartAt: desiredStartAt }
        return
      }

      const drag = dragRef.current
      if (!drag || drag.pointerId !== event.pointerId) return

      const sourceTrack = project.tracks.find((t) => t.id === drag.originTrackId)
      const clip = sourceTrack?.clips.find((c) => c.id === drag.clipId)
      if (!sourceTrack || !clip) return

      const deltaPx = event.clientX - drag.startPointerX
      // Threshold kecil (3px) supaya klik yang sedikit "goyang" (jitter
      // mouse alami) masih dianggap klik murni, bukan drag -- dipakai
      // handlePointerUp untuk memutuskan apakah ini seleksi clip atau
      // akhir dari penggeseran.
      if (Math.abs(deltaPx) > 3) pointerMovedRef.current = true
      const deltaUs = pxToUs(deltaPx)

      // Clip yang tergabung grup (lihat `groupClips.ts`): geser SELURUH
      // anggota grup bersama lewat `moveGroup` (atomik, menolak kalau ada
      // anggota yang akan overlap clip non-anggota), BUKAN logic drag biasa
      // di bawah -- grup SENGAJA tidak mendukung pindah track atau snapping
      // saat di-drag (menyederhanakan interaksi: geser horizontal murni),
      // beda dari clip lepas yang mendukung keduanya.
      if (clip.group_id) {
        const desiredStartAt = Math.max(0, drag.originalStartAt + deltaUs)
        const delta = desiredStartAt - clip.start_at
        if (delta !== 0) {
          const nextProject = moveGroup(project, clip.group_id, delta)
          onChange(nextProject)
        }
        dragRef.current = { ...drag, startPointerX: event.clientX, originalStartAt: desiredStartAt }
        return
      }

      const rawDesiredStartAt = Math.max(0, drag.originalStartAt + deltaUs)
      // Snap diterapkan DULU (ke tepi clip lain/playhead/titik 0), baru hasil
      // snap itu di-clamp terhadap overlap (clampClipStartAt) -- urutan ini
      // penting: snap duluan supaya clip bisa "menempel" pas ke suatu titik,
      // clamp belakangan supaya hasil akhir tetap valid (tidak overlap) kalau
      // ternyata titik snap itu sendiri bikin overlap dengan clip lain.
      const desiredStartAt = snapStartAt(rawDesiredStartAt, clip.duration, collectSnapTargets(project, positionUs, clip.id))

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
    [project, onChange, positionUs, findTrackIdAtPointerY, bulkSelection],
  )

  const handlePointerUp = useCallback(
    (trackId: string, clipId: string) => (event: React.PointerEvent<HTMLDivElement>) => {
      const bulkDrag = bulkDragRef.current
      if (bulkDrag && bulkDrag.pointerId === event.pointerId) {
        bulkDragRef.current = null
        setDraggingClipId(null)
        return
      }

      // Mode "Pilih Banyak" aktif TAPI clip ini belum punya drag state sama
      // sekali (lihat handlePointerDown: clip yang BUKAN anggota bulkSelection
      // sengaja tidak membuat drag state apapun) -- klik/tap murni di sini
      // berarti toggle clip ini masuk seleksi massal.
      if (bulkSelectionMode) {
        onToggleBulkSelection?.({ trackId, clipId })
        return
      }

      const drag = dragRef.current
      if (drag && drag.pointerId === event.pointerId) {
        if (!pointerMovedRef.current) {
          const selection = { trackId: drag.originTrackId, clipId: drag.clipId }
          if (drag.isGroupSelectModifier) {
            onToggleGroupSelection?.(selection)
          } else {
            onSelectClip?.(selection)
          }
        }
        dragRef.current = null
        setDraggingClipId(null)
      }
    },
    [onSelectClip, onToggleGroupSelection, bulkSelectionMode, onToggleBulkSelection],
  )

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

  // Reorder track (z-order/layer): naik (-1) = direndex LEBIH TINGGI di
  // array tracks = digambar LEBIH ATAS oleh compositor (lihat moveTrack di
  // timelineTypes.ts untuk kenapa ini aman murni TypeScript).
  const handleMoveTrack = useCallback(
    (trackId: string, direction: -1 | 1) => {
      onChange(moveTrack(project, trackId, direction))
    },
    [project, onChange],
  )

  // Toggle satu field boolean (locked/muted/hidden) pada satu track --
  // dipakai ketiga tombol header track (lihat render di bawah), murni
  // menulis ProjectData baru, konsisten dengan pola Timeline.tsx lainnya.
  const handleToggleTrackFlag = useCallback(
    (trackId: string, flag: 'locked' | 'muted' | 'solo' | 'hidden') => {
      onChange({
        ...project,
        tracks: project.tracks.map((t) => (t.id === trackId ? { ...t, [flag]: !t[flag] } : t)),
      })
    },
    [project, onChange],
  )

  return (
    <div className="timeline">
      {project.tracks.map((track, trackIndex) => (
        <div
          key={track.id}
          className={`timeline__track${track.hidden ? ' timeline__track--hidden' : ''}`}
          style={{ height: TRACK_HEIGHT }}
        >
          <div className="timeline__track-label">
            <span>{track.name}</span>
            <div className="timeline__track-reorder">
              <button
                type="button"
                className="timeline__track-flag"
                onClick={() => handleMoveTrack(track.id, -1)}
                disabled={trackIndex === 0}
                aria-label={`Naikkan track ${track.name} (tampil lebih depan)`}
                title="Naikkan layer (tampil lebih depan saat render)"
              >
                ▲
              </button>
              <button
                type="button"
                className="timeline__track-flag"
                onClick={() => handleMoveTrack(track.id, 1)}
                disabled={trackIndex === project.tracks.length - 1}
                aria-label={`Turunkan track ${track.name} (tampil lebih belakang)`}
                title="Turunkan layer (tampil lebih belakang saat render)"
              >
                ▼
              </button>
            </div>
            <button
              type="button"
              className={`timeline__track-flag${track.locked ? ' timeline__track-flag--active' : ''}`}
              onClick={() => handleToggleTrackFlag(track.id, 'locked')}
              aria-label={`${track.locked ? 'Buka kunci' : 'Kunci'} track ${track.name}`}
              title={`${track.locked ? 'Buka kunci' : 'Kunci'} track (cegah clip digeser)`}
            >
              {track.locked ? '🔒' : '🔓'}
            </button>
            {track.kind === 'Audio' && (
              <button
                type="button"
                className={`timeline__track-flag${track.muted ? ' timeline__track-flag--active' : ''}`}
                onClick={() => handleToggleTrackFlag(track.id, 'muted')}
                aria-label={`${track.muted ? 'Nyalakan' : 'Bisukan'} track ${track.name}`}
                title={`${track.muted ? 'Nyalakan suara' : 'Bisukan'} track`}
              >
                {track.muted ? '🔇' : '🔊'}
              </button>
            )}
            {track.kind === 'Audio' && (
              <button
                type="button"
                className={`timeline__track-flag${track.solo ? ' timeline__track-flag--active' : ''}`}
                onClick={() => handleToggleTrackFlag(track.id, 'solo')}
                aria-label={`${track.solo ? 'Matikan' : 'Nyalakan'} solo track ${track.name}`}
                title={`${track.solo ? 'Matikan solo' : 'Solo'} track (saat ada track lain di-solo, track tanpa solo dibisukan sementara)`}
              >
                {track.solo ? '🎧' : '🎙️'}
              </button>
            )}
            {track.kind !== 'Audio' && (
              <button
                type="button"
                className={`timeline__track-flag${track.hidden ? ' timeline__track-flag--active' : ''}`}
                onClick={() => handleToggleTrackFlag(track.id, 'hidden')}
                aria-label={`${track.hidden ? 'Tampilkan' : 'Sembunyikan'} track ${track.name}`}
                title={`${track.hidden ? 'Tampilkan' : 'Sembunyikan'} track (tidak ikut dirender)`}
              >
                {track.hidden ? '🙈' : '👁'}
              </button>
            )}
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
                onPointerUp={handlePointerUp(track.id, clip.id)}
                onClick={() => {
                  // Track terkunci: pointerdown sengaja di-skip (lihat
                  // handlePointerDown) sehingga drag state tidak pernah
                  // terbentuk dan onPointerUp tidak melakukan apa-apa --
                  // onClick di sini jadi satu-satunya jalan untuk tetap bisa
                  // memilih/membuka editor properti clip di track terkunci.
                  // Dilewati sepenuhnya selagi mode Pilih Banyak aktif --
                  // handlePointerUp sudah menangani toggle seleksi di mode
                  // itu, track terkunci pun tetap bisa masuk bulk selection.
                  if (track.locked && !bulkSelectionMode) onSelectClip?.({ trackId: track.id, clipId: clip.id })
                }}
              >
                <div
                  className={`timeline__clip timeline__clip--${track.kind.toLowerCase()}${draggingClipId === clip.id ? ' timeline__clip--dragging' : ''}${groupSelection?.has(clip.id) ? ' timeline__clip--group-selected' : ''}${clip.group_id ? ' timeline__clip--grouped' : ''}${bulkSelection?.has(clip.id) ? ' timeline__clip--bulk-selected' : ''}`}
                  title={clip.group_id ? `Bagian dari grup "${clip.group_id}" (Ctrl/Cmd+klik untuk pilih)` : 'Ctrl/Cmd+klik untuk pilih ke grup'}
                >
                  {clip.text ? clip.text.content || '(teks kosong)' : typeof clip.source_name === 'string' ? clip.source_name : clip.source_id}
                  {track.kind === 'Audio' && (
                    <>
                      <AudioWaveform
                        sourceId={clip.source_id}
                        sourceIn={clip.source_in}
                        duration={clip.duration}
                        widthPx={usToPx(clip.duration)}
                        heightPx={TRACK_HEIGHT - 8}
                      />
                      <div
                        className="timeline__fade-handle timeline__fade-handle--in"
                        onPointerDown={handleFadeHandlePointerDown(track.id, clip.id, 'in', detectFadeInUs(clip))}
                        onPointerMove={handleFadeHandlePointerMove}
                        onPointerUp={handleFadeHandlePointerUp}
                        title="Drag untuk atur fade in"
                      />
                      <div
                        className="timeline__fade-handle timeline__fade-handle--out"
                        onPointerDown={handleFadeHandlePointerDown(track.id, clip.id, 'out', detectFadeOutUs(clip))}
                        onPointerMove={handleFadeHandlePointerMove}
                        onPointerUp={handleFadeHandlePointerUp}
                        title="Drag untuk atur fade out"
                      />
                    </>
                  )}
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
