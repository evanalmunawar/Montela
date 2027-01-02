//! Mixdown audio NATIVE (desktop/mobile): menggabungkan seluruh clip Audio
//! di sebuah `Project` menjadi satu buffer PCM utuh, siap di-mux bareng
//! video hasil `Compositor` (lihat `compositor.rs`).
//!
//! Mirror `audioMixdown.ts` di web (`OfflineAudioContext` + `GainNode` di
//! sana), TAPI pure Rust tanpa Web Audio API -- dipakai jalur desktop/mobile
//! (Tauri command/`mobile/rust`) yang tidak punya browser APIs sama sekali.
//! Jalur web TETAP memakai `audioMixdown.ts` sendiri (tidak diganti modul
//! ini) karena Web Audio API/`OfflineAudioContext` sudah teroptimasi native
//! oleh browser -- tidak ada alasan menggantinya dengan WASM.
//!
//! BERBEDA dari `Compositor` (`compositor.rs`): compositor merender SATU
//! frame pada SATU posisi waktu (dipanggil berulang kali, satu per frame
//! output). Mixdown audio di sini sebaliknya merender SELURUH durasi project
//! SEKALIGUS dalam satu panggilan (`mixdown`) -- konsisten dengan
//! `AudioDecoder::decode_all` (lihat `media/audio.rs`) yang juga bekerja
//! dengan buffer PCM utuh, bukan posisi per-waktu.

use crate::media::{AudioData, AudioDecoder, AudioError};
use crate::timeline::{Clip, Project, TimeUs};

/// Sample rate & channel count OUTPUT mixdown -- disamakan dengan target
/// `FfmpegAudioDecoder` (lihat `media/audio.rs`) supaya tidak perlu
/// resampling tambahan antara hasil decode tiap clip dan buffer mixdown.
pub const MIXDOWN_SAMPLE_RATE: u32 = 48_000;
pub const MIXDOWN_CHANNELS: u16 = 2;

/// Menyediakan akses ke `AudioDecoder` berdasarkan `source_id` sebuah clip
/// audio -- pola identik `SourceResolver` di `compositor.rs`, trait
/// terpisah karena `AudioDecoder` adalah keluarga trait yang berbeda dari
/// `FrameDecoder` (lihat dokumentasi `media/audio.rs` untuk alasannya).
///
/// Diimplementasikan oleh `SourceRegistry` (lihat `media/registry.rs`),
/// hanya tersedia saat feature `ffmpeg` aktif -- mixdown native ini tidak
/// ada artinya tanpa `FfmpegAudioDecoder`.
pub trait AudioSourceResolver {
    fn resolve_audio(&mut self, source_id: &str) -> Option<&mut dyn AudioDecoder>;
}

/// Error yang mungkin terjadi saat mixdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MixdownError {
    /// Decoder audio untuk source_id sebuah clip tidak ditemukan lewat
    /// `AudioSourceResolver`. BEDA dari compositor: ini TIDAK menggagalkan
    /// seluruh mixdown (lihat `mixdown()`) -- source yang gagal di-resolve
    /// cukup di-skip, supaya satu clip audio rusak/hilang tidak menggagalkan
    /// seluruh export (video tetap bisa jadi, hanya clip itu yang hilang
    /// suaranya). Varian ini disimpan untuk keperluan logging/debugging oleh
    /// pemanggil yang ingin tahu clip mana yang gagal.
    SourceNotResolved {
        source_id: String,
    },
    Decode(AudioError),
}

/// Hasil decode satu source audio, di-cache per `source_id` di dalam satu
/// panggilan `mixdown` -- clip yang berbeda bisa memakai `source_id` yang
/// sama (mis. clip sama di-split jadi dua, source_in berbeda tapi source_id
/// sama), jadi decode seluruh file cukup sekali per source_id, bukan per
/// clip.
struct DecodedSource {
    samples: Vec<f32>, // interleaved, MIXDOWN_CHANNELS channel, MIXDOWN_SAMPLE_RATE
}

