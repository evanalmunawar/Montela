//! Chroma key: buat warna latar (mis. green screen) jadi transparan.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::media::source::Frame;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChromaKey {
    /// Warna latar yang dihapus.
    pub color: [u8; 3],
    /// Jarak warna (tanpa melihat terang-gelap) yang dihapus penuh: 0.0..1.0.
    pub similarity: f64,
    /// Lebar tepi setengah transparan di luar `similarity`.
    pub smoothness: f64,
    /// Buang pantulan warna latar di sisa objek: 0.0..1.0.
    pub spill: f64,
}

/// Komponen warna (Cb, Cr) BT.601; abu-abu ada di (0, 0).
fn chroma(rgb: [u8; 3]) -> (f32, f32) {
    let [r, g, b] = rgb.map(|c| c as f32 / 255.0);
    (
        -0.168_736 * r - 0.331_264 * g + 0.5 * b,
        0.5 * r - 0.418_688 * g - 0.081_312 * b,
    )
}

pub fn apply_chroma_key(frame: &mut Frame, key: &ChromaKey) {
    let (kb, kr) = chroma(key.color);
    let similarity = key.similarity as f32;
    let smoothness = (key.smoothness as f32).max(0.001);
    let spill = key.spill.clamp(0.0, 1.0) as f32;
    // Channel dominan warna latar, untuk menekan pantulannya.
    let dominant = (0..3).max_by_key(|&i| key.color[i]).unwrap_or(1);
    frame
        .rgba
        .as_chunks_mut::<4>()
        .0
        .par_iter_mut()
        .with_min_len(4096)
        .for_each(|pixel| {
            let (cb, cr) = chroma([pixel[0], pixel[1], pixel[2]]);
            let distance = ((cb - kb).powi(2) + (cr - kr).powi(2)).sqrt();
            let t = ((distance - similarity) / smoothness).clamp(0.0, 1.0);
            let keep = t * t * (3.0 - 2.0 * t);
            if keep < 1.0 {
                pixel[3] = (pixel[3] as f32 * keep).round() as u8;
            }
            if spill > 0.0 {
                let limit = pixel[(dominant + 1) % 3].max(pixel[(dominant + 2) % 3]);
                if pixel[dominant] > limit {
                    let excess = (pixel[dominant] - limit) as f32 * spill;
                    pixel[dominant] -= excess.round() as u8;
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::source::Dimensions;

    #[test]
    fn removes_green_screen_and_keeps_subject() {
        let key = ChromaKey {
            color: [0, 190, 60],
            similarity: 0.18,
            smoothness: 0.1,
            spill: 1.0,
        };
        // Latar terang, latar berbayang, kulit, putih.
        let mut frame = Frame {
            dimensions: Dimensions {
                width: 4,
                height: 1,
            },
            rgba: vec![
                20, 200, 70, 255, 10, 150, 45, 255, 220, 170, 140, 255, 240, 240, 240, 255,
            ],
        };
        apply_chroma_key(&mut frame, &key);
        let alpha: Vec<u8> = frame.rgba.chunks(4).map(|p| p[3]).collect();
        assert_eq!(alpha, [0, 0, 255, 255]);
        assert_eq!(&frame.rgba[8..11], [220, 170, 140]);
    }
}
