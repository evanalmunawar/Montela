//! Efek warna & blur dasar per-clip: brightness, contrast, saturation,
//! grayscale, blur.
//!
//! Pola yang dipakai sama seperti `Transform` di `timeline.rs`: tiap
//! parameter adalah `AnimatedValue<f64>` supaya bisa di-keyframe (animasi
//! berubah seiring waktu), direpresentasikan via `Effects` (melekat ke
//! `Clip` lewat field opsional `effects: Option<Effects>`, dievaluasi jadi
//! `ResolvedEffects` pada satu `relative_time` tertentu, lalu diterapkan ke
//! `Frame` pakai `apply_effects()`.
//!
//! Semua efek murni operasi pixel pure-Rust (tidak ada dependency baru),
//! supaya tetap WASM-safe seperti seluruh pipeline compositor.
//!
//! Urutan penerapan di `apply_effects()`: brightness -> contrast ->
//! saturation -> grayscale -> blur. Brightness/contrast/saturation beroperasi
//! per-pixel independen (urutan di antara ketiganya murni konvensi, hasil
//! visualnya hampir tidak berbeda signifikan untuk urutan manapun), grayscale
//! sebagai partial-mix (`0.0..=1.0`) jadi harus setelah ketiganya supaya
//! mixing warnanya memakai warna yang SUDAH terkena brightness/contrast/
//! saturation. Blur HARUS terakhir karena dia butuh baca pixel TETANGGA
//! (box blur), kalau diterapkan sebelum efek per-pixel lain, hasilnya identik
//! (operasi per-pixel komutatif terhadap blur), tapi menaruhnya di akhir
//! lebih murah: blur adalah operasi paling mahal (butuh buffer kedua +
//! pembacaan radius^2 pixel per output pixel), jadi dilakukan sekali di akhir
//! atas hasil yang sudah final, bukan berulang kali di tengah pipeline.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::keyframe::AnimatedValue;
use crate::media::source::Frame;
use crate::timeline::TimeUs;

/// Parameter efek per-clip, semua bisa di-keyframe. Melekat ke `Clip` lewat
/// field opsional `effects: Option<Effects>` (konsisten dengan `mask`/`text`/
/// `transition_in`/`transition_out` — `None` berarti clip tidak punya efek
/// apapun, default untuk clip baru maupun file project lama).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Effects {
    /// Offset brightness: 0.0 = tidak berubah, ditambahkan ke tiap channel
    /// RGB setelah dinormalisasi ke rentang 0.0..=1.0 (jadi -1.0 = hitam
    /// total, 1.0 = putih total, biasanya dipakai di rentang kecil mis.
    /// -0.3..=0.3 untuk penyesuaian wajar).
    pub brightness: AnimatedValue<f64>,
    /// Faktor contrast: 1.0 = tidak berubah, memperbesar/mengecilkan jarak
    /// tiap channel dari titik tengah 0.5 (nilai > 1.0 menambah kontras,
    /// < 1.0 mengurangi, 0.0 = flat abu-abu 0.5).
    pub contrast: AnimatedValue<f64>,
    /// Faktor saturation: 1.0 = tidak berubah, 0.0 = grayscale penuh (lewat
    /// interpolasi linear ke luminance BT.601 per-pixel), > 1.0 memperkuat
    /// warna (boleh melebihi 1.0, akan di-clamp ke rentang channel valid).
    pub saturation: AnimatedValue<f64>,
    /// Mix ke grayscale: 0.0 = warna asli penuh, 1.0 = grayscale penuh
    /// (BT.601), nilai di antaranya mem-blend linear. Sengaja terpisah dari
    /// `saturation` (bukan cuma alias `saturation: 0.0`) supaya keduanya
    /// bisa dipakai independen dan di-keyframe terpisah (mis. saturation
    /// turun perlahan sementara grayscale dipakai sebagai efek reveal).
    pub grayscale: AnimatedValue<f64>,
    /// Radius box blur dalam pixel: 0.0 = tidak blur. Dibatasi maksimum di
    /// `apply_effects()` (lihat `MAX_BLUR_RADIUS_PX`) untuk mencegah radius
    /// ekstrem membuat render satu frame jadi sangat lambat (biaya box blur
    /// per pixel tumbuh O(radius^2)).
    pub blur: AnimatedValue<f64>,
    /// -1.0 (dingin/biru) .. 1.0 (hangat/jingga).
    #[serde(default = "zero")]
    pub temperature: AnimatedValue<f64>,
    /// Angkat warna hitam (kesan film lama): 0.0..1.0.
    #[serde(default = "zero")]
    pub fade: AnimatedValue<f64>,
    /// Gelapkan sudut frame: 0.0..1.0.
    #[serde(default = "zero")]
    pub vignette: AnimatedValue<f64>,
}