/// Mixdown seluruh clip Audio di `project` (dari track berjenis Audio yang
/// `is_audible`, lihat `Track::is_audible`) menjadi satu buffer PCM
/// interleaved f32 berdurasi `duration_us`, pada `MIXDOWN_SAMPLE_RATE`/
/// `MIXDOWN_CHANNELS`.
///
/// Track non-Audio (Video/Text) diabaikan seluruhnya -- hanya
/// `TrackKind::Audio` yang relevan untuk mixdown, sama seperti
/// `audioMixdown.ts` yang hanya mengecek `track.kind === 'Audio'`. Ini
/// TIDAK memproses audio yang mungkin ter-"extract" dari clip Video (track
/// video TIDAK ikut dicek di sini) -- berbeda dari jalur web yang
/// mengekstrak audio dari file video lalu mendaftarkannya SEBAGAI clip
/// Audio tambahan di `audioSources.ts` (lihat `videoFrameRegistration.ts`).
/// Jalur native (desktop/mobile) belum mereplikasi ekstraksi ini -- lihat
/// catatan "utang teknis" di `docs/desktop-architecture.md`.
///
/// Clip yang source-nya gagal di-resolve atau gagal di-decode di-SKIP
/// (bukan meng-gagalkan seluruh mixdown) -- konsisten dengan sikap
/// `audioMixdown.ts` yang diam-diam skip source yang belum/gagal di-decode,
/// supaya satu clip audio rusak tidak menggagalkan seluruh export.
///
/// Mengembalikan `None` kalau tidak ada clip audio sama sekali yang berhasil
/// di-mixdown (tidak ada track Audio audible, atau semua source gagal) --
/// pemanggil (mis. Tauri command export) cukup skip audio track, tetap
/// hasilkan video-only, sama seperti perilaku `mixdownProjectAudio` di web.
pub fn mixdown(
    project: &Project,
    duration_us: TimeUs,
    resolver: &mut dyn AudioSourceResolver,
) -> Option<AudioData> {
    mixdown_with_levels(project, duration_us, resolver).map(|(audio, _)| audio)
}

/// Lebar satu bacaan level meter.
pub const LEVEL_US: TimeUs = 50_000;

/// Puncak suara tiap [`LEVEL_US`], per baris (sesudah fader) dan master.
#[derive(Debug, Clone, Default)]
pub struct Levels {
    pub rows: Vec<(String, Vec<f32>)>,
    pub master: Vec<f32>,
}

fn peaks(samples: &[f32]) -> Vec<f32> {
    let window = time_us_to_sample_index(LEVEL_US) * MIXDOWN_CHANNELS as usize;
    samples
        .chunks(window)
        .map(|c| c.iter().fold(0.0f32, |m, s| m.max(s.abs())))
        .collect()
}

/// [`mixdown`] sekaligus dengan bacaan level untuk meter.
pub fn mixdown_with_levels(
    project: &Project,
    duration_us: TimeUs,
    resolver: &mut dyn AudioSourceResolver,
) -> Option<(AudioData, Levels)> {
    use crate::timeline::TrackKind;
    use std::collections::HashMap;

    let total_samples = duration_us_to_sample_count(duration_us);
    let mut output = vec![0.0f32; total_samples * MIXDOWN_CHANNELS as usize];
    let mut row = output.clone();
    let mut levels = Levels::default();
    let mut decoded_cache: HashMap<String, DecodedSource> = HashMap::new();

    let all_tracks = project.tracks();
    for track in all_tracks {
        if track.kind != TrackKind::Audio || !track.is_audible(all_tracks) {
            continue;
        }

        let mut has_clip = false;
        for clip in track.clips() {
            let Some(decoded) = get_or_decode(&mut decoded_cache, clip, resolver) else {
                continue; // source tidak ditemukan/gagal decode -- skip diam-diam
            };
            mix_clip_into_output(&mut row, clip, decoded, total_samples);
            has_clip = true;
        }
        if !has_clip {
            continue;
        }

        if let Some(mix) = &track.mix {
            mix.apply(&mut row);
        }
        levels.rows.push((track.id.clone(), peaks(&row)));
        for (out, sample) in output.iter_mut().zip(&mut row) {
            *out += std::mem::take(sample);
        }
    }

    if levels.rows.is_empty() {
        return None;
    }
    if let Some(master) = &project.master {
        master.apply(&mut output);
    }
    // Proyek yang tidak memakai mixer dibiarkan persis seperti sebelumnya.
    if project.master.is_some() || all_tracks.iter().any(|t| t.mix.is_some()) {
        crate::audio_fx::limit(&mut output);
    }
    levels.master = peaks(&output);

    Some((
        AudioData {
            channels: MIXDOWN_CHANNELS,
            sample_rate: MIXDOWN_SAMPLE_RATE,
            samples: output,
        },
        levels,
    ))
}

