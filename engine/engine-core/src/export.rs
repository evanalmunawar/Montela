//! Export project jadi satu file video (MP4, H.264 + AAC) — Fase 6
//! (`docs/roadmap.md`).
//!
//! Berbeda dari jalur web (`web/src/ExportButton.tsx`, encode lewat
//! Mediabunny/WebCodecs browser native): modul ini untuk NATIVE
//! (desktop/mobile), yang tidak punya WebCodecs. Memakai `ffmpeg-next` —
//! crate yang SAMA PERSIS dengan yang sudah dipakai `FfmpegVideoDecoder`/
//! `FfmpegAudioDecoder` (lihat `media/video.rs`/`media/audio.rs`) — jadi
//! tidak menambah dependency baru. Keputusan lengkap & alasan di
//! `docs/decisions.md` (2026-12-14).
//!
//! Alur: render setiap frame lewat `Compositor::render_at` (sama seperti
//! preview), convert RGBA8 -> YUV420P, encode H.264, DAN sekali di awal,
//! mixdown seluruh audio lewat `audio_mixer::mixdown`, convert PCM f32
//! interleaved -> format yang diminta encoder AAC, encode -- lalu MUX
//! keduanya jadi satu file MP4 lewat `format::context::Output`.
//!
//! Ini baru fungsi inti (dipanggil langsung dengan path file tujuan) --
//! BELUM terhubung ke command Tauri atau fungsi mobile/uniffi (2 item
//! roadmap Fase 6 berikutnya), supaya logic ini teruji independen dulu
//! sebelum dipasang ke permukaan API platform manapun.

use crate::audio_mixer::AudioSourceResolver;
use crate::compositor::SourceResolver;
use crate::media::source::Dimensions;
use crate::timeline::Project;

/// Error yang mungkin terjadi selama export.
#[derive(Debug)]
pub enum ExportError {
    /// Gagal membuat/membuka file output atau inisialisasi muxer.
    OutputSetup(String),
    /// Gagal setup encoder video atau audio.
    EncoderSetup(String),
    /// Gagal saat compositing satu frame (lihat `CompositeError`).
    Render(String),
    /// Gagal saat convert format pixel/sample atau proses encode.
    Encode(String),
    /// Gagal menulis header/trailer/packet ke file output.
    Mux(String),
    /// Callback progress mengembalikan `false`.
    Cancelled,
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportError::Cancelled => write!(f, "Ekspor dibatalkan"),
            ExportError::OutputSetup(m) => write!(f, "Gagal setup output: {m}"),
            ExportError::EncoderSetup(m) => write!(f, "Gagal setup encoder: {m}"),
            ExportError::Render(m) => write!(f, "Gagal render frame: {m}"),
            ExportError::Encode(m) => write!(f, "Gagal encode: {m}"),
            ExportError::Mux(m) => write!(f, "Gagal mux: {m}"),
        }
    }
}

impl std::error::Error for ExportError {}

/// Pengaturan output export. `fps` & `output_size` sengaja parameter
/// terpisah (bukan field `Project`) -- `Project` tidak menyimpan resolusi/
/// frame rate, sama seperti jalur web (`ExportButton.tsx` menentukan
/// keduanya sendiri saat export, lihat Fase 2/3.4 di roadmap).
pub struct ExportSettings {
    pub output_size: Dimensions,
    pub fps: u32,
    pub output_path: std::path::PathBuf,
}

/// Callback progress, dipanggil setelah tiap frame video selesai di-encode.
/// Kembalikan `false` untuk membatalkan ekspor.
/// Parameter: (frame_ke, total_frame). Dipakai nanti oleh command
/// Tauri/mobile untuk report progress ke UI (item roadmap Fase 6
/// berikutnya) -- di sini baru lewat sebagai closure sederhana.
pub type ProgressCallback<'a> = dyn FnMut(u64, u64) -> bool + 'a;

#[cfg(feature = "ffmpeg")]
mod ffmpeg_export {
    use super::*;
    use crate::audio_mixer::mixdown;
    use crate::compositor::Compositor;
    use crate::timeline::TimeUs;
    use ffmpeg::codec::{self, encoder};
    use ffmpeg::format::{self, sample::Sample as SampleFormat, sample::Type as SampleType};
    use ffmpeg::software::resampling::context::Context as ResamplingContext;
    use ffmpeg::software::scaling::{
        context::Context as ScalingContext, flag::Flags as ScalingFlags,
    };
    use ffmpeg::util::channel_layout::ChannelLayout;
    use ffmpeg::{format::Pixel, Rational};
    use ffmpeg_next as ffmpeg;

