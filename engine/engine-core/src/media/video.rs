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

    use ffmpeg::media::Type as MediaType;
    use ffmpeg::software::scaling::{
        context::Context as ScalingContext, flag::Flags as ScalingFlags,
    };
    use ffmpeg::util::format::pixel::Pixel;
    use ffmpeg_next as ffmpeg;

    use crate::media::source::{
        Dimensions, Frame, FrameDecoder, MediaError, MediaKind, MediaMetadata,
    };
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
                Err(MediaError::DecodeFailed(
                    "Gagal inisialisasi FFmpeg".to_string(),
                ))
            }
        }
    }

    pub struct FfmpegVideoDecoder {
        path: PathBuf,
        /// File & decoder dibiarkan terbuka antar frame supaya playback
        /// berurutan tidak perlu buka + seek ulang.
        session: Option<Session>,
    }

    /// Lompat lebih jauh dari ini ke depan = seek, bukan decode satu-satu.
    const MAX_FORWARD_US: TimeUs = 1_000_000;

    struct Session {
        input: ffmpeg::format::context::Input,
        decoder: ffmpeg::decoder::Video,
        stream_index: usize,
        time_base: ffmpeg::Rational,
        /// Frame terakhir dari decoder dan PTS-nya.
        current: ffmpeg::frame::Video,
        current_pts: Option<i64>,
        previous_pts: Option<i64>,
        eof_sent: bool,
        /// Konverter ke RGBA, dipakai ulang selama format & ukuran sama.
        scaler: Option<(Pixel, Dimensions, Dimensions, ScalingContext)>,
    }

    // SAFETY: pointer FFmpeg di sini hanya dimiliki satu decoder dan hanya
    // diakses lewat `&mut self`, jadi aman dipindah antar thread.
    unsafe impl Send for Session {}

    /// Putaran searah jarum jam (0..=3 kali 90 derajat) dari display matrix,
    /// mis. video HP yang direkam tegak tapi disimpan mendatar.
    fn clockwise_rotation(frame: &ffmpeg::frame::Video) -> u8 {
        let Some(side) = frame.side_data(ffmpeg::util::frame::side_data::Type::DisplayMatrix)
        else {
            return 0;
        };
        let data = side.data();
        if data.len() < 36 {
            return 0;
        }
        let value =
            |i: usize| i32::from_ne_bytes(data[i * 4..i * 4 + 4].try_into().unwrap()) as f64;
        let degrees = value(1).atan2(value(0)).to_degrees();
        (degrees / 90.0).round().rem_euclid(4.0) as u8
    }

    fn rotate(frame: Frame, quarters: u8) -> Frame {
        if quarters == 0 {
            return frame;
        }
        let (w, h) = (
            frame.dimensions.width as usize,
            frame.dimensions.height as usize,
        );
        let (out_w, out_h) = if quarters == 2 { (w, h) } else { (h, w) };
        let mut rgba = vec![0u8; frame.rgba.len()];
        for y in 0..h {
            for x in 0..w {
                let (nx, ny) = match quarters {
                    1 => (h - 1 - y, x),
                    2 => (w - 1 - x, h - 1 - y),
                    _ => (y, w - 1 - x),
                };
                let from = (y * w + x) * 4;
                let to = (ny * out_w + nx) * 4;
                rgba[to..to + 4].copy_from_slice(&frame.rgba[from..from + 4]);
            }
        }
        Frame {
            dimensions: Dimensions {
                width: out_w as u32,
                height: out_h as u32,
            },
            rgba,
        }
    }

    impl Session {
        /// Decode frame berikutnya ke `current`. `false` = stream habis.
        fn advance(&mut self) -> Result<bool, MediaError> {
            let mut frame = ffmpeg::frame::Video::empty();
            loop {
                if self.decoder.receive_frame(&mut frame).is_ok() {
                    self.previous_pts = self.current_pts;
                    self.current_pts = Some(frame.pts().unwrap_or(0));
                    self.current = frame;
                    return Ok(true);
                }
                if self.eof_sent {
                    return Ok(false);
                }
                let index = self.stream_index;
                let packet = self
                    .input
                    .packets()
                    .find(|(s, _)| s.index() == index)
                    .map(|(_, p)| p);
                match packet {
                    Some(packet) => self.decoder.send_packet(&packet).map_err(|e| {
                        MediaError::DecodeFailed(format!("Gagal kirim packet ke decoder: {e}"))
                    })?,
                    None => {
                        // Flush: keluarkan frame yang masih tertahan di decoder.
                        let _ = self.decoder.send_eof();
                        self.eof_sent = true;
                    }
                }
            }
        }

        fn seek(&mut self, target_ts: i64) {
            // Gagal seek (mis. posisi 0) tidak fatal: lanjut dari posisi baca.
            let _ = self.input.seek(target_ts, ..target_ts);
            self.decoder.flush();
            self.current_pts = None;
            self.previous_pts = None;
            self.eof_sent = false;
        }
    }

    impl Session {
        /// Konversi frame terakhir ke RGBA, sekaligus dikecilkan `factor`.
        fn current_rgba(&mut self, factor: f64) -> Result<Frame, MediaError> {
            let decoded = &self.current;
            let format = decoded.format();
            let source = Dimensions {
                width: decoded.width(),
                height: decoded.height(),
            };
            let shrink = |v: u32| ((v as f64 * factor).round() as u32).max(1);
            let (width, height) = (shrink(source.width), shrink(source.height));
            let target = Dimensions { width, height };

            let reusable = matches!(&self.scaler, Some((f, s, t, _)) if *f == format && *s == source && *t == target);
            if !reusable {
                let context = ScalingContext::get(
                    format,
                    source.width,
                    source.height,
                    Pixel::RGBA,
                    width,
                    height,
                    ScalingFlags::BILINEAR,
                )
                .map_err(|e| MediaError::DecodeFailed(format!("Gagal setup scaler: {e}")))?;
                self.scaler = Some((format, source, target, context));
            }
            let scaler = &mut self.scaler.as_mut().unwrap().3;
            let mut rgba_frame = ffmpeg::frame::Video::empty();
            scaler
                .run(decoded, &mut rgba_frame)
                .map_err(|e| MediaError::DecodeFailed(format!("Gagal convert ke RGBA: {e}")))?;

            // Stride bisa lebih lebar dari `width * 4`: salin baris per baris.
            let stride = rgba_frame.stride(0);
            let src = rgba_frame.data(0);
            let row_bytes = width as usize * 4;
            let mut rgba = Vec::with_capacity(row_bytes * height as usize);
            for row in 0..height as usize {
                let start = row * stride;
                rgba.extend_from_slice(&src[start..start + row_bytes]);
            }
            Ok(rotate(
                Frame {
                    dimensions: target,
                    rgba,
                },
                clockwise_rotation(decoded),
            ))
        }
    }

    impl FfmpegVideoDecoder {
        pub fn new(path: impl AsRef<Path>) -> Self {
            Self {
                path: path.as_ref().to_path_buf(),
                session: None,
            }
        }

        fn open_session(&self) -> Result<Session, MediaError> {
            let input = self.open()?;
            let stream = input.streams().best(MediaType::Video).ok_or_else(|| {
                MediaError::UnsupportedFormat("Tidak ada video stream".to_string())
            })?;
            let stream_index = stream.index();
            let time_base = stream.time_base();
            let mut context = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
                .map_err(|e| {
                    MediaError::DecodeFailed(format!("Parameter codec tidak valid: {e}"))
                })?;
            // Decode multi-core.
            context.set_threading(ffmpeg::codec::threading::Config::kind(
                ffmpeg::codec::threading::Type::Frame,
            ));
            let decoder = context.decoder().video().map_err(|e| {
                MediaError::DecodeFailed(format!("Codec video tidak didukung: {e}"))
            })?;
            Ok(Session {
                input,
                decoder,
                stream_index,
                time_base,
                current: ffmpeg::frame::Video::empty(),
                current_pts: None,
                previous_pts: None,
                eof_sent: false,
                scaler: None,
            })
        }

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
            let stream = input.streams().best(MediaType::Video).ok_or_else(|| {
                MediaError::UnsupportedFormat("Tidak ada video stream".to_string())
            })?;

            let decoder_ctx = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
                .map_err(|e| {
                    MediaError::MetadataReadFailed(format!("Parameter codec tidak valid: {e}"))
                })?;
            let video_decoder = decoder_ctx.decoder().video().map_err(|e| {
                MediaError::MetadataReadFailed(format!("Codec video tidak didukung: {e}"))
            })?;

            // Ukuran tampil (sudah diputar) diambil dari frame pertama: info
            // rotasi paling konsisten terbaca di frame hasil decode.
            let dimensions = match FfmpegVideoDecoder::new(&self.path).decode_at(0) {
                Ok(frame) => frame.dimensions,
                Err(_) => Dimensions {
                    width: video_decoder.width(),
                    height: video_decoder.height(),
                },
            };

            // Durasi stream dalam satuan time_base milik stream itu sendiri
            // (bukan microseconds langsung) — harus dikonversi.
            let duration = if stream.duration() > 0 {
                Some(timebase_to_us(stream.duration(), stream.time_base()))
            } else if input.duration() > 0 {
                // Fallback: beberapa container tidak mengisi durasi per-stream,
                // tapi mengisi durasi di level format context (dalam
                // AV_TIME_BASE, bukan time_base stream).
                Some(timebase_to_us(
                    input.duration(),
                    ffmpeg::Rational(1, ffmpeg::ffi::AV_TIME_BASE),
                ))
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
            Ok(self.decode_at_scaled(position, 1.0)?.0)
        }

        fn decode_at_scaled(
            &mut self,
            position: TimeUs,
            factor: f64,
        ) -> Result<(Frame, f64), MediaError> {
            let factor = if factor > 0.0 && factor < 1.0 {
                factor
            } else {
                1.0
            };
            if !self.path.exists() {
                return Err(MediaError::NotFound(self.path.display().to_string()));
            }
            ensure_ffmpeg_initialized()?;

            if self.session.is_none() {
                self.session = Some(self.open_session()?);
            }
            let session = self.session.as_mut().unwrap();

            // Yang diminta: frame pertama dengan PTS >= target.
            let target_ts = us_to_timebase(position, session.time_base);
            let max_forward = us_to_timebase(MAX_FORWARD_US, session.time_base);
            let cached = matches!(
                (session.previous_pts, session.current_pts),
                (Some(previous), Some(current)) if previous < target_ts && current >= target_ts
            );
            if !cached {
                let continue_forward = matches!(
                    session.current_pts,
                    Some(current) if current < target_ts && target_ts - current <= max_forward
                );
                if !continue_forward {
                    session.seek(target_ts);
                }
                loop {
                    if !session.advance()? {
                        // Lewat frame terakhir (durasi container/audio sering
                        // lebih panjang dari video): tahan frame terakhir.
                        if session.current_pts.is_some() {
                            break;
                        }
                        self.session = None;
                        return Err(MediaError::DecodeFailed(format!(
                            "Tidak ada frame ditemukan pada posisi {position}us"
                        )));
                    }
                    if session.current_pts.unwrap_or(0) >= target_ts {
                        break;
                    }
                }
            }
            Ok((session.current_rgba(factor)?, factor))
        }
    }

    /// Konversi microseconds (satuan TimeUs di seluruh engine) ke satuan
    /// time_base milik stream FFmpeg tertentu (biasanya pecahan seperti 1/90000).
    fn us_to_timebase(position_us: TimeUs, time_base: ffmpeg::Rational) -> i64 {
        // position_us * (time_base_denominator / time_base_numerator) / 1_000_000
        // Dihitung lewat f64 untuk menghindari overflow i64 pada durasi panjang;
        // presisi f64 lebih dari cukup untuk durasi video wajar (jam-an).
        let us_per_tb_unit =
            (time_base.numerator() as f64 / time_base.denominator() as f64) * 1_000_000.0;
        if us_per_tb_unit <= 0.0 {
            return 0;
        }
        (position_us as f64 / us_per_tb_unit).round() as i64
    }

    /// Konversi satuan time_base (dari durasi stream/packet PTS) ke microseconds.
    fn timebase_to_us(value: i64, time_base: ffmpeg::Rational) -> TimeUs {
        let us_per_tb_unit =
            (time_base.numerator() as f64 / time_base.denominator() as f64) * 1_000_000.0;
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
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("color=c={color}:s=16x16:d={duration_secs}:r=10"),
                    "-pix_fmt",
                    "yuv420p",
                    "-c:v",
                    "libx264",
                    path.to_str().unwrap(),
                ])
                .output()
                .expect("binary ffmpeg harus ada di sistem untuk generate test fixture");
            assert!(
                status.status.success(),
                "ffmpeg gagal generate test video: {:?}",
                String::from_utf8_lossy(&status.stderr)
            );
        }

        #[test]
        fn metadata_reads_dimensions_and_duration_from_real_file() {
            let path = std::env::temp_dir().join("montela_test_ffmpeg_metadata.mp4");
            generate_test_video(&path, "red", 2);

            let decoder = FfmpegVideoDecoder::new(&path);
            let meta = decoder.metadata().expect("metadata harus berhasil dibaca");

            assert_eq!(meta.kind, MediaKind::Video);
            assert_eq!(
                meta.dimensions,
                Dimensions {
                    width: 16,
                    height: 16
                }
            );
            let duration = meta
                .duration
                .expect("video test punya durasi 2 detik, harus terbaca");
            // Toleransi 300ms karena pembulatan container/muxer.
            assert!(
                (1_700_000..=2_300_000).contains(&duration),
                "durasi seharusnya ~2 juta us, got {duration}"
            );
            let frame_rate = meta.frame_rate.expect("frame rate harus terbaca");
            assert!(
                (9.0..=11.0).contains(&frame_rate),
                "frame rate seharusnya ~10fps, got {frame_rate}"
            );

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
            let frame = red_decoder
                .decode_at(0)
                .expect("decode frame merah harus berhasil");
            assert_eq!(
                frame.dimensions,
                Dimensions {
                    width: 16,
                    height: 16
                }
            );
            // Cek pixel tengah: harus didominasi merah (toleransi karena
            // encoding YUV420 lossy sedikit menggeser warna solid).
            let mid = (frame.rgba.len() / 2 / 4) * 4;
            assert!(
                frame.rgba[mid] > 180,
                "channel merah seharusnya tinggi, got {}",
                frame.rgba[mid]
            );
            assert!(
                frame.rgba[mid + 2] < 80,
                "channel biru seharusnya rendah, got {}",
                frame.rgba[mid + 2]
            );
            assert_eq!(
                frame.rgba[mid + 3],
                255,
                "video tidak punya alpha channel, harus selalu opaque"
            );

            let mut blue_decoder = FfmpegVideoDecoder::new(&blue_path);
            let frame = blue_decoder
                .decode_at(0)
                .expect("decode frame biru harus berhasil");
            let mid = (frame.rgba.len() / 2 / 4) * 4;
            assert!(
                frame.rgba[mid + 2] > 180,
                "channel biru seharusnya tinggi, got {}",
                frame.rgba[mid + 2]
            );
            assert!(
                frame.rgba[mid] < 80,
                "channel merah seharusnya rendah, got {}",
                frame.rgba[mid]
            );

            let _ = std::fs::remove_file(&red_path);
            let _ = std::fs::remove_file(&blue_path);
        }

        #[test]
        fn decode_at_reuses_session_forward_backward_and_repeat() {
            let path = std::env::temp_dir().join("montela_test_decode_session.mp4");
            generate_test_video(&path, "red", 3);

            let mut decoder = FfmpegVideoDecoder::new(&path);
            for pos in [0i64, 0, 100_000, 150_000, 2_500_000, 500_000, 2_900_000, 0] {
                let frame = decoder.decode_at(pos);
                assert!(frame.is_ok(), "decode_at({pos}) gagal: {frame:?}");
            }
            assert!(decoder.decode_at(100_000).is_ok());

            let _ = std::fs::remove_file(&path);
        }

        /// Regresi: export gagal di ujung klip saat audio lebih panjang dari video.
        #[test]
        fn decode_at_scaled_shrinks_frame_and_keeps_color() {
            let path = std::env::temp_dir().join("montela_test_ffmpeg_decode_scaled.mp4");
            generate_test_video(&path, "red", 1);
            let mut decoder = FfmpegVideoDecoder::new(&path);
            let full = decoder.decode_at(0).unwrap();
            let (small, factor) = decoder.decode_at_scaled(0, 0.5).unwrap();
            assert_eq!(factor, 0.5);
            assert_eq!(small.dimensions.width, full.dimensions.width / 2);
            assert_eq!(small.dimensions.height, full.dimensions.height / 2);
            for channel in 0..4 {
                assert!(small.rgba[channel].abs_diff(full.rgba[channel]) <= 3);
            }
            assert_eq!(decoder.decode_at(0).unwrap().dimensions, full.dimensions);
        }

        #[test]
        fn decode_at_applies_rotation_from_display_matrix() {
            let dir = std::env::temp_dir();
            let flat = dir.join("montela_test_rotation_flat.mp4");
            // Kiri merah, kanan biru.
            let ok = Command::new("ffmpeg")
                .args([
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=red:s=32x32:d=1:r=10",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=blue:s=32x32:d=1:r=10",
                ])
                .args([
                    "-filter_complex",
                    "hstack",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:v",
                    "libx264",
                ])
                .arg(&flat)
                .status()
                .unwrap();
            assert!(ok.success());
            // display_rotation = berlawanan jarum jam: -90 berarti tampil diputar searah.
            for (angle, red_on_top) in [("-90", true), ("90", false)] {
                let out = dir.join(format!("montela_test_rotation_{angle}.mp4"));
                let ok = Command::new("ffmpeg")
                    .args(["-y", "-display_rotation", angle, "-i"])
                    .arg(&flat)
                    .args(["-c", "copy"])
                    .arg(&out)
                    .status()
                    .unwrap();
                assert!(ok.success());
                let decoder = FfmpegVideoDecoder::new(&out);
                assert_eq!(
                    decoder.metadata().unwrap().dimensions,
                    Dimensions {
                        width: 32,
                        height: 64
                    }
                );
                let frame = FfmpegVideoDecoder::new(&out).decode_at(0).unwrap();
                let top_is_red = frame.rgba[0] > frame.rgba[2];
                assert_eq!(top_is_red, red_on_top, "sudut {angle}");
            }
        }

        #[test]
        fn decode_at_holds_last_frame_past_end_of_video() {
            let path = std::env::temp_dir().join("montela_test_audio_longer.mp4");
            let status = Command::new("ffmpeg")
                .args([
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=red:s=16x16:d=2:r=10",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=d=3",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:v",
                    "libx264",
                    "-c:a",
                    "aac",
                    path.to_str().unwrap(),
                ])
                .output()
                .expect("binary ffmpeg harus ada di sistem");
            assert!(status.status.success());

            let mut decoder = FfmpegVideoDecoder::new(&path);
            // Berurutan seperti export, lalu lompat langsung ke luar durasi.
            for pos in [1_900_000i64, 2_500_000, 2_900_000, 500_000, 9_000_000] {
                let frame = decoder.decode_at(pos);
                assert!(frame.is_ok(), "decode_at({pos}) gagal: {frame:?}");
                assert!(frame.unwrap().rgba[0] > 180);
            }

            let _ = std::fs::remove_file(&path);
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
                assert!(
                    frame.is_ok(),
                    "decode_at({pos}) seharusnya berhasil, got {frame:?}"
                );
            }

            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(feature = "ffmpeg")]
pub use ffmpeg_decoder::FfmpegVideoDecoder;
