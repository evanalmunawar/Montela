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
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

use super::image::ImageDecoder;
use super::rawframe::RawFrameDecoder;
use super::source::{Dimensions, FrameDecoder};
use super::vector::VectorDecoder;
use crate::compositor::SourceResolver;

#[cfg(feature = "ffmpeg")]
use super::video::FfmpegVideoDecoder;

#[cfg(feature = "ffmpeg")]
use super::audio::{AudioDecoder, FfmpegAudioDecoder};
#[cfg(feature = "ffmpeg")]
use crate::audio_mixer::AudioSourceResolver;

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

fn classify_extension(ext: &str) -> FileKind {
    match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => FileKind::Image,
        "svg" => FileKind::Vector,
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "3gp" => FileKind::Video,
        _ => FileKind::Unsupported,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn classify_path(path: &Path) -> FileKind {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return FileKind::Unsupported;
    };
    classify_extension(ext)
}

/// Decoder konkret yang sudah dipilih & dibuat untuk satu source.
enum ResolvedDecoder {
    Image(ImageDecoder),
    Vector(VectorDecoder),
    #[cfg(feature = "ffmpeg")]
    Video(FfmpegVideoDecoder),
    RawFrame(RawFrameDecoder),
}

impl ResolvedDecoder {
    fn as_frame_decoder(&mut self) -> &mut dyn FrameDecoder {
        match self {
            ResolvedDecoder::Image(d) => d,
            ResolvedDecoder::Vector(d) => d,
            #[cfg(feature = "ffmpeg")]
            ResolvedDecoder::Video(d) => d,
            ResolvedDecoder::RawFrame(d) => d,
        }
    }
}

/// Sumber media yang terdaftar tapi belum dibuatkan decoder-nya.
///
/// Dua jalur registrasi dengan kebutuhan platform berbeda:
/// - `Path`: native/desktop/testing, baca dari disk via `fs::read` saat
///   di-resolve. Tidak tersedia di WASM (tidak ada filesystem).
/// - `Bytes`: universal — dipakai WASM (bytes dari file yang di-drop/dipilih
///   user di browser, lewat JS), dan bisa juga dipakai native kalau
///   pemanggil sudah punya bytes di tangan.
#[derive(Clone)]
enum PendingSource {
    #[cfg(not(target_arch = "wasm32"))]
    Path(PathBuf),
    Bytes {
        bytes: Vec<u8>,
        extension: String,
    },
    /// Satu frame RGBA yang sudah di-decode di LUAR engine ini (lihat
    /// `rawframe.rs`) -- dipakai video di WASM, lihat `register_raw_rgba`.
    RawRgba {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
}

/// Registry source media untuk satu project: memetakan `source_id` ke
/// sumbernya (path atau bytes), dan membuat decoder yang sesuai secara
/// otomatis saat dibutuhkan.
pub struct SourceRegistry {
    /// Sumber terdaftar, belum tentu sudah dibuatkan decoder-nya.
    sources: HashMap<String, PendingSource>,
    /// Decoder VISUAL yang sudah dibuat (lazy, dibuat saat pertama kali di-resolve).
    decoders: HashMap<String, ResolvedDecoder>,
    /// Decoder AUDIO yang sudah dibuat (lazy), terpisah dari `decoders` di
    /// atas — `AudioDecoder` adalah trait yang berbeda dari `FrameDecoder`
    /// (lihat dokumentasi `media/audio.rs`), dan sebuah `source_id` bisa saja
    /// di-resolve lewat KEDUA jalur dalam skenario yang sama (mis. clip
    /// video yang audio-nya diproses terpisah di jalur mixdown native —
    /// lihat `docs/desktop-architecture.md`), jadi cache-nya tidak boleh
    /// saling menimpa. Hanya ada saat feature `ffmpeg` aktif, karena
    /// `FfmpegAudioDecoder` adalah satu-satunya implementasi `AudioDecoder`
    /// native saat ini.
    #[cfg(feature = "ffmpeg")]
    audio_decoders: HashMap<String, FfmpegAudioDecoder>,
    /// Ukuran target rasterisasi untuk source berjenis vektor (SVG).
    vector_target_size: Dimensions,
}

impl SourceRegistry {
    pub fn new(vector_target_size: Dimensions) -> Self {
        Self {
            sources: HashMap::new(),
            decoders: HashMap::new(),
            #[cfg(feature = "ffmpeg")]
            audio_decoders: HashMap::new(),
            vector_target_size,
        }
    }