    /// Sama seperti `media/video.rs`/`media/audio.rs`: inisialisasi global
    /// FFmpeg sekali saja, idempotent dipanggil dari modul manapun.
    fn ensure_ffmpeg_initialized() -> Result<(), ExportError> {
        use std::sync::Once;
        static INIT: Once = Once::new();
        static mut INIT_RESULT: bool = false;
        // SAFETY: ditulis hanya sekali di dalam closure `Once::call_once`.
        unsafe {
            INIT.call_once(|| {
                INIT_RESULT = ffmpeg::init().is_ok();
            });
            if INIT_RESULT {
                Ok(())
            } else {
                Err(ExportError::EncoderSetup(
                    "Gagal inisialisasi FFmpeg".to_string(),
                ))
            }
        }
    }

    /// Jumlah frame video total untuk durasi project pada `fps` tertentu.
    /// Pakai `ceil` (bukan floor) supaya frame terakhir yang sebagian tetap
    /// ikut ter-render -- konsisten dengan pola "render sampai durasi penuh
    /// tercover" di `ExportButton.tsx` web.
    fn frame_count(duration_us: TimeUs, fps: u32) -> u64 {
        if duration_us <= 0 || fps == 0 {
            return 0;
        }
        let frame_duration_us = 1_000_000.0 / fps as f64;
        (duration_us as f64 / frame_duration_us).ceil() as u64
    }

