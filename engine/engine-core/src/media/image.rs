//! Decoder untuk gambar statis (JPEG, PNG, WebP, dst).
//!
//! Pakai crate `image` (pure Rust) — bukan FFmpeg — karena:
//! - Gambar statis tidak butuh codec kompleks seperti video
//! - Pure Rust berarti bisa dikompilasi ke WASM tanpa masalah,
//!   tidak seperti FFmpeg yang berat di browser
//! - Dukungan format yang dibutuhkan (JPEG/PNG/WebP) sudah matang di crate ini
//!
//! Inti decoder bekerja murni dari **bytes in-memory** (`from_bytes`), bukan
//! path — supaya bisa dipakai di target WASM (browser tidak punya
//! filesystem; source media berasal dari file yang di-drop/dipilih user,
//! tersedia sebagai bytes lewat JS). Constructor `new` (path) tetap ada
//! untuk kenyamanan di native/desktop/testing, dan hanya melakukan
//! `fs::read` lalu delegasi ke `from_bytes`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use std::path::Path;

use image::GenericImageView;

use super::source::{Dimensions, Frame, FrameDecoder, MediaError, MediaKind, MediaMetadata};
use crate::timeline::TimeUs;

pub struct ImageDecoder {
    bytes: Vec<u8>,
    /// Penanda di `FULL_CACHE`.
    id: u64,
    /// Versi kecil terakhir untuk preview, beserta faktornya.
    small: Option<(f64, image::RgbaImage)>,
}

impl ImageDecoder {
    /// Buat decoder langsung dari bytes gambar (format apa pun yang didukung
    /// crate `image`). Satu-satunya cara di target WASM; di native ini juga
    /// dipakai di belakang layar oleh `new`.
    pub fn from_bytes(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            bytes: bytes.into(),
            id: next_id(),
            small: None,
        }
    }

    /// Baca gambar dari path di disk. Hanya tersedia di native (non-WASM) —
    /// target `wasm32-unknown-unknown` tidak punya filesystem.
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
}

impl FrameDecoder for ImageDecoder {
    fn metadata(&self) -> Result<MediaMetadata, MediaError> {
        let dimensions = image::load_from_memory(&self.bytes)
            .map_err(|e| MediaError::MetadataReadFailed(e.to_string()))?
            .dimensions();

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
        Ok(to_frame(self.load()?.as_ref()))
    }

    fn decode_at_scaled(
        &mut self,
        _position: TimeUs,
        factor: f64,
    ) -> Result<(Frame, f64), MediaError> {
        if !(factor > 0.0 && factor < 1.0) {
            return Ok((to_frame(self.load()?.as_ref()), 1.0));
        }
        // Dibulatkan ke atas per seperempat oktaf, supaya zoom beranimasi
        // tidak mengecilkan ulang tiap frame.
        let factor = 2f64.powf((factor.log2() * 4.0).ceil() / 4.0).min(1.0);
        if self
            .small
            .as_ref()
            .is_none_or(|(cached, _)| *cached != factor)
        {
            let full = self.load()?;
            let full = full.as_ref();
            let shrink = |v: u32| ((v as f64 * factor).round() as u32).max(1);
            let small =
                image::imageops::thumbnail(full, shrink(full.width()), shrink(full.height()));
            self.small = Some((factor, small));
        }
        Ok((
            to_frame(&self.small.as_ref().expect("baru diisi").1),
            factor,
        ))
    }
}

/// Gambar ukuran penuh yang terakhir dipakai. Dibatasi karena satu foto bisa
/// puluhan MB; dua cukup untuk transisi antar foto saat export.
static FULL_CACHE: Mutex<Vec<(u64, Arc<image::RgbaImage>)>> = Mutex::new(Vec::new());
const FULL_CACHE_SIZE: usize = 2;

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl ImageDecoder {
    /// Decode foto itu mahal, jadi hasilnya disimpan sebentar.
    fn load(&mut self) -> Result<Arc<image::RgbaImage>, MediaError> {
        let mut cache = FULL_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, image)) = cache.iter().find(|(id, _)| *id == self.id) {
            return Ok(image.clone());
        }
        let img = image::load_from_memory(&self.bytes)
            .map_err(|e| MediaError::DecodeFailed(e.to_string()))?;
        let image = Arc::new(img.to_rgba8());
        if cache.len() >= FULL_CACHE_SIZE {
            cache.remove(0);
        }
        cache.push((self.id, image.clone()));
        Ok(image)
    }
}

fn to_frame(image: &image::RgbaImage) -> Frame {
    let (width, height) = image.dimensions();
    Frame {
        dimensions: Dimensions { width, height },
        rgba: image.as_raw().clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_fails_for_nonexistent_file() {
        assert!(matches!(
            ImageDecoder::new("/tmp/montela-test-does-not-exist.png"),
            Err(MediaError::NotFound(_))
        ));
    }

    #[test]
    fn metadata_fails_for_garbage_bytes() {
        let decoder = ImageDecoder::from_bytes(b"bukan gambar sama sekali".to_vec());
        assert!(matches!(
            decoder.metadata(),
            Err(MediaError::MetadataReadFailed(_))
        ));
    }

    #[test]
    fn decode_a_generated_png_round_trips_correctly() {
        let dir = std::env::temp_dir();
        let path = dir.join("montela_test_image_decoder.png");

        // Buat gambar 4x3 merah solid untuk test, lalu decode ulang.
        let img = ::image::RgbaImage::from_pixel(4, 3, ::image::Rgba([255, 0, 0, 255]));
        img.save(&path).expect("failed to write test png");

        let mut decoder = ImageDecoder::new(&path).unwrap();
        let meta = decoder.metadata().unwrap();
        assert_eq!(meta.kind, MediaKind::Image);
        assert_eq!(
            meta.dimensions,
            Dimensions {
                width: 4,
                height: 3
            }
        );
        assert_eq!(meta.duration, None);

        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(
            frame.dimensions,
            Dimensions {
                width: 4,
                height: 3
            }
        );
        assert_eq!(frame.rgba.len(), 4 * 3 * 4);
        // Pixel pertama harus merah solid (R=255, G=0, B=0, A=255).
        assert_eq!(&frame.rgba[0..4], &[255, 0, 0, 255]);

        let _ = std::fs::remove_file(&path);
    }

    /// Regresi: `from_bytes` adalah jalur yang dipakai di WASM (tanpa
    /// filesystem sama sekali) — harus bisa decode penuh tanpa menyentuh path.
    #[test]
    fn decode_from_bytes_works_without_filesystem() {
        let img = ::image::RgbaImage::from_pixel(2, 2, ::image::Rgba([0, 255, 0, 255]));
        let mut png_bytes: Vec<u8> = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            ::image::ImageFormat::Png,
        )
        .unwrap();

        let mut decoder = ImageDecoder::from_bytes(png_bytes);
        let meta = decoder.metadata().unwrap();
        assert_eq!(
            meta.dimensions,
            Dimensions {
                width: 2,
                height: 2
            }
        );

        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(&frame.rgba[0..4], &[0, 255, 0, 255]);
    }
}
