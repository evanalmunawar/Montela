//! Isi warna/gradasi sebuah klip: mengganti warna bentuk dan teks, atau jadi
//! lapisan di atas video dan gambar. Alpha frame (bentuknya) tidak berubah.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::keyframe::AnimatedValue;
use crate::media::source::Frame;
use crate::timeline::TimeUs;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillKind {
    /// Bentuk dan teks jadi tidak terisi.
    None,
    Solid,
    Linear,
    Radial,
    /// Berputar mengelilingi pusat.
    Sweep,
    /// Diisi foto/video (khusus teks dan bentuk).
    Media,
}

/// Foto/video pengisi. Selalu menutupi seluruh bidang (cover), jadi tetap pas
/// walau ukuran klipnya diubah.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FillMedia {
    pub source_id: String,
    /// Posisi awal di video pengisi (dipakai setelah klip dipotong).
    #[serde(default)]
    pub start_at: TimeUs,
    /// Pembesaran di atas ukuran pas, >= 1.
    pub zoom: AnimatedValue<f64>,
    /// Bagian berlebih yang ditampilkan: 0 = kiri/atas, 0.5 = tengah, 1 = kanan/bawah.
    pub x: AnimatedValue<f64>,
    pub y: AnimatedValue<f64>,
}

/// Titik warna gradasi; `pos` 0..1, channel warna 0..255.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FillStop {
    pub pos: AnimatedValue<f64>,
    pub r: AnimatedValue<f64>,
    pub g: AnimatedValue<f64>,
    pub b: AnimatedValue<f64>,
    pub a: AnimatedValue<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fill {
    pub kind: FillKind,
    pub stops: Vec<FillStop>,
    /// Derajat: arah gradasi lurus, atau titik mulai gradasi putar.
    pub angle: AnimatedValue<f64>,
    pub opacity: AnimatedValue<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<FillMedia>,
}

const STEPS: usize = 256;

/// Warna di sepanjang gradasi, sudah dievaluasi pada satu waktu.
fn ramp(fill: &Fill, time: TimeUs) -> [[f32; 4]; STEPS] {
    let value = |v: &AnimatedValue<f64>| v.value_at(time).unwrap_or(0.0) as f32;
    let mut stops: Vec<(f32, [f32; 4])> = fill
        .stops
        .iter()
        .map(|s| {
            (
                value(&s.pos),
                [value(&s.r), value(&s.g), value(&s.b), value(&s.a) / 255.0],
            )
        })
        .collect();
    if fill.kind == FillKind::Solid {
        stops.truncate(1);
    }
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    std::array::from_fn(|i| {
        let t = i as f32 / (STEPS - 1) as f32;
        let next = stops.iter().position(|(pos, _)| *pos > t);
        match next {
            _ if stops.is_empty() => [0.0; 4],
            Some(0) => stops[0].1,
            None => stops[stops.len() - 1].1,
            Some(n) => {
                let (from, a) = stops[n - 1];
                let (to, b) = stops[n];
                let mix = (t - from) / (to - from);
                std::array::from_fn(|c| a[c] + (b[c] - a[c]) * mix)
            }
        }
    })
}

/// Kotak pembatas pixel yang terlihat: (kiri, atas, lebar, tinggi).
pub fn bounds(frame: &Frame) -> (f32, f32, f32, f32) {
    let width = frame.dimensions.width as usize;
    let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
    for (i, pixel) in frame.rgba.as_chunks::<4>().0.iter().enumerate() {
        if pixel[3] > 0 {
            let (x, y) = (i % width, i / width);
            (left, top) = (left.min(x), top.min(y));
            (right, bottom) = (right.max(x + 1), bottom.max(y + 1));
        }
    }
    if right == 0 {
        return (0.0, 0.0, 1.0, 1.0);
    }
    (
        left as f32,
        top as f32,
        (right - left) as f32,
        (bottom - top) as f32,
    )
}