fn zero() -> AnimatedValue<f64> {
    AnimatedValue::constant(0.0)
}

impl Effects {
    /// Efek netral: semua parameter di titik yang tidak mengubah apapun.
    /// Dipakai sebagai default untuk clip yang belum di-keyframe efeknya
    /// sama sekali.
    pub fn identity() -> Self {
        Self {
            brightness: AnimatedValue::constant(0.0),
            contrast: AnimatedValue::constant(1.0),
            saturation: AnimatedValue::constant(1.0),
            grayscale: AnimatedValue::constant(0.0),
            blur: AnimatedValue::constant(0.0),
            temperature: zero(),
            fade: zero(),
            vignette: zero(),
        }
    }

    /// Versi `Effects` ini untuk clip hasil split KANAN -- lihat
    /// `Transform::split_at`/`AnimatedValue::split_at` untuk aturan
    /// reindex-nya, dipakai sama persis di sini untuk tiap parameter efek.
    pub(crate) fn split_at(&self, split_at: crate::timeline::TimeUs) -> Self {
        Self {
            brightness: self.brightness.split_at(split_at),
            contrast: self.contrast.split_at(split_at),
            saturation: self.saturation.split_at(split_at),
            grayscale: self.grayscale.split_at(split_at),
            blur: self.blur.split_at(split_at),
            temperature: self.temperature.split_at(split_at),
            fade: self.fade.split_at(split_at),
            vignette: self.vignette.split_at(split_at),
        }
    }
}

impl Default for Effects {
    fn default() -> Self {
        Self::identity()
    }
}

/// Hasil evaluasi `Effects` pada satu `relative_time` tertentu -- mirror
/// pola `ResolvedTransform` di `compositor.rs`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedEffects {
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub grayscale: f64,
    pub blur: f64,
    pub temperature: f64,
    pub fade: f64,
    pub vignette: f64,
}

/// Evaluasi semua `AnimatedValue` di dalam `Effects` pada `relative_time`.
/// Memakai nilai identity kalau untuk suatu alasan `value_at` gagal (mis.
/// keyframes kosong -- seharusnya tidak pernah terjadi lewat `Effects::
/// identity()`/constructor normal, tapi tetap aman-gagal alih-alih panic).
pub fn resolve_effects(effects: &Effects, relative_time: TimeUs) -> ResolvedEffects {
    ResolvedEffects {
        brightness: effects.brightness.value_at(relative_time).unwrap_or(0.0),
        contrast: effects.contrast.value_at(relative_time).unwrap_or(1.0),
        saturation: effects.saturation.value_at(relative_time).unwrap_or(1.0),
        grayscale: effects.grayscale.value_at(relative_time).unwrap_or(0.0),
        blur: effects.blur.value_at(relative_time).unwrap_or(0.0),
        temperature: effects.temperature.value_at(relative_time).unwrap_or(0.0),
        fade: effects.fade.value_at(relative_time).unwrap_or(0.0),
        vignette: effects.vignette.value_at(relative_time).unwrap_or(0.0),
    }
}

/// Batas atas radius blur (pixel) -- box blur O(radius^2) per pixel, radius
/// besar di frame beresolusi tinggi bisa membuat satu frame butuh waktu
/// render yang sangat lama. 50px sudah jauh melebihi kebutuhan blur wajar
/// untuk efek dasar (blur halus/medium), jadi dipilih sebagai pagar aman.
const MAX_BLUR_RADIUS_PX: f64 = 50.0;

