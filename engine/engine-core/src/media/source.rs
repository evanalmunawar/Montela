//! Tipe dan trait umum yang dipakai semua jenis media (video/gambar/vektor).

use crate::timeline::TimeUs;

/// Jenis media yang didukung engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Video,
    Image,
    Vector,
}

/// Dimensi dalam pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dimensions {
    pub width: u32,
    pub height: u32,
}

/// Metadata umum sebuah source media, terlepas dari jenisnya.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaMetadata {
    pub kind: MediaKind,
    pub dimensions: Dimensions,
    /// Durasi media. `None` untuk gambar statis/vektor (tidak punya durasi intrinsik).
    pub duration: Option<TimeUs>,
    /// Frame rate dalam frame per detik. `None` untuk media tanpa frame rate (gambar).
    pub frame_rate: Option<f64>,
}

/// Error yang mungkin terjadi saat membaca atau decode media.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaError {
    /// File tidak ditemukan di path yang diberikan.
    NotFound(String),
    /// Format/codec tidak didukung oleh decoder yang tersedia.
    UnsupportedFormat(String),
    /// Gagal membaca metadata dari file.
    MetadataReadFailed(String),
    /// Gagal decode frame pada posisi waktu tertentu.
    DecodeFailed(String),
}

/// Satu frame gambar mentah hasil decode, dalam format RGBA8.
///
/// Representasi ini sengaja sederhana (bukan GPU texture) karena
/// `FrameDecoder` adalah lapisan paling bawah — konversi ke GPU texture
/// untuk compositing adalah tanggung jawab modul render, bukan modul media.
#[derive(Debug, Clone)]
pub struct Frame {
    pub dimensions: Dimensions,
    /// Data pixel RGBA8, panjang = width * height * 4.
    pub rgba: Vec<u8>,
}

/// Abstraksi decoder: menghasilkan frame pada posisi waktu tertentu.
///
/// Diimplementasikan berbeda per platform/jenis media:
/// - `video::FfmpegVideoDecoder` — native, pakai FFmpeg (desktop/testing)
/// - `image::ImageDecoder` — pure Rust, tanpa dependency native
/// - (rencana) `WebCodecsDecoder` — untuk target web, lihat docs/architecture.md
///
/// Timeline dan compositing hanya bergantung pada trait ini, tidak pada
/// implementasi decoder spesifik.
pub trait FrameDecoder {
    /// Baca metadata source tanpa decode seluruh isinya.
    fn metadata(&self) -> Result<MediaMetadata, MediaError>;

    /// Decode satu frame pada posisi waktu tertentu (relatif ke awal source,
    /// bukan posisi di timeline project).
    fn decode_at(&mut self, position: TimeUs) -> Result<Frame, MediaError>;

    /// Seperti `decode_at`, tapi decoder boleh langsung mengecilkan frame
    /// sebesar `factor` (< 1.0) kalau itu lebih murah. Mengembalikan faktor
    /// yang benar-benar diterapkan; default: frame asli (1.0).
    fn decode_at_scaled(
        &mut self,
        position: TimeUs,
        _factor: f64,
    ) -> Result<(Frame, f64), MediaError> {
        Ok((self.decode_at(position)?, 1.0))
    }
}
