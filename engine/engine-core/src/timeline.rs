//! Timeline data model: Project, Track, dan Clip.
//!
//! Unit waktu yang dipakai di seluruh model adalah **microseconds** (µs),
//! disimpan sebagai `i64`. Alasan pakai microseconds daripada frame number:
//! frame rate bisa berbeda antar clip (mis. campur 24fps dan 60fps dalam
//! satu project), jadi waktu absolut lebih aman sebagai basis dan bisa
//! dikonversi ke frame kapan saja saat dibutuhkan untuk rendering.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::keyframe::AnimatedValue;
use crate::mask::Mask;

/// Posisi waktu dalam microseconds, dihitung dari awal timeline (0).
pub type TimeUs = i64;

/// ID unik untuk sebuah clip, track, atau source media.
/// Memakai String agar fleksibel (UUID, atau ID buatan sendiri).
pub type Id = String;

/// Jenis konten yang dibawa oleh sebuah track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Video,
    Audio,
    Text,
}

/// Error yang mungkin terjadi saat memanipulasi timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimelineError {
    /// Clip baru akan bertumpuk (overlap) dengan clip lain di track yang sama.
    ClipOverlap { track_id: Id, with_clip_id: Id },
    /// Durasi atau trim range yang diberikan tidak valid (misal durasi <= 0).
    InvalidDuration,
    /// Track dengan ID tersebut tidak ditemukan di project.
    TrackNotFound(Id),
    /// Clip dengan ID tersebut tidak ditemukan di track.
    ClipNotFound(Id),
}

/// Transform visual sebuah clip: opacity, posisi, dan scale, masing-masing
/// bisa dianimasikan lewat keyframe (lihat `keyframe.rs`).
///
/// Posisi waktu yang dipakai untuk mengevaluasi keyframe di sini adalah
/// **waktu relatif terhadap awal clip** (0 = saat clip mulai tampil di
/// timeline), bukan waktu absolut project. Ini supaya kalau sebuah clip
/// digeser ke posisi lain di timeline, animasinya ikut bergeser bersamanya
/// alih-alih tetap terpaku ke waktu absolut lama — perilaku yang sama
/// dipakai software editing video pada umumnya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    /// 0.0 = sepenuhnya transparan, 1.0 = sepenuhnya opaque.
    pub opacity: AnimatedValue<f64>,
    /// Offset posisi horizontal dalam pixel, relatif ke posisi asal (0,0).
    pub position_x: AnimatedValue<f64>,
    /// Offset posisi vertikal dalam pixel, relatif ke posisi asal (0,0).
    pub position_y: AnimatedValue<f64>,
    /// Faktor skala: 1.0 = ukuran asli, 2.0 = dua kali lebih besar, dst.
    pub scale: AnimatedValue<f64>,
}

impl Transform {
    /// Transform netral: opacity 100%, tanpa pergeseran posisi, skala asli.
    /// Dipakai sebagai default untuk clip yang belum di-keyframe sama sekali.
    pub fn identity() -> Self {
        Self {
            opacity: AnimatedValue::constant(1.0),
            position_x: AnimatedValue::constant(0.0),
            position_y: AnimatedValue::constant(0.0),
            scale: AnimatedValue::constant(1.0),
        }
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self::identity()
    }
}

/// Satu potongan media di dalam track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: Id,
    /// ID ke source media (file video/audio) yang direferensikan clip ini.
    pub source_id: Id,
    /// Posisi mulai clip ini di timeline (bukan di source media).
    pub start_at: TimeUs,
    /// Durasi clip ini tampil di timeline.
    pub duration: TimeUs,
    /// Titik mulai pemotongan (trim) dari source media asli.
    pub source_in: TimeUs,
    /// Animasi opacity/posisi/scale clip ini. Default `Transform::identity()`
    /// untuk clip yang belum di-keyframe.
    ///
    /// `#[serde(default)]`: supaya file project lama (disimpan sebelum
    /// field ini ada) tetap bisa dibuka — field yang hilang di JSON akan
    /// diisi `Transform::default()` (= identity) alih-alih gagal deserialize.
    #[serde(default)]
    pub transform: Transform,
    /// Kurva kecepatan playback (speed ramping): multiplier terhadap
    /// kecepatan normal — 1.0 = normal, 2.0 = dua kali lebih cepat,
    /// 0.5 = setengah kecepatan (slow motion), dst.
    ///
    /// Berbeda dari `transform` (yang nilainya dipakai langsung sebagai
    /// posisi/opacity/scale pada satu waktu), `speed` adalah *rate* yang
    /// harus **diintegrasikan** dari awal clip untuk tahu seberapa jauh
    /// posisi di source media sudah berjalan — lihat
    /// `AnimatedValue::integrate` di `keyframe.rs` dan pemakaiannya di
    /// `compositor.rs`.
    ///
    /// `#[serde(default)]` dengan alasan sama seperti `transform`: file
    /// project lama tanpa field ini akan terisi `AnimatedValue::constant(1.0)`.
    #[serde(default = "default_speed")]
    pub speed: AnimatedValue<f64>,
    /// Mask opsional yang menyembunyikan sebagian area clip ini (shape
    /// rect/ellipse atau custom vector path) — lihat `mask.rs`. `None`
    /// berarti clip tampil penuh tanpa masking, yang juga jadi default
    /// untuk clip baru maupun file project lama (`#[serde(default)]`)
    /// yang belum punya field ini.
    #[serde(default)]
    pub mask: Option<Mask>,
}

