//! Bentuk JSON proyek, sama persis dengan yang ditulis editor Android.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub(crate) const AUDIO: &str = "Audio";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: String,
    pub source_id: String,
    pub start_at: i64,
    pub duration: i64,
    #[serde(default)]
    pub source_in: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Clip {
    pub fn end(&self) -> i64 {
        self.start_at + self.duration
    }

    pub fn overlaps(&self, start: i64, duration: i64) -> bool {
        start < self.end() && self.start_at < start + duration
    }

    /// Kecepatan putar (keyframe pertama `speed`), 1.0 kalau tidak diatur.
    pub fn speed(&self) -> f64 {
        self.extra
            .get("speed")
            .and_then(|s| s["keyframes"][0]["value"].as_f64())
            .unwrap_or(1.0)
    }

    /// Panjang file asli yang terpakai oleh `timeline_us` di timeline.
    pub fn to_source_us(&self, timeline_us: i64) -> i64 {
        (timeline_us as f64 * self.speed()) as i64
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    /// "Video", "Audio", atau "Text".
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub clips: Vec<Clip>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Track {
    pub fn is_audio(&self) -> bool {
        self.kind == AUDIO
    }

    /// Baris bentuk dan null/kamera punya jenis sendiri di UI walau di engine
    /// tergolong Video.
    pub(crate) fn row_kind(&self) -> &str {
        if !self.clips.is_empty() && self.clips.iter().all(|c| c.extra.contains_key("rig")) {
            "Rig"
        } else if !self.clips.is_empty() && self.clips.iter().all(|c| c.extra.contains_key("shape"))
        {
            "Shape"
        } else {
            &self.kind
        }
    }

    pub(crate) fn is_free(&self, start: i64, duration: i64) -> bool {
        !self.clips.iter().any(|c| c.overlaps(start, duration))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub markers: Vec<i64>,
    /// Urutan baris = urutan gambar: yang terakhir paling depan.
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Document {
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("Document selalu bisa jadi JSON")
    }

    pub fn duration(&self) -> i64 {
        self.tracks
            .iter()
            .flat_map(|t| &t.clips)
            .map(Clip::end)
            .max()
            .unwrap_or(0)
    }

    pub fn clip(&self, id: &str) -> Option<&Clip> {
        self.tracks
            .iter()
            .flat_map(|t| &t.clips)
            .find(|c| c.id == id)
    }

    pub(crate) fn locate(&self, id: &str) -> Option<(usize, usize)> {
        self.tracks
            .iter()
            .enumerate()
            .find_map(|(t, track)| Some((t, track.clips.iter().position(|c| c.id == id)?)))
    }
}
