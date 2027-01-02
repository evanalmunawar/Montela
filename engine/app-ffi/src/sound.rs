//! Siapkan campuran suara dari proyek (decode di-cache) lalu putar.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use montela_engine_core::audio_mixer::{
    mixdown_with_levels, AudioSourceResolver, Levels, LEVEL_US,
};
use montela_engine_core::media::{AudioData, AudioDecoder, AudioError, AudioMetadata, Dimensions};
use montela_engine_core::timeline::Project;

use crate::output::Playback;

/// Salinan proyek yang dibutuhkan untuk mencampur, supaya kunci utama cepat lepas.
pub struct Snapshot {
    /// Baris video sudah disalin jadi baris suara.
    pub project: Project,
    pub output: Dimensions,
    /// Semua media proyek (untuk render).
    pub media: Vec<(String, PathBuf)>,
    /// Media yang dipakai klip (untuk suara).
    pub sources: Vec<(String, PathBuf)>,
}

struct Cached(Arc<AudioData>);

impl AudioDecoder for Cached {
    fn metadata(&self) -> Result<AudioMetadata, AudioError> {
        Ok(AudioMetadata {
            channels: self.0.channels,
            sample_rate: self.0.sample_rate,
            duration: None,
        })
    }

    fn decode_all(&mut self) -> Result<AudioData, AudioError> {
        Ok(self.0.as_ref().clone())
    }
}

struct Resolver(HashMap<String, Cached>);

impl AudioSourceResolver for Resolver {
    fn resolve_audio(&mut self, source_id: &str) -> Option<&mut dyn AudioDecoder> {
        self.0
            .get_mut(source_id)
            .map(|c| c as &mut dyn AudioDecoder)
    }
}

#[cfg(feature = "ffmpeg")]
fn decode(path: &std::path::Path) -> Option<AudioData> {
    montela_engine_core::media::audio::FfmpegAudioDecoder::new(path)
        .decode_all()
        .ok()
}

#[cfg(not(feature = "ffmpeg"))]
fn decode(_path: &std::path::Path) -> Option<AudioData> {
    None
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
pub struct Sound {
    /// `None` = sumber tanpa suara, tidak perlu dicoba lagi.
    cache: Mutex<HashMap<String, Option<Arc<AudioData>>>>,
    playback: Mutex<Option<Playback>>,
    /// Bacaan meter dari campuran terakhir.
    levels: Mutex<Levels>,
    /// Naik tiap `stop`, supaya pencampuran yang keburu dibatalkan tidak diputar.
    generation: AtomicU64,
}

impl Sound {
    /// Campuran f32 stereo seluruh proyek; `None` kalau tidak ada suara.
    pub fn mix(&self, snapshot: &Snapshot) -> Option<Vec<f32>> {
        let mut cache = lock(&self.cache);
        cache.retain(|id, _| snapshot.sources.iter().any(|(source, _)| source == id));
        let mut resolver = Resolver(HashMap::new());
        for (id, path) in &snapshot.sources {
            let data = cache
                .entry(id.clone())
                .or_insert_with(|| decode(path).map(Arc::new));
            if let Some(data) = data {
                resolver.0.insert(id.clone(), Cached(data.clone()));
            }
        }
        if resolver.0.is_empty() {
            return None;
        }
        let mixed = mixdown_with_levels(
            &snapshot.project,
            snapshot.project.duration(),
            &mut resolver,
        );
        let (audio, levels) = mixed.unzip();
        *lock(&self.levels) = levels.unwrap_or_default();
        audio.map(|m| m.samples)
    }

    /// Puncak suara pada `time_us`: `{"master": 0.5, "rows": {id: 0.3}}`.
    pub fn levels_at(&self, time_us: i64) -> String {
        let levels = lock(&self.levels);
        let at = (time_us.max(0) / LEVEL_US) as usize;
        let value = |peaks: &[f32]| peaks.get(at).copied().unwrap_or(0.0);
        let rows: serde_json::Map<String, serde_json::Value> = levels
            .rows
            .iter()
            // Suara dari baris video memakai id baris videonya.
            .map(|(id, peaks)| {
                let id = id.strip_suffix("-suara").unwrap_or(id);
                (id.to_string(), value(peaks).into())
            })
            .collect();
        serde_json::json!({"master": value(&levels.master), "rows": rows}).to_string()
    }

    /// Catat sebelum mengambil snapshot.
    pub fn ticket(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// `false` = tidak ada suara untuk diputar.
    pub fn play(&self, snapshot: &Snapshot, from_us: i64, ticket: u64) -> Result<bool, String> {
        let Some(samples) = self.mix(snapshot) else {
            return Ok(false);
        };
        let mut playback = lock(&self.playback);
        if ticket != self.ticket() {
            return Ok(false);
        }
        *playback = None;
        *playback = Some(Playback::start(Arc::new(samples), from_us)?);
        Ok(true)
    }

    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        *lock(&self.playback) = None;
    }

    /// Posisi putar, atau -1 kalau sedang diam.
    pub fn position_us(&self) -> i64 {
        lock(&self.playback)
            .as_ref()
            .map_or(-1, Playback::position_us)
    }
}