/// Ukuran decode (relatif ke asli) yang cukup untuk menutupi `area`.
pub fn cover_scale(media: (u32, u32), area: (f32, f32), zoom: f32) -> f32 {
    (area.0 / media.0.max(1) as f32).max(area.1 / media.1.max(1) as f32) * zoom.max(1.0)
}

/// Isi bagian terlihat `frame` dengan `source`; bentuknya (alpha) tetap.
pub fn apply_media_fill(frame: &mut Frame, source: &Frame, fill: &Fill, time: TimeUs) {
    let Some(media) = &fill.media else { return };
    let value = |v: &AnimatedValue<f64>, or: f64| v.value_at(time).unwrap_or(or) as f32;
    let opacity = value(&fill.opacity, 1.0).clamp(0.0, 1.0);
    let zoom = value(&media.zoom, 1.0).max(1.0);
    let (pan_x, pan_y) = (
        value(&media.x, 0.5).clamp(0.0, 1.0),
        value(&media.y, 0.5).clamp(0.0, 1.0),
    );
    let (left, top, w, h) = bounds(frame);
    let (sw, sh) = (
        source.dimensions.width as usize,
        source.dimensions.height as usize,
    );
    if sw == 0 || sh == 0 {
        return;
    }
    let scale = cover_scale((sw as u32, sh as u32), (w, h), zoom);
    let origin_x = left - (sw as f32 * scale - w) * pan_x;
    let origin_y = top - (sh as f32 * scale - h) * pan_y;
    let width = frame.dimensions.width as usize;

    frame
        .rgba
        .par_chunks_mut(width * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let v = ((y as f32 + 0.5 - origin_y) / scale - 0.5).clamp(0.0, (sh - 1) as f32);
            let (v0, fv) = (v as usize, v.fract());
            let v1 = (v0 + 1).min(sh - 1);
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if pixel[3] == 0 {
                    continue;
                }
                let u = ((x as f32 + 0.5 - origin_x) / scale - 0.5).clamp(0.0, (sw - 1) as f32);
                let (u0, fu) = (u as usize, u.fract());
                let u1 = (u0 + 1).min(sw - 1);
                let at = |x: usize, y: usize, c: usize| source.rgba[(y * sw + x) * 4 + c] as f32;
                let sample: [f32; 4] = std::array::from_fn(|c| {
                    let upper = at(u0, v0, c) + (at(u1, v0, c) - at(u0, v0, c)) * fu;
                    let lower = at(u0, v1, c) + (at(u1, v1, c) - at(u0, v1, c)) * fu;
                    upper + (lower - upper) * fv
                });
                let alpha = pixel[3] as f32 * sample[3] / 255.0 * opacity;
                *pixel = [
                    sample[0].round() as u8,
                    sample[1].round() as u8,
                    sample[2].round() as u8,
                    alpha.round() as u8,
                ];
            }
        });
}