    /// Buat `SourceRegistry` KEDUA yang berbagi daftar `sources` yang sama
    /// (di-clone, bukan di-share lewat referensi) tapi mulai dengan cache
    /// decoder KOSONG. Dibutuhkan khusus untuk `export::export()` (Fase 6):
    /// fungsi itu butuh SATU resolver visual (`SourceResolver`) DAN SATU
    /// resolver audio (`AudioSourceResolver`) SEKALIGUS sebagai dua `&mut`
    /// terpisah -- walau `SourceRegistry` mengimplementasikan KEDUA trait
    /// itu, Rust borrow checker tidak mengizinkan dua `&mut` ke satu
    /// instance yang sama secara bersamaan (lihat panggilan di
    /// `desktop/src-tauri/src/engine_commands.rs::engine_export`). Dua
    /// registry dengan `sources` yang sama tapi decoder cache independen
    /// (satu dipakai lewat jalur visual, satu lewat jalur audio) adalah
    /// solusi paling sederhana yang tidak butuh `unsafe`/split-borrow --
    /// konsekuensinya source yang dipakai lewat KEDUA jalur (mis. file
    /// video yang dirender visual DAN diambil audionya) akan di-decode dua
    /// kali secara independen, yang memang sudah jadi perilaku bawaan
    /// `audio_decoders`/`decoders` terpisah di dalam satu registry pun
    /// (lihat dokumentasi field di atas).
    pub fn fork_for_audio(&self) -> Self {
        Self {
            sources: self.sources.clone(),
            decoders: HashMap::new(),
            #[cfg(feature = "ffmpeg")]
            audio_decoders: HashMap::new(),
            vector_target_size: self.vector_target_size,
        }
    }

    /// Daftarkan sebuah source media lewat path di disk. Decoder belum
    /// dibuat di sini — baru dibuat lazy saat pertama kali diakses lewat
    /// `resolve`. Hanya tersedia di native (non-WASM).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn register(&mut self, source_id: impl Into<String>, path: impl AsRef<Path>) {
        self.sources.insert(
            source_id.into(),
            PendingSource::Path(path.as_ref().to_path_buf()),
        );
    }

    /// Daftarkan sebuah source media lewat bytes in-memory, dengan
    /// `extension` (tanpa titik, mis. "png"/"svg") untuk menentukan decoder
    /// mana yang dipakai — sama seperti ekstensi file di `register`.
    ///
    /// Ini satu-satunya cara registrasi di WASM (tidak ada filesystem di
    /// browser): source media berasal dari file yang di-drop/dipilih user,
    /// dibaca jadi bytes lewat JS (mis. `File.arrayBuffer()`), lalu
    /// diserahkan ke sini.
    pub fn register_bytes(
        &mut self,
        source_id: impl Into<String>,
        extension: impl Into<String>,
        bytes: impl Into<Vec<u8>>,
    ) {
        self.sources.insert(
            source_id.into(),
            PendingSource::Bytes {
                bytes: bytes.into(),
                extension: extension.into(),
            },
        );
    }

    /// Daftarkan (atau GANTI, kalau `source_id` sudah ada) satu frame RGBA
    /// mentah yang SUDAH di-decode di luar engine ini -- lihat `rawframe.rs`
    /// untuk kenapa ini dibutuhkan (video tidak bisa di-decode FFmpeg di
    /// WASM, jadi JS yang decode per posisi waktu lalu register hasilnya ke
    /// sini). Dipanggil ULANG tiap kali frame baru tersedia (mis. playhead
    /// berpindah ke posisi lain di dalam clip video yang sama) -- decoder
    /// & cache lama untuk `source_id` ini otomatis dibuang (lihat `resolve`)
    /// supaya frame berikutnya yang dipakai, bukan frame lama yang di-cache.
    ///
    /// `rgba` harus berpanjang persis `width * height * 4` (RGBA8) -- kalau
    /// tidak, `resolve` untuk source ini akan mengembalikan `None` alih-alih
    /// panic, lihat `RawFrameDecoder::new_checked`.
    pub fn register_raw_rgba(
        &mut self,
        source_id: impl Into<String>,
        width: u32,
        height: u32,
        rgba: impl Into<Vec<u8>>,
    ) {
        let source_id = source_id.into();
        self.sources.insert(
            source_id.clone(),
            PendingSource::RawRgba {
                width,
                height,
                rgba: rgba.into(),
            },
        );
        // Decoder lama (kalau ada, dari frame SEBELUMNYA pada source_id yang
        // sama) harus dibuang supaya `resolve` membuat ulang dari pending
        // source yang baru saja di-insert -- beda dari Path/Bytes yang
        // kontennya tidak berubah-ubah antar frame sehingga cache lama masih
        // valid untuk dipakai terus.
        self.decoders.remove(&source_id);
    }

    /// Cek apakah sebuah source_id terdaftar.
    pub fn contains(&self, source_id: &str) -> bool {
        self.sources.contains_key(source_id)
    }
}

