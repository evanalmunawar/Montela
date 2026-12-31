//! Decoder untuk audio (MP3/WAV/AAC/OGG, dst, termasuk audio stream di dalam
//! file video) via FFmpeg.
//!
//! Pola & alasan sama seperti `video.rs`: FFmpeg dipakai karena decode codec
//! audio adalah pekerjaan besar kalau dibangun dari nol, dan implementasi
//! ini ada di balik feature flag `ffmpeg` karena FFmpeg adalah library
//! native (tidak bisa dikompilasi ke WASM). Target web menangani audio
//! lewat Web Audio API (`decodeAudioData`) di sisi JS -- lihat
//! `web/src/audioSources.ts` dan `docs/architecture.md`.
//!
//! BERBEDA dari `FrameDecoder` (video/image/vector): audio tidak punya
//! konsep "satu frame pada satu posisi waktu" yang berguna untuk
//! compositing per-frame -- mixing audio butuh RENTANG sample, bukan satu
//! titik. Jadi modul ini punya trait sendiri (`AudioDecoder`) dan tipe
//! hasil sendiri (`AudioData`, PCM interleaved f32), bukan reuse
//! `FrameDecoder`/`Frame`. Scope MVP: `decode_all` men-decode SELURUH file
//! sekaligus (bukan rentang/posisi tertentu) -- cukup untuk kasus
//! pemakaian saat ini (mixing seluruh clip audio project, mirror pola
//! `audioMixdown.ts` di web yang juga kerja dengan buffer PCM utuh).

use crate::timeline::TimeUs;

/// Metadata audio: channel count & sample rate ASLI dari file (sebelum
/// resampling), plus durasi kalau tersedia.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioMetadata {
    pub channels: u16,
    pub sample_rate: u32,
    pub duration: Option<TimeUs>,
}

/// Error yang mungkin terjadi saat membaca atau decode audio.
///
/// Sengaja TIDAK reuse `MediaError` dari `source.rs` -- varian error di
/// sana (`UnsupportedFormat`, dll) cocok secara nama, tapi menyatukan tipe
/// error lintas "keluarga" decoder (visual vs audio) yang tidak saling
/// berinteraksi hanya menambah coupling tanpa manfaat nyata; masing-masing
/// bisa berkembang independen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioError {
    NotFound(String),
    UnsupportedFormat(String),
    MetadataReadFailed(String),
    DecodeFailed(String),
}

/// Hasil decode audio: PCM interleaved f32 (sample per channel berselang-seling,
/// mis. untuk stereo: [L0, R0, L1, R1, ...]) pada `sample_rate` & `channels`
/// TARGET (hasil resampling), bukan necessarily sama dengan source asli --
/// lihat `TARGET_SAMPLE_RATE`/`TARGET_CHANNELS` di bawah. Diseragamkan
/// supaya hasil decode dari berbagai source (sample rate/channel berbeda-beda)
/// bisa langsung di-mixing tanpa resampling tambahan di pemanggil.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioData {
    pub channels: u16,
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

/// Abstraksi decoder audio: baca metadata, atau decode seluruh isi jadi PCM.
///
/// Diimplementasikan oleh `FfmpegAudioDecoder` (native). Rencana ke depan:
/// web memakai Web Audio API (`decodeAudioData`) di sisi JS, BUKAN
/// implementasi trait ini -- lihat catatan di kepala file.
pub trait AudioDecoder {
    fn metadata(&self) -> Result<AudioMetadata, AudioError>;
    fn decode_all(&mut self) -> Result<AudioData, AudioError>;
}

#[cfg(feature = "ffmpeg")]
mod ffmpeg_decoder {
    use std::path::{Path, PathBuf};

    use ffmpeg::format::sample::{Sample as SampleFormat, Type as SampleType};
    use ffmpeg::media::Type as MediaType;
    use ffmpeg::software::resampling::context::Context as ResamplingContext;
    use ffmpeg::util::channel_layout::ChannelLayout;
    use ffmpeg_next as ffmpeg;

    use super::{AudioData, AudioDecoder, AudioError, AudioMetadata};
    use crate::timeline::TimeUs;

