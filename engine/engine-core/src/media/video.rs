//! Decoder untuk video (MP4/MOV/MKV, H.264/H.265/VP9, dst) via FFmpeg.
//!
//! FFmpeg dipakai di sini (bukan dibangun dari nol) karena decode codec
//! video modern adalah pekerjaan bertahun-tahun kalau dikerjakan sendiri.
//! Lihat `/docs/decisions.md` untuk catatan lisensi FFmpeg/HEVC.
//!
//! Implementasi ini ada di balik feature flag `ffmpeg` karena FFmpeg adalah
//! library native (bukan pure Rust) sehingga tidak bisa dikompilasi ke WASM.
//! Target web nantinya memakai decoder lain (rencana: WebCodecs API) yang
//! mengimplementasikan trait `FrameDecoder` yang sama — lihat `source.rs`.

#[cfg(feature = "ffmpeg")]
mod ffmpeg_decoder {
    use std::path::{Path, PathBuf};

    use crate::media::source::{Dimensions, Frame, FrameDecoder, MediaError, MediaKind, MediaMetadata};
    use crate::timeline::TimeUs;

    pub struct FfmpegVideoDecoder {
        path: PathBuf,
    }

    impl FfmpegVideoDecoder {
        pub fn new(path: impl AsRef<Path>) -> Self {
            Self {
                path: path.as_ref().to_path_buf(),
            }
        }
    }

    impl FrameDecoder for FfmpegVideoDecoder {
        fn metadata(&self) -> Result<MediaMetadata, MediaError> {
            if !self.path.exists() {
                return Err(MediaError::NotFound(self.path.display().to_string()));
            }

            // TODO: implementasi nyata pakai ffmpeg-next:
            // - buka input context lewat ffmpeg_next::format::input
            // - cari video stream pertama, baca codec parameters
            // - hitung dimensions, duration, dan frame_rate dari stream
            // Untuk sekarang, kembalikan error eksplisit (bukan data palsu)
            // supaya pemanggil tahu ini belum diimplementasikan nyata.
            Err(MediaError::UnsupportedFormat(
                "FFmpeg metadata reading belum diimplementasikan".to_string(),
            ))
        }

        fn decode_at(&mut self, _position: TimeUs) -> Result<Frame, MediaError> {
            // TODO: implementasi nyata pakai ffmpeg-next:
            // - seek ke posisi waktu yang diminta
            // - decode frame terdekat, convert ke RGBA8 pakai ffmpeg_next::software::scaling
            let _ = Dimensions { width: 0, height: 0 };
            let _ = MediaKind::Video;
            Err(MediaError::DecodeFailed(
                "FFmpeg frame decoding belum diimplementasikan".to_string(),
            ))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn metadata_fails_for_nonexistent_file() {
            let decoder = FfmpegVideoDecoder::new("/tmp/montela-test-does-not-exist.mp4");
            assert!(matches!(decoder.metadata(), Err(MediaError::NotFound(_))));
        }
    }
}

#[cfg(feature = "ffmpeg")]
pub use ffmpeg_decoder::FfmpegVideoDecoder;