impl SourceResolver for SourceRegistry {
    fn resolve(&mut self, source_id: &str) -> Option<&mut dyn FrameDecoder> {
        if !self.decoders.contains_key(source_id) {
            let source = self.sources.get(source_id)?;
            let decoder = match source {
                #[cfg(not(target_arch = "wasm32"))]
                PendingSource::Path(path) => match classify_path(path) {
                    FileKind::Image => ResolvedDecoder::Image(ImageDecoder::new(path).ok()?),
                    FileKind::Vector => ResolvedDecoder::Vector(
                        VectorDecoder::new(path)
                            .ok()?
                            .with_target_size(self.vector_target_size),
                    ),
                    #[cfg(feature = "ffmpeg")]
                    FileKind::Video => ResolvedDecoder::Video(FfmpegVideoDecoder::new(path)),
                    #[cfg(not(feature = "ffmpeg"))]
                    FileKind::Video => return None,
                    FileKind::Unsupported => return None,
                },
                PendingSource::Bytes { bytes, extension } => match classify_extension(extension) {
                    FileKind::Image => {
                        ResolvedDecoder::Image(ImageDecoder::from_bytes(bytes.clone()))
                    }
                    FileKind::Vector => ResolvedDecoder::Vector(
                        VectorDecoder::from_bytes(bytes.clone())
                            .with_target_size(self.vector_target_size),
                    ),
                    // Video dari bytes FILE in-memory (bukan frame yang sudah
                    // di-decode -- itu jalur RawRgba di bawah) belum
                    // diimplementasikan: FFmpeg (satu-satunya decoder video
                    // file saat ini) butuh path file, bukan bytes. Lihat
                    // docs/architecture.md.
                    FileKind::Video => return None,
                    FileKind::Unsupported => return None,
                },
                PendingSource::RawRgba {
                    width,
                    height,
                    rgba,
                } => match RawFrameDecoder::new_checked(*width, *height, rgba.clone()) {
                    Ok(decoder) => ResolvedDecoder::RawFrame(decoder),
                    Err(_) => return None,
                },
            };
            self.decoders.insert(source_id.to_string(), decoder);
        }

        self.decoders
            .get_mut(source_id)
            .map(|d| d.as_frame_decoder())
    }
}

/// Implementasi `AudioSourceResolver` — jalur RESOLVE TERPISAH dari
/// `SourceResolver` di atas (visual), hanya tersedia saat feature `ffmpeg`
/// aktif. Dengan sengaja hanya mendukung `PendingSource::Path` (native, baca
/// dari disk) — `FfmpegAudioDecoder` butuh path file, bukan bytes
/// in-memory, SAMA PERSIS keterbatasan `FfmpegVideoDecoder` untuk video dari
/// bytes (lihat komentar `FileKind::Video` di `resolve()` atas). Artinya
/// `PendingSource::Bytes`/`RawRgba` TIDAK bisa di-resolve audio (mixdown
/// native ini memang untuk desktop/mobile yang selalu punya akses
/// filesystem, bukan WASM).
///
/// Tidak mengecek ekstensi lewat `classify_extension` (yang hanya kenal
/// visual: image/vector/video) — `FfmpegAudioDecoder` sendiri yang akan
/// menentukan lewat FFmpeg apakah file punya audio stream yang valid
/// (`metadata()`/`decode_all()` mengembalikan `AudioError::UnsupportedFormat`
/// kalau tidak), jadi SEMUA path (termasuk `.mp4`/`.mov` yang juga
/// di-resolve visual lewat `FfmpegVideoDecoder` di `resolve()` di atas) layak
/// dicoba sebagai source audio.
#[cfg(feature = "ffmpeg")]
impl AudioSourceResolver for SourceRegistry {
    fn resolve_audio(&mut self, source_id: &str) -> Option<&mut dyn AudioDecoder> {
        if !self.audio_decoders.contains_key(source_id) {
            let source = self.sources.get(source_id)?;
            let path = match source {
                PendingSource::Path(path) => path.clone(),
                PendingSource::Bytes { .. } | PendingSource::RawRgba { .. } => return None,
            };
            self.audio_decoders
                .insert(source_id.to_string(), FfmpegAudioDecoder::new(path));
        }

        self.audio_decoders
            .get_mut(source_id)
            .map(|d| d as &mut dyn AudioDecoder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn target_size() -> Dimensions {
        Dimensions {
            width: 8,
            height: 8,
        }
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
        assert_eq!(
            frame.dimensions,
            Dimensions {
                width: 2,
                height: 2
            }
        );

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

    /// Jalur `register_bytes` adalah satu-satunya cara registrasi di WASM
    /// (tidak ada filesystem) — harus menghasilkan decoder yang berfungsi
    /// sama persis dengan `register` (path), tanpa menyentuh disk sama sekali.
    #[test]
    fn register_bytes_resolves_image_decoder_without_touching_disk() {
        let img = ::image::RgbaImage::from_pixel(2, 2, ::image::Rgba([255, 0, 255, 255]));
        let mut png_bytes: Vec<u8> = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            ::image::ImageFormat::Png,
        )
        .unwrap();

        let mut registry = SourceRegistry::new(target_size());
        assert!(!registry.contains("s1"));
        registry.register_bytes("s1", "png", png_bytes);
        assert!(registry.contains("s1"));

        let decoder = registry.resolve("s1").expect("should resolve to a decoder");
        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(
            frame.dimensions,
            Dimensions {
                width: 2,
                height: 2
            }
        );
        assert_eq!(&frame.rgba[0..4], &[255, 0, 255, 255]);
    }

    #[test]
    fn register_bytes_resolves_vector_decoder() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#00ff00"/></svg>"##;

        let mut registry = SourceRegistry::new(target_size());
        registry.register_bytes("s1", "svg", svg.as_bytes().to_vec());

        let decoder = registry.resolve("s1").expect("should resolve to a decoder");
        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(frame.dimensions, target_size());
    }

    #[test]
    fn register_bytes_returns_none_for_unsupported_extension() {
        let mut registry = SourceRegistry::new(target_size());
        registry.register_bytes("s1", "xyz", b"not a real media file".to_vec());
        assert!(registry.resolve("s1").is_none());
    }

    #[cfg(feature = "ffmpeg")]
    #[test]
    fn resolve_picks_video_decoder_for_mp4_when_ffmpeg_enabled() {
        use std::process::Command;

        let path = std::env::temp_dir().join("montela_test_registry_video.mp4");
        let status = Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=green:s=8x8:d=1:r=5",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                path.to_str().unwrap(),
            ])
            .output()
            .expect("binary ffmpeg harus ada di sistem untuk test ini");
        assert!(status.status.success());