    /// Format output seragam untuk semua hasil decode audio di engine ini:
    /// 48kHz stereo f32 interleaved. Nilai umum untuk mixing/editing audio
    /// (mis. default sample rate banyak DAW & Web Audio API), dan
    /// menyeragamkan seluruh source (apa pun sample rate/channel aslinya)
    /// supaya downstream (mixing multi-track) tidak perlu resampling lagi.
    const TARGET_SAMPLE_RATE: u32 = 48_000;
    const TARGET_CHANNELS: u16 = 2;

    /// Sama seperti `video.rs`: inisialisasi global FFmpeg sekali saja.
    /// Dipisah per modul (bukan dibagi dengan `video.rs`) karena
    /// `ffmpeg::init()` sendiri idempotent/aman dipanggil dari mana saja,
    /// dan menjaga `audio.rs` tidak bergantung pada detail internal
    /// `video.rs`.
    fn ensure_ffmpeg_initialized() -> Result<(), AudioError> {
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
                Err(AudioError::DecodeFailed(
                    "Gagal inisialisasi FFmpeg".to_string(),
                ))
            }
        }
    }

    pub struct FfmpegAudioDecoder {
        path: PathBuf,
    }

    impl FfmpegAudioDecoder {
        pub fn new(path: impl AsRef<Path>) -> Self {
            Self {
                path: path.as_ref().to_path_buf(),
            }
        }

        /// Buka ulang input context dari path tiap operasi -- pola yang
        /// sama seperti `FfmpegVideoDecoder::open`, menjaga decoder tetap
        /// ringan/stateless antar panggilan.
        fn open(&self) -> Result<ffmpeg::format::context::Input, AudioError> {
            ffmpeg::format::input(&self.path)
                .map_err(|e| AudioError::DecodeFailed(format!("Gagal membuka file audio: {e}")))
        }
    }

    impl AudioDecoder for FfmpegAudioDecoder {
        fn metadata(&self) -> Result<AudioMetadata, AudioError> {
            if !self.path.exists() {
                return Err(AudioError::NotFound(self.path.display().to_string()));
            }
            ensure_ffmpeg_initialized()?;

            let input = self.open()?;
            let stream = input.streams().best(MediaType::Audio).ok_or_else(|| {
                AudioError::UnsupportedFormat("Tidak ada audio stream".to_string())
            })?;

            let decoder_ctx = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
                .map_err(|e| {
                    AudioError::MetadataReadFailed(format!("Parameter codec tidak valid: {e}"))
                })?;
            let audio_decoder = decoder_ctx.decoder().audio().map_err(|e| {
                AudioError::MetadataReadFailed(format!("Codec audio tidak didukung: {e}"))
            })?;

            let duration = if stream.duration() > 0 {
                Some(timebase_to_us(stream.duration(), stream.time_base()))
            } else if input.duration() > 0 {
                Some(timebase_to_us(
                    input.duration(),
                    ffmpeg::Rational(1, ffmpeg::ffi::AV_TIME_BASE),
                ))
            } else {
                None
            };

            Ok(AudioMetadata {
                channels: audio_decoder.channels(),
                sample_rate: audio_decoder.rate(),
                duration,
            })
        }

        fn decode_all(&mut self) -> Result<AudioData, AudioError> {
            if !self.path.exists() {
                return Err(AudioError::NotFound(self.path.display().to_string()));
            }
            ensure_ffmpeg_initialized()?;

            let mut input = self.open()?;
            let stream_index = input
                .streams()
                .best(MediaType::Audio)
                .ok_or_else(|| AudioError::UnsupportedFormat("Tidak ada audio stream".to_string()))?
                .index();

            let decoder_ctx = {
                let stream = input.stream(stream_index).unwrap();
                ffmpeg::codec::context::Context::from_parameters(stream.parameters()).map_err(
                    |e| AudioError::DecodeFailed(format!("Parameter codec tidak valid: {e}")),
                )?
            };
            let mut audio_decoder = decoder_ctx.decoder().audio().map_err(|e| {
                AudioError::DecodeFailed(format!("Codec audio tidak didukung: {e}"))
            })?;

            let dst_channel_layout = ChannelLayout::default(TARGET_CHANNELS as i32);

            // Resampler dibuat SEKALI dari properti decoder context (bukan
            // dari frame pertama yang didecode) -- penting karena
            // `decoded.channel_layout()` pada frame individual kadang
            // kosong/tidak konsisten antar frame untuk sebagian codec/
            // container (terutama PCM/WAV sederhana), walau channel count
            // aktualnya tetap sama sepanjang stream. Memakai properti dari
            // decoder context (stabil, diketahui sebelum decode dimulai)
            // menghindari swr_convert_frame menolak frame berikutnya dengan
            // error "Input changed" akibat konfigurasi yang dipakai saat
            // swr_init tidak cocok dengan apa yang dibaca ulang dari frame.
            let src_channel_layout = ChannelLayout::default(audio_decoder.channels() as i32);
            let mut resampler = ResamplingContext::get(
                audio_decoder.format(),
                src_channel_layout,
                audio_decoder.rate(),
                SampleFormat::F32(SampleType::Packed),
                dst_channel_layout,
                TARGET_SAMPLE_RATE,
            )
            .map_err(|e| AudioError::DecodeFailed(format!("Gagal setup resampler: {e}")))?;

            let mut interleaved: Vec<f32> = Vec::new();

            let mut push_resampled_frame =
                |decoded: &mut ffmpeg::frame::Audio| -> Result<(), AudioError> {
                    // PENTING: `swr_convert_frame` (dipanggil lewat `run()` di
                    // bawah) membandingkan channel layout BITMASK aktual pada
                    // frame terhadap config yang dipakai saat resampler dibuat
                    // (`swr_init`), BUKAN cuma channel count. Untuk sebagian
                    // codec/container (terutama PCM/WAV), frame hasil decode
                    // punya channel_layout kosong (0x0) walau channel count-nya
                    // benar -- kalau dibiarkan, itu tidak cocok dengan layout
                    // (non-zero) yang dipakai resampler, dan `run()` gagal
                    // dengan error "Input changed" walau tidak ada yang
                    // benar-benar berubah. Set ulang channel_layout frame di
                    // sini (diturunkan dari channel count yang sama persis
                    // dipakai membuat resampler di atas) sebelum `run()`.
                    decoded.set_channel_layout(src_channel_layout);

                    let mut resampled = ffmpeg::frame::Audio::empty();
                    resampler.run(decoded, &mut resampled).map_err(|e| {
                        AudioError::DecodeFailed(format!("Gagal resample audio: {e}"))
                    })?;

                    // Format Packed (interleaved): satu plane (index 0) berisi
                    // semua channel berselang-seling, bukan per-channel plane
                    // terpisah seperti Planar -- jadi `data(0)` sudah langsung
                    // dalam urutan [L0, R0, L1, R1, ...] yang diinginkan
                    // `AudioData::samples`.
                    let sample_count = resampled.samples() * TARGET_CHANNELS as usize;
                    let raw: &[f32] = unsafe {
                        std::slice::from_raw_parts(
                            resampled.data(0).as_ptr() as *const f32,
                            sample_count,
                        )
                    };
                    interleaved.extend_from_slice(raw);
                    Ok(())
                };

            for (stream, packet) in input.packets() {
                if stream.index() != stream_index {
                    continue;
                }
                if audio_decoder.send_packet(&packet).is_err() {
                    // Packet korup/tidak valid di tengah stream -- lewati,
                    // jangan gagalkan seluruh decode karena satu packet buruk.
                    continue;
                }

                let mut decoded = ffmpeg::frame::Audio::empty();
                while audio_decoder.receive_frame(&mut decoded).is_ok() {
                    push_resampled_frame(&mut decoded)?;
                }
            }

            // Flush: beberapa codec menahan beberapa frame di buffer
            // internal sampai diberi sinyal EOF (send_eof), harus di-drain
            // juga supaya tidak kehilangan sample di akhir file.
            let _ = audio_decoder.send_eof();
            let mut decoded = ffmpeg::frame::Audio::empty();
            while audio_decoder.receive_frame(&mut decoded).is_ok() {
                push_resampled_frame(&mut decoded)?;
            }

            Ok(AudioData {
                channels: TARGET_CHANNELS,
                sample_rate: TARGET_SAMPLE_RATE,
                samples: interleaved,
            })
        }
    }

    /// Konversi satuan time_base (dari durasi stream/packet PTS) ke microseconds.
    /// Duplikat kecil dari fungsi yang sama di `video.rs` -- helper sekecil
    /// ini (beberapa baris aritmatika) tidak sepadan untuk dipindah ke
    /// modul shared hanya demi menghindari 1 duplikasi antara 2 decoder.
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
            let decoder = FfmpegAudioDecoder::new("/tmp/montela-test-audio-does-not-exist.mp3");
            assert!(matches!(decoder.metadata(), Err(AudioError::NotFound(_))));
        }

        #[test]
        fn decode_all_errors_for_nonexistent_file() {
            let mut decoder = FfmpegAudioDecoder::new("/tmp/montela-test-audio-does-not-exist.mp3");
            assert!(matches!(decoder.decode_all(), Err(AudioError::NotFound(_))));
        }

        /// Generate test audio pendek (sine wave pada frekuensi tertentu)
        /// pakai binary `ffmpeg` di sistem -- independen dari kode yang
        /// sedang diuji, sama seperti pola `generate_test_video` di video.rs.
        fn generate_test_audio(path: &Path, freq_hz: u32, duration_secs: u32, sample_rate: u32) {
            let status = Command::new("ffmpeg")
                .args([
                    "-y",
                    "-f", "lavfi",
                    "-i", &format!("sine=frequency={freq_hz}:duration={duration_secs}:sample_rate={sample_rate}"),
                    "-c:a", "pcm_s16le",
                    path.to_str().unwrap(),
                ])
                .output()
                .expect("binary ffmpeg harus ada di sistem untuk generate test fixture");
            assert!(
                status.status.success(),
                "ffmpeg gagal generate test audio: {:?}",
                String::from_utf8_lossy(&status.stderr)
            );
        }

        #[test]
        fn metadata_reads_duration_from_real_file() {
            let path = std::env::temp_dir().join("montela_test_ffmpeg_audio_metadata.wav");
            generate_test_audio(&path, 440, 2, 44_100);

            let decoder = FfmpegAudioDecoder::new(&path);
            let meta = decoder.metadata().expect("metadata harus berhasil dibaca");

            assert!(meta.channels >= 1);
            assert!(meta.sample_rate > 0);
            let duration = meta
                .duration
                .expect("audio test punya durasi 2 detik, harus terbaca");
            assert!(
                (1_700_000..=2_300_000).contains(&duration),
                "durasi seharusnya ~2 juta us, got {duration}"
            );

            let _ = std::fs::remove_file(&path);
        }

        #[test]
        fn decode_all_produces_resampled_pcm_at_target_format() {
            let path = std::env::temp_dir().join("montela_test_ffmpeg_audio_decode.wav");
            // Sample rate asli (44.1kHz) sengaja beda dari target (48kHz)
            // untuk memastikan resampling benar-benar jalan, bukan
            // kebetulan sudah sama.
            generate_test_audio(&path, 440, 1, 44_100);

            let mut decoder = FfmpegAudioDecoder::new(&path);
            let data = decoder.decode_all().expect("decode_all harus berhasil");

            assert_eq!(data.channels, 2);
            assert_eq!(data.sample_rate, 48_000);
            assert!(!data.samples.is_empty(), "harus menghasilkan sample PCM");

            // Durasi ~1 detik pada 48kHz stereo interleaved -> ~96000 sample
            // f32 (2 channel * 48000). Toleransi longgar karena perilaku
            // flush/buffering resampler di tepi.
            let expected = 48_000 * 2;
            let got = data.samples.len();
            assert!(
                (expected as f64 * 0.9..=expected as f64 * 1.1).contains(&(got as f64)),
                "jumlah sample seharusnya ~{expected}, got {got}"
            );

            // Sanity check: audio sine wave bukan silence -- harus ada
            // sample dengan magnitude signifikan. Threshold rendah (0.03)
            // karena filter lavfi `sine` secara default TIDAK menghasilkan
            // amplitude full-scale (±1.0) -- diverifikasi lewat observasi:
            // sample mentah hasil decode PCM 16-bit sebelum resample punya
            // puncak sekitar ±4095 dari rentang ±32767 (~0.125 relatif),
            // yang di sample tertentu sedikit teredam lagi oleh interpolasi
            // resampler. Threshold ini masih cukup ketat untuk menangkap
            // regresi silence (semua nol) tanpa salah gagal pada amplitude
            // rendah yang memang valid untuk sumber test ini.
            let has_signal = data.samples.iter().any(|s| s.abs() > 0.03);
            assert!(
                has_signal,
                "hasil decode tidak boleh silence untuk sine wave input"
            );

            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(feature = "ffmpeg")]
pub use ffmpeg_decoder::FfmpegAudioDecoder;