/// Ambil hasil decode source sebuah clip dari cache, atau decode baru kalau
/// belum ada di cache (lazy, sama pola seperti `SourceRegistry::resolve`).
fn get_or_decode<'a>(
    cache: &'a mut std::collections::HashMap<String, DecodedSource>,
    clip: &Clip,
    resolver: &mut dyn AudioSourceResolver,
) -> Option<&'a DecodedSource> {
    if !cache.contains_key(&clip.source_id) {
        let decoder = resolver.resolve_audio(&clip.source_id)?;
        let data = decoder.decode_all().ok()?;
        // Pertahankan hanya hasil yang SUDAH pada target format -- lihat
        // dokumentasi `AudioData` di `media/audio.rs`: `FfmpegAudioDecoder`
        // SELALU resample ke `TARGET_SAMPLE_RATE`/`TARGET_CHANNELS` (sama
        // persis `MIXDOWN_SAMPLE_RATE`/`MIXDOWN_CHANNELS` di sini), jadi
        // tidak perlu resampling tambahan.
        cache.insert(
            clip.source_id.clone(),
            DecodedSource {
                samples: data.samples,
            },
        );
    }
    cache.get(&clip.source_id)
}

/// Campurkan (tambahkan, bukan timpa -- additive mixing) satu clip audio ke
/// `output`, dengan menerapkan kurva `clip.volume` sebagai gain per-sample,
/// pada posisi `clip.start_at` sepanjang `clip.duration`, dimulai dari
/// offset `clip.source_in` di dalam source yang sudah di-decode.
///
/// Kalau `clip.speed` bukan 1.0x, source di-time-stretch dulu ([`stretch`]):
/// temponya berubah, nadanya tetap.
fn mix_clip_into_output(
    output: &mut [f32],
    clip: &Clip,
    source: &DecodedSource,
    total_samples: usize,
) {
    let channels = MIXDOWN_CHANNELS as usize;
    let start_sample = time_us_to_sample_index(clip.start_at);
    let clip_duration_samples = time_us_to_sample_index(clip.duration);
    let source_in_samples = time_us_to_sample_index(clip.source_in);
    let source_total_samples = source.samples.len() / channels;
    let stretched = clip
        .speed
        .keyframes()
        .iter()
        .any(|k| (k.value - 1.0).abs() > 1e-6)
        .then(|| stretch(clip, source, clip_duration_samples));
    let (samples, source_in_samples, source_total_samples) = match &stretched {
        Some(samples) => (samples, 0, clip_duration_samples),
        None => (&source.samples, source_in_samples, source_total_samples),
    };

    for i in 0..clip_duration_samples {
        let out_sample_idx = start_sample + i;
        if out_sample_idx >= total_samples {
            break; // melewati akhir durasi project -- sisa clip dipotong
        }

        let src_sample_idx = source_in_samples + i;
        if src_sample_idx >= source_total_samples {
            break; // source sudah habis (clip trim melebihi panjang file asli)
        }

        // Volume dievaluasi pada waktu RELATIF clip (sejak awal clip, mirror
        // `relative_time` di compositor.rs), bukan waktu absolut project --
        // konsisten dengan `scheduleVolumeGain(..., offsetUs=0)` di
        // `audioMixdown.ts` yang juga selalu mulai dari awal clip (mixdown,
        // bukan scheduler realtime yang bisa mulai di tengah).
        let relative_time_us = sample_index_to_time_us(i as i64);
        let gain = clip.volume.value_at(relative_time_us).unwrap_or(1.0) as f32;

        for ch in 0..channels {
            let out_idx = out_sample_idx * channels + ch;
            let src_idx = src_sample_idx * channels + ch;
            // Additive mixing: beberapa clip audio (di track berbeda, atau
            // bahkan overlap antar track) menjumlahkan amplitudo-nya --
            // sama seperti bagaimana `AudioContext`/speaker fisik mencampur
            // beberapa sumber suara. TIDAK ada clamping ke [-1.0, 1.0] di
            // sini (bisa clipping kalau terlalu banyak sumber keras
            // bertumpuk) -- sama seperti `OfflineAudioContext` web yang juga
            // tidak clamp otomatis; encoder audio hilir (Opus/AAC) yang
            // akan menangani clamping saat konversi ke integer PCM.
            output[out_idx] += samples[src_idx] * gain;
        }
    }
}