    pub fn export(
        project: &Project,
        full_size: Dimensions,
        settings: &ExportSettings,
        resolver: &mut dyn SourceResolver,
        audio_resolver: &mut dyn AudioSourceResolver,
        mut on_progress: Option<&mut ProgressCallback<'_>>,
    ) -> Result<(), ExportError> {
        ensure_ffmpeg_initialized()?;

        let duration_us = project.duration();
        let total_frames = frame_count(duration_us, settings.fps);

        let mut octx = format::output(&settings.output_path)
            .map_err(|e| ExportError::OutputSetup(format!("Gagal buat file output: {e}")))?;
        let global_header = octx.format().flags().contains(format::Flags::GLOBAL_HEADER);

        // --- Setup encoder video (H.264) ---
        let video_codec = encoder::find(codec::Id::H264).ok_or_else(|| {
            ExportError::EncoderSetup("Encoder H.264 (libx264) tidak ditemukan -- FFmpeg build ini mungkin tidak menyertakannya".to_string())
        })?;
        let mut video_ost = octx
            .add_stream(video_codec)
            .map_err(|e| ExportError::EncoderSetup(format!("Gagal tambah video stream: {e}")))?;
        let video_stream_index = video_ost.index();

        let mut video_encoder = codec::context::Context::new_with_codec(video_codec)
            .encoder()
            .video()
            .map_err(|e| ExportError::EncoderSetup(format!("Gagal setup video encoder: {e}")))?;
        video_encoder.set_width(settings.output_size.width);
        video_encoder.set_height(settings.output_size.height);
        video_encoder.set_format(Pixel::YUV420P);
        // time_base video = 1/fps: satu unit time_base persis satu frame,
        // menyederhanakan penentuan PTS (lihat loop render di bawah: PTS
        // frame ke-i cukup `i`, tidak perlu konversi microseconds->time_base).
        let video_time_base = Rational(1, settings.fps as i32);
        video_encoder.set_time_base(video_time_base);
        video_encoder.set_frame_rate(Some(Rational(settings.fps as i32, 1)));
        if global_header {
            video_encoder.set_flags(codec::Flags::GLOBAL_HEADER);
        }
        let mut video_encoder = video_encoder
            .open_as(video_codec)
            .map_err(|e| ExportError::EncoderSetup(format!("Gagal buka video encoder: {e}")))?;
        video_ost.set_parameters(&video_encoder);
        video_ost.set_time_base(video_time_base);

        // --- Setup encoder audio (AAC) ---
        let audio_codec = encoder::find(codec::Id::AAC)
            .ok_or_else(|| ExportError::EncoderSetup("Encoder AAC tidak ditemukan".to_string()))?;
        let mut audio_ost = octx
            .add_stream(audio_codec)
            .map_err(|e| ExportError::EncoderSetup(format!("Gagal tambah audio stream: {e}")))?;
        let audio_stream_index = audio_ost.index();

        const AUDIO_SAMPLE_RATE: u32 = 48_000;
        const AUDIO_CHANNELS: i32 = 2;
        let audio_channel_layout = ChannelLayout::default(AUDIO_CHANNELS);

        let mut audio_encoder_ctx = codec::context::Context::new_with_codec(audio_codec)
            .encoder()
            .audio()
            .map_err(|e| ExportError::EncoderSetup(format!("Gagal setup audio encoder: {e}")))?;
        audio_encoder_ctx.set_rate(AUDIO_SAMPLE_RATE as i32);
        // CATATAN: sengaja TIDAK memanggil `set_channels()` terpisah --
        // method itu di-guard `#[cfg(not(feature = "ffmpeg_7_0"))]` DI
        // DALAM crate ffmpeg-next sendiri (bukan feature proyek ini),
        // yang aktif/tidaknya tergantung versi FFmpeg C library yang
        // terdeteksi oleh ffmpeg-sys-next saat build -- jadi bisa saja
        // berhasil compile di satu environment tapi gagal `no method
        // named set_channels` di environment lain dengan FFmpeg >= 7.0
        // (CI Windows/macOS/Linux pakai FFmpeg lebih baru dari sandbox
        // lokal pengembangan). `set_channel_layout()` saja sudah cukup --
        // channel count otomatis mengikuti channel layout di KEDUA versi.
        audio_encoder_ctx.set_channel_layout(audio_channel_layout);
        // AAC encoder FFmpeg (native) butuh sample format planar float.
        let audio_sample_format = SampleFormat::F32(SampleType::Planar);
        audio_encoder_ctx.set_format(audio_sample_format);
        let audio_time_base = Rational(1, AUDIO_SAMPLE_RATE as i32);
        audio_encoder_ctx.set_time_base(audio_time_base);
        if global_header {
            audio_encoder_ctx.set_flags(codec::Flags::GLOBAL_HEADER);
        }
        let mut audio_encoder = audio_encoder_ctx
            .open_as(audio_codec)
            .map_err(|e| ExportError::EncoderSetup(format!("Gagal buka audio encoder: {e}")))?;
        audio_ost.set_parameters(&audio_encoder);
        audio_ost.set_time_base(audio_time_base);

        octx.write_header()
            .map_err(|e| ExportError::Mux(format!("Gagal tulis header: {e}")))?;

        let video_ost_time_base = octx.stream(video_stream_index).unwrap().time_base();
        let audio_ost_time_base = octx.stream(audio_stream_index).unwrap().time_base();

        // --- Render & encode video, frame demi frame ---
        let compositor = Compositor::scaled(full_size, settings.output_size);
        let frame_duration_us = if settings.fps == 0 {
            0
        } else {
            1_000_000 / settings.fps as TimeUs
        };
        let mut scaler: Option<ScalingContext> = None;

        for frame_index in 0..total_frames {
            let position = frame_index as TimeUs * frame_duration_us;
            let frame = compositor
                .render_at(project, position, resolver)
                .map_err(|e| ExportError::Render(format!("{e:?}")))?;

            if scaler.is_none() {
                scaler = Some(
                    ScalingContext::get(
                        Pixel::RGBA,
                        settings.output_size.width,
                        settings.output_size.height,
                        Pixel::YUV420P,
                        settings.output_size.width,
                        settings.output_size.height,
                        ScalingFlags::BILINEAR,
                    )
                    .map_err(|e| {
                        ExportError::Encode(format!("Gagal setup scaler RGBA->YUV420P: {e}"))
                    })?,
                );
            }

            let mut rgba_frame = ffmpeg::frame::Video::new(
                Pixel::RGBA,
                settings.output_size.width,
                settings.output_size.height,
            );
            // Salin baris per baris sesuai stride tujuan FFmpeg -- pola
            // yang sama (arah sebaliknya) seperti di `media/video.rs`.
            let dst_stride = rgba_frame.stride(0);
            let row_bytes = settings.output_size.width as usize * 4;
            for y in 0..settings.output_size.height as usize {
                let src_start = y * row_bytes;
                let dst_start = y * dst_stride;
                rgba_frame.data_mut(0)[dst_start..dst_start + row_bytes]
                    .copy_from_slice(&frame.rgba[src_start..src_start + row_bytes]);
            }

            let mut yuv_frame = ffmpeg::frame::Video::empty();
            scaler
                .as_mut()
                .unwrap()
                .run(&rgba_frame, &mut yuv_frame)
                .map_err(|e| ExportError::Encode(format!("Gagal convert RGBA->YUV420P: {e}")))?;
            yuv_frame.set_pts(Some(frame_index as i64));

            video_encoder.send_frame(&yuv_frame).map_err(|e| {
                ExportError::Encode(format!("Gagal kirim frame ke video encoder: {e}"))
            })?;
            drain_video_packets(
                &mut video_encoder,
                &mut octx,
                video_stream_index,
                video_time_base,
                video_ost_time_base,
            )?;

            if let Some(cb) = on_progress.as_deref_mut() {
                if !cb(frame_index + 1, total_frames) {
                    return Err(ExportError::Cancelled);
                }
            }
        }

        video_encoder
            .send_eof()
            .map_err(|e| ExportError::Encode(format!("Gagal flush video encoder: {e}")))?;
        drain_video_packets(
            &mut video_encoder,
            &mut octx,
            video_stream_index,
            video_time_base,
            video_ost_time_base,
        )?;

        // --- Mixdown & encode audio (satu kali, seluruh durasi) ---
        let audio_data = mixdown(project, duration_us, audio_resolver);
        if let Some(audio_data) = audio_data {
            encode_audio(
                &audio_data,
                &mut audio_encoder,
                &mut octx,
                audio_stream_index,
                audio_ost_time_base,
                &mut |_, _| true,
            )?;
        }

        audio_encoder
            .send_eof()
            .map_err(|e| ExportError::Encode(format!("Gagal flush audio encoder: {e}")))?;
        drain_audio_packets(
            &mut audio_encoder,
            &mut octx,
            audio_stream_index,
            audio_time_base,
            audio_ost_time_base,
        )?;

        octx.write_trailer()
            .map_err(|e| ExportError::Mux(format!("Gagal tulis trailer: {e}")))?;
        Ok(())
    }

