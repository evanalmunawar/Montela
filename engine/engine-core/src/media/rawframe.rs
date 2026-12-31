//! Decoder untuk frame RGBA mentah yang sudah di-decode di LUAR engine ini
//! (lihat `registry.rs::register_raw_rgba`).
//!
//! Dipakai untuk video di target WASM: FFmpeg (satu-satunya decoder video
//! yang ada, lihat `media/video.rs`) tidak bisa dikompilasi ke WASM, jadi
//! video di-decode di sisi JS lewat Mediabunny/WebCodecs (per-posisi-waktu,
//! sinkron dengan `positionUs` yang sama dipakai untuk render), lalu HASIL
//! decode-nya (bukan file video mentahnya) didaftarkan ke registry ini
//! sebagai pixel RGBA langsung.
//!
//! Berbeda dari `ImageDecoder`/`VectorDecoder` yang decode dari BYTES FILE
//! (PNG/SVG, dll — compositor bebas decode ulang kapan saja), decoder ini
//! HANYA menyimpan satu frame pixel yang sudah jadi dan selalu
//! mengembalikannya apa adanya di `decode_at` terlepas dari `position` yang
//! diminta — "decode" yang sesungguhnya (memilih frame video yang tepat
//! untuk suatu waktu) sudah terjadi di sisi JS SEBELUM registrasi. Konsekuensi
//! penting: pemanggil (`wasm_api.rs`) harus register ULANG frame baru setiap
//! kali posisi playhead berubah dan ada clip video aktif di posisi itu —
//! lihat `EnginePreview.tsx`/`ExportButton.tsx` di sisi web.

use super::source::{Dimensions, Frame, FrameDecoder, MediaError, MediaKind, MediaMetadata};
use crate::timeline::TimeUs;

pub struct RawFrameDecoder {
    frame: Frame,
}

impl RawFrameDecoder {
    /// `rgba` harus berpanjang persis `width * height * 4` (RGBA8
    /// non-premultiplied, sama format dengan `Frame::rgba` di seluruh
    /// engine ini) -- lihat `new_checked` untuk variant yang memvalidasi ini.
    pub fn new(width: u32, height: u32, rgba: impl Into<Vec<u8>>) -> Self {
        Self {
            frame: Frame {
                dimensions: Dimensions { width, height },
                rgba: rgba.into(),
            },
        }
    }

    /// Sama seperti `new`, tapi memvalidasi panjang `rgba` sesuai `width`/
    /// `height` -- dipakai di jalur WASM (`wasm_api.rs`) supaya input yang
    /// salah dari JS (mis. ukuran canvas tidak sesuai klaim width/height)
    /// gagal secara eksplisit saat registrasi, bukan panic/out-of-bounds
    /// belakangan saat decode_at dipanggil compositor.
    pub fn new_checked(
        width: u32,
        height: u32,
        rgba: impl Into<Vec<u8>>,
    ) -> Result<Self, MediaError> {
        let rgba = rgba.into();
        let expected_len = (width as usize) * (height as usize) * 4;
        if rgba.len() != expected_len {
            return Err(MediaError::DecodeFailed(format!(
                "raw rgba length mismatch: expected {expected_len} bytes untuk {width}x{height}, dapat {}",
                rgba.len()
            )));
        }
        Ok(Self::new(width, height, rgba))
    }
}

impl FrameDecoder for RawFrameDecoder {
    fn metadata(&self) -> Result<MediaMetadata, MediaError> {
        Ok(MediaMetadata {
            kind: MediaKind::Video,
            dimensions: self.frame.dimensions,
            // Durasi/frame_rate intrinsik tidak relevan di sini -- source ini
            // cuma satu frame "foto" dari video pada satu waktu, durasi
            // sesungguhnya clip video diatur lewat `Clip::duration` seperti
            // biasa di timeline.rs, dikontrol penuh dari sisi JS.
            duration: None,
            frame_rate: None,
        })
    }

    fn decode_at(&mut self, _position: TimeUs) -> Result<Frame, MediaError> {
        Ok(self.frame.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_at_returns_the_registered_frame_regardless_of_position() {
        let rgba = vec![10, 20, 30, 255, 40, 50, 60, 255];
        let mut decoder = RawFrameDecoder::new(2, 1, rgba.clone());

        let frame_a = decoder.decode_at(0).unwrap();
        let frame_b = decoder.decode_at(999_999).unwrap();

        assert_eq!(
            frame_a.dimensions,
            Dimensions {
                width: 2,
                height: 1
            }
        );
        assert_eq!(frame_a.rgba, rgba);
        assert_eq!(frame_b.rgba, rgba);
    }

    #[test]
    fn new_checked_rejects_mismatched_length() {
        let result = RawFrameDecoder::new_checked(2, 2, vec![0u8; 10]);
        assert!(matches!(result, Err(MediaError::DecodeFailed(_))));
    }

    #[test]
    fn new_checked_accepts_matching_length() {
        let result = RawFrameDecoder::new_checked(2, 2, vec![0u8; 16]);
        assert!(result.is_ok());
    }
}