/// `replace`: warna frame diganti dan alpha-nya dikali alpha isi (bentuk/teks).
/// Kalau tidak, isi dicampur di atas warna asli (video/gambar).
pub fn apply_fill(frame: &mut Frame, fill: &Fill, time: TimeUs, replace: bool) {
    if fill.kind == FillKind::None {
        if replace {
            frame.rgba.par_chunks_mut(4).for_each(|p| p[3] = 0);
        }
        return;
    }
    // Media butuh decoder; diurus compositor lewat `apply_media_fill`.
    if fill.kind == FillKind::Media {
        return;
    }
    let opacity = fill.opacity.value_at(time).unwrap_or(1.0).clamp(0.0, 1.0) as f32;
    let colors = ramp(fill, time);
    let angle = fill.angle.value_at(time).unwrap_or(0.0).to_radians() as f32;
    let (sin, cos) = angle.sin_cos();
    // Teks dan bentuk: gradasi mengikuti bagian yang terlihat.
    let (left, top, w, h) = if replace {
        bounds(frame)
    } else {
        (
            0.0,
            0.0,
            frame.dimensions.width as f32,
            frame.dimensions.height as f32,
        )
    };
    let (cx, cy) = (left + w / 2.0, top + h / 2.0);
    let along = ((w * cos).abs() + (h * sin).abs()).max(1.0);
    let radius = (w.hypot(h) / 2.0).max(1.0);
    let width = frame.dimensions.width as usize;
    let kind = fill.kind;

    frame
        .rgba
        .par_chunks_mut(width * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let dy = y as f32 + 0.5 - cy;
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if pixel[3] == 0 {
                    continue;
                }
                let dx = x as f32 + 0.5 - cx;
                let t = match kind {
                    FillKind::Linear => (dx * cos + dy * sin) / along + 0.5,
                    FillKind::Radial => dx.hypot(dy) / radius,
                    FillKind::Sweep => {
                        ((dy.atan2(dx) - angle) / std::f32::consts::TAU).rem_euclid(1.0)
                    }
                    FillKind::Solid | FillKind::None | FillKind::Media => 0.0,
                };
                let [r, g, b, a] = colors[(t.clamp(0.0, 1.0) * (STEPS - 1) as f32) as usize];
                let strength = a * opacity;
                if replace {
                    *pixel = [
                        r.round() as u8,
                        g.round() as u8,
                        b.round() as u8,
                        (pixel[3] as f32 * strength).round() as u8,
                    ];
                } else {
                    for (channel, color) in pixel.iter_mut().zip([r, g, b]) {
                        *channel =
                            (*channel as f32 + (color - *channel as f32) * strength).round() as u8;
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::source::Dimensions;

    fn stop(pos: f64, r: f64, b: f64) -> FillStop {
        let c = AnimatedValue::constant;
        FillStop {
            pos: c(pos),
            r: c(r),
            g: c(0.0),
            b: c(b),
            a: c(255.0),
        }
    }

    fn fill(kind: FillKind, opacity: f64) -> Fill {
        Fill {
            kind,
            stops: vec![stop(0.0, 255.0, 0.0), stop(1.0, 0.0, 255.0)],
            angle: AnimatedValue::constant(0.0),
            opacity: AnimatedValue::constant(opacity),
            media: None,
        }
    }

    fn gray() -> Frame {
        let mut rgba = [100, 100, 100, 255].repeat(10);
        rgba[3] = 0;
        Frame {
            dimensions: Dimensions {
                width: 10,
                height: 1,
            },
            rgba,
        }
    }

    #[test]
    fn replaces_colors_but_keeps_shape() {
        let mut frame = gray();
        apply_fill(&mut frame, &fill(FillKind::Linear, 1.0), 0, true);
        assert_eq!(frame.rgba[3], 0);
        assert!(frame.rgba[4] > 200 && frame.rgba[6] < 50);
        assert!(frame.rgba[36] < 50 && frame.rgba[38] > 200);
        apply_fill(&mut frame, &fill(FillKind::None, 1.0), 0, true);
        assert!(frame.rgba.chunks(4).all(|p| p[3] == 0));
    }

    #[test]
    fn media_covers_shape_and_pans() {
        let c = AnimatedValue::constant;
        // Sumber 2x1 (merah, biru) menutupi bidang 10x1.
        let source = Frame {
            dimensions: Dimensions {
                width: 2,
                height: 1,
            },
            rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
        };
        let mut media = fill(FillKind::Media, 1.0);
        media.media = Some(FillMedia {
            source_id: "m".into(),
            start_at: 0,
            zoom: c(2.0),
            x: c(0.0),
            y: c(0.5),
        });
        let mut left = gray();
        apply_media_fill(&mut left, &source, &media, 0);
        assert_eq!(left.rgba[3], 0);
        assert!(left.rgba[4] > 200);
        media.media.as_mut().unwrap().x = c(1.0);
        let mut right = gray();
        apply_media_fill(&mut right, &source, &media, 0);
        assert!(right.rgba[6] > 100 && right.rgba[6] > left.rgba[6]);
    }

    #[test]
    fn tints_media_by_opacity() {
        let mut frame = gray();
        apply_fill(&mut frame, &fill(FillKind::Solid, 0.5), 0, false);
        assert_eq!(&frame.rgba[4..8], &[178, 50, 50, 255]);
    }
}
