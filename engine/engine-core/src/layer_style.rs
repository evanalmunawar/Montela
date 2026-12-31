//! Border dan bayangan di sekeliling bentuk sebuah klip (mengikuti alpha-nya).

use std::sync::{Arc, Mutex};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::keyframe::AnimatedValue;
use crate::media::source::{Dimensions, Frame};
use crate::timeline::TimeUs;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BorderPosition {
    Inside,
    Center,
    Outside,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Border {
    pub position: BorderPosition,
    pub color: [u8; 4],
    /// Pixel pada ukuran output.
    pub width: AnimatedValue<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropShadow {
    pub color: [u8; 4],
    /// Pixel pada ukuran output, begitu juga `x` dan `y`.
    pub blur: AnimatedValue<f64>,
    /// 0..1.
    pub alpha: AnimatedValue<f64>,
    pub x: AnimatedValue<f64>,
    pub y: AnimatedValue<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LayerStyle {
    /// Lapisan pertama paling dekat dengan tepi; berikutnya menumpuk di luarnya.
    #[serde(default)]
    pub borders: Vec<Border>,
    #[serde(default)]
    pub shadow: Option<DropShadow>,
}

/// Satu pita border: jarak `from..to` dari tepi.
struct Band {
    from: f32,
    to: f32,
    color: [u8; 4],
}

/// Gambar border dan bayangan. Frame diperbesar merata ke segala arah;
/// angka kedua adalah tambahan di tiap sisi (pixel).
pub fn apply_layer_style(
    frame: &Frame,
    style: &LayerStyle,
    time: TimeUs,
    scale: f64,
) -> (Frame, usize) {
    let value = |v: &AnimatedValue<f64>| v.value_at(time).unwrap_or(0.0);

    let (mut outer, mut inner) = (Vec::new(), Vec::new());
    let (mut outer_edge, mut inner_edge) = (0.0f32, 0.0f32);
    for border in &style.borders {
        let width = (value(&border.width) * scale).clamp(0.0, 400.0) as f32;
        let (out, in_) = match border.position {
            BorderPosition::Outside => (width, 0.0),
            BorderPosition::Inside => (0.0, width),
            BorderPosition::Center => (width / 2.0, width / 2.0),
        };
        if out > 0.0 {
            outer.push(Band {
                from: outer_edge,
                to: outer_edge + out,
                color: border.color,
            });
            outer_edge += out;
        }
        if in_ > 0.0 {
            inner.push(Band {
                from: inner_edge,
                to: inner_edge + in_,
                color: border.color,
            });
            inner_edge += in_;
        }
    }

    let shadow = style.shadow.as_ref().map(|s| {
        let blur = (value(&s.blur) * scale).clamp(0.0, 400.0);
        let offset =
            |v: &AnimatedValue<f64>| (value(v) * scale).clamp(-2000.0, 2000.0).round() as i64;
        let alpha = value(&s.alpha).clamp(0.0, 1.0) as f32 * s.color[3] as f32 / 255.0;
        (s.color, blur, offset(&s.x), offset(&s.y), alpha)
    });

    if outer.is_empty() && inner.is_empty() && shadow.is_none() {
        return (frame.clone(), 0);
    }

    let reach = shadow.map_or(0, |(_, blur, x, y, _)| {
        blur.ceil() as usize + x.unsigned_abs().max(y.unsigned_abs()) as usize
    });
    let pad = outer_edge.ceil() as usize + reach + 1;
    let (w, h) = (
        frame.dimensions.width as usize,
        frame.dimensions.height as usize,
    );
    let (pw, ph) = (w + pad * 2, h + pad * 2);
    let mut layer = vec![[0.0f32; 4]; pw * ph];
    let source = frame.rgba.as_chunks::<4>().0;
    for y in 0..h {
        for x in 0..w {
            let [r, g, b, a] = source[y * w + x];
            // Premultiplied selama menumpuk.
            let a = a as f32 / 255.0;
            layer[(y + pad) * pw + x + pad] = [r as f32 * a, g as f32 * a, b as f32 * a, a];
        }
    }

    let solid: Vec<bool> = layer.iter().map(|p| p[3] >= 0.5).collect();
    // Seberapa penuh pixel berjarak `d` dari tepi tertutup pita `band`.
    let cover =
        |band: &Band, d: f32| (band.to - d + 1.0).clamp(0.0, 1.0) * (d - band.from).clamp(0.0, 1.0);
    let paint = |color: [u8; 4], coverage: f32| {
        let a = color[3] as f32 / 255.0 * coverage;
        [
            color[0] as f32 * a,
            color[1] as f32 * a,
            color[2] as f32 * a,
            a,
        ]
    };

    let geometry = geometry(&layer);
    if !inner.is_empty() {
        let distance = geometry.inside(&solid, pw, ph);
        layer
            .par_iter_mut()
            .zip(distance)
            .zip(&solid)
            .for_each(|((pixel, &d), &is_solid)| {
                if !is_solid {
                    return;
                }
                for band in &inner {
                    let mut border = paint(band.color, cover(band, d));
                    // Border dalam tidak keluar dari bentuk aslinya.
                    let shape = pixel[3];
                    border.iter_mut().for_each(|c| *c *= shape);
                    let keep = 1.0 - band.color[3] as f32 / 255.0 * cover(band, d);
                    for c in 0..3 {
                        pixel[c] = border[c] + pixel[c] * keep;
                    }
                }
            });
    }

    if !outer.is_empty() {
        let distance = geometry.outside(&solid, pw, ph);
        layer
            .par_iter_mut()
            .zip(distance)
            .zip(&solid)
            .for_each(|((pixel, &d), &is_solid)| {
                // Di dalam bentuk hanya tepi halusnya yang diisi dari belakang.
                if is_solid && (pixel[3] >= 1.0 || d >= 0.0) {
                    return;
                }
                let d = if is_solid { 1.0 } else { d };
                for band in &outer {
                    over_under(pixel, paint(band.color, cover(band, d)));
                }
            });
    }

    if let Some((color, blur, dx, dy, alpha)) = shadow {
        let radius = (blur / 3.0).round() as usize;
        // Bentuk bayangan ikut lebar border di luar.
        let key = (dx, dy, radius, outer_edge.to_bits());
        let mut slot = geometry.shadow.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_none_or(|(cached, _)| *cached != key) {
            *slot = Some((key, shadow_mask(&layer, pw, ph, dx, dy, radius)));
        }
        let mask = &slot.as_ref().expect("baru diisi").1;
        layer.par_iter_mut().zip(mask).for_each(|(pixel, &m)| {
            over_under(pixel, paint([color[0], color[1], color[2], 255], m * alpha));
        });
    }

    let mut rgba = vec![0u8; pw * ph * 4];
    rgba.as_chunks_mut::<4>()
        .0
        .par_iter_mut()
        .zip(&layer)
        .for_each(|(out, p)| {
            if p[3] > 0.0 {
                let un = |c: f32| (c / p[3]).round().clamp(0.0, 255.0) as u8;
                *out = [
                    un(p[0]),
                    un(p[1]),
                    un(p[2]),
                    (p[3] * 255.0).round().min(255.0) as u8,
                ];
            }
        });
    (
        Frame {
            dimensions: Dimensions {
                width: pw as u32,
                height: ph as u32,
            },
            rgba,
        },
        pad,
    )
}

/// Hasil hitungan mahal yang hanya bergantung pada bentuk (alpha). Untuk
/// video bentuknya tetap dari frame ke frame, jadi cukup dihitung sekali.
struct Geometry {
    size: usize,
    alpha: Vec<u8>,
    inside: std::sync::OnceLock<Vec<f32>>,
    outside: std::sync::OnceLock<Vec<f32>>,
    shadow: Mutex<Option<(ShadowKey, Vec<f32>)>>,
}

/// Geser x, geser y, radius blur, dan lebar border luar.
type ShadowKey = (i64, i64, usize, u32);

impl Geometry {
    fn inside(&self, solid: &[bool], w: usize, h: usize) -> &Vec<f32> {
        self.inside.get_or_init(|| distances(solid, w, h, false))
    }

    fn outside(&self, solid: &[bool], w: usize, h: usize) -> &Vec<f32> {
        self.outside.get_or_init(|| distances(solid, w, h, true))
    }
}

const GEOMETRY_CACHE: usize = 4;

fn geometry(layer: &[[f32; 4]]) -> Arc<Geometry> {
    static CACHE: Mutex<Vec<Arc<Geometry>>> = Mutex::new(Vec::new());
    let alpha: Vec<u8> = layer.iter().map(|p| (p[3] * 255.0).round() as u8).collect();
    let mut entries = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = entries
        .iter()
        .find(|g| g.size == alpha.len() && g.alpha == alpha)
    {
        return found.clone();
    }
    if entries.len() >= GEOMETRY_CACHE {
        entries.remove(0);
    }
    let created = Arc::new(Geometry {
        size: alpha.len(),
        alpha,
        inside: Default::default(),
        outside: Default::default(),
        shadow: Mutex::new(None),
    });
    entries.push(created.clone());
    created
}

fn shadow_mask(
    layer: &[[f32; 4]],
    pw: usize,
    ph: usize,
    dx: i64,
    dy: i64,
    radius: usize,
) -> Vec<f32> {
    let mut mask = vec![0.0f32; pw * ph];
    for y in 0..ph {
        let sy = y as i64 - dy;
        if sy < 0 || sy >= ph as i64 {
            continue;
        }
        for x in 0..pw {
            let sx = x as i64 - dx;
            if sx >= 0 && sx < pw as i64 {
                mask[y * pw + x] = layer[sy as usize * pw + sx as usize][3];
            }
        }
    }
    // Tiga kali box blur mendekati Gaussian.
    if radius > 0 {
        for _ in 0..3 {
            mask = box_blur(&mask, pw, ph, radius);
            mask = transpose(&box_blur(&transpose(&mask, pw, ph), ph, pw, radius), ph, pw);
        }
    }
    mask
}

/// Taruh `under` (premultiplied) di belakang `pixel`.
fn over_under(pixel: &mut [f32; 4], under: [f32; 4]) {
    let keep = 1.0 - pixel[3];
    for c in 0..4 {
        pixel[c] += under[c] * keep;
    }
}

/// Jarak Euclidean tiap pixel ke pixel terdekat yang `solid == target`
/// (Felzenszwalb & Huttenlocher, linear). Pixel padat yang menempel ke luar
/// bentuk ditandai -1 saat `target` true.
fn distances(solid: &[bool], w: usize, h: usize, target: bool) -> Vec<f32> {
    const FAR: f32 = 1e12;
    let start: Vec<f32> = solid
        .iter()
        .map(|&s| if s == target { 0.0 } else { FAR })
        .collect();
    let columns = transpose(&start, w, h);
    let mut pass = vec![0.0f32; w * h];
    pass.par_chunks_mut(h)
        .zip(columns.par_chunks(h))
        .for_each(|(out, column)| parabolas(column, out));
    let rows = transpose(&pass, h, w);
    let mut out = vec![0.0f32; w * h];
    out.par_chunks_mut(w)
        .zip(rows.par_chunks(w))
        .for_each(|(out, row)| parabolas(row, out));
    out.par_iter_mut().for_each(|d| *d = d.sqrt());
    if target {
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let edge = solid[i]
                    && ((x > 0 && !solid[i - 1])
                        || (x + 1 < w && !solid[i + 1])
                        || (y > 0 && !solid[i - w])
                        || (y + 1 < h && !solid[i + w]));
                if edge {
                    out[i] = -1.0;
                }
            }
        }
    }
    out
}

fn parabolas(f: &[f32], out: &mut [f32]) {
    let n = f.len();
    let mut v = vec![0usize; n];
    let mut z = vec![0.0f32; n + 1];
    let mut k = 0;
    (z[0], z[1]) = (f32::NEG_INFINITY, f32::INFINITY);
    let cross = |q: usize, p: usize| {
        ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2 * q - 2 * p) as f32
    };
    for q in 1..n {
        let mut s = cross(q, v[k]);
        while s <= z[k] {
            k -= 1;
            s = cross(q, v[k]);
        }
        k += 1;
        v[k] = q;
        (z[k], z[k + 1]) = (s, f32::INFINITY);
    }
    k = 0;
    for (q, out) in out.iter_mut().enumerate() {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let d = q as f32 - v[k] as f32;
        *out = d * d + f[v[k]];
    }
}