    /// Encode seluruh hasil mixdown (tanpa flush). `on_chunk(selesai, total)`
    /// mengembalikan `false` untuk membatalkan.
    fn encode_audio(
        audio_data: &crate::media::audio::AudioData,
        audio_encoder: &mut encoder::Audio,
        octx: &mut format::context::Output,
        stream_index: usize,
        ost_time_base: Rational,
        on_chunk: &mut dyn FnMut(usize, usize) -> bool,
    ) -> Result<(), ExportError> {
        let time_base = Rational(1, audio_encoder.rate() as i32);
        let frame_size = audio_encoder.frame_size().max(1) as usize;
        let total_samples_per_channel = audio_data.samples.len() / audio_data.channels as usize;

        let src_channel_layout = ChannelLayout::default(audio_data.channels as i32);
        let mut resampler = ResamplingContext::get(
            SampleFormat::F32(SampleType::Packed),
            src_channel_layout,
            audio_data.sample_rate,
            audio_encoder.format(),
            audio_encoder.channel_layout(),
            audio_encoder.rate(),
        )
        .map_err(|e| ExportError::Encode(format!("Gagal setup resampler audio: {e}")))?;

        let mut pts: i64 = 0;
        let mut sample_offset = 0usize;
        while sample_offset < total_samples_per_channel {
            let chunk_samples = frame_size.min(total_samples_per_channel - sample_offset);

            let mut src_frame = ffmpeg::frame::Audio::new(
                SampleFormat::F32(SampleType::Packed),
                chunk_samples,
                src_channel_layout,
            );
            // PENTING (sama gotcha yang didokumentasikan di
            // `media/audio.rs`): channel_layout pada frame yang baru
            // dibuat bisa tidak konsisten/bitmask kosong dengan yang
            // dipakai resampler saat `swr_init` -- set ulang eksplisit
            // sebelum `run()`, atau `swr_convert_frame` gagal dengan
            // "Input changed" walau tidak ada yang benar-benar berubah.
            src_frame.set_channel_layout(src_channel_layout);
            src_frame.set_rate(audio_data.sample_rate);
            let start = sample_offset * audio_data.channels as usize;
            let end = start + chunk_samples * audio_data.channels as usize;
            let chunk: &[f32] = &audio_data.samples[start..end];
            let bytes: &[u8] =
                unsafe { std::slice::from_raw_parts(chunk.as_ptr() as *const u8, chunk.len() * 4) };
            src_frame.data_mut(0)[..bytes.len()].copy_from_slice(bytes);

            let mut dst_frame = ffmpeg::frame::Audio::empty();
            resampler
                .run(&src_frame, &mut dst_frame)
                .map_err(|e| ExportError::Encode(format!("Gagal resample audio: {e}")))?;
            dst_frame.set_pts(Some(pts));
            pts += dst_frame.samples() as i64;

            audio_encoder.send_frame(&dst_frame).map_err(|e| {
                ExportError::Encode(format!("Gagal kirim frame ke audio encoder: {e}"))
            })?;
            drain_audio_packets(audio_encoder, octx, stream_index, time_base, ost_time_base)?;

            sample_offset += chunk_samples;
            if !on_chunk(sample_offset, total_samples_per_channel) {
                return Err(ExportError::Cancelled);
            }
        }
        Ok(())
    }

