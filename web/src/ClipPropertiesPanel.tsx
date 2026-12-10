import { useState } from 'react'
import KeyframeEditor from './KeyframeEditor'
import type {
  ClipData,
  EffectsData,
  ProjectData,
  TimeUs,
  TransformData,
  TransitionInData,
  TransitionOutData,
} from './timelineTypes'
import { animatedValueAt, constantAnimatedValue, identityEffects, identityTransform } from './timelineTypes'
import type { AnimatedValueData } from './timelineTypes'

/**
 * Panel properti untuk clip Video/Audio yang sedang dipilih (perluasan pola
 * `onSelectClip` yang sudah ada untuk clip teks, lihat `TextEditor.tsx` &
 * `Timeline.tsx`). Berisi dua bagian:
 * - Transisi in/out: dropdown jenis + durasi, menulis `clip.transition_in`/
 *   `clip.transition_out` langsung (bukan `AnimatedValueData`, jadi tidak
 *   butuh `KeyframeEditor`).
 * - Effects: 5 parameter (brightness/contrast/saturation/grayscale/blur),
 *   masing-masing lewat `KeyframeEditor` -- scope UI ini SENGAJA hanya
 *   Effects (bukan Transform/opacity/position/scale), sesuai jawaban user
 *   saat question "parameter mana yang dapat UI keyframe duluan?".
 *
 * Sama seperti `TextEditor.tsx`, `Dashboard.tsx` me-remount komponen ini
 * lewat `key={selectedClip.clipId}` setiap kali clip yang dipilih berubah,
 * jadi tidak perlu `useEffect` untuk sinkronisasi apapun di sini -- semua
 * derived langsung dari props `project` di tiap render.
 */
interface ClipPropertiesPanelProps {
  project: ProjectData
  selectedClip: { trackId: string; clipId: string }
  positionUs: TimeUs
  onChange: (project: ProjectData) => void
  onClose: () => void
}

const DEFAULT_TRANSITION_DURATION_US = 500_000 // 0.5 detik

const EFFECT_FIELDS: Array<{
  key: keyof EffectsData
  label: string
  min: number
  max: number
  step: number
}> = [
  { key: 'brightness', label: 'Brightness', min: -1, max: 1, step: 0.01 },
  { key: 'contrast', label: 'Contrast', min: 0, max: 3, step: 0.01 },
  { key: 'saturation', label: 'Saturation', min: 0, max: 3, step: 0.01 },
  { key: 'grayscale', label: 'Grayscale', min: 0, max: 1, step: 0.01 },
  { key: 'blur', label: 'Blur (px)', min: 0, max: 50, step: 1 },
]

// Default value tiap field Transform kalau belum pernah di-keyframe sama
// sekali -- dipakai `animatedValueAt` (sama pola seperti EFFECT_FIELDS yang
// pakai 1 untuk contrast/saturation, 0 untuk lainnya). Konsisten dengan
// `Transform::identity()`/`identityTransform()`: opacity & scale default 1,
// sisanya (posisi/rotasi/anchor) default 0.
const TRANSFORM_FIELDS: Array<{
  key: keyof TransformData
  label: string
  min: number
  max: number
  step: number
  defaultValue: number
}> = [
  { key: 'position_x', label: 'Posisi X (px)', min: -2000, max: 2000, step: 1, defaultValue: 0 },
  { key: 'position_y', label: 'Posisi Y (px)', min: -2000, max: 2000, step: 1, defaultValue: 0 },
  { key: 'scale', label: 'Scale', min: 0.01, max: 5, step: 0.01, defaultValue: 1 },
  { key: 'rotation', label: 'Rotasi (derajat)', min: -360, max: 360, step: 1, defaultValue: 0 },
  { key: 'anchor_x', label: 'Anchor X (fraksi)', min: 0, max: 1, step: 0.01, defaultValue: 0 },
  { key: 'anchor_y', label: 'Anchor Y (fraksi)', min: 0, max: 1, step: 0.01, defaultValue: 0 },
]

