import type { AnimatedValueData, ClipData, TimeUs } from './timelineTypes'
import { constantAnimatedValue } from './timelineTypes'

/**
 * Fade in/out audio direpresentasikan sebagai keyframe VOLUME biasa (lihat
 * dokumentasi `ClipData.volume`), BUKAN field durasi terpisah -- jadi fungsi
 * di sini murni helper UI yang menyisipkan/mengubah keyframe
 * `volume` di posisi yang tepat ketika pengguna men-drag handle fade di
 * `Timeline.tsx`, sama sekali tidak ada representasi data baru.
 *
 * Konvensi keyframe fade:
 * - Fade IN: keyframe di `t=0` (volume=0) dan `t=fadeInUs` (volume=targetVolume).
 * - Fade OUT: keyframe di `t=duration-fadeOutUs` (volume=targetVolume) dan
 *   `t=duration` (volume=0).
 * `targetVolume` diambil dari volume clip SAAT INI di titik itu (lewat
 * `animatedValueAt`, dipanggil oleh caller) supaya fade tidak menimpa volume
 * manual yang sudah diatur di keyframe lain -- lihat `Dashboard.tsx`/
 * `Timeline.tsx` untuk pemanggilan konkretnya.
 */

/**
 * Atur/ubah fade IN sejauh `fadeInUs` dari awal clip. `fadeInUs <= 0`
 * menghapus fade in (kembali ke volume konstan di awal). `targetVolume`
 * adalah volume clip pada posisi `fadeInUs` SAAT INI (sebelum perubahan) --
 * caller menghitungnya lewat `animatedValueAt(clip.volume, 1.0, fadeInUs)`.
 */
export function setFadeIn(volume: AnimatedValueData | undefined, fadeInUs: TimeUs, targetVolume: number): AnimatedValueData {
  const existing = volume ?? constantAnimatedValue(1.0)
  // Buang keyframe lama di rentang [0, fadeInUs lama ATAU baru] -- supaya
  // aman, pakai rentang [0, max yang masuk akal] dengan membuang semua
  // keyframe di awal clip (at <= fadeInUs) dan menata ulang dari nol.
  const kept = existing.keyframes.filter((kf) => kf.at > fadeInUs)
  if (fadeInUs <= 0) {
    // Tanpa fade in: pastikan tetap ada keyframe di t=0 supaya volume di
    // awal clip tidak jadi undefined (fallback ke keyframe pertama yang kept).
    const first = kept[0]
    const startValue = first ? first.value : targetVolume
    return { keyframes: [{ at: 0, value: startValue, easing: 'Linear' }, ...kept] }
  }
  return {
    keyframes: [
      { at: 0, value: 0, easing: 'Linear' },
      { at: fadeInUs, value: targetVolume, easing: 'Linear' },
      ...kept,
    ],
  }
}

/**
 * Atur/ubah fade OUT sejauh `fadeOutUs` dari AKHIR clip (`clipDuration`).
 * `fadeOutUs <= 0` menghapus fade out. `targetVolume` adalah volume clip pada
 * posisi `clipDuration - fadeOutUs` SAAT INI (sebelum perubahan).
 */
export function setFadeOut(
  volume: AnimatedValueData | undefined,
  clipDuration: TimeUs,
  fadeOutUs: TimeUs,
  targetVolume: number,
): AnimatedValueData {
  const existing = volume ?? constantAnimatedValue(1.0)
  const fadeStart = clipDuration - fadeOutUs
  const kept = existing.keyframes.filter((kf) => kf.at < fadeStart)
  if (fadeOutUs <= 0) {
    const last = kept[kept.length - 1]
    const endValue = last ? last.value : targetVolume
    return { keyframes: [...kept, { at: clipDuration, value: endValue, easing: 'Linear' }] }
  }
  return {
    keyframes: [
      ...kept,
      { at: fadeStart, value: targetVolume, easing: 'Linear' },
      { at: clipDuration, value: 0, easing: 'Linear' },
    ],
  }
}

/** Deteksi durasi fade-in SAAT INI pada sebuah clip (untuk menggambar posisi
 * handle fade di `Timeline.tsx`) -- heuristik: cari keyframe PERTAMA bernilai
 * ~0 di t=0 diikuti keyframe naik, kembalikan posisi keyframe naik itu.
 * Mengembalikan 0 kalau tidak terdeteksi (tidak ada fade in). */
export function detectFadeInUs(clip: ClipData): TimeUs {
  const kfs = clip.volume?.keyframes
  if (!kfs || kfs.length < 2) return 0
  const sorted = [...kfs].sort((a, b) => a.at - b.at)
  if (sorted[0].at !== 0 || sorted[0].value > 0.001) return 0
  return sorted[1].at
}

/** Sama seperti `detectFadeInUs` tapi untuk fade-out di akhir clip. */
export function detectFadeOutUs(clip: ClipData): TimeUs {
  const kfs = clip.volume?.keyframes
  if (!kfs || kfs.length < 2) return 0
  const sorted = [...kfs].sort((a, b) => a.at - b.at)
  const last = sorted[sorted.length - 1]
  if (last.at !== clip.duration || last.value > 0.001) return 0
  return clip.duration - sorted[sorted.length - 2].at
}