    /// Mixdown seluruh timeline jadi satu file MP3.
    pub fn export_mp3(
        project: &Project,
        output_path: &std::path::Path,
        bitrate_kbps: u32,
        audio_resolver: &mut dyn AudioSourceResolver,
        mut on_progress: Option<&mut ProgressCallback<'_>>,
    ) -> Result<(), ExportError> {
        ensure_ffmpeg_initialized()?;
        let audio_data = mixdown(project, project.duration(), audio_resolver)
            .ok_or_else(|| ExportError::Render("Timeline tidak punya suara".to_string()))?;

        let mut octx = format::output(&output_path)
            .map_err(|e| ExportError::OutputSetup(format!("Gagal buat file output: {e}")))?;
        let codec = encoder::find(codec::Id::MP3).ok_or_else(|| {
            ExportError::EncoderSetup("Encoder MP3 (LAME) tidak ditemukan".to_string())
        })?;
        let mut ost = octx
            .add_stream(codec)
            .map_err(|e| ExportError::EncoderSetup(format!("Gagal tambah audio stream: {e}")))?;
        let stream_index = ost.index();
        let mut context = codec::context::Context::new_with_codec(codec)
            .encoder()
            .audio()
            .map_err(|e| ExportError::EncoderSetup(format!("Gagal setup audio encoder: {e}")))?;
        context.set_rate(48_000);
        context.set_channel_layout(ChannelLayout::default(2));
        context.set_format(SampleFormat::F32(SampleType::Planar));
        context.set_bit_rate(bitrate_kbps as usize * 1000);
        context.set_time_base(Rational(1, 48_000));
        let mut mp3 = context
            .open_as(codec)
            .map_err(|e| ExportError::EncoderSetup(format!("Gagal buka encoder MP3: {e}")))?;
        ost.set_parameters(&mp3);
        ost.set_time_base(Rational(1, 48_000));

        octx.write_header()
            .map_err(|e| ExportError::Mux(format!("Gagal tulis header: {e}")))?;
        let ost_time_base = octx.stream(stream_index).unwrap().time_base();
        encode_audio(
            &audio_data,
            &mut mp3,
            &mut octx,
            stream_index,
            ost_time_base,
            &mut |done, total| {
                on_progress
                    .as_deref_mut()
                    .map(|cb| cb(done as u64, total as u64))
                    .unwrap_or(true)
            },
        )?;
        mp3.send_eof()
            .map_err(|e| ExportError::Encode(format!("Gagal flush encoder MP3: {e}")))?;
        drain_audio_packets(
            &mut mp3,
            &mut octx,
            stream_index,
            Rational(1, 48_000),
            ost_time_base,
        )?;
        octx.write_trailer()
            .map_err(|e| ExportError::Mux(format!("Gagal tulis trailer: {e}")))?;
        Ok(())
    }

    fn drain_video_packets(
        encoder: &mut encoder::Video,
        octx: &mut format::context::Output,
        stream_index: usize,
        encoder_time_base: Rational,
        ost_time_base: Rational,
    ) -> Result<(), ExportError> {
        let mut packet = ffmpeg::Packet::empty();
        while encoder.receive_packet(&mut packet).is_ok() {
            packet.set_stream(stream_index);
            packet.rescale_ts(encoder_time_base, ost_time_base);
            packet
                .write_interleaved(octx)
                .map_err(|e| ExportError::Mux(format!("Gagal tulis video packet: {e}")))?;
        }
        Ok(())
    }