/// Terapkan `ResolvedEffects` ke `Frame`. Tidak melakukan apapun (clone
/// murni) kalau semua parameter persis di nilai identity-nya -- menghindari
/// alokasi buffer tambahan untuk clip yang tidak punya efek aktif di momen
/// itu (umum terjadi: clip punya `effects` tapi sedang di keyframe yang
/// kebetulan identity, atau efek baru mulai beranimasi di waktu lain).
pub fn apply_effects(frame: &Frame, resolved: &ResolvedEffects) -> Frame {
    let is_identity = resolved.brightness == 0.0
        && resolved.contrast == 1.0
        && resolved.saturation == 1.0
        && resolved.grayscale == 0.0
        && resolved.blur == 0.0
        && resolved.temperature == 0.0
        && resolved.fade == 0.0
        && resolved.vignette == 0.0;
    if is_identity {
        return frame.clone();
    }

    let mut rgba = frame.rgba.clone();
    rgba.as_chunks_mut::<4>()
        .0
        .par_iter_mut()
        .with_min_len(4096)
        .for_each(|pixel| apply_per_pixel_effects(pixel, resolved));

    if resolved.vignette > 0.0 {
        apply_vignette(
            &mut rgba,
            frame.dimensions.width as usize,
            resolved.vignette.min(1.0),
        );
    }

    let blur_radius = resolved.blur.clamp(0.0, MAX_BLUR_RADIUS_PX).round() as usize;
    let rgba = if blur_radius > 0 {
        box_blur(
            &rgba,
            frame.dimensions.width as usize,
            frame.dimensions.height as usize,
            blur_radius,
        )
    } else {
        rgba
    };

    Frame {
        dimensions: frame.dimensions,
        rgba,
    }
}