/// Rata-rata bergerak mendatar.
fn box_blur(input: &[f32], w: usize, _h: usize, radius: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; input.len()];
    out.par_chunks_mut(w)
        .zip(input.par_chunks(w))
        .for_each(|(out, row)| {
            let window = (radius * 2 + 1) as f32;
            let mut sum: f32 = row.iter().take(radius + 1).sum();
            for x in 0..w {
                out[x] = sum / window;
                if x + radius + 1 < w {
                    sum += row[x + radius + 1];
                }
                if x >= radius {
                    sum -= row[x - radius];
                }
            }
        });
    out
}

/// `w` x `h` jadi `h` x `w`.
fn transpose(input: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; input.len()];
    out.par_chunks_mut(h).enumerate().for_each(|(x, column)| {
        for (y, value) in column.iter_mut().enumerate() {
            *value = input[y * w + x];
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kotak merah 10x10.
    fn square() -> Frame {
        Frame {
            dimensions: Dimensions {
                width: 10,
                height: 10,
            },
            rgba: [255, 0, 0, 255].repeat(100),
        }
    }

    fn pixel(frame: &Frame, pad: usize, x: i64, y: i64) -> [u8; 4] {
        let i = ((y + pad as i64) * frame.dimensions.width as i64 + x + pad as i64) as usize * 4;
        frame.rgba[i..i + 4].try_into().unwrap()
    }

    fn border(position: BorderPosition, color: [u8; 4], width: f64) -> Border {
        Border {
            position,
            color,
            width: AnimatedValue::constant(width),
        }
    }

    #[test]
    fn borders_sit_outside_or_inside_and_stack() {
        let blue = [0, 0, 255, 255];
        let green = [0, 255, 0, 255];
        let style = LayerStyle {
            borders: vec![
                border(BorderPosition::Outside, blue, 2.0),
                border(BorderPosition::Outside, green, 2.0),
            ],
            shadow: None,
        };
        let (frame, pad) = apply_layer_style(&square(), &style, 0, 1.0);
        assert_eq!(pixel(&frame, pad, 5, 5), [255, 0, 0, 255]);
        assert_eq!(pixel(&frame, pad, -1, 5), blue);
        assert_eq!(pixel(&frame, pad, -3, 5), green);

        let style = LayerStyle {
            borders: vec![border(BorderPosition::Inside, blue, 2.0)],
            shadow: None,
        };
        let (frame, pad) = apply_layer_style(&square(), &style, 0, 1.0);
        assert_eq!(pixel(&frame, pad, 0, 5), blue);
        assert_eq!(pixel(&frame, pad, 1, 5), blue);
        assert_eq!(pixel(&frame, pad, 5, 5), [255, 0, 0, 255]);
        assert_eq!(pixel(&frame, pad, -1, 5)[3], 0);
    }

    #[test]
    fn shadow_is_offset_and_behind() {
        let shadow = DropShadow {
            color: [0, 0, 0, 255],
            blur: AnimatedValue::constant(0.0),
            alpha: AnimatedValue::constant(1.0),
            x: AnimatedValue::constant(4.0),
            y: AnimatedValue::constant(0.0),
        };
        let style = LayerStyle {
            borders: Vec::new(),
            shadow: Some(shadow),
        };
        let (frame, pad) = apply_layer_style(&square(), &style, 0, 1.0);
        assert_eq!(pixel(&frame, pad, 5, 5), [255, 0, 0, 255]);
        assert_eq!(pixel(&frame, pad, 12, 5), [0, 0, 0, 255]);
        assert_eq!(pixel(&frame, pad, -1, 5)[3], 0);
    }
}