/// Panjang jendela time-stretch (~43 ms), setengahnya, dan jarak pencarian.
const WINDOW: usize = 2048;
const HOP: usize = WINDOW / 2;
const SEARCH: i64 = 512;

/// Time-stretch WSOLA: potongan pendek source disambung bertumpuk, dibaca
/// secepat `clip.speed`. Tiap potongan digeser sedikit ke posisi yang paling
/// nyambung dengan potongan sebelumnya, supaya nadanya tetap dan tidak bergetar.
fn stretch(clip: &Clip, source: &DecodedSource, frames: usize) -> Vec<f32> {
    let channels = MIXDOWN_CHANNELS as usize;
    let total = (source.samples.len() / channels) as i64;
    let mono = |i: i64| {
        if i < 0 || i >= total {
            0.0
        } else {
            let at = i as usize * channels;
            source.samples[at..at + channels].iter().sum::<f32>()
        }
    };
    let mut out = vec![0.0f32; frames * channels];
    let mut ideal = time_us_to_sample_index(clip.source_in) as f64;
    let mut previous: Option<i64> = None;

    for out_start in (0..frames).step_by(HOP) {
        let mut start = ideal.round() as i64;
        if let Some(previous) = previous {
            let natural = previous + HOP as i64;
            let score = |candidate: i64| {
                let (mut dot, mut energy) = (0.0f32, 1e-9f32);
                for k in (0..HOP as i64).step_by(4) {
                    let sample = mono(candidate + k);
                    dot += sample * mono(natural + k);
                    energy += sample * sample;
                }
                dot / energy.sqrt()
            };
            let (center, mut best) = (start, score(start));
            for delta in (-SEARCH..=SEARCH).step_by(4) {
                let value = score(center + delta);
                if value > best {
                    best = value;
                    start = center + delta;
                }
            }
        }
        for k in 0..WINDOW.min(frames - out_start) {
            let at = start + k as i64;
            if at >= total {
                break;
            }
            // Potongan pertama tidak di-fade-in: tidak ada yang ditumpuk di awal.
            let weight = if previous.is_none() && k < HOP {
                1.0
            } else {
                0.5 - 0.5 * (std::f32::consts::TAU * k as f32 / WINDOW as f32).cos()
            };
            for ch in 0..channels {
                out[(out_start + k) * channels + ch] +=
                    source.samples[at as usize * channels + ch] * weight;
            }
        }
        previous = Some(start);
        let time = sample_index_to_time_us(out_start as i64);
        ideal += clip.speed.value_at(time).unwrap_or(1.0) * HOP as f64;
    }
    out
}

