import type { AnimatedValueData, TimeUs } from './timelineTypes'

/**
 * Editor keyframe sederhana untuk SATU parameter (`AnimatedValueData`),
 * dipakai `ClipPropertiesPanel.tsx` untuk tiap parameter `Effects`.
 *
 * Scope sengaja minimal (bukan kurva visual seperti After Effects/Premiere):
 * slider untuk nilai pada `relativeTimeUs` saat ini (posisi playhead relatif
 * terhadap awal clip), daftar titik keyframe yang sudah ada (waktu dalam
 * detik, bisa dihapus), dan tombol "Tambah titik" untuk menyisipkan keyframe
 * BARU persis di `relativeTimeUs` saat ini dengan nilai slider saat ini.
 * Semua keyframe baru dibuat dengan `easing: 'Linear'` -- lihat catatan di
 * `timelineTypes.ts::KeyframeData` kenapa easing lain tidak diekspos di UI.
 *
 * Kalau belum ada keyframe sama sekali di waktu manapun selain satu titik
 * konstan (`keyframes.length <= 1`), slider LANGSUNG mengubah nilai titik
 * itu di tempat (tidak menambah titik baru) -- supaya mengatur nilai statis
 * (kasus paling umum) tidak otomatis membuat banyak titik keyframe yang
 * tidak diinginkan.
 */
interface KeyframeEditorProps {
  label: string
  value: AnimatedValueData
  onChange: (next: AnimatedValueData) => void
  relativeTimeUs: TimeUs
  min: number
  max: number
  step: number
  currentValue: number
}

function formatTime(us: TimeUs): string {
  return (us / 1_000_000).toFixed(2)
}

function KeyframeEditor({ label, value, onChange, relativeTimeUs, min, max, step, currentValue }: KeyframeEditorProps) {
  function handleSliderChange(newValue: number) {
    if (value.keyframes.length <= 1) {
      onChange({ keyframes: [{ at: value.keyframes[0]?.at ?? 0, value: newValue, easing: 'Linear' }] })
      return
    }

    // Ada beberapa keyframe: kalau sudah ada titik PERSIS di relativeTimeUs
    // saat ini, update nilainya di tempat; kalau belum, tambahkan titik baru
    // di sana (ini yang membuat slider "menambah keyframe" saat playhead
    // digeser ke waktu baru lalu nilai diubah).
    const existingIndex = value.keyframes.findIndex((k) => k.at === relativeTimeUs)
    const nextKeyframes =
      existingIndex >= 0
        ? value.keyframes.map((k, i) => (i === existingIndex ? { ...k, value: newValue } : k))
        : [...value.keyframes, { at: relativeTimeUs, value: newValue, easing: 'Linear' as const }].sort((a, b) => a.at - b.at)

    onChange({ keyframes: nextKeyframes })
  }

  function handleAddKeyframeAtCurrentTime() {
    if (value.keyframes.some((k) => k.at === relativeTimeUs)) return // sudah ada titik di sini
    const nextKeyframes = [...value.keyframes, { at: relativeTimeUs, value: currentValue, easing: 'Linear' as const }].sort(
      (a, b) => a.at - b.at,
    )
    onChange({ keyframes: nextKeyframes })
  }

  function handleRemoveKeyframe(index: number) {
    const nextKeyframes = value.keyframes.filter((_, i) => i !== index)
    // Tidak boleh sampai 0 keyframe sama sekali -- AnimatedValue di Rust
    // selalu punya minimal 1 titik (lihat value_at: keyframes kosong ->
    // None, di-treat sebagai nilai default identity oleh resolve_effects).
    onChange({ keyframes: nextKeyframes.length > 0 ? nextKeyframes : value.keyframes })
  }

  return (
    <div className="keyframe-editor">
      <div className="keyframe-editor__header">
        <span className="keyframe-editor__label">{label}</span>
        <button type="button" onClick={handleAddKeyframeAtCurrentTime} title="Tambah titik keyframe di posisi playhead saat ini">
          + Titik
        </button>
      </div>

      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={currentValue}
        onChange={(e) => handleSliderChange(Number(e.target.value))}
      />
      <span className="keyframe-editor__value">{currentValue.toFixed(2)}</span>

      {value.keyframes.length > 1 && (
        <ul className="keyframe-editor__points">
          {value.keyframes.map((kf, i) => (
            <li key={`${kf.at}-${i}`}>
              <span>{formatTime(kf.at)}s: {kf.value.toFixed(2)}</span>
              <button type="button" onClick={() => handleRemoveKeyframe(i)} title="Hapus titik ini">
                ✕
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}

export default KeyframeEditor