        let mut registry = SourceRegistry::new(target_size());
        registry.register("s1", &path);

        let decoder = registry
            .resolve("s1")
            .expect("mp4 harus di-resolve jadi video decoder saat feature ffmpeg aktif");
        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(
            frame.dimensions,
            Dimensions {
                width: 8,
                height: 8
            }
        );

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn register_raw_rgba_resolves_to_the_exact_pixels_given() {
        let mut registry = SourceRegistry::new(target_size());
        let rgba = vec![9, 8, 7, 255, 6, 5, 4, 255];
        registry.register_raw_rgba("s1", 2, 1, rgba.clone());

        let decoder = registry
            .resolve("s1")
            .expect("should resolve to a raw frame decoder");
        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(
            frame.dimensions,
            Dimensions {
                width: 2,
                height: 1
            }
        );
        assert_eq!(frame.rgba, rgba);
    }

    #[test]
    fn register_raw_rgba_returns_none_for_mismatched_pixel_length() {
        let mut registry = SourceRegistry::new(target_size());
        registry.register_raw_rgba("s1", 2, 2, vec![0u8; 10]); // seharusnya 16 byte
        assert!(registry.resolve("s1").is_none());
    }

    #[test]
    fn register_raw_rgba_called_again_replaces_the_previous_frame() {
        let mut registry = SourceRegistry::new(target_size());
        registry.register_raw_rgba("s1", 1, 1, vec![1, 1, 1, 255]);
        registry.resolve("s1").unwrap(); // cache decoder frame pertama

        registry.register_raw_rgba("s1", 1, 1, vec![2, 2, 2, 255]);
        let decoder = registry
            .resolve("s1")
            .expect("should resolve to the replaced frame");
        let frame = decoder.decode_at(0).unwrap();
        assert_eq!(frame.rgba, vec![2, 2, 2, 255]);
    }

    #[cfg(not(feature = "ffmpeg"))]
    #[test]
    fn resolve_returns_none_for_video_extension_without_ffmpeg_feature() {
        // Tanpa feature ffmpeg (mis. target WASM web), file video dikenali
        // ekstensinya tapi belum ada decoder pengganti (WebCodecs, rencana),
        // jadi resolve harus None, bukan panic atau decoder yang salah.
        let path = std::env::temp_dir().join("montela_test_registry_video_no_ffmpeg.mp4");
        fs::write(
            &path,
            b"fake mp4 content, isinya tidak penting untuk test ini",
        )
        .unwrap();

        let mut registry = SourceRegistry::new(target_size());
        registry.register("s1", &path);
        assert!(registry.resolve("s1").is_none());

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn android_video_extensions_are_accepted() {
        // Semua ekstensi video yang diterima impor Android.
        for extension in ["mp4", "mov", "mkv", "webm", "WEBM", "avi", "3gp"] {
            assert!(
                matches!(classify_extension(extension), FileKind::Video),
                "{extension}"
            );
        }
    }
}
