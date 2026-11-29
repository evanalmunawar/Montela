//! Decoder untuk gambar statis (JPEG, PNG, WebP, dst).
//!
//! Pakai crate `image` (pure Rust) — bukan FFmpeg — karena:
//! - Gambar statis tidak butuh codec kompleks seperti video
//! - Pure Rust berarti bisa dikompilasi ke WASM tanpa masalah,
//!   tidak seperti FFmpeg yang berat di browser
//! - Dukungan format yang dibutuhkan (JPEG/PNG/WebP) sudah matang di crate ini

use std::path::{Path, PathBuf};

use super::source::{Dimensions, Frame, FrameDecoder, MediaError, MediaKind, MediaMetadata};
use crate::timeline::TimeUs;

pub struct ImageDecoder {
    path: PathBuf,
}

impl ImageDecoder {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
        }
    }
}

impl FrameDecoder for ImageDecoder {
    fn metadata(&self) -> Result<MediaMetadata, MediaError> {
        if !self.path.exists() {
            return Err(MediaError::NotFound(self.path.display().to_string()));
        }

        let dimensions = image::image_dimensions(&self.path)
            .map_err(|e| MediaError::MetadataReadFailed(e.to_string()))?;

        Ok(MediaMetadata {
            kind: MediaKind::Image,
            dimensions: Dimensions {
                width: dimensions.0,
                height: dimensions.1,
            },
            duration: None,
            frame_rate: None,
        })
    }

    fn decode_at(&mut self, _position: TimeUs) -> Result<Frame, MediaError> {
        // Gambar statis: posisi waktu diabaikan, selalu hasil yang sama.
        let img = image::open(&self.path).map_err(|e| MediaError::DecodeFailed(e.to_string()))?;
        let rgba_img = img.to_rgba8();
        let (width, height) = rgba_img.dimensions();

        Ok(Frame {
            dimensions: Dimensions { width, height },
            rgba: rgba_img.into_raw(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_fails_for_nonexistent_file() {
        let decoder = ImageDecoder::new("/tmp/montela-test-does-not-exist.png");
        assert!(matches!(decoder.metadata(), Err(MediaError::NotFound(_))));
    }

    #[test]
    fn decode_a_generated_png_round_trips_correctly() {
        let dir = std::env::temp_dir();
        let path = dir.join("montela_test_image_decoder.png");

        // Buat gambar 4x3 merah solid untuk test, lalu decode ulang.
        let img = ::image::RgbaImage::from_pixel(4, 3, ::image::Rgba([255, 0, 0, 255]));
        img.save(&path).expect("failed to write test png");

        let mut decoder = ImageDecoder::new(&path);
        let meta = decoder.metadata().unwrap();
        assert_eq!(meta.kind, MediaKind::Image);
        assert_eq!(meta.dimensions, Dimensions { width: 4, height: 3 });
        assert_eq!(meta.duration, None);

        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(frame.dimensions, Dimensions { width: 4, height: 3 });
        assert_eq!(frame.rgba.len(), 4 * 3 * 4);
        // Pixel pertama harus merah solid (R=255, G=0, B=0, A=255).
        assert_eq!(&frame.rgba[0..4], &[255, 0, 0, 255]);

        let _ = std::fs::remove_file(&path);
    }
}