function ClipPropertiesPanel({ project, selectedClip, positionUs, onChange, onClose }: ClipPropertiesPanelProps) {
  const track = project.tracks.find((t) => t.id === selectedClip.trackId)
  const clip = track?.clips.find((c) => c.id === selectedClip.clipId)

  // Waktu playhead RELATIF terhadap awal clip -- `AnimatedValue` di Rust
  // dievaluasi dalam relative_time (lihat `render_clip_frame` di
  // compositor.rs), bukan waktu absolut timeline. Dipakai KeyframeEditor
  // untuk tahu "sekarang jam berapa" di dalam clip ini.
  const relativeTimeUs = clip ? positionUs - clip.start_at : 0

  // Draft lokal untuk effects, dibuat identity kalau clip belum punya
  // `effects` sama sekali -- panel menampilkan nilai identity (tidak
  // mengubah apapun) sampai user benar-benar menggeser slider pertama kali,
  // di titik mana `handleEffectsChange` menulis `effects` ke clip.
  const [draftEffects, setDraftEffects] = useState<EffectsData>(clip?.effects ?? identityEffects())
  // Sama pola seperti draftEffects -- draft lokal, identity kalau clip belum
  // punya `transform` eksplisit sama sekali (lihat dokumentasi `identityTransform`
  // untuk kenapa anchor default-nya 0.0 bukan 0.5).
  const [draftTransform, setDraftTransform] = useState<TransformData>(clip?.transform ?? identityTransform())
  // Volume audio (Fase 3.3) -- sama pola seperti draftTransform/draftEffects,
  // identity (1.0 = normal) kalau clip belum punya `volume` eksplisit.
  const [draftVolume, setDraftVolume] = useState<AnimatedValueData>(clip?.volume ?? constantAnimatedValue(1.0))

  if (!track || !clip) {
    return null
  }

  function updateClip(patch: Partial<ClipData>) {
    const nextProject: ProjectData = {
      ...project,
      tracks: project.tracks.map((t) =>
        t.id !== selectedClip.trackId
          ? t
          : { ...t, clips: t.clips.map((c) => (c.id === selectedClip.clipId ? { ...c, ...patch } : c)) },
      ),
    }
    onChange(nextProject)
  }

  function handleTransitionInTypeChange(kind: 'none' | 'Crossfade' | 'FadeFromBlack') {
    if (kind === 'none') {
      updateClip({ transition_in: undefined })
      return
    }
    const duration = kind === 'Crossfade' && clip?.transition_in && 'Crossfade' in clip.transition_in
      ? clip.transition_in.Crossfade.duration
      : kind === 'FadeFromBlack' && clip?.transition_in && 'FadeFromBlack' in clip.transition_in
        ? clip.transition_in.FadeFromBlack.duration
        : DEFAULT_TRANSITION_DURATION_US
    const next: TransitionInData = kind === 'Crossfade' ? { Crossfade: { duration } } : { FadeFromBlack: { duration } }
    updateClip({ transition_in: next })
  }

  function handleTransitionInDurationChange(duration: TimeUs) {
    if (!clip?.transition_in) return
    const next: TransitionInData = 'Crossfade' in clip.transition_in ? { Crossfade: { duration } } : { FadeFromBlack: { duration } }
    updateClip({ transition_in: next })
  }

  function handleTransitionOutTypeChange(kind: 'none' | 'FadeToBlack') {
    if (kind === 'none') {
      updateClip({ transition_out: undefined })
      return
    }
    const duration = clip?.transition_out?.FadeToBlack.duration ?? DEFAULT_TRANSITION_DURATION_US
    const next: TransitionOutData = { FadeToBlack: { duration } }
    updateClip({ transition_out: next })
  }

  function handleTransitionOutDurationChange(duration: TimeUs) {
    if (!clip?.transition_out) return
    updateClip({ transition_out: { FadeToBlack: { duration } } })
  }

  function handleEffectsChange(field: keyof EffectsData, next: EffectsData[typeof field]) {
    const nextEffects: EffectsData = { ...draftEffects, [field]: next }
    setDraftEffects(nextEffects)
    updateClip({ effects: nextEffects })
  }

  function handleTransformChange(field: keyof TransformData, next: TransformData[typeof field]) {
    const nextTransform: TransformData = { ...draftTransform, [field]: next }
    setDraftTransform(nextTransform)
    updateClip({ transform: nextTransform })
  }

  function handleVolumeChange(next: AnimatedValueData) {
    setDraftVolume(next)
    updateClip({ volume: next })
  }

  const transitionInKind: 'none' | 'Crossfade' | 'FadeFromBlack' = !clip.transition_in
    ? 'none'
    : 'Crossfade' in clip.transition_in
      ? 'Crossfade'
      : 'FadeFromBlack'
  const transitionInDuration = !clip.transition_in
    ? DEFAULT_TRANSITION_DURATION_US
    : 'Crossfade' in clip.transition_in
      ? clip.transition_in.Crossfade.duration
      : clip.transition_in.FadeFromBlack.duration

  const transitionOutKind: 'none' | 'FadeToBlack' = clip.transition_out ? 'FadeToBlack' : 'none'
  const transitionOutDuration = clip.transition_out?.FadeToBlack.duration ?? DEFAULT_TRANSITION_DURATION_US

  return (
    <div className="clip-properties-panel">
      <div className="clip-properties-panel__header">
        <span className="clip-properties-panel__title">Properti Clip</span>
        <button type="button" onClick={onClose}>
          Tutup
        </button>
      </div>

      <div className="clip-properties-panel__section">
        <p className="clip-properties-panel__section-title">Transisi Masuk</p>
        <div className="clip-properties-panel__row">
          <select value={transitionInKind} onChange={(e) => handleTransitionInTypeChange(e.target.value as typeof transitionInKind)}>
            <option value="none">Tanpa transisi</option>
            <option value="Crossfade">Crossfade</option>
            <option value="FadeFromBlack">Fade dari hitam</option>
          </select>
          {transitionInKind !== 'none' && (
            <label>
              <span>Durasi (detik)</span>
              <input
                type="number"
                min={0.1}
                step={0.1}
                value={transitionInDuration / 1_000_000}
                onChange={(e) => handleTransitionInDurationChange(Math.round(Number(e.target.value) * 1_000_000))}
              />
            </label>
          )}
        </div>
      </div>

      <div className="clip-properties-panel__section">
        <p className="clip-properties-panel__section-title">Transisi Keluar</p>
        <div className="clip-properties-panel__row">
          <select value={transitionOutKind} onChange={(e) => handleTransitionOutTypeChange(e.target.value as typeof transitionOutKind)}>
            <option value="none">Tanpa transisi</option>
            <option value="FadeToBlack">Fade ke hitam</option>
          </select>
          {transitionOutKind !== 'none' && (
            <label>
              <span>Durasi (detik)</span>
              <input
                type="number"
                min={0.1}
                step={0.1}
                value={transitionOutDuration / 1_000_000}
                onChange={(e) => handleTransitionOutDurationChange(Math.round(Number(e.target.value) * 1_000_000))}
              />
            </label>
          )}
        </div>
      </div>

      <div className="clip-properties-panel__section">
        <p className="clip-properties-panel__section-title">Transform (keyframeable)</p>
        <p className="clip-properties-panel__hint">
          Anchor menentukan titik pusat rotasi &amp; skala, sekaligus titik yang diposisikan oleh Posisi X/Y (default pojok kiri-atas, 0,0 — ubah ke 0.5, 0.5 untuk rotasi di sekitar tengah objek).
        </p>
        {TRANSFORM_FIELDS.map(({ key, label, min, max, step, defaultValue }) => (
          <KeyframeEditor
            key={key}
            label={label}
            value={draftTransform[key]}
            onChange={(next) => handleTransformChange(key, next)}
            relativeTimeUs={relativeTimeUs}
            min={min}
            max={max}
            step={step}
            currentValue={animatedValueAt(draftTransform[key], defaultValue, relativeTimeUs)}
          />
        ))}
      </div>

      {track?.kind === 'Audio' && (
        <div className="clip-properties-panel__section">
          <p className="clip-properties-panel__section-title">Volume (keyframeable)</p>
          <p className="clip-properties-panel__hint">
            Fade in/out otomatis menyisipkan 2 keyframe di sini (lihat handle di ujung clip pada timeline) — keyframe manual tetap bisa ditambah/diubah di sini kapan saja.
          </p>
          <KeyframeEditor
            label="Volume"
            value={draftVolume}
            onChange={handleVolumeChange}
            relativeTimeUs={relativeTimeUs}
            min={0}
            max={2}
            step={0.01}
            currentValue={animatedValueAt(draftVolume, 1.0, relativeTimeUs)}
          />
        </div>
      )}

      <div className="clip-properties-panel__section">
        <p className="clip-properties-panel__section-title">Efek (keyframeable)</p>
        {EFFECT_FIELDS.map(({ key, label, min, max, step }) => (
          <KeyframeEditor
            key={key}
            label={label}
            value={draftEffects[key]}
            onChange={(next) => handleEffectsChange(key, next)}
            relativeTimeUs={relativeTimeUs}
            min={min}
            max={max}
            step={step}
            currentValue={animatedValueAt(draftEffects[key], key === 'contrast' || key === 'saturation' ? 1 : 0, relativeTimeUs)}
          />
        ))}
      </div>
    </div>
  )
}

export default ClipPropertiesPanel
