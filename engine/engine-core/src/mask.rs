//! Masking: menyembunyikan sebagian area sebuah clip lewat bentuk tertentu
//! (rect/ellipse/custom vector path), dievaluasi sebagai alpha mask lalu
//! dikalikan ke alpha channel frame asli.
//!
//! Desain: `Mask` adalah *definisi* bentuk (bisa di-keyframe posisi/ukurannya
//! lewat `AnimatedValue`, sama seperti `Transform`), sedangkan fungsi di
//! modul ini yang mengevaluasinya jadi buffer alpha grayscale pada satu
//! waktu tertentu, lalu `compositor.rs` yang mengalikannya ke `Frame`.
//!
//! Kenapa alpha mask (grayscale 0..255), bukan boolean mask: supaya tepi
//! mask bisa di-*feather* (gradasi halus, bukan tepi tajam/aliased), dan
//! supaya custom vector mask (SVG dengan opacity/gradient sendiri) bisa
//! dipakai apa adanya tanpa threshold biner.

use serde::{Deserialize, Serialize};

use crate::keyframe::AnimatedValue;
use crate::media::source::{Dimensions, Frame};
use crate::timeline::TimeUs;

/// Bentuk geometris dasar untuk shape mask. Posisi & ukuran dalam pixel,
/// relatif ke pojok kiri-atas frame clip (bukan ke canvas project) — sama
/// seperti konvensi `Transform::position_x/y` di `timeline.rs`, supaya
/// perilakunya konsisten saat clip dipindah di timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeGeometry {
    pub x: AnimatedValue<f64>,
    pub y: AnimatedValue<f64>,
    pub width: AnimatedValue<f64>,
    pub height: AnimatedValue<f64>,
}

impl ShapeGeometry {
    /// Geometri default: mask selebar/setinggi 100x100 di pojok kiri-atas.
    /// Nilai ini sengaja sembarang (bukan auto-fit ukuran frame) karena
    /// `ShapeGeometry` di-evaluasi lepas dari frame yang sedang di-mask —
    /// pemanggil (UI/engine) yang menyesuaikan ke ukuran clip saat membuat
    /// mask baru.
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x: AnimatedValue::constant(x),
            y: AnimatedValue::constant(y),
            width: AnimatedValue::constant(width),
            height: AnimatedValue::constant(height),
        }
    }
}

/// Jenis & sumber mask yang didukung.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MaskShape {
    /// Persegi (opsional rounded corner lewat `corner_radius`).
    Rect {
        geometry: ShapeGeometry,
        corner_radius: f64,
    },
    /// Elips, memenuhi bounding box dari `geometry`.
    Ellipse { geometry: ShapeGeometry },
    /// Custom path dari file SVG — source_id merujuk ke source media yang
    /// sama seperti clip biasa (didaftarkan lewat `SourceRegistry`). Alpha
    /// channel hasil rasterisasi SVG itu sendiri yang dipakai sebagai mask,
    /// jadi desainer bisa pakai shape apapun yang bisa digambar di SVG
    /// (termasuk gradient untuk feather manual).
    Vector { source_id: String },
    /// Track/alpha matte: memakai clip lain (`source_id`, di-resolve lewat
    /// `SourceResolver` yang sama) sebagai sumber mask, dievaluasi pada
    /// waktu yang sama (`relative_time`) dengan clip yang di-mask — mirip
    /// "track matte" di After Effects/Premiere. `mode` menentukan bagaimana
    /// frame sumber dikonversi jadi alpha: lewat alpha channel-nya sendiri
    /// (`Alpha`) atau lewat luminance RGB-nya (`Luma`, untuk source yang
    /// opaque penuh tapi polanya ada di kecerahan, mis. video hitam-putih).
    Track {
        source_id: String,
        mode: TrackMaskMode,
    },
}

/// Mode konversi frame sumber track mask jadi alpha mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackMaskMode {
    /// Pakai alpha channel frame sumber apa adanya.
    Alpha,
    /// Pakai luminance (ITU-R BT.601: 0.299R + 0.587G + 0.114B) frame sumber
    /// sebagai alpha — berguna untuk source RGB opaque (video/gambar) yang
    /// ingin dipakai sebagai mask berdasarkan terang-gelapnya.
    Luma,
}