/// Nilai default untuk field `speed`: kecepatan normal (1.0x) konstan.
/// Dipakai baik sebagai default saat membuat `Clip` baru maupun sebagai
/// fallback `#[serde(default = ...)]` saat deserialize file project lama.
fn default_speed() -> AnimatedValue<f64> {
    AnimatedValue::constant(1.0)
}

impl Clip {
    pub fn new(id: impl Into<Id>, source_id: impl Into<Id>, start_at: TimeUs, duration: TimeUs) -> Result<Self, TimelineError> {
        if duration <= 0 {
            return Err(TimelineError::InvalidDuration);
        }
        Ok(Self {
            id: id.into(),
            source_id: source_id.into(),
            start_at,
            duration,
            source_in: 0,
            transform: Transform::identity(),
            speed: default_speed(),
            mask: None,
        })
    }

    /// Waktu relatif terhadap awal clip ini, dipakai untuk mengevaluasi
    /// keyframe transform. Mengembalikan 0 jika `absolute_time` sebelum
    /// clip ini mulai (di-clamp, tidak negatif).
    pub fn relative_time(&self, absolute_time: TimeUs) -> TimeUs {
        (absolute_time - self.start_at).max(0)
    }

    /// Posisi di source media pada waktu timeline absolut `absolute_time`,
    /// dengan memperhitungkan `source_in` (titik trim) dan `speed` (speed
    /// ramping). Mengintegrasikan kurva speed dari awal clip (waktu
    /// relatif 0) sampai `relative_time(absolute_time)`, supaya percepatan/
    /// perlambatan yang terjadi SEBELUM waktu ini ikut terhitung, bukan
    /// cuma mengalikan speed sesaat dengan waktu yang berlalu.
    pub fn source_position_at(&self, absolute_time: TimeUs) -> TimeUs {
        let relative = self.relative_time(absolute_time);
        let elapsed_in_source = self.speed.integrate(0, relative);
        self.source_in + elapsed_in_source.round() as TimeUs
    }

    /// Posisi akhir clip ini di timeline (eksklusif).
    pub fn end_at(&self) -> TimeUs {
        self.start_at + self.duration
    }

    /// Cek apakah rentang waktu clip ini bertumpuk dengan clip lain.
    fn overlaps(&self, other: &Clip) -> bool {
        self.start_at < other.end_at() && other.start_at < self.end_at()
    }
}

/// Satu jalur (track) dalam timeline, berisi urutan clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: Id,
    pub kind: TrackKind,
    pub name: String,
    clips: Vec<Clip>,
}

impl Track {
    pub fn new(id: impl Into<Id>, kind: TrackKind, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind,
            name: name.into(),
            clips: Vec::new(),
        }
    }

    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    /// Tambahkan clip ke track ini. Gagal jika clip bertumpuk dengan clip lain.
    pub fn add_clip(&mut self, clip: Clip) -> Result<(), TimelineError> {
        if let Some(existing) = self.clips.iter().find(|c| c.overlaps(&clip)) {
            return Err(TimelineError::ClipOverlap {
                track_id: self.id.clone(),
                with_clip_id: existing.id.clone(),
            });
        }
        self.clips.push(clip);
        self.clips.sort_by_key(|c| c.start_at);
        Ok(())
    }

    pub fn remove_clip(&mut self, clip_id: &str) -> Result<(), TimelineError> {
        let len_before = self.clips.len();
        self.clips.retain(|c| c.id != clip_id);
        if self.clips.len() == len_before {
            return Err(TimelineError::ClipNotFound(clip_id.to_string()));
        }
        Ok(())
    }
}