/// Terapkan brightness -> contrast -> saturation -> grayscale ke SATU pixel
/// RGBA (alpha tidak disentuh sama sekali -- kelima efek ini murni efek
/// warna, transparansi tetap tanggung jawab `Transform::opacity`/mask).
fn apply_per_pixel_effects(pixel: &mut [u8; 4], resolved: &ResolvedEffects) {
    let mut rgb = [
        pixel[0] as f64 / 255.0,
        pixel[1] as f64 / 255.0,
        pixel[2] as f64 / 255.0,
    ];

    // Brightness: offset langsung.
    for c in rgb.iter_mut() {
        *c += resolved.brightness;
    }

    // Contrast: perbesar/kecilkan jarak dari titik tengah 0.5.
    for c in rgb.iter_mut() {
        *c = (*c - 0.5) * resolved.contrast + 0.5;
    }

    // Saturation: interpolasi linear antara grayscale (BT.601) dan warna
    // asli, berdasarkan faktor (bisa > 1.0 untuk memperkuat warna).
    if resolved.saturation != 1.0 {
        let luminance = bt601_luminance(rgb);
        for c in rgb.iter_mut() {
            *c = luminance + (*c - luminance) * resolved.saturation;
        }
    }

    // Grayscale: mix linear 0.0..=1.0 menuju grayscale BT.601, diterapkan
    // SETELAH brightness/contrast/saturation supaya warna yang di-mix sudah
    // mencerminkan efek-efek sebelumnya (lihat komentar modul).
    if resolved.grayscale > 0.0 {
        let luminance = bt601_luminance(rgb);
        let mix = resolved.grayscale.clamp(0.0, 1.0);
        for c in rgb.iter_mut() {
            *c += (luminance - *c) * mix;
        }
    }

    rgb[0] += 0.12 * resolved.temperature;
    rgb[2] -= 0.12 * resolved.temperature;

    if resolved.fade > 0.0 {
        let lift = 0.25 * resolved.fade.min(1.0);
        for c in rgb.iter_mut() {
            *c = lift + c.clamp(0.0, 1.0) * (1.0 - lift);
        }
    }

    for (channel, value) in pixel.iter_mut().take(3).zip(rgb) {
        *channel = (value * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

/// Luminance BT.601 (sama koefisien yang dipakai `mask.rs::Track` mode Luma
/// -- konsisten satu formula luminance di seluruh engine).
/// Jarak dari pusat relatif terhadap ukuran frame, jadi preview = export.
fn apply_vignette(rgba: &mut [u8], width: usize, amount: f64) {
    let width = width.max(1);
    let height = (rgba.len() / 4 / width).max(1);
    for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let dx = ((index % width) as f64 + 0.5) / width as f64 * 2.0 - 1.0;
        let dy = ((index / width) as f64 + 0.5) / height as f64 * 2.0 - 1.0;
        let edge = (((dx * dx + dy * dy) / 2.0 - 0.15) / 0.85).clamp(0.0, 1.0);
        let keep = 1.0 - amount * edge;
        for c in pixel.iter_mut().take(3) {
            *c = (*c as f64 * keep).round() as u8;
        }
    }
}

fn bt601_luminance(rgb: [f64; 3]) -> f64 {
    0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2]
}

/// Box blur sederhana (rata-rata pixel dalam kotak `radius` di sekeliling
/// tiap pixel), dua pass terpisah horizontal lalu vertikal (lebih cepat
/// daripada box 2D penuh: O(w*h*radius) dua kali, bukan O(w*h*radius^2)
/// sekali) -- teknik standar untuk aproksimasi box blur 2D.
///
/// Alpha channel IKUT di-blur (blur transparansi tepi clip sekaligus warna),
/// bukan premultiplied alpha -- `Frame` di seluruh engine konsisten memakai
/// straight alpha (lihat `vector.rs`/`text.rs`), jadi mem-blur tiap channel
/// independen aman di sini.
fn box_blur(rgba: &[u8], width: usize, height: usize, radius: usize) -> Vec<u8> {
    let horizontal = box_blur_pass(rgba, width, height, radius, true);
    box_blur_pass(&horizontal, width, height, radius, false)
}

fn box_blur_pass(
    rgba: &[u8],
    width: usize,
    height: usize,
    radius: usize,
    horizontal: bool,
) -> Vec<u8> {
    let mut output = vec![0u8; rgba.len()];
    let (primary_len, secondary_len) = if horizontal {
        (width, height)
    } else {
        (height, width)
    };

    for secondary in 0..secondary_len {
        for primary in 0..primary_len {
            let mut sum = [0u32; 4];
            let mut count = 0u32;

            let lo = primary.saturating_sub(radius);
            let hi = (primary + radius).min(primary_len - 1);
            for p in lo..=hi {
                let (x, y) = if horizontal {
                    (p, secondary)
                } else {
                    (secondary, p)
                };
                let idx = (y * width + x) * 4;
                for (channel, acc) in sum.iter_mut().enumerate() {
                    *acc += rgba[idx + channel] as u32;
                }
                count += 1;
            }

            let (x, y) = if horizontal {
                (primary, secondary)
            } else {
                (secondary, primary)
            };
            let out_idx = (y * width + x) * 4;
            for (channel, total) in sum.iter().enumerate() {
                output[out_idx + channel] = (*total / count.max(1)) as u8;
            }
        }
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::source::Dimensions;

    fn solid_frame(width: u32, height: u32, rgba: [u8; 4]) -> Frame {
        let pixel_count = width as usize * height as usize;
        let mut buf = Vec::with_capacity(pixel_count * 4);
        for _ in 0..pixel_count {
            buf.extend_from_slice(&rgba);
        }
        Frame {
            dimensions: Dimensions { width, height },
            rgba: buf,
        }
    }

    fn identity() -> ResolvedEffects {
        ResolvedEffects {
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            grayscale: 0.0,
            blur: 0.0,
            temperature: 0.0,
            fade: 0.0,
            vignette: 0.0,
        }
    }

    #[test]
    fn apply_effects_identity_does_not_change_frame() {
        let frame = solid_frame(4, 4, [100, 150, 200, 255]);
        let result = apply_effects(&frame, &identity());
        assert_eq!(result.rgba, frame.rgba);
    }

    #[test]
    fn apply_effects_brightness_increases_channel_values() {
        let frame = solid_frame(2, 2, [100, 100, 100, 255]);
        let resolved = ResolvedEffects {
            brightness: 0.2,
            ..identity()
        };
        let result = apply_effects(&frame, &resolved);
        // 100/255 + 0.2 = ~0.592 -> ~151
        assert!(
            result.rgba[0] > 140 && result.rgba[0] < 160,
            "R harus naik signifikan, didapat {}",
            result.rgba[0]
        );
        assert_eq!(
            result.rgba[3], 255,
            "alpha tidak boleh ikut berubah oleh brightness"
        );
    }

    #[test]
    fn apply_effects_negative_brightness_decreases_channel_values() {
        let frame = solid_frame(2, 2, [200, 200, 200, 255]);
        let resolved = ResolvedEffects {
            brightness: -0.3,
            ..identity()
        };
        let result = apply_effects(&frame, &resolved);
        assert!(
            result.rgba[0] < 150,
            "R harus turun signifikan, didapat {}",
            result.rgba[0]
        );
    }

    #[test]
    fn apply_effects_grayscale_full_mix_removes_color_difference() {
        // Pixel oranye terang -- R, G, B jauh berbeda satu sama lain.
        let frame = solid_frame(2, 2, [255, 128, 0, 255]);
        let resolved = ResolvedEffects {
            grayscale: 1.0,
            ..identity()
        };
        let result = apply_effects(&frame, &resolved);
        assert_eq!(
            result.rgba[0], result.rgba[1],
            "grayscale penuh: R harus sama dengan G"
        );
        assert_eq!(
            result.rgba[1], result.rgba[2],
            "grayscale penuh: G harus sama dengan B"
        );
    }

    #[test]
    fn apply_effects_grayscale_partial_mix_is_between_original_and_gray() {
        let frame = solid_frame(2, 2, [255, 0, 0, 255]);
        let full_gray = apply_effects(
            &frame,
            &ResolvedEffects {
                grayscale: 1.0,
                ..identity()
            },
        );
        let half_gray = apply_effects(
            &frame,
            &ResolvedEffects {
                grayscale: 0.5,
                ..identity()
            },
        );
        // R di half_gray harus di antara R asli (255) dan R full_gray.
        assert!(half_gray.rgba[0] < 255 && half_gray.rgba[0] > full_gray.rgba[0]);
    }

    #[test]
    fn apply_effects_saturation_zero_matches_full_grayscale() {
        let frame = solid_frame(2, 2, [255, 128, 0, 255]);
        let via_saturation = apply_effects(
            &frame,
            &ResolvedEffects {
                saturation: 0.0,
                ..identity()
            },
        );
        let via_grayscale = apply_effects(
            &frame,
            &ResolvedEffects {
                grayscale: 1.0,
                ..identity()
            },
        );
        assert_eq!(
            via_saturation.rgba, via_grayscale.rgba,
            "saturation 0.0 harus identik dengan grayscale 1.0 (luminance sama)"
        );
    }

    #[test]
    fn apply_effects_contrast_pushes_values_away_from_midpoint() {
        let frame = solid_frame(2, 2, [180, 180, 180, 255]); // di atas titik tengah 0.5 (~127)
        let resolved = ResolvedEffects {
            contrast: 2.0,
            ..identity()
        };
        let result = apply_effects(&frame, &resolved);
        assert!(
            result.rgba[0] > 180,
            "contrast > 1.0 pada channel di atas 0.5 harus mendorongnya lebih tinggi lagi"
        );
    }

    #[test]
    fn apply_effects_blur_averages_sharp_edge() {
        // Kanvas separuh putih separuh hitam (tepi tajam vertikal) --
        // setelah blur, pixel persis di tepi harus jadi abu-abu (dicampur),
        // bukan lagi murni hitam/putih.
        let width = 10u32;
        let height = 10u32;
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let _ = y;
                let value = if x < width / 2 { 255 } else { 0 };
                rgba.extend_from_slice(&[value, value, value, 255]);
            }
        }
        let frame = Frame {
            dimensions: Dimensions { width, height },
            rgba,
        };
        let resolved = ResolvedEffects {
            blur: 3.0,
            ..identity()
        };
        let result = apply_effects(&frame, &resolved);

        let mid_y = (height / 2) as usize;
        let edge_x = (width / 2) as usize;
        let idx = (mid_y * width as usize + edge_x) * 4;
        let value = result.rgba[idx];
        assert!(
            value > 10 && value < 245,
            "pixel di tepi tajam setelah blur harus jadi abu-abu campuran, didapat {value}"
        );
    }

    #[test]
    fn apply_effects_blur_zero_keeps_frame_unchanged() {
        let frame = solid_frame(4, 4, [50, 60, 70, 255]);
        let resolved = ResolvedEffects {
            brightness: 0.1,
            blur: 0.0,
            ..identity()
        };
        let with_blur_zero = apply_effects(&frame, &resolved);
        let without_blur_field = apply_effects(
            &frame,
            &ResolvedEffects {
                brightness: 0.1,
                ..identity()
            },
        );
        assert_eq!(with_blur_zero.rgba, without_blur_field.rgba);
    }

    #[test]
    fn resolve_effects_uses_identity_defaults_for_constant_values() {
        let effects = Effects::identity();
        let resolved = resolve_effects(&effects, 0);
        assert_eq!(resolved, identity());
    }

    #[test]
    fn resolve_effects_evaluates_keyframed_brightness_over_time() {
        use crate::keyframe::{Easing, Keyframe};
        let mut effects = Effects::identity();
        effects.brightness = AnimatedValue::new();
        effects
            .brightness
            .add_keyframe(Keyframe::new(0, 0.0, Easing::Linear));
        effects
            .brightness
            .add_keyframe(Keyframe::new(1000, 1.0, Easing::Linear));

        assert_eq!(resolve_effects(&effects, 0).brightness, 0.0);
        assert_eq!(resolve_effects(&effects, 500).brightness, 0.5);
        assert_eq!(resolve_effects(&effects, 1000).brightness, 1.0);
    }
}