/// Mask yang menempel ke sebuah clip: bentuknya (`shape`), apakah areanya
/// dibalik (`invert`), dan seberapa halus tepinya (`feather_px`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    pub shape: MaskShape,
    /// Jika `true`, area YANG DI LUAR shape yang tampil (area dalam shape
    /// yang disembunyikan) — kebalikan dari default.
    #[serde(default)]
    pub invert: bool,
    /// Radius blur di tepi mask dalam pixel, untuk transisi halus alih-alih
    /// tepi tajam. 0.0 = tepi tajam (default).
    #[serde(default)]
    pub feather_px: f64,
}

impl Mask {
    pub fn rect(geometry: ShapeGeometry) -> Self {
        Self {
            shape: MaskShape::Rect {
                geometry,
                corner_radius: 0.0,
            },
            invert: false,
            feather_px: 0.0,
        }
    }

    pub fn ellipse(geometry: ShapeGeometry) -> Self {
        Self {
            shape: MaskShape::Ellipse { geometry },
            invert: false,
            feather_px: 0.0,
        }
    }

    pub fn vector(source_id: impl Into<String>) -> Self {
        Self {
            shape: MaskShape::Vector {
                source_id: source_id.into(),
            },
            invert: false,
            feather_px: 0.0,
        }
    }

    pub fn track(source_id: impl Into<String>, mode: TrackMaskMode) -> Self {
        Self {
            shape: MaskShape::Track {
                source_id: source_id.into(),
                mode,
            },
            invert: false,
            feather_px: 0.0,
        }
    }

    pub fn inverted(mut self) -> Self {
        self.invert = true;
        self
    }

    pub fn with_feather(mut self, feather_px: f64) -> Self {
        self.feather_px = feather_px;
        self
    }
}

/// Buffer alpha grayscale (0..255 per pixel, row-major, panjang = width*height),
/// dipisah dari `Frame` (yang RGBA penuh) karena mask sendiri tidak punya warna.
pub struct AlphaMask {
    pub dimensions: Dimensions,
    pub values: Vec<u8>,
}