/// Satu project edit: kumpulan track yang membentuk sebuah timeline.
///
/// `track_index` sengaja tidak diserialize (`#[serde(skip)]`) karena ia
/// cuma cache lookup yang diturunkan dari `tracks` — menyimpannya di file
/// hanya menambah ukuran file dan berisiko jadi tidak sinkron kalau file
/// diedit manual. Saat deserialize, `track_index` direkonstruksi ulang
/// lewat `rebuild_index()` (lihat `project.rs`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    tracks: Vec<Track>,
    #[serde(skip)]
    track_index: HashMap<Id, usize>,
}

impl Project {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            tracks: Vec::new(),
            track_index: HashMap::new(),
        }
    }

    /// Bangun ulang `track_index` dari isi `tracks`. Dipanggil otomatis
    /// setelah deserialize (lihat `project.rs`) karena index tidak
    /// ikut tersimpan di file.
    pub(crate) fn rebuild_index(&mut self) {
        self.track_index = self
            .tracks
            .iter()
            .enumerate()
            .map(|(idx, t)| (t.id.clone(), idx))
            .collect();
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn add_track(&mut self, track: Track) {
        self.track_index.insert(track.id.clone(), self.tracks.len());
        self.tracks.push(track);
    }

    pub fn track_mut(&mut self, track_id: &str) -> Result<&mut Track, TimelineError> {
        let idx = self
            .track_index
            .get(track_id)
            .ok_or_else(|| TimelineError::TrackNotFound(track_id.to_string()))?;
        Ok(&mut self.tracks[*idx])
    }

    /// Total durasi project: posisi akhir clip paling jauh di seluruh track.
    pub fn duration(&self) -> TimeUs {
        self.tracks
            .iter()
            .flat_map(|t| t.clips())
            .map(|c| c.end_at())
            .max()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_rejects_zero_or_negative_duration() {
        assert_eq!(Clip::new("c1", "src1", 0, 0), Err(TimelineError::InvalidDuration));
        assert_eq!(Clip::new("c1", "src1", 0, -5), Err(TimelineError::InvalidDuration));
    }

    #[test]
    fn clip_end_at_is_start_plus_duration() {
        let clip = Clip::new("c1", "src1", 1_000, 5_000).unwrap();
        assert_eq!(clip.end_at(), 6_000);
    }

    #[test]
    fn track_accepts_non_overlapping_clips() {
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track.add_clip(Clip::new("c1", "src1", 0, 1_000).unwrap()).unwrap();
        track.add_clip(Clip::new("c2", "src1", 1_000, 1_000).unwrap()).unwrap();
        assert_eq!(track.clips().len(), 2);
    }

    #[test]
    fn track_rejects_overlapping_clips() {
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track.add_clip(Clip::new("c1", "src1", 0, 1_000).unwrap()).unwrap();
        let result = track.add_clip(Clip::new("c2", "src1", 500, 1_000).unwrap());
        assert_eq!(
            result,
            Err(TimelineError::ClipOverlap {
                track_id: "t1".to_string(),
                with_clip_id: "c1".to_string(),
            })
        );
    }

    #[test]
    fn track_remove_clip_works_and_errors_on_missing() {
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track.add_clip(Clip::new("c1", "src1", 0, 1_000).unwrap()).unwrap();
        track.remove_clip("c1").unwrap();
        assert!(track.clips().is_empty());
        assert_eq!(track.remove_clip("c1"), Err(TimelineError::ClipNotFound("c1".to_string())));
    }

    #[test]
    fn project_duration_is_max_clip_end() {
        let mut project = Project::new("Test Project");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track.add_clip(Clip::new("c1", "src1", 0, 1_000).unwrap()).unwrap();
        track.add_clip(Clip::new("c2", "src1", 2_000, 3_000).unwrap()).unwrap();
        project.add_track(track);
        assert_eq!(project.duration(), 5_000);
    }

    #[test]
    fn project_duration_is_zero_for_empty_project() {
        let project = Project::new("Empty");
        assert_eq!(project.duration(), 0);
    }

    #[test]
    fn project_track_mut_errors_on_missing_track() {
        let mut project = Project::new("Test");
        assert_eq!(
            project.track_mut("nonexistent"),
            Err(TimelineError::TrackNotFound("nonexistent".to_string()))
        );
    }
}
