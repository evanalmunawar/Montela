//! Aksi editing. Semua waktu dalam microseconds.

use serde_json::{json, Value};
use uuid::Uuid;

use crate::history::History;
use crate::layout::{move_to_row, move_track, place_clip, push_overlaps, replace_and_close, snap_delta};
use crate::model::{Clip, Document, Track};

pub const MIN_CLIP_US: i64 = 100_000;
const MARKER_NEAR_US: i64 = 150_000;

fn new_id(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4())
}

fn animated(points: &[(i64, f64)]) -> Value {
    let keys: Vec<Value> = points.iter().map(|&(at, value)| json!({"at": at, "value": value, "easing": "Linear"})).collect();
    json!({ "keyframes": keys })
}

/// Bangun ulang kurva `volume` engine dari `ui_volume` dan fade.
fn bake_volume(clip: &mut Clip) {
    if !["ui_volume", "ui_fade_in", "ui_fade_out"].iter().any(|k| clip.extra.contains_key(*k)) {
        return;
    }
    let number = |key: &str| clip.extra.get(key).and_then(Value::as_f64);
    let volume = number("ui_volume").unwrap_or(1.0);
    let half = clip.duration / 2;
    let fade_in = (number("ui_fade_in").unwrap_or(0.0) as i64).min(half);
    let fade_out = (number("ui_fade_out").unwrap_or(0.0) as i64).min(half);
    let mut points = vec![(0, if fade_in > 0 { 0.0 } else { volume })];
    if fade_in > 0 {
        points.push((fade_in, volume));
    }
    if fade_out > 0 {
        let start = clip.duration - fade_out;
        if points.last().map(|p| p.0) != Some(start) {
            points.push((start, volume));
        }
        points.push((clip.duration, 0.0));
    }
    clip.extra.insert("volume".into(), animated(&points));
}

/// Ubah waktu tiap penanda gerak (`ui_keys`).
fn map_key_times(clip: &mut Clip, change: impl Fn(i64) -> i64) {
    if let Some(keys) = clip.extra.get_mut("ui_keys").and_then(Value::as_array_mut) {
        for key in keys {
            if let Some(at) = key["at"].as_i64() {
                key["at"] = change(at).into();
            }
        }
    }
}

/// Bagian sebelum `offset`. Transisi dan fade dibiarkan.
fn left_part(clip: &Clip, offset: i64) -> Clip {
    let mut left = clip.clone();
    left.duration = offset;
    left.extra.remove("ui_anim_out");
    bake_volume(&mut left);
    left
}

/// Bagian mulai `offset` dari awal klip.
fn right_part(clip: &Clip, offset: i64) -> Clip {
    let mut right = clip.clone();
    right.start_at += offset;
    right.duration -= offset;
    right.source_in += clip.to_source_us(offset);
    right.extra.remove("ui_anim_in");
    map_key_times(&mut right, |at| at - offset);
    bake_volume(&mut right);
    right
}

/// Buang transisi dan fade di sisi yang terbelah.
fn open_edge(clip: &mut Clip, transition: &str, fade: &str) {
    clip.extra.remove(transition);
    if clip.extra.contains_key(fade) {
        clip.extra.insert(fade.into(), 0.into());
        bake_volume(clip);
    }
}

/// Dokumen yang sedang diedit beserta riwayatnya.
#[derive(Debug, Default)]
pub struct Editor {
    doc: Document,
    history: History,
}

