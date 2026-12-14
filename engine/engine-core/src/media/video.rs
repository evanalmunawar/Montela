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

    use ffmpeg_next as ffmpeg;
    use ffmpeg::software::scaling::{context::Context as ScalingContext, flag::Flags as ScalingFlags};
    use ffmpeg::util::format::pixel::Pixel;
    use ffmpeg::media::Type as MediaType;

    use crate::media::source::{Dimensions, Frame, FrameDecoder, MediaError, MediaKind, MediaMetadata};
    use crate::timeline::TimeUs;

    /// Inisialisasi global FFmpeg (registrasi codec/format) sekali saja,
    /// aman dipanggil berkali-kali (ffmpeg-next sendiri idempotent di
    /// baliknya), tapi kita jaga lewat `std::sync::Once` supaya jelas
    /// niatnya dan tidak melakukan kerja berulang tanpa perlu.
    fn ensure_ffmpeg_initialized() -> Result<(), MediaError> {
        use std::sync::Once;
        static INIT: Once = Once::new();
        static mut INIT_RESULT: bool = false;

        // SAFETY: ditulis hanya sekali di dalam closure `Once::call_once`,
        // yang menjamin tidak ada akses konkuren ke static mutable ini.
        unsafe {
            INIT.call_once(|| {
                INIT_RESULT = ffmpeg::init().is_ok();
            });
            if INIT_RESULT {
                Ok(())
            } else {
                Err(MediaError::DecodeFailed("Gagal inisialisasi FFmpeg".to_string()))
            }
        }
    }

    pub struct FfmpegVideoDecoder {
        path: PathBuf,
    }

    impl FfmpegVideoDecoder {
        pub fn new(path: impl AsRef<Path>) -> Self {
            Self {
                path: path.as_ref().to_path_buf(),
            }
        }

        /// Buka ulang input context dari path. Dipanggil di setiap operasi
        /// (bukan disimpan sebagai state) — pola yang sama seperti
        /// `ImageDecoder`/`VectorDecoder`, supaya `FfmpegVideoDecoder` tetap
        /// ringan dan tidak memegang file handle/decoder state antar panggilan.
        fn open(&self) -> Result<ffmpeg::format::context::Input, MediaError> {
            ffmpeg::format::input(&self.path)
                .map_err(|e| MediaError::DecodeFailed(format!("Gagal membuka file video: {e}")))
        }
    }

    impl FrameDecoder for FfmpegVideoDecoder {
        fn metadata(&self) -> Result<MediaMetadata, MediaError> {
            if !self.path.exists() {
                return Err(MediaError::NotFound(self.path.display().to_string()));
            }
            ensure_ffmpeg_initialized()?;

            let input = self.open()?;
            let stream = input
                .streams()
                .best(MediaType::Video)
                .ok_or_else(|| MediaError::UnsupportedFormat("Tidak ada video stream".to_string()))?;

            let decoder_ctx = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
                .map_err(|e| MediaError::MetadataReadFailed(format!("Parameter codec tidak valid: {e}")))?;
            let video_decoder = decoder_ctx
                .decoder()
                .video()
                .map_err(|e| MediaError::MetadataReadFailed(format!("Codec video tidak didukung: {e}")))?;

            let dimensions = Dimensions {
                width: video_decoder.width(),
                height: video_decoder.height(),
            };

            // Durasi stream dalam satuan time_base milik stream itu sendiri
            // (bukan microseconds langsung) — harus dikonversi.
            let duration = if stream.duration() > 0 {
                Some(timebase_to_us(stream.duration(), stream.time_base()))
            } else if input.duration() > 0 {
                // Fallback: beberapa container tidak mengisi durasi per-stream,
                // tapi mengisi durasi di level format context (dalam
                // AV_TIME_BASE, bukan time_base stream).
                Some(timebase_to_us(input.duration(), ffmpeg::Rational(1, ffmpeg::ffi::AV_TIME_BASE)))
            } else {
                None
            };

            // Frame rate: pakai average_frame_rate stream (lebih akurat untuk
            // variable frame rate dibanding r_frame_rate).
            let frame_rate = {
                let fr = stream.avg_frame_rate();
                if fr.numerator() > 0 && fr.denominator() > 0 {
                    Some(fr.numerator() as f64 / fr.denominator() as f64)
                } else {
                    None
                }
            };

            Ok(MediaMetadata {
                kind: MediaKind::Video,
                dimensions,
                duration,
                frame_rate,
            })
        }

        fn decode_at(&mut self, position: TimeUs) -> Result<Frame, MediaError> {
            if !self.path.exists() {
                return Err(MediaError::NotFound(self.path.display().to_string()));
            }
            ensure_ffmpeg_initialized()?;

            let mut input = self.open()?;
            let stream_index = input
                .streams()
                .best(MediaType::Video)
                .ok_or_else(|| MediaError::UnsupportedFormat("Tidak ada video stream".to_string()))?
                .index();
            let time_base = input.stream(stream_index).unwrap().time_base();

            let decoder_ctx = {
                let stream = input.stream(stream_index).unwrap();
                ffmpeg::codec::context::Context::from_parameters(stream.parameters())
                    .map_err(|e| MediaError::DecodeFailed(format!("Parameter codec tidak valid: {e}")))?
            };
            let mut video_decoder = decoder_ctx
                .decoder()
                .video()
                .map_err(|e| MediaError::DecodeFailed(format!("Codec video tidak didukung: {e}")))?;

            // Seek ke posisi target (dikonversi dari microseconds ke time_base
            // stream). Seek FFmpeg hanya presisi sampai keyframe terdekat
            // SEBELUM target, jadi kita masih perlu decode maju sampai
            // menemukan frame dengan PTS >= target.
            let target_ts = us_to_timebase(position, time_base);
            // Abaikan error seek: kalau gagal (mis. posisi 0 di awal file),
            // tetap lanjut decode dari posisi baca saat ini.
            let _ = input.seek(target_ts, ..target_ts);

            let mut scaler: Option<ScalingContext> = None;
            let mut result: Option<Frame> = None;

            'demux: for (stream, packet) in input.packets() {
                if stream.index() != stream_index {
                    continue;
                }
                video_decoder
                    .send_packet(&packet)
                    .map_err(|e| MediaError::DecodeFailed(format!("Gagal kirim packet ke decoder: {e}")))?;

                let mut decoded = ffmpeg::frame::Video::empty();
                while video_decoder.receive_frame(&mut decoded).is_ok() {
                    let pts = decoded.pts().unwrap_or(0);
                    if pts < target_ts {
                        // Frame ini masih sebelum target (wajar, karena seek
                        // mendarat di keyframe sebelumnya) — lewati, cari yang
                        // lebih dekat ke target.
                        continue;
                    }

                    if scaler.is_none() {
                        scaler = Some(
                            ScalingContext::get(
                                decoded.format(),
                                decoded.width(),
                                decoded.height(),
                                Pixel::RGBA,
                                decoded.width(),
                                decoded.height(),
                                ScalingFlags::BILINEAR,
                            )
                            .map_err(|e| MediaError::DecodeFailed(format!("Gagal setup scaler: {e}")))?,
                        );
                    }

                    let mut rgba_frame = ffmpeg::frame::Video::empty();
                    scaler
                        .as_mut()
                        .unwrap()
                        .run(&decoded, &mut rgba_frame)
                        .map_err(|e| MediaError::DecodeFailed(format!("Gagal convert ke RGBA: {e}")))?;

                    // AV_PIX_FMT_RGBA dari FFmpeg adalah straight alpha (RGB
                    // tidak dikalikan alpha) — konsisten dengan kontrak
                    // `Frame.rgba` di seluruh engine, jadi tidak perlu
                    // konversi tambahan seperti pada `vector.rs`.
                    //
                    // `rgba_frame.data(0)` mengikuti stride (`stride(0)`),
                    // yang bisa lebih lebar dari `width * 4` karena padding
                    // alignment FFmpeg — harus disalin baris per baris, bukan
                    // langsung `to_vec()` mentah-mentah.
                    let width = decoded.width();
                    let height = decoded.height();
                    let stride = rgba_frame.stride(0);
                    let src = rgba_frame.data(0);
                    let row_bytes = width as usize * 4;
                    let mut rgba = Vec::with_capacity(row_bytes * height as usize);
                    for row in 0..height as usize {
                        let start = row * stride;
                        rgba.extend_from_slice(&src[start..start + row_bytes]);
                    }

                    result = Some(Frame {
                        dimensions: Dimensions { width, height },
                        rgba,
                    });
                    break 'demux;
                }
            }

            // PENTING: kalau belum ketemu setelah packet demuxer habis, masih
            // ada kemungkinan beberapa frame terakhir tertahan di buffer
            // internal decoder (lookahead/reordering, umum terjadi pada
            // encoder seperti libx264) -- tanpa sinyal EOF eksplisit,
            // frame-frame itu tidak pernah keluar lewat `receive_frame`.
            // Ini terutama kena untuk posisi dekat AKHIR file (semua frame
            // tersisa sudah masuk ke decoder lewat packet, tapi belum
            // "dikeluarkan" semua) -- ditemukan lewat test export native
            // yang me-render sampai mendekati durasi penuh clip (Fase 6).
            if result.is_none() {
                let _ = video_decoder.send_eof();
                let mut decoded = ffmpeg::frame::Video::empty();
                while video_decoder.receive_frame(&mut decoded).is_ok() {
                    let pts = decoded.pts().unwrap_or(0);
                    if pts < target_ts {
                        continue;
                    }

                    if scaler.is_none() {
                        scaler = Some(
                            ScalingContext::get(
                                decoded.format(),
                                decoded.width(),
                                decoded.height(),
                                Pixel::RGBA,
                                decoded.width(),
                                decoded.height(),
                                ScalingFlags::BILINEAR,
                            )
                            .map_err(|e| MediaError::DecodeFailed(format!("Gagal setup scaler: {e}")))?,
                        );
                    }

                    let mut rgba_frame = ffmpeg::frame::Video::empty();
                    scaler
                        .as_mut()
                        .unwrap()
                        .run(&decoded, &mut rgba_frame)
                        .map_err(|e| MediaError::DecodeFailed(format!("Gagal convert ke RGBA: {e}")))?;

                    let width = decoded.width();
                    let height = decoded.height();
                    let stride = rgba_frame.stride(0);
                    let src = rgba_frame.data(0);
                    let row_bytes = width as usize * 4;
                    let mut rgba = Vec::with_capacity(row_bytes * height as usize);
                    for row in 0..height as usize {
                        let start = row * stride;
                        rgba.extend_from_slice(&src[start..start + row_bytes]);
                    }

                    result = Some(Frame {
                        dimensions: Dimensions { width, height },
                        rgba,
                    });
                    break;
                }
            }

            result.ok_or_else(|| {
                MediaError::DecodeFailed(format!("Tidak ada frame ditemukan pada posisi {position}us"))
            })
        }
    }

    /// Konversi microseconds (satuan TimeUs di seluruh engine) ke satuan
    /// time_base milik stream FFmpeg tertentu (biasanya pecahan seperti 1/90000).
    fn us_to_timebase(position_us: TimeUs, time_base: ffmpeg::Rational) -> i64 {
        // position_us * (time_base_denominator / time_base_numerator) / 1_000_000
        // Dihitung lewat f64 untuk menghindari overflow i64 pada durasi panjang;
        // presisi f64 lebih dari cukup untuk durasi video wajar (jam-an).
        let us_per_tb_unit = (time_base.numerator() as f64 / time_base.denominator() as f64) * 1_000_000.0;
        if us_per_tb_unit <= 0.0 {
            return 0;
        }
        (position_us as f64 / us_per_tb_unit).round() as i64
    }

    /// Konversi satuan time_base (dari durasi stream/packet PTS) ke microseconds.
    fn timebase_to_us(value: i64, time_base: ffmpeg::Rational) -> TimeUs {
        let us_per_tb_unit = (time_base.numerator() as f64 / time_base.denominator() as f64) * 1_000_000.0;
        (value as f64 * us_per_tb_unit).round() as TimeUs
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::process::Command;

        #[test]
        fn metadata_fails_for_nonexistent_file() {
            let decoder = FfmpegVideoDecoder::new("/tmp/montela-test-does-not-exist.mp4");
            assert!(matches!(decoder.metadata(), Err(MediaError::NotFound(_))));
        }

        /// Generate video test pendek (warna solid per detik) pakai binary
        /// `ffmpeg` di sistem — bukan lewat crate kita sendiri, supaya test
        /// ini benar-benar independen dari kode yang sedang diuji.
        fn generate_test_video(path: &Path, color: &str, duration_secs: u32) {
            let status = Command::new("ffmpeg")
                .args([
                    "-y",
                    "-f", "lavfi",
                    "-i", &format!("color=c={color}:s=16x16:d={duration_secs}:r=10"),
                    "-pix_fmt", "yuv420p",
                    "-c:v", "libx264",
                    path.to_str().unwrap(),
                ])
                .output()
                .expect("binary ffmpeg harus ada di sistem untuk generate test fixture");
            assert!(status.status.success(), "ffmpeg gagal generate test video: {:?}", String::from_utf8_lossy(&status.stderr));
        }

        #[test]
        fn metadata_reads_dimensions_and_duration_from_real_file() {
            let path = std::env::temp_dir().join("montela_test_ffmpeg_metadata.mp4");
            generate_test_video(&path, "red", 2);

            let decoder = FfmpegVideoDecoder::new(&path);
            let meta = decoder.metadata().expect("metadata harus berhasil dibaca");

            assert_eq!(meta.kind, MediaKind::Video);
            assert_eq!(meta.dimensions, Dimensions { width: 16, height: 16 });
            let duration = meta.duration.expect("video test punya durasi 2 detik, harus terbaca");
            // Toleransi 300ms karena pembulatan container/muxer.
            assert!(
                (1_700_000..=2_300_000).contains(&duration),
                "durasi seharusnya ~2 juta us, got {duration}"
            );
            let frame_rate = meta.frame_rate.expect("frame rate harus terbaca");
            assert!((9.0..=11.0).contains(&frame_rate), "frame rate seharusnya ~10fps, got {frame_rate}");

            let _ = std::fs::remove_file(&path);
        }

        #[test]
        fn decode_at_returns_correct_color_at_different_positions() {
            // Dua video warna solid berbeda, dipakai untuk memastikan
            // decode_at benar-benar membaca frame pada posisi yang diminta
            // (bukan selalu frame pertama atau data acak).
            let red_path = std::env::temp_dir().join("montela_test_ffmpeg_decode_red.mp4");
            let blue_path = std::env::temp_dir().join("montela_test_ffmpeg_decode_blue.mp4");
            generate_test_video(&red_path, "red", 1);
            generate_test_video(&blue_path, "blue", 1);

            let mut red_decoder = FfmpegVideoDecoder::new(&red_path);
            let frame = red_decoder.decode_at(0).expect("decode frame merah harus berhasil");
            assert_eq!(frame.dimensions, Dimensions { width: 16, height: 16 });
            // Cek pixel tengah: harus didominasi merah (toleransi karena
            // encoding YUV420 lossy sedikit menggeser warna solid).
            let mid = (frame.rgba.len() / 2 / 4) * 4;
            assert!(frame.rgba[mid] > 180, "channel merah seharusnya tinggi, got {}", frame.rgba[mid]);
            assert!(frame.rgba[mid + 2] < 80, "channel biru seharusnya rendah, got {}", frame.rgba[mid + 2]);
            assert_eq!(frame.rgba[mid + 3], 255, "video tidak punya alpha channel, harus selalu opaque");

            let mut blue_decoder = FfmpegVideoDecoder::new(&blue_path);
            let frame = blue_decoder.decode_at(0).expect("decode frame biru harus berhasil");
            let mid = (frame.rgba.len() / 2 / 4) * 4;
            assert!(frame.rgba[mid + 2] > 180, "channel biru seharusnya tinggi, got {}", frame.rgba[mid + 2]);
            assert!(frame.rgba[mid] < 80, "channel merah seharusnya rendah, got {}", frame.rgba[mid]);

            let _ = std::fs::remove_file(&red_path);
            let _ = std::fs::remove_file(&blue_path);
        }

        #[test]
        fn decode_at_errors_for_nonexistent_file() {
            let mut decoder = FfmpegVideoDecoder::new("/tmp/montela-test-does-not-exist.mp4");
            assert!(matches!(decoder.decode_at(0), Err(MediaError::NotFound(_))));
        }

        /// Regresi: posisi DEKAT AKHIR file pendek (semua frame dalam satu
        /// GOP karena durasi singkat) sempat gagal dengan
        /// "Tidak ada frame ditemukan" walau posisinya valid (masih di
        /// dalam durasi video) -- root cause: setelah loop packet demuxer
        /// habis, decoder TIDAK pernah di-flush (`send_eof`), jadi 1-2
        /// frame terakhir yang masih tertahan di buffer internal decoder
        /// (lookahead/reordering, umum pada encoder seperti libx264) tidak
        /// pernah ter-`receive_frame`. Ditemukan saat implementasi export
        /// native (Fase 6, `export.rs`) yang pertama kali me-render sampai
        /// mendekati durasi penuh clip secara sistematis.
        #[test]
        fn decode_at_succeeds_near_end_of_short_single_gop_clip() {
            let path = std::env::temp_dir().join("montela_test_decode_at_near_end.mp4");
            generate_test_video(&path, "red", 2); // 2 detik @ 10fps = 20 frame, 1 GOP

            let mut decoder = FfmpegVideoDecoder::new(&path);
            // 1_800_000us & 1_900_000us sebelumnya gagal (frame ke-19 & ke-20
            // tertahan di buffer decoder tanpa flush) -- sekarang harus
            // berhasil karena keduanya masih di dalam durasi video.
            for pos in [1_800_000i64, 1_900_000] {
                let frame = decoder.decode_at(pos);
                assert!(frame.is_ok(), "decode_at({pos}) seharusnya berhasil, got {frame:?}");
            }

            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(feature = "ffmpeg")]
pub use ffmpeg_decoder::FfmpegVideoDecoder;