fn duration_us_to_sample_count(duration_us: TimeUs) -> usize {
    time_us_to_sample_index(duration_us).max(1)
}

fn time_us_to_sample_index(time_us: TimeUs) -> usize {
    ((time_us as f64 / 1_000_000.0) * MIXDOWN_SAMPLE_RATE as f64)
        .round()
        .max(0.0) as usize
}

fn sample_index_to_time_us(sample_index: i64) -> TimeUs {
    ((sample_index as f64 / MIXDOWN_SAMPLE_RATE as f64) * 1_000_000.0).round() as TimeUs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{Track, TrackKind};

    /// Resolver palsu untuk testing: memetakan source_id ke `AudioData`
    /// statis (sine wave sederhana dibuat manual, tanpa FFmpeg).
    struct TestAudioDecoder {
        data: AudioData,
    }

    impl AudioDecoder for TestAudioDecoder {
        fn metadata(&self) -> Result<crate::media::AudioMetadata, AudioError> {
            unimplemented!("tidak dipakai mixdown()")
        }

        fn decode_all(&mut self) -> Result<AudioData, AudioError> {
            Ok(self.data.clone())
        }
    }

    struct TestResolver {
        decoders: std::collections::HashMap<String, TestAudioDecoder>,
    }

    impl AudioSourceResolver for TestResolver {
        fn resolve_audio(&mut self, source_id: &str) -> Option<&mut dyn AudioDecoder> {
            self.decoders
                .get_mut(source_id)
                .map(|d| d as &mut dyn AudioDecoder)
        }
    }

    /// Buat `AudioData` konstan (semua sample sama) berdurasi tertentu --
    /// cukup untuk menguji posisi/gain, tidak perlu sinyal audio realistis.
    fn constant_audio(duration_secs: f64, value: f32) -> AudioData {
        let sample_count = (MIXDOWN_SAMPLE_RATE as f64 * duration_secs) as usize;
        AudioData {
            channels: MIXDOWN_CHANNELS,
            sample_rate: MIXDOWN_SAMPLE_RATE,
            samples: vec![value; sample_count * MIXDOWN_CHANNELS as usize],
        }
    }

    #[test]
    fn mixdown_returns_none_when_no_audio_track() {
        let project = Project::new("Empty");
        let mut resolver = TestResolver {
            decoders: std::collections::HashMap::new(),
        };
        assert!(mixdown(&project, 1_000_000, &mut resolver).is_none());
    }

    #[test]
    fn mixdown_returns_none_when_source_not_resolved() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Audio, "Audio 1");
        track
            .add_clip(Clip::new("c1", "missing", 0, 1_000_000).unwrap())
            .unwrap();
        project.add_track(track);

        let mut resolver = TestResolver {
            decoders: std::collections::HashMap::new(),
        };
        assert!(mixdown(&project, 1_000_000, &mut resolver).is_none());
    }

    #[test]
    fn mixdown_places_clip_samples_at_start_at_offset() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Audio, "Audio 1");
        // Clip mulai di detik ke-1, durasi 1 detik.
        track
            .add_clip(Clip::new("c1", "s1", 1_000_000, 1_000_000).unwrap())
            .unwrap();
        project.add_track(track);

        let mut resolver = TestResolver {
            decoders: std::collections::HashMap::from([(
                "s1".to_string(),
                TestAudioDecoder {
                    data: constant_audio(2.0, 0.5),
                },
            )]),
        };

        let result = mixdown(&project, 2_000_000, &mut resolver).expect("harus menghasilkan audio");
        assert_eq!(result.sample_rate, MIXDOWN_SAMPLE_RATE);
        assert_eq!(result.channels, MIXDOWN_CHANNELS);

        // Sample di detik ke-0 (sebelum clip mulai) harus senyap (0.0).
        assert_eq!(result.samples[0], 0.0);
        // Sample tepat di detik ke-1 (awal clip) harus berisi sinyal (0.5).
        let one_second_idx = MIXDOWN_SAMPLE_RATE as usize * MIXDOWN_CHANNELS as usize;
        assert!((result.samples[one_second_idx] - 0.5).abs() < 0.001);
    }

    #[test]
    fn mixdown_applies_volume_keyframe_as_gain() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Audio, "Audio 1");
        let mut clip = Clip::new("c1", "s1", 0, 1_000_000).unwrap();
        clip.volume = crate::keyframe::AnimatedValue::constant(0.5);
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let mut resolver = TestResolver {
            decoders: std::collections::HashMap::from([(
                "s1".to_string(),
                TestAudioDecoder {
                    data: constant_audio(1.0, 1.0),
                },
            )]),
        };

        let result = mixdown(&project, 1_000_000, &mut resolver).expect("harus menghasilkan audio");
        // Source amplitude 1.0 dengan gain 0.5 -> hasil harus ~0.5.
        assert!(
            (result.samples[0] - 0.5).abs() < 0.001,
            "got {}",
            result.samples[0]
        );
    }

    #[test]
    fn mixdown_applies_row_and_master_faders_and_reports_levels() {
        let fader = |v: f64| {
            Some(crate::audio_fx::Channel {
                gain: Some(crate::keyframe::AnimatedValue::constant(v)),
                ..Default::default()
            })
        };
        let mut project = Project::new("Test");
        for (id, mix) in [("t1", fader(0.5)), ("t2", None)] {
            let mut track = Track::new(id, TrackKind::Audio, id);
            track
                .add_clip(Clip::new(format!("c-{id}"), "s1", 0, 1_000_000).unwrap())
                .unwrap();
            track.mix = mix;
            project.add_track(track);
        }
        project.master = fader(0.5);
        let mut resolver = TestResolver {
            decoders: std::collections::HashMap::from([(
                "s1".to_string(),
                TestAudioDecoder {
                    data: constant_audio(1.0, 0.4),
                },
            )]),
        };

        let (audio, levels) = mixdown_with_levels(&project, 1_000_000, &mut resolver).unwrap();
        assert!((audio.samples[200] - 0.3).abs() < 0.001);
        assert_eq!(levels.rows.len(), 2);
        assert!((levels.rows[0].1[5] - 0.2).abs() < 0.001);
        assert!((levels.rows[1].1[5] - 0.4).abs() < 0.001);
        assert!((levels.master[5] - 0.3).abs() < 0.001);
    }

    #[test]
    fn mixdown_sums_overlapping_clips_from_different_tracks() {
        let mut project = Project::new("Test");

        let mut track1 = Track::new("t1", TrackKind::Audio, "Audio 1");
        track1
            .add_clip(Clip::new("c1", "s1", 0, 1_000_000).unwrap())
            .unwrap();
        project.add_track(track1);

        let mut track2 = Track::new("t2", TrackKind::Audio, "Audio 2");
        track2
            .add_clip(Clip::new("c2", "s2", 0, 1_000_000).unwrap())
            .unwrap();
        project.add_track(track2);

        let mut resolver = TestResolver {
            decoders: std::collections::HashMap::from([
                (
                    "s1".to_string(),
                    TestAudioDecoder {
                        data: constant_audio(1.0, 0.3),
                    },
                ),
                (
                    "s2".to_string(),
                    TestAudioDecoder {
                        data: constant_audio(1.0, 0.2),
                    },
                ),
            ]),
        };

        let result = mixdown(&project, 1_000_000, &mut resolver).expect("harus menghasilkan audio");
        // Additive mixing: 0.3 + 0.2 = 0.5.
        assert!(
            (result.samples[0] - 0.5).abs() < 0.001,
            "got {}",
            result.samples[0]
        );
    }

    #[test]
    fn mixdown_skips_muted_track() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Audio, "Audio 1");
        track.muted = true;
        track
            .add_clip(Clip::new("c1", "s1", 0, 1_000_000).unwrap())
            .unwrap();
        project.add_track(track);

        let mut resolver = TestResolver {
            decoders: std::collections::HashMap::from([(
                "s1".to_string(),
                TestAudioDecoder {
                    data: constant_audio(1.0, 1.0),
                },
            )]),
        };

        assert!(mixdown(&project, 1_000_000, &mut resolver).is_none());
    }

    #[test]
    fn mixdown_only_includes_soloed_track_when_any_track_is_soloed() {
        let mut project = Project::new("Test");

        let mut soloed = Track::new("t1", TrackKind::Audio, "Soloed");
        soloed.solo = true;
        soloed
            .add_clip(Clip::new("c1", "s1", 0, 1_000_000).unwrap())
            .unwrap();
        project.add_track(soloed);

        let mut not_soloed = Track::new("t2", TrackKind::Audio, "Not soloed");
        not_soloed
            .add_clip(Clip::new("c2", "s2", 0, 1_000_000).unwrap())
            .unwrap();
        project.add_track(not_soloed);

        let mut resolver = TestResolver {
            decoders: std::collections::HashMap::from([
                (
                    "s1".to_string(),
                    TestAudioDecoder {
                        data: constant_audio(1.0, 0.3),
                    },
                ),
                (
                    "s2".to_string(),
                    TestAudioDecoder {
                        data: constant_audio(1.0, 0.9),
                    },
                ),
            ]),
        };

        let result = mixdown(&project, 1_000_000, &mut resolver).expect("harus menghasilkan audio");
        // Hanya track yang di-solo (0.3) yang ikut, track lain (0.9) diabaikan.
        assert!(
            (result.samples[0] - 0.3).abs() < 0.001,
            "got {}",
            result.samples[0]
        );
    }

    #[test]
    fn mixdown_ignores_non_audio_tracks() {
        let mut project = Project::new("Test");
        let mut video_track = Track::new("t1", TrackKind::Video, "Video 1");
        // source_id "s1" tetap dipakai -- seandainya mixdown KELIRU
        // memprosesnya, test akan "berhasil" secara salah (false negative),
        // jadi resolver SENGAJA kosong (tidak terdaftar) supaya jika modul
        // ini keliru mencoba resolve clip video, test ini gagal lewat
        // panic/None alih-alih diam-diam lolos.
        video_track
            .add_clip(Clip::new("c1", "s1", 0, 1_000_000).unwrap())
            .unwrap();
        project.add_track(video_track);

        let mut resolver = TestResolver {
            decoders: std::collections::HashMap::new(),
        };
        assert!(mixdown(&project, 1_000_000, &mut resolver).is_none());
    }

    #[test]
    fn stretch_changes_tempo_and_keeps_pitch() {
        let rate = MIXDOWN_SAMPLE_RATE as f32;
        let channels = MIXDOWN_CHANNELS as usize;
        // 1 detik sinus 440 Hz.
        let samples = (0..MIXDOWN_SAMPLE_RATE as usize)
            .flat_map(|i| {
                let v = (std::f32::consts::TAU * 440.0 * i as f32 / rate).sin();
                std::iter::repeat_n(v, channels)
            })
            .collect();
        let source = DecodedSource { samples };
        for speed in [0.5, 2.0] {
            let mut clip = Clip::new("c", "s", 0, 500_000).unwrap();
            clip.speed = crate::keyframe::AnimatedValue::constant(speed);
            let out = stretch(&clip, &source, MIXDOWN_SAMPLE_RATE as usize / 2);
            let left: Vec<f32> = out.iter().step_by(channels).copied().collect();
            let crossings = left
                .windows(2)
                .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
                .count();
            // Tetap ~440 Hz selama 0,5 detik, dan tidak ada lubang suara.
            assert!(
                (200..=240).contains(&crossings),
                "speed {speed}: {crossings}"
            );
            assert!(left.chunks(2000).all(|c| c.iter().any(|v| v.abs() > 0.7)));
        }
    }
}
