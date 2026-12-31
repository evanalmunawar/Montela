//! Decoder untuk grafik vektor (SVG).
//!
//! Berbeda dari foto/video, SVG tidak punya resolusi pixel tetap — ia harus
//! di-*rasterize* (dirender jadi pixel) pada ukuran tertentu. `Frame` yang
//! dihasilkan `decode_at` di sini selalu memakai `target_size` yang diminta
//! pemanggil (misal ukuran output project), bukan ukuran intrinsik file SVG.
//!
//! Pakai crate `resvg` + `usvg` (pure Rust) — bukan library native — supaya
//! tetap bisa dikompilasi ke WASM seperti image decoder.

#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use resvg::tiny_skia;
use resvg::usvg::{Options, Transform, Tree};

use super::source::{Dimensions, Frame, FrameDecoder, MediaError, MediaKind, MediaMetadata};
use crate::timeline::TimeUs;

pub struct VectorDecoder {
    bytes: Vec<u8>,
    /// Ukuran output rasterisasi. SVG tidak punya resolusi pixel intrinsik,
    /// jadi ukuran ini wajib ditentukan di awal (lihat `with_target_size`).
    target_size: Dimensions,
}

impl VectorDecoder {
    /// Ukuran default jika target_size tidak diset eksplisit.
    const DEFAULT_SIZE: Dimensions = Dimensions {
        width: 1920,
        height: 1080,
    };

    /// Buat decoder langsung dari bytes isi file SVG. Satu-satunya cara di
    /// target WASM; di native ini juga dipakai di belakang layar oleh `new`.
    pub fn from_bytes(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            bytes: bytes.into(),
            target_size: Self::DEFAULT_SIZE,
        }
    }

    /// Baca SVG dari path di disk. Hanya tersedia di native (non-WASM).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(path: impl AsRef<Path>) -> Result<Self, MediaError> {
        let path = path.as_ref();
        if !path.exists() {
            return Err(MediaError::NotFound(path.display().to_string()));
        }
        let bytes =
            std::fs::read(path).map_err(|e| MediaError::MetadataReadFailed(e.to_string()))?;
        Ok(Self::from_bytes(bytes))
    }

    /// Set ukuran rasterisasi output. Panggil ini sebelum `decode_at` kalau
    /// ukuran default (1920x1080) tidak sesuai kebutuhan (misal matching
    /// ukuran project).
    pub fn with_target_size(mut self, size: Dimensions) -> Self {
        self.target_size = size;
        self
    }

    fn load_tree(&self) -> Result<Tree, MediaError> {
        Tree::from_data(&self.bytes, &Options::default())
            .map_err(|e| MediaError::UnsupportedFormat(e.to_string()))
    }
}

impl FrameDecoder for VectorDecoder {
    fn metadata(&self) -> Result<MediaMetadata, MediaError> {
        // Ukuran intrinsik SVG (dari viewBox/width/height) dipakai sekadar
        // info; rasterisasi sebenarnya tetap pakai target_size.
        let tree = self.load_tree()?;
        let size = tree.size();

        Ok(MediaMetadata {
            kind: MediaKind::Vector,
            dimensions: Dimensions {
                width: size.width().round() as u32,
                height: size.height().round() as u32,
            },
            duration: None,
            frame_rate: None,
        })
    }

    fn decode_at(&mut self, _position: TimeUs) -> Result<Frame, MediaError> {
        // SVG statis: posisi waktu diabaikan, selalu hasil yang sama
        // (SVG dengan animasi SMIL belum didukung di fase ini).
        let tree = self.load_tree()?;

        let Dimensions { width, height } = self.target_size;
        let mut pixmap = tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| MediaError::DecodeFailed("ukuran target tidak valid".to_string()))?;

        let svg_size = tree.size();
        let scale_x = width as f32 / svg_size.width();
        let scale_y = height as f32 / svg_size.height();
        let transform = Transform::from_scale(scale_x, scale_y);

        resvg::render(&tree, transform, &mut pixmap.as_mut());

        Ok(Frame {
            dimensions: Dimensions { width, height },
            rgba: unpremultiply(pixmap.take()),
        })
    }
}

/// Rasterisasi SVG jadi PNG transparan dengan rasio aslinya; sisi terpanjang
/// `max_side` pixel. `font_dir` dipakai untuk teks di dalam SVG.
pub fn svg_to_png(
    bytes: &[u8],
    max_side: u32,
    font_dir: Option<&str>,
) -> Result<Vec<u8>, MediaError> {
    let mut options = Options {
        font_family: "Roboto".to_string(),
        ..Options::default()
    };
    if let Some(dir) = font_dir {
        options.fontdb_mut().load_fonts_dir(dir);
    }
    let tree = Tree::from_data(bytes, &options)
        .map_err(|e| MediaError::UnsupportedFormat(e.to_string()))?;
    let size = tree.size();
    let scale = max_side as f32 / size.width().max(size.height());
    let side = |v: f32| ((v * scale).round() as u32).max(1);
    let (width, height) = (side(size.width()), side(size.height()));
    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| MediaError::DecodeFailed("ukuran SVG tidak valid".to_string()))?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );

    let image = image::RgbaImage::from_raw(width, height, unpremultiply(pixmap.take()))
        .ok_or_else(|| MediaError::DecodeFailed("buffer SVG tidak valid".to_string()))?;
    let mut png = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| MediaError::DecodeFailed(e.to_string()))?;
    Ok(png.into_inner())
}

