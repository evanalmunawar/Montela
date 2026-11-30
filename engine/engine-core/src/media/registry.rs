//! `SourceRegistry`: implementasi `SourceResolver` yang memetakan `source_id`
//! ke file media di disk, lalu otomatis memilih decoder yang tepat
//! (image/vector/video) berdasarkan ekstensi file.
//!
//! Ini jembatan antara `timeline.rs` (yang hanya menyimpan `source_id` string
//! di tiap `Clip`) dan `media/` (decoder konkret) — dipakai sebagai
//! `SourceResolver` oleh `Compositor` (lihat `compositor.rs`).
//!
//! Decoder dibuat sekali per source lalu di-cache (lazy init), supaya tidak
//! perlu membuka ulang file tiap kali sebuah frame diminta.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::image::ImageDecoder;
use super::source::{Dimensions, FrameDecoder};
use super::vector::VectorDecoder;
use crate::compositor::SourceResolver;

#[cfg(feature = "ffmpeg")]
use super::video::FfmpegVideoDecoder;

/// Jenis file yang dikenali lewat ekstensinya, untuk menentukan decoder mana
/// yang dipakai.
///
/// `Video` hanya bisa di-resolve jadi decoder nyata saat feature `ffmpeg`
/// aktif (native/desktop/testing) — lihat `media/video.rs`. Tanpa feature
/// itu (mis. target WASM web), file video dikenali tapi `resolve()`
/// mengembalikan `None`, karena decoder penggantinya untuk web (WebCodecs,
/// rencana) belum ada — lihat `docs/architecture.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileKind {
    Image,
    Vector,
    Video,
    Unsupported,
}

fn classify_extension(path: &Path) -> FileKind {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return FileKind::Unsupported;
    };

    match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => FileKind::Image,
        "svg" => FileKind::Vector,
        "mp4" | "mov" | "mkv" => FileKind::Video,
        _ => FileKind::Unsupported,
    }
}

/// Decoder konkret yang sudah dipilih & dibuat untuk satu source.
enum ResolvedDecoder {
    Image(ImageDecoder),
    Vector(VectorDecoder),
    #[cfg(feature = "ffmpeg")]
    Video(FfmpegVideoDecoder),
}

impl ResolvedDecoder {
    fn as_frame_decoder(&mut self) -> &mut dyn FrameDecoder {
        match self {
            ResolvedDecoder::Image(d) => d,
            ResolvedDecoder::Vector(d) => d,
            #[cfg(feature = "ffmpeg")]
            ResolvedDecoder::Video(d) => d,
        }
    }
}

/// Registry source media untuk satu project: memetakan `source_id` ke path
/// file, dan membuat decoder yang sesuai secara otomatis saat dibutuhkan.
pub struct SourceRegistry {
    /// Path file terdaftar, belum tentu sudah dibuatkan decoder-nya.
    paths: HashMap<String, PathBuf>,
    /// Decoder yang sudah dibuat (lazy, dibuat saat pertama kali di-resolve).
    decoders: HashMap<String, ResolvedDecoder>,
    /// Ukuran target rasterisasi untuk source berjenis vektor (SVG).
    vector_target_size: Dimensions,
}

impl SourceRegistry {
    pub fn new(vector_target_size: Dimensions) -> Self {
        Self {
            paths: HashMap::new(),
            decoders: HashMap::new(),
            vector_target_size,
        }
    }

    /// Daftarkan sebuah source media. Decoder belum dibuat di sini — baru
    /// dibuat lazy saat pertama kali diakses lewat `resolve`.
    pub fn register(&mut self, source_id: impl Into<String>, path: impl AsRef<Path>) {
        self.paths.insert(source_id.into(), path.as_ref().to_path_buf());
    }

    /// Cek apakah sebuah source_id terdaftar.
    pub fn contains(&self, source_id: &str) -> bool {
        self.paths.contains_key(source_id)
    }
}