    fn drain_audio_packets(
        encoder: &mut encoder::Audio,
        octx: &mut format::context::Output,
        stream_index: usize,
        encoder_time_base: Rational,
        ost_time_base: Rational,
    ) -> Result<(), ExportError> {
        let mut packet = ffmpeg::Packet::empty();
        while encoder.receive_packet(&mut packet).is_ok() {
            packet.set_stream(stream_index);
            packet.rescale_ts(encoder_time_base, ost_time_base);
            packet
                .write_interleaved(octx)
                .map_err(|e| ExportError::Mux(format!("Gagal tulis audio packet: {e}")))?;
        }
        Ok(())
    }
}

#[cfg(feature = "ffmpeg")]
pub fn export(
    project: &Project,
    settings: &ExportSettings,
    resolver: &mut dyn SourceResolver,
    audio_resolver: &mut dyn AudioSourceResolver,
    on_progress: Option<&mut ProgressCallback<'_>>,
) -> Result<(), ExportError> {
    ffmpeg_export::export(
        project,
        settings.output_size,
        settings,
        resolver,
        audio_resolver,
        on_progress,
    )
}

#[cfg(feature = "ffmpeg")]
pub use ffmpeg_export::export_mp3;

/// Seperti [`export`], tapi project dikomposisi di `full_size` lalu dirender ke
/// `settings.output_size` (rasio sama).
#[cfg(feature = "ffmpeg")]
pub fn export_from(
    project: &Project,
    full_size: Dimensions,
    settings: &ExportSettings,
    resolver: &mut dyn SourceResolver,
    audio_resolver: &mut dyn AudioSourceResolver,
    on_progress: Option<&mut ProgressCallback<'_>>,
) -> Result<(), ExportError> {
    ffmpeg_export::export(
        project,
        full_size,
        settings,
        resolver,
        audio_resolver,
        on_progress,
    )
}

#[cfg(not(feature = "ffmpeg"))]
pub fn export(
    _project: &Project,
    _settings: &ExportSettings,
    _resolver: &mut dyn SourceResolver,
    _audio_resolver: &mut dyn AudioSourceResolver,
    _on_progress: Option<&mut ProgressCallback<'_>>,
) -> Result<(), ExportError> {
    Err(ExportError::EncoderSetup(
        "Export native butuh feature \"ffmpeg\" (hanya tersedia di desktop/mobile, bukan WASM web)"
            .to_string(),
    ))
}

#[cfg(all(test, feature = "ffmpeg"))]
mod tests {
    use super::*;
    use crate::audio_mixer::AudioSourceResolver;
    use crate::media::registry::SourceRegistry;
    use crate::timeline::{Clip, TimeUs, Track, TrackKind};
    use std::process::Command;

    /// Resolver audio yang tidak pernah mengembalikan apa pun -- dipakai
    /// test yang sengaja hanya export video (tanpa clip audio di project,
    /// sehingga `mixdown()` di dalam `export()` tidak akan benar-benar
    /// memanggil `resolve_audio` -- resolver ini hanya untuk memenuhi
    /// signature fungsi).
    struct EmptyAudioResolver;
    impl AudioSourceResolver for EmptyAudioResolver {
        fn resolve_audio(
            &mut self,
            _source_id: &str,
        ) -> Option<&mut dyn crate::media::audio::AudioDecoder> {
            None
        }
    }

    fn make_clip(id: &str, source_id: &str, start_at: TimeUs, duration: TimeUs) -> Clip {
        Clip::new(id, source_id, start_at, duration).expect("clip harus valid")
    }