/// `tiny_skia::Pixmap` (dipakai resvg) menyimpan pixel dalam format
/// *premultiplied alpha* — nilai RGB sudah dikalikan alpha-nya duluan
/// (mis. merah solid dengan alpha 50% tersimpan sebagai R=127, bukan R=255).
///
/// `Frame` di seluruh engine ini memakai *straight alpha* (RGB independen
/// dari alpha, sama seperti output decoder `image`), supaya compositor
/// (lihat `compositor.rs`) bisa memperlakukan semua decoder secara seragam.
/// Tanpa konversi ini, alpha blending di compositor akan menerapkan alpha
/// dua kali (sekali dari premultiply resvg, sekali dari blending kita)
/// dan menghasilkan warna yang terlalu redup.
fn unpremultiply(mut rgba: Vec<u8>) -> Vec<u8> {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let a = pixel[3];
        if a == 0 || a == 255 {
            continue;
        }
        let alpha = a as f32 / 255.0;
        for channel in pixel.iter_mut().take(3) {
            *channel = (*channel as f32 / alpha).round().min(255.0) as u8;
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SAMPLE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
        <rect width="10" height="10" fill="#ff0000"/>
    </svg>"##;

    #[test]
    fn new_fails_for_nonexistent_file() {
        assert!(matches!(
            VectorDecoder::new("/tmp/montela-test-does-not-exist.svg"),
            Err(MediaError::NotFound(_))
        ));
    }

    #[test]
    fn metadata_reads_intrinsic_svg_dimensions() {
        let decoder = VectorDecoder::from_bytes(SAMPLE_SVG.as_bytes().to_vec());

        let meta = decoder.metadata().unwrap();
        assert_eq!(meta.kind, MediaKind::Vector);
        assert_eq!(
            meta.dimensions,
            Dimensions {
                width: 10,
                height: 10
            }
        );
        assert_eq!(meta.duration, None);
    }

    #[test]
    fn decode_rasterizes_to_requested_target_size() {
        let mut decoder = VectorDecoder::from_bytes(SAMPLE_SVG.as_bytes().to_vec())
            .with_target_size(Dimensions {
                width: 20,
                height: 20,
            });

        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(
            frame.dimensions,
            Dimensions {
                width: 20,
                height: 20
            }
        );
        assert_eq!(frame.rgba.len(), 20 * 20 * 4);
        // Pixel di tengah persegi merah harus didominasi channel merah.
        let center_offset = (10 * 20 + 10) * 4;
        assert!(frame.rgba[center_offset] > 200);
    }

    #[test]
    fn decode_uses_default_size_when_not_set() {
        let mut decoder = VectorDecoder::from_bytes(SAMPLE_SVG.as_bytes().to_vec());

        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(frame.dimensions, VectorDecoder::DEFAULT_SIZE);
    }

    /// Regresi: output `decode_at` harus straight alpha (bukan premultiplied
    /// seperti format asli `tiny_skia::Pixmap`), supaya alpha blending di
    /// compositor tidak menerapkan alpha dua kali. Lihat komentar di
    /// `unpremultiply()` untuk penjelasan lengkap.
    #[test]
    fn decode_output_is_straight_alpha_not_premultiplied() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="#ff0000" fill-opacity="0.5"/></svg>"##;
        let mut decoder =
            VectorDecoder::from_bytes(svg.as_bytes().to_vec()).with_target_size(Dimensions {
                width: 4,
                height: 4,
            });
        let frame = decoder.decode_at(0).unwrap();

        // Merah solid dengan alpha ~50%: straight alpha -> R mendekati 255,
        // bukan ~127 (yang berarti masih premultiplied).
        let r = frame.rgba[0];
        let a = frame.rgba[3];
        assert!(r > 200, "R harus straight alpha (~255), didapat: {r}");
        assert!((100..160).contains(&a), "alpha harus ~50%, didapat: {a}");
    }

    /// Regresi: `new` (path, native) harus tetap menghasilkan output yang
    /// identik dengan `from_bytes` (WASM) — jalur path hanya `fs::read` lalu
    /// delegasi, tidak ada logic decode yang berbeda.
    #[test]
    fn new_from_path_matches_from_bytes() {
        let path = std::env::temp_dir().join("montela_test_vector_new_vs_bytes.svg");
        fs::write(&path, SAMPLE_SVG).unwrap();

        let mut from_path = VectorDecoder::new(&path).unwrap();
        let mut from_bytes = VectorDecoder::from_bytes(SAMPLE_SVG.as_bytes().to_vec());

        assert_eq!(
            from_path.decode_at(0).unwrap().rgba,
            from_bytes.decode_at(0).unwrap().rgba
        );

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn unpremultiply_converts_known_premultiplied_value() {
        // Merah dengan alpha 50% dalam format premultiplied: R=127 (bukan 255).
        let premultiplied = vec![127, 0, 0, 128];
        let straight = unpremultiply(premultiplied);
        // Setelah un-premultiply: R harus kembali mendekati 255.
        assert!(straight[0] > 240, "expected ~255, got {}", straight[0]);
        assert_eq!(straight[3], 128, "alpha tidak boleh berubah");
    }

    #[test]
    fn unpremultiply_leaves_fully_opaque_and_transparent_pixels_unchanged() {
        let opaque = vec![10, 20, 30, 255];
        assert_eq!(unpremultiply(opaque.clone()), opaque);

        let transparent = vec![0, 0, 0, 0];
        assert_eq!(unpremultiply(transparent.clone()), transparent);
    }

    #[test]
    fn svg_to_png_keeps_aspect_ratio() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="10" height="10" fill="#ff0000"/></svg>"##;
        let png = svg_to_png(svg, 100, None).unwrap();
        let image = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (100, 50));
        assert_eq!(image.get_pixel(25, 25).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(75, 25).0[3], 0);
    }
}