impl Editor {
    pub fn new(doc: Document) -> Self {
        Self { doc, history: History::default() }
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn undo(&mut self) -> bool {
        self.history.step(&mut self.doc.tracks, false)
    }

    pub fn redo(&mut self) -> bool {
        self.history.step(&mut self.doc.tracks, true)
    }

    /// Jalankan perubahan pada baris dan catat ke riwayat. Baris yang jadi
    /// kosong dibuang. `gesture_ms` diisi untuk drag supaya jadi satu langkah.
    fn change<R>(&mut self, gesture_ms: Option<u64>, edit: impl FnOnce(&mut Vec<Track>) -> R) -> R {
        let before = self.doc.tracks.clone();
        let result = edit(&mut self.doc.tracks);
        self.doc.tracks.retain(|t| !t.clips.is_empty());
        self.history.record(before, &self.doc.tracks, gesture_ms);
        result
    }

    /// Taruh media di ujung baris sejenis. Mengembalikan id klip.
    pub fn add_media(&mut self, source_id: &str, duration: i64, audio: bool) -> String {
        let id = new_id("clip");
        let kind = if audio { "Audio" } else { "Video" };
        let clip_id = id.clone();
        let source_id = source_id.to_string();
        self.change(None, |tracks| {
            let found = tracks.iter().position(|t| t.row_kind() == kind);
            let index = found.unwrap_or_else(|| {
                // Baris video baru diletakkan di belakang teks.
                let text = tracks.iter().position(|t| t.kind == "Text");
                let at = text.filter(|_| !audio).unwrap_or(tracks.len());
                let row = Track { id: new_id("track"), kind: kind.into(), name: kind.into(), clips: Vec::new(), extra: Default::default() };
                tracks.insert(at, row);
                at
            });
            let start_at = tracks[index].clips.iter().map(Clip::end).max().unwrap_or(0);
            tracks[index].clips.push(Clip { id: clip_id, source_id, start_at, duration, source_in: 0, extra: Default::default() });
        });
        id
    }

    pub fn delete(&mut self, ids: &[&str]) {
        self.change(None, |tracks| {
            for track in tracks {
                for id in ids {
                    track.clips = replace_and_close(&track.clips, id, Vec::new());
                }
            }
        });
    }

    fn can_cut(clip: &Clip, at: i64) -> bool {
        at > clip.start_at + MIN_CLIP_US && at < clip.end() - MIN_CLIP_US
    }

    fn cut(&mut self, id: &str, at: i64, ripple: bool, parts: impl FnOnce(&Clip, i64) -> Vec<Clip>) -> Option<String> {
        let (t, c) = self.doc.locate(id)?;
        let clip = self.doc.tracks[t].clips[c].clone();
        if !Self::can_cut(&clip, at) {
            return None;
        }
        let result = parts(&clip, at - clip.start_at);
        let selected = result.last()?.id.clone();
        self.change(None, |tracks| {
            if ripple {
                tracks[t].clips = replace_and_close(&tracks[t].clips, &clip.id, result);
            } else {
                tracks[t].clips.splice(c..=c, result);
            }
        });
        Some(selected)
    }

    /// Belah jadi dua di `at`; mengembalikan id bagian kanan.
    pub fn split(&mut self, id: &str, at: i64) -> Option<String> {
        self.cut(id, at, false, |clip, offset| {
            let mut left = left_part(clip, offset);
            open_edge(&mut left, "transition_out", "ui_fade_out");
            let mut right = right_part(clip, offset);
            open_edge(&mut right, "transition_in", "ui_fade_in");
            right.id = new_id("clip");
            vec![left, right]
        })
    }

    /// Buang bagian sebelum `at`; klip yang menempel ikut merapat.
    pub fn cut_left(&mut self, id: &str, at: i64) -> Option<String> {
        self.cut(id, at, true, |clip, offset| {
            let mut right = right_part(clip, offset);
            right.start_at = clip.start_at;
            vec![right]
        })
    }

    /// Buang bagian sesudah `at`; klip yang menempel ikut merapat.
    pub fn cut_right(&mut self, id: &str, at: i64) -> Option<String> {
        self.cut(id, at, true, |clip, offset| vec![left_part(clip, offset)])
    }

    /// Tepi semua klip selain `skip`, penanda, titik 0, dan playhead.
    fn snap_edges(&self, skip: &[&str], playhead: i64) -> Vec<i64> {
        self.doc
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .filter(|c| !skip.contains(&c.id.as_str()))
            .flat_map(|c| [c.start_at, c.end()])
            .chain(self.doc.markers.iter().copied())
            .chain([0, playhead])
            .collect()
    }

    /// Geser satu klip tanpa menimpa. Mengembalikan garis magnet kalau menempel.
    pub fn move_clip(&mut self, id: &str, desired: i64, playhead: i64, snap_us: i64, now_ms: u64) -> Option<i64> {
        let (t, c) = self.doc.locate(id)?;
        let duration = self.doc.tracks[t].clips[c].duration;
        let snap = snap_delta(&[desired, desired + duration], &self.snap_edges(&[id], playhead), snap_us);
        let wanted = desired + snap.map_or(0, |s| s.0);
        let mut others = self.doc.tracks[t].clips.clone();
        others.remove(c);
        let start = place_clip(&others, wanted, duration, 0);
        self.change(Some(now_ms), |tracks| tracks[t].clips[c].start_at = start);
        snap.map(|s| s.1).filter(|&edge| edge == start || edge == start + duration)
    }

    /// Geser beberapa klip bersama; jarak antar klip tetap.
    pub fn move_clips(&mut self, ids: &[&str], anchor: &str, desired: i64, playhead: i64, snap_us: i64, now_ms: u64) -> Option<i64> {
        let moving: Vec<Clip> = ids.iter().filter_map(|id| self.doc.clip(id).cloned()).collect();
        let wanted = desired - self.doc.clip(anchor).filter(|a| ids.contains(&a.id.as_str()))?.start_at;
        let points: Vec<i64> = moving.iter().flat_map(|c| [c.start_at + wanted, c.end() + wanted]).collect();
        let snap = snap_delta(&points, &self.snap_edges(ids, playhead), snap_us);

        // Batas geser: awal timeline dan klip tak terpilih di baris yang sama.
        let mut low = -moving.iter().map(|c| c.start_at).min()?;
        let mut high = i64::MAX;
        for track in &self.doc.tracks {
            let (selected, others): (Vec<&Clip>, Vec<&Clip>) = track.clips.iter().partition(|c| ids.contains(&c.id.as_str()));
            for clip in &selected {
                for other in &others {
                    if other.start_at < clip.start_at {
                        low = low.max(other.end() - clip.start_at);
                    } else {
                        high = high.min(other.start_at - clip.end());
                    }
                }
            }
        }
        let asked = wanted + snap.map_or(0, |s| s.0);
        let delta = asked.clamp(low.min(0), high.max(0));
        self.change(Some(now_ms), |tracks| {
            for clip in tracks.iter_mut().flat_map(|t| &mut t.clips) {
                if ids.contains(&clip.id.as_str()) {
                    clip.start_at += delta;
                }
            }
        });
        snap.map(|s| s.1).filter(|_| delta == asked)
    }

    /// Geser tepi kiri/kanan. `endless` = teks/bentuk/gambar (tanpa batas file).
    #[allow(clippy::too_many_arguments)]
    pub fn trim(&mut self, id: &str, left: bool, desired: i64, endless: bool, playhead: i64, snap_us: i64, now_ms: u64) -> Option<i64> {
        let (t, c) = self.doc.locate(id)?;
        let clip = self.doc.tracks[t].clips[c].clone();
        let snap = snap_delta(&[desired], &self.snap_edges(&[id], playhead), snap_us);
        let wanted = desired + snap.map_or(0, |s| s.0);
        let others = self.doc.tracks[t].clips.iter().filter(|o| o.id != clip.id);
        let mut updated = clip.clone();
        let edge = if left {
            let previous_end = others.filter(|o| o.start_at < clip.start_at).map(Clip::end).max().unwrap_or(0);
            // Video/audio tidak bisa mundur melewati awal file aslinya.
            let min_start = if endless {
                previous_end
            } else {
                previous_end.max(clip.start_at - (clip.source_in as f64 / clip.speed()) as i64)
            };
            let start = wanted.clamp(min_start, min_start.max(clip.end() - MIN_CLIP_US));
            updated.start_at = start;
            updated.duration = clip.end() - start;
            updated.source_in = (clip.source_in + clip.to_source_us(start - clip.start_at)).max(0);
            map_key_times(&mut updated, |at| at - (start - clip.start_at));
            start
        } else {
            let max_end = others.filter(|o| o.start_at > clip.start_at).map(|o| o.start_at).min().unwrap_or(i64::MAX);
            let min_end = clip.start_at + MIN_CLIP_US;
            updated.duration = wanted.clamp(min_end, max_end.max(min_end)) - clip.start_at;
            updated.end()
        };
        bake_volume(&mut updated);
        self.change(Some(now_ms), |tracks| tracks[t].clips[c] = updated);
        snap.map(|s| s.1).filter(|&e| e == edge)
    }

    /// Ubah kecepatan; panjang klip di timeline ikut berubah.
    pub fn set_speed(&mut self, id: &str, speed: f64) {
        let Some((t, c)) = self.doc.locate(id) else { return };
        let mut updated = self.doc.tracks[t].clips[c].clone();
        if speed <= 0.0 || speed == updated.speed() {
            return;
        }
        let duration = ((updated.duration as f64 * (updated.speed() / speed)).round() as i64).max(MIN_CLIP_US);
        let ratio = duration as f64 / updated.duration as f64;
        updated.duration = duration;
        updated.extra.insert("speed".into(), animated(&[(0, speed)]));
        map_key_times(&mut updated, |at| (at as f64 * ratio).round() as i64);
        bake_volume(&mut updated);
        self.change(None, |tracks| {
            let mut clips = replace_and_close(&tracks[t].clips, id, vec![updated]);
            push_overlaps(&mut clips);
            tracks[t].clips = clips;
        });
    }

    pub fn move_to_row(&mut self, id: &str, rows: i64) {
        self.change(None, |tracks| *tracks = move_to_row(tracks, id, rows, &new_id("track")));
    }

    pub fn move_track(&mut self, track_id: &str, rows: i64) {
        self.change(None, |tracks| *tracks = move_track(tracks, track_id, rows));
    }

    /// Salin klip (beserta baris asalnya) untuk ditempel atau diduplikat.
    pub fn copy(&self, ids: &[&str]) -> Vec<Track> {
        let mut rows = self.doc.tracks.clone();
        for row in &mut rows {
            row.clips.retain(|c| ids.contains(&c.id.as_str()));
        }
        rows.retain(|t| !t.clips.is_empty());
        rows
    }

    /// Tempel hasil [`Editor::copy`] dengan geseran `offset`. Masuk ke baris
    /// asal kalau kosong (kecuali `new_row`), selain itu baris baru di bawahnya.
    pub fn paste(&mut self, rows: &[Track], offset: i64, new_row: bool) -> Vec<String> {
        let mut added = Vec::new();
        self.change(None, |tracks| {
            for origin in rows {
                let copies: Vec<Clip> = origin
                    .clips
                    .iter()
                    .map(|clip| {
                        let mut copy = clip.clone();
                        copy.id = new_id("clip");
                        for kind in ["text", "shape"] {
                            if copy.extra.contains_key(kind) {
                                copy.source_id = format!("{kind}:{}", copy.id);
                            }
                        }
                        copy.start_at += offset;
                        copy.extra.remove("transition_in");
                        added.push(copy.id.clone());
                        copy
                    })
                    .collect();
                let target = tracks.iter().position(|t| {
                    !new_row
                        && t.id == origin.id
                        && t.row_kind() == origin.row_kind()
                        && copies.iter().all(|c| t.is_free(c.start_at, c.duration))
                });
                if let Some(target) = target {
                    tracks[target].clips.extend(copies);
                    continue;
                }
                let row = Track { id: new_id("track"), clips: copies, ..origin.clone() };
                match tracks.iter().position(|t| t.id == origin.id) {
                    // Baris visual tampil terbalik, audio tidak.
                    Some(at) => tracks.insert(at + usize::from(origin.is_audio()), row),
                    None => tracks.push(row),
                }
            }
        });
        added
    }

    /// Tepi klip terdekat sesudah (`forward`) atau sebelum `from`.
    pub fn jump_cut(&self, from: i64, forward: bool) -> i64 {
        let edges = self.doc.tracks.iter().flat_map(|t| &t.clips).flat_map(|c| [c.start_at, c.end()]);
        if forward {
            edges.filter(|&e| e > from).min().unwrap_or_else(|| self.doc.duration())
        } else {
            edges.filter(|&e| e < from).max().unwrap_or(0)
        }
    }

    /// Pasang penanda; kalau sudah ada di situ, dibuang (saat tidak memutar).
    pub fn toggle_marker(&mut self, at: i64, playing: bool) {
        let markers = &mut self.doc.markers;
        match markers.iter().position(|&m| (m - at).abs() <= MARKER_NEAR_US) {
            None => {
                markers.push(at);
                markers.sort_unstable();
            }
            Some(i) if !playing => {
                markers.remove(i);
            }
            Some(_) => {}
        }
    }
}