    fn generate_test_video(
        path: &std::path::Path,
        color: &str,
        w: u32,
        h: u32,
        duration_secs: u32,
    ) {
        let status = Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={color}:s={w}x{h}:d={duration_secs}:r=10"),
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                path.to_str().unwrap(),
            ])
            .output()
            .expect("binary ffmpeg harus ada di sistem untuk test ini");
        assert!(status.status.success());
    }

    fn generate_test_audio(path: &std::path::Path, duration_secs: u32) {
        let status = Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                &format!("sine=frequency=440:duration={duration_secs}:sample_rate=44100"),
                "-c:a",
                "pcm_s16le",
                path.to_str().unwrap(),
            ])
            .output()
            .expect("binary ffmpeg harus ada di sistem untuk test ini");
        assert!(status.status.success());
    }

    fn probe_duration_secs(path: &std::path::Path) -> f64 {
        let output = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
                path.to_str().unwrap(),
            ])
            .output()
            .expect("ffprobe harus ada di sistem untuk test ini");
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .unwrap_or(0.0)
    }

    fn probe_has_stream(path: &std::path::Path, kind: &str) -> bool {
        let output = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                kind,
                "-show_entries",
                "stream=index",
                "-of",
                "csv=p=0",
                path.to_str().unwrap(),
            ])
            .output()
            .expect("ffprobe harus ada di sistem untuk test ini");
        !String::from_utf8_lossy(&output.stdout).trim().is_empty()
    }

    #[test]
    fn export_video_only_produces_playable_mp4_with_correct_duration() {
        let tmp = std::env::temp_dir();
        let video_path = tmp.join("montela_test_export_video_only_src.mp4");
        generate_test_video(&video_path, "red", 16, 16, 2);

        let mut project = Project::new("test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track.add_clip(make_clip("c1", "s1", 0, 2_000_000)).unwrap();
        project.add_track(track);

        let mut registry = SourceRegistry::new(Dimensions {
            width: 16,
            height: 16,
        });
        registry.register("s1", &video_path);

        let output_path = tmp.join("montela_test_export_video_only_out.mp4");
        let settings = ExportSettings {
            output_size: Dimensions {
                width: 16,
                height: 16,
            },
            fps: 10,
            output_path: output_path.clone(),
        };

        let mut dummy_audio_resolver = EmptyAudioResolver;
        export(
            &project,
            &settings,
            &mut registry,
            &mut dummy_audio_resolver,
            None,
        )
        .expect("export harus berhasil");

        assert!(output_path.exists());
        let duration = probe_duration_secs(&output_path);
        assert!(
            (1.5..=2.5).contains(&duration),
            "durasi output seharusnya ~2 detik, got {duration}"
        );
        assert!(
            probe_has_stream(&output_path, "v"),
            "output harus punya video stream"
        );

        let _ = std::fs::remove_file(&video_path);
        let _ = std::fs::remove_file(&output_path);
    }

    #[test]
    fn export_with_audio_produces_file_with_both_streams() {
        let tmp = std::env::temp_dir();
        let video_path = tmp.join("montela_test_export_av_video_src.mp4");
        let audio_path = tmp.join("montela_test_export_av_audio_src.wav");
        generate_test_video(&video_path, "blue", 16, 16, 2);
        generate_test_audio(&audio_path, 2);

        let mut project = Project::new("test");
        let mut video_track = Track::new("t1", TrackKind::Video, "Video 1");
        video_track
            .add_clip(make_clip("c1", "s_video", 0, 2_000_000))
            .unwrap();
        project.add_track(video_track);
        let mut audio_track = Track::new("t2", TrackKind::Audio, "Audio 1");
        audio_track
            .add_clip(make_clip("c2", "s_audio", 0, 2_000_000))
            .unwrap();
        project.add_track(audio_track);

        let mut registry = SourceRegistry::new(Dimensions {
            width: 16,
            height: 16,
        });
        registry.register("s_video", &video_path);
        registry.register("s_audio", &audio_path);

        let output_path = tmp.join("montela_test_export_av_out.mp4");
        let settings = ExportSettings {
            output_size: Dimensions {
                width: 16,
                height: 16,
            },
            fps: 10,
            output_path: output_path.clone(),
        };

        // SourceRegistry mengimplementasikan KEDUA trait (visual & audio) --
        // lihat `media/registry.rs` -- jadi bisa dipakai sebagai resolver
        // untuk keduanya sekaligus di sini.
        let mut registry2 = SourceRegistry::new(Dimensions {
            width: 16,
            height: 16,
        });
        registry2.register("s_video", &video_path);
        registry2.register("s_audio", &audio_path);

        export(&project, &settings, &mut registry, &mut registry2, None)
            .expect("export harus berhasil");

        assert!(output_path.exists());
        assert!(
            probe_has_stream(&output_path, "v"),
            "output harus punya video stream"
        );
        assert!(
            probe_has_stream(&output_path, "a"),
            "output harus punya audio stream"
        );

        let _ = std::fs::remove_file(&video_path);
        let _ = std::fs::remove_file(&audio_path);
        let _ = std::fs::remove_file(&audio_path);
        let _ = std::fs::remove_file(&output_path);
    }
}