/// Evaluasi `ShapeGeometry` pada `relative_time` jadi angka konkret.
struct ResolvedGeometry {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

fn resolve_geometry(geometry: &ShapeGeometry, relative_time: TimeUs) -> ResolvedGeometry {
    ResolvedGeometry {
        x: geometry.x.value_at(relative_time).unwrap_or(0.0),
        y: geometry.y.value_at(relative_time).unwrap_or(0.0),
        width: geometry.width.value_at(relative_time).unwrap_or(0.0),
        height: geometry.height.value_at(relative_time).unwrap_or(0.0),
    }
}

/// Hasilkan `AlphaMask` dari shape rect pada ukuran `output_size`, dengan
/// opsional rounded corner dan feather. Dikerjakan secara langsung per-pixel
/// (bukan lewat rasterizer vektor) karena bentuknya primitif & sudah pasti
/// axis-aligned — tidak butuh beban resvg untuk ini.
fn rasterize_rect(
    output_size: Dimensions,
    geom: &ResolvedGeometry,
    corner_radius: f64,
    feather_px: f64,
) -> Vec<u8> {
    let Dimensions { width, height } = output_size;
    let mut values = vec![0u8; width as usize * height as usize];

    let (rx, ry, rw, rh) = (geom.x, geom.y, geom.width.max(0.0), geom.height.max(0.0));
    let radius = corner_radius.max(0.0).min(rw.min(rh) / 2.0);

    for py in 0..height {
        for px in 0..width {
            // Jarak sinyal (signed distance) dari pixel ke tepi rect: negatif
            // = di dalam, positif = di luar. Dipakai untuk rect biasa maupun
            // rounded-rect (via jarak ke "rect inti" yang diperkecil radius,
            // ditambah radius lagi) — pendekatan standar signed-distance-field
            // untuk rounded rect.
            let fx = px as f64 + 0.5;
            let fy = py as f64 + 0.5;

            let dist = if radius > 0.0 {
                // Jarak terhadap rect yang diperkecil sebesar radius di tiap sisi.
                let inner_x0 = rx + radius;
                let inner_y0 = ry + radius;
                let inner_x1 = rx + rw - radius;
                let inner_y1 = ry + rh - radius;
                let cx = fx.clamp(inner_x0, inner_x1);
                let cy = fy.clamp(inner_y0, inner_y1);
                ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() - radius
            } else {
                let dx = (rx - fx).max(fx - (rx + rw));
                let dy = (ry - fy).max(fy - (ry + rh));
                if dx.max(dy) < 0.0 {
                    dx.max(dy)
                } else {
                    (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt()
                }
            };

            values[py as usize * width as usize + px as usize] =
                distance_to_alpha(dist, feather_px);
        }
    }

    values
}

/// Hasilkan `AlphaMask` dari shape ellipse (memenuhi bounding box `geom`).
fn rasterize_ellipse(output_size: Dimensions, geom: &ResolvedGeometry, feather_px: f64) -> Vec<u8> {
    let Dimensions { width, height } = output_size;
    let mut values = vec![0u8; width as usize * height as usize];

    let rw = geom.width.max(1e-6);
    let rh = geom.height.max(1e-6);
    let cx = geom.x + rw / 2.0;
    let cy = geom.y + rh / 2.0;
    let a = rw / 2.0;
    let b = rh / 2.0;

    for py in 0..height {
        for px in 0..width {
            let fx = px as f64 + 0.5;
            let fy = py as f64 + 0.5;

            // Normalized ellipse equation: (x/a)^2 + (y/b)^2 = 1 di tepi.
            // Dikonversi jadi perkiraan jarak pixel (bukan jarak elips eksak,
            // tapi cukup halus untuk feathering) dengan mengalikan deviasi
            // dari 1.0 dengan radius rata-rata.
            let nx = (fx - cx) / a;
            let ny = (fy - cy) / b;
            let normalized = (nx * nx + ny * ny).sqrt();
            let dist = (normalized - 1.0) * ((a + b) / 2.0);

            values[py as usize * width as usize + px as usize] =
                distance_to_alpha(dist, feather_px);
        }
    }

    values
}

/// Konversi signed distance (negatif = dalam shape, positif = luar) jadi
/// nilai alpha 0..255, dengan transisi selebar `feather_px` di sekitar tepi
/// (dist == 0). Tanpa feather (`feather_px <= 0`), hasilnya tepi tajam biner.
fn distance_to_alpha(dist: f64, feather_px: f64) -> u8 {
    if feather_px <= 0.0 {
        return if dist <= 0.0 { 255 } else { 0 };
    }
    // dist == -feather_px/2 -> alpha 255 (dalam penuh)
    // dist == +feather_px/2 -> alpha 0 (luar penuh)
    let t = (0.5 - dist / feather_px).clamp(0.0, 1.0);
    (t * 255.0).round() as u8
}

/// Resize sebuah buffer RGBA ke `target` lewat nearest-neighbor — dipakai
/// saat frame sumber track mask berbeda dimensi dari frame yang di-mask.
/// Nearest-neighbor dipilih (bukan bilinear) karena kesederhanaannya cukup
/// untuk mask (yang nilainya akan di-feather terpisah jika perlu), dan
/// menghindari duplikasi logic dengan `scale_frame` milik compositor yang
/// bekerja dengan factor, bukan target dimensi eksplisit.
fn resize_rgba_nearest(frame: &Frame, target: Dimensions) -> Frame {
    if frame.dimensions == target {
        return Frame {
            dimensions: frame.dimensions,
            rgba: frame.rgba.clone(),
        };
    }

    let mut rgba = vec![0u8; target.width as usize * target.height as usize * 4];
    for y in 0..target.height {
        let src_y = (y as u64 * frame.dimensions.height as u64 / target.height.max(1) as u64)
            .min(frame.dimensions.height.saturating_sub(1) as u64) as u32;
        for x in 0..target.width {
            let src_x = (x as u64 * frame.dimensions.width as u64 / target.width.max(1) as u64)
                .min(frame.dimensions.width.saturating_sub(1) as u64)
                as u32;
            let src_idx = (src_y as usize * frame.dimensions.width as usize + src_x as usize) * 4;
            let dst_idx = (y as usize * target.width as usize + x as usize) * 4;
            rgba[dst_idx..dst_idx + 4].copy_from_slice(&frame.rgba[src_idx..src_idx + 4]);
        }
    }

    Frame {
        dimensions: target,
        rgba,
    }
}

/// Evaluasi sebuah `Mask` jadi `AlphaMask` pada `relative_time`, untuk
/// output berukuran `output_size`. `resolve_source_frame` dipanggil untuk
/// `MaskShape::Vector` (dengan waktu 0, karena SVG statis tidak bergantung
/// waktu) maupun `MaskShape::Track` (dengan `relative_time`, supaya frame
/// clip mask yang diambil sinkron dengan posisi clip yang di-mask) — closure
/// supaya modul ini tidak perlu bergantung langsung pada
/// `SourceResolver`/`FrameDecoder` dari compositor (dependency diserahkan ke
/// pemanggil, pola yang sama seperti trait `SourceResolver` di `compositor.rs`).
pub fn evaluate_mask(
    mask: &Mask,
    output_size: Dimensions,
    relative_time: TimeUs,
    mut resolve_source_frame: impl FnMut(&str, TimeUs) -> Option<Frame>,
) -> AlphaMask {
    let mut values = match &mask.shape {
        MaskShape::Rect {
            geometry,
            corner_radius,
        } => {
            let geom = resolve_geometry(geometry, relative_time);
            rasterize_rect(output_size, &geom, *corner_radius, mask.feather_px)
        }
        MaskShape::Ellipse { geometry } => {
            let geom = resolve_geometry(geometry, relative_time);
            rasterize_ellipse(output_size, &geom, mask.feather_px)
        }
        MaskShape::Vector { source_id } => {
            // Alpha channel SVG yang sudah dirasterisasi dipakai langsung
            // sebagai mask — mendukung shape custom apapun yang bisa
            // digambar di SVG, termasuk gradient buatan tangan sebagai
            // feather manual, tanpa logic tambahan di sini.
            match resolve_source_frame(source_id, 0) {
                Some(frame) if frame.dimensions == output_size => {
                    frame.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect()
                }
                _ => vec![0u8; output_size.width as usize * output_size.height as usize],
            }
        }
        MaskShape::Track { source_id, mode } => {
            match resolve_source_frame(source_id, relative_time) {
                Some(frame) => {
                    let frame = resize_rgba_nearest(&frame, output_size);
                    match mode {
                        TrackMaskMode::Alpha => {
                            frame.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect()
                        }
                        TrackMaskMode::Luma => frame
                            .rgba
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|p| {
                                // ITU-R BT.601 luma, nilai pecahan dibulatkan.
                                let luma =
                                    0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
                                luma.round().clamp(0.0, 255.0) as u8
                            })
                            .collect(),
                    }
                }
                None => vec![0u8; output_size.width as usize * output_size.height as usize],
            }
        }
    };

    if mask.invert {
        for v in values.iter_mut() {
            *v = 255 - *v;
        }
    }

    AlphaMask {
        dimensions: output_size,
        values,
    }
}

/// Kalikan `AlphaMask` ke alpha channel sebuah `Frame` (in-place di clone).
/// Dipanggil compositor setelah mask dievaluasi, sebelum opacity/blending
/// biasa — supaya mask bekerja di ruang "alpha asli clip", konsisten
/// dengan urutan operasi transform lain di `compositor.rs`.
pub fn apply_mask(frame: &Frame, mask: &AlphaMask) -> Frame {
    debug_assert_eq!(
        frame.dimensions, mask.dimensions,
        "AlphaMask harus seukuran frame yang di-mask"
    );

    let mut rgba = frame.rgba.clone();
    for (pixel, &mask_alpha) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(mask.values.iter())
    {
        let original_a = pixel[3] as f64 / 255.0;
        let mask_a = mask_alpha as f64 / 255.0;
        pixel[3] = (original_a * mask_a * 255.0).round() as u8;
    }

    Frame {
        dimensions: frame.dimensions,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size() -> Dimensions {
        Dimensions {
            width: 10,
            height: 10,
        }
    }

    #[test]
    fn rect_mask_hides_pixels_outside_geometry() {
        let mask = Mask::rect(ShapeGeometry::new(2.0, 2.0, 4.0, 4.0));
        let alpha = evaluate_mask(&mask, size(), 0, |_, _| None);

        // Pixel di tengah area rect (mis. x=3,y=3) harus tampil (alpha tinggi).
        assert_eq!(alpha.values[3 * 10 + 3], 255);
        // Pixel di luar area rect (mis. x=8,y=8) harus tersembunyi (alpha 0).
        assert_eq!(alpha.values[8 * 10 + 8], 0);
    }

    #[test]
    fn ellipse_mask_hides_corners_of_its_bounding_box() {
        let mask = Mask::ellipse(ShapeGeometry::new(0.0, 0.0, 10.0, 10.0));
        let alpha = evaluate_mask(&mask, size(), 0, |_, _| None);

        // Pusat elips (5,5) harus tampil penuh.
        assert_eq!(alpha.values[5 * 10 + 5], 255);
        // Pojok bounding box (0,0) harus di luar elips -> tersembunyi.
        assert_eq!(alpha.values[0], 0);
    }

    #[test]
    fn invert_flips_visible_and_hidden_areas() {
        let mask = Mask::rect(ShapeGeometry::new(2.0, 2.0, 4.0, 4.0)).inverted();
        let alpha = evaluate_mask(&mask, size(), 0, |_, _| None);

        // Dengan invert, pixel di DALAM rect jadi tersembunyi...
        assert_eq!(alpha.values[3 * 10 + 3], 0);
        // ...dan pixel di LUAR rect jadi tampil.
        assert_eq!(alpha.values[8 * 10 + 8], 255);
    }

    #[test]
    fn feather_produces_gradual_transition_at_edge() {
        let sharp = Mask::rect(ShapeGeometry::new(2.0, 2.0, 4.0, 4.0));
        let feathered = sharp.clone().with_feather(4.0);

        let sharp_alpha = evaluate_mask(&sharp, size(), 0, |_, _| None);
        let feathered_alpha = evaluate_mask(&feathered, size(), 0, |_, _| None);

        // Di tepi (mis. x=6,y=3, tepat di batas kanan rect x=2..6), versi
        // tajam akan langsung 0 atau 255, sedangkan versi feather harus ada
        // nilai di antaranya (transisi halus).
        let edge_sharp = sharp_alpha.values[3 * 10 + 6];
        let edge_feathered = feathered_alpha.values[3 * 10 + 6];
        assert!(
            edge_sharp == 0 || edge_sharp == 255,
            "tepi tajam harus biner, got {edge_sharp}"
        );
        assert!(
            edge_feathered > 0 && edge_feathered < 255,
            "tepi feather harus gradual, got {edge_feathered}"
        );
    }

    #[test]
    fn vector_mask_uses_alpha_channel_of_resolved_frame() {
        let mask = Mask::vector("my-svg-mask");
        // Simulasikan frame hasil rasterisasi SVG: setengah kiri alpha 255, kanan alpha 0.
        let mut rgba = vec![0u8; size().width as usize * size().height as usize * 4];
        for y in 0..10usize {
            for x in 0..10usize {
                let idx = (y * 10 + x) * 4;
                rgba[idx + 3] = if x < 5 { 255 } else { 0 };
            }
        }
        let fake_frame = Frame {
            dimensions: size(),
            rgba,
        };

        let alpha = evaluate_mask(&mask, size(), 0, |source_id, _time| {
            assert_eq!(source_id, "my-svg-mask");
            Some(fake_frame.clone())
        });

        assert_eq!(alpha.values[5 * 10 + 2], 255);
        assert_eq!(alpha.values[5 * 10 + 7], 0);
    }

    #[test]
    fn vector_mask_falls_back_to_fully_hidden_when_unresolved() {
        let mask = Mask::vector("missing");
        let alpha = evaluate_mask(&mask, size(), 0, |_, _| None);
        assert!(alpha.values.iter().all(|&v| v == 0));
    }

    #[test]
    fn track_mask_alpha_mode_uses_source_frame_alpha_channel() {
        let mask = Mask::track("matte-clip", TrackMaskMode::Alpha);
        let mut rgba = vec![0u8; size().width as usize * size().height as usize * 4];
        for y in 0..10usize {
            for x in 0..10usize {
                let idx = (y * 10 + x) * 4;
                rgba[idx + 3] = if x < 5 { 200 } else { 10 };
            }
        }
        let source_frame = Frame {
            dimensions: size(),
            rgba,
        };

        let alpha = evaluate_mask(&mask, size(), 123, |source_id, time| {
            assert_eq!(source_id, "matte-clip");
            // Harus dipanggil dengan relative_time yang sama dipakai
            // evaluate_mask, supaya frame clip mask sinkron dengan clip
            // yang di-mask (bukan selalu waktu 0 seperti Vector).
            assert_eq!(time, 123);
            Some(source_frame.clone())
        });

        assert_eq!(alpha.values[5 * 10 + 2], 200);
        assert_eq!(alpha.values[5 * 10 + 7], 10);
    }

    #[test]
    fn track_mask_luma_mode_converts_brightness_to_alpha() {
        let mask = Mask::track("matte-clip", TrackMaskMode::Luma);
        let mut rgba = vec![255u8; size().width as usize * size().height as usize * 4];
        // Pixel di (2,5): hitam penuh (luma 0). Pixel di (7,5): putih penuh (luma 255).
        let black_idx = (5 * 10 + 2) * 4;
        rgba[black_idx] = 0;
        rgba[black_idx + 1] = 0;
        rgba[black_idx + 2] = 0;
        let source_frame = Frame {
            dimensions: size(),
            rgba,
        };

        let alpha = evaluate_mask(&mask, size(), 0, |_, _| Some(source_frame.clone()));

        assert_eq!(
            alpha.values[5 * 10 + 2],
            0,
            "pixel hitam harus jadi alpha 0"
        );
        assert_eq!(
            alpha.values[5 * 10 + 7],
            255,
            "pixel putih harus jadi alpha 255"
        );
    }

    #[test]
    fn track_mask_resizes_source_frame_to_match_output_size() {
        // Source frame 2x2 (lebih kecil dari output 10x10): harus di-resize
        // dulu, bukan error atau diam-diam diabaikan.
        let small = Frame {
            dimensions: Dimensions {
                width: 2,
                height: 2,
            },
            rgba: vec![
                255, 0, 0, 255, // (0,0) merah
                0, 255, 0, 255, // (1,0) hijau
                0, 0, 255, 255, // (0,1) biru
                255, 255, 0, 255, // (1,1) kuning
            ],
        };
        let mask = Mask::track("small-matte", TrackMaskMode::Alpha);
        let alpha = evaluate_mask(&mask, size(), 0, |_, _| Some(small.clone()));

        // Semua pixel alpha source = 255, jadi hasil resize juga harus semua 255.
        assert!(alpha.values.iter().all(|&v| v == 255));
    }

    #[test]
    fn track_mask_falls_back_to_fully_hidden_when_unresolved() {
        let mask = Mask::track("missing", TrackMaskMode::Alpha);
        let alpha = evaluate_mask(&mask, size(), 0, |_, _| None);
        assert!(alpha.values.iter().all(|&v| v == 0));
    }

    #[test]
    fn apply_mask_multiplies_alpha_channel() {
        let frame = Frame {
            dimensions: size(),
            rgba: vec![255u8; size().width as usize * size().height as usize * 4],
        };
        let alpha = AlphaMask {
            dimensions: size(),
            values: vec![128u8; size().width as usize * size().height as usize],
        };

        let masked = apply_mask(&frame, &alpha);
        // Alpha asli 255 * mask ~50% (128/255) harus jadi ~128.
        assert!(
            (120..136).contains(&masked.rgba[3]),
            "got {}",
            masked.rgba[3]
        );
        // Channel warna tidak boleh berubah (masking cuma memengaruhi alpha).
        assert_eq!(masked.rgba[0], 255);
    }
}