impl SourceResolver for SourceRegistry {
    fn resolve(&mut self, source_id: &str) -> Option<&mut dyn FrameDecoder> {
        if !self.decoders.contains_key(source_id) {
            let path = self.paths.get(source_id)?;
            let decoder = match classify_extension(path) {
                FileKind::Image => ResolvedDecoder::Image(ImageDecoder::new(path)),
                FileKind::Vector => {
                    ResolvedDecoder::Vector(VectorDecoder::new(path).with_target_size(self.vector_target_size))
                }
                #[cfg(feature = "ffmpeg")]
                FileKind::Video => ResolvedDecoder::Video(FfmpegVideoDecoder::new(path)),
                #[cfg(not(feature = "ffmpeg"))]
                FileKind::Video => return None,
                FileKind::Unsupported => return None,
            };
            self.decoders.insert(source_id.to_string(), decoder);
        }

        self.decoders.get_mut(source_id).map(|d| d.as_frame_decoder())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn target_size() -> Dimensions {
        Dimensions { width: 8, height: 8 }
    }

    #[test]
    fn resolve_returns_none_for_unregistered_source() {
        let mut registry = SourceRegistry::new(target_size());
        assert!(registry.resolve("nonexistent").is_none());
    }

    #[test]
    fn resolve_returns_none_for_unsupported_extension() {
        let path = std::env::temp_dir().join("montela_test_registry_unsupported.xyz");
        fs::write(&path, b"not a real media file").unwrap();

        let mut registry = SourceRegistry::new(target_size());
        registry.register("s1", &path);
        assert!(registry.resolve("s1").is_none());

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn resolve_picks_image_decoder_for_png() {
        let path = std::env::temp_dir().join("montela_test_registry_image.png");
        let img = ::image::RgbaImage::from_pixel(2, 2, ::image::Rgba([0, 255, 0, 255]));
        img.save(&path).unwrap();

        let mut registry = SourceRegistry::new(target_size());
        registry.register("s1", &path);

        let decoder = registry.resolve("s1").expect("should resolve to a decoder");
        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(frame.dimensions, Dimensions { width: 2, height: 2 });

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn resolve_picks_vector_decoder_for_svg() {
        let path = std::env::temp_dir().join("montela_test_registry_vector.svg");
        fs::write(
            &path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#00ff00"/></svg>"##,
        )
        .unwrap();

        let mut registry = SourceRegistry::new(target_size());
        registry.register("s1", &path);

        let decoder = registry.resolve("s1").expect("should resolve to a decoder");
        let frame = decoder.decode_at(0).unwrap();
        // Rasterisasi memakai vector_target_size registry, bukan ukuran intrinsik SVG.
        assert_eq!(frame.dimensions, target_size());

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn resolve_caches_decoder_across_calls() {
        let path = std::env::temp_dir().join("montela_test_registry_cache.png");
        let img = ::image::RgbaImage::from_pixel(3, 3, ::image::Rgba([0, 0, 255, 255]));
        img.save(&path).unwrap();

        let mut registry = SourceRegistry::new(target_size());
        registry.register("s1", &path);

        registry.resolve("s1").unwrap();
        assert_eq!(registry.decoders.len(), 1);
        registry.resolve("s1").unwrap();
        // Masih 1 decoder di cache, tidak dibuat ulang.
        assert_eq!(registry.decoders.len(), 1);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn contains_reflects_registered_sources() {
        let mut registry = SourceRegistry::new(target_size());
        assert!(!registry.contains("s1"));
        registry.register("s1", "/some/path.png");
        assert!(registry.contains("s1"));
    }

    #[cfg(feature = "ffmpeg")]
    #[test]
    fn resolve_picks_video_decoder_for_mp4_when_ffmpeg_enabled() {
        use std::process::Command;

        let path = std::env::temp_dir().join("montela_test_registry_video.mp4");
        let status = Command::new("ffmpeg")
            .args(["-y", "-f", "lavfi", "-i", "color=c=green:s=8x8:d=1:r=5", "-pix_fmt", "yuv420p", "-c:v", "libx264", path.to_str().unwrap()])
            .output()
            .expect("binary ffmpeg harus ada di sistem untuk test ini");
        assert!(status.status.success());

        let mut registry = SourceRegistry::new(target_size());
        registry.register("s1", &path);

        let decoder = registry.resolve("s1").expect("mp4 harus di-resolve jadi video decoder saat feature ffmpeg aktif");
        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(frame.dimensions, Dimensions { width: 8, height: 8 });

        let _ = fs::remove_file(&path);
    }

    #[cfg(not(feature = "ffmpeg"))]
    #[test]
    fn resolve_returns_none_for_video_extension_without_ffmpeg_feature() {
        // Tanpa feature ffmpeg (mis. target WASM web), file video dikenali
        // ekstensinya tapi belum ada decoder pengganti (WebCodecs, rencana),
        // jadi resolve harus None, bukan panic atau decoder yang salah.
        let path = std::env::temp_dir().join("montela_test_registry_video_no_ffmpeg.mp4");
        fs::write(&path, b"fake mp4 content, isinya tidak penting untuk test ini").unwrap();

        let mut registry = SourceRegistry::new(target_size());
        registry.register("s1", &path);
        assert!(registry.resolve("s1").is_none());

        let _ = fs::remove_file(&path);
    }
}
