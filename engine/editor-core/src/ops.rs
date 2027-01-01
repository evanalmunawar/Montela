//! Aksi tambahan: properti klip, klip baru, duplikat/tempel, suara, dan kurva.

use serde_json::{Map, Value};

use crate::edit::{new_id, Editor, MIN_CLIP_US};
use crate::model::{Clip, Track, AUDIO};

/// Field engine yang diturunkan dari `ui_*`: ikut dibuang kalau sumbernya habis.
const DERIVED: [(&str, &[&str]); 5] = [
    ("grade", &["ui_grade"]),
    ("style", &["ui_style"]),
    ("fill", &["ui_fill"]),
    ("volume", &["ui_volume", "ui_fade_in", "ui_fade_out"]),
    (
        "transform",
        &[
            "ui_x",
            "ui_y",
            "ui_scale",
            "ui_rotation",
            "ui_opacity",
            "ui_keys",
            "ui_anim_in",
            "ui_anim_out",
            "ui_anim_loop",
        ],
    ),
];

/// Pasang (atau buang, kalau `null`) properti klip.
fn apply_patch(clip: &mut Clip, set: &Map<String, Value>) {
    for (key, value) in set {
        if value.is_null() {
            clip.extra.remove(key);
        } else {
            clip.extra.insert(key.clone(), value.clone());
        }
    }
    for (derived, sources) in DERIVED {
        let removed = set
            .iter()
            .any(|(k, v)| v.is_null() && sources.contains(&k.as_str()));
        if removed && !sources.iter().any(|k| clip.extra.contains_key(*k)) {
            clip.extra.remove(derived);
        }
    }
    if set.get("ui_text_anim").is_some_and(Value::is_null) {
        if let Some(text) = clip.extra.get_mut("text").and_then(Value::as_object_mut) {
            text.remove("reveal");
        }
    }
}

/// Bagian gaya yang bisa ditempel ke klip lain.
pub const STYLE_PARTS: [&str; 9] = [
    "grade",
    "transform",
    "animation",
    "effects",
    "layer",
    "fill",
    "blend",
    "chroma",
    "text",
];

fn part_fits(part: &str, clip: &Clip, audio: bool) -> bool {
    match part {
        "text" => clip.extra.contains_key("text"),
        "chroma" => !audio && !clip.extra.contains_key("text") && !clip.extra.contains_key("shape"),
        _ => !audio,
    }
}

fn part_keys(part: &str) -> &'static [&'static str] {
    match part {
        "transform" => &["ui_x", "ui_y", "ui_scale", "ui_rotation", "ui_opacity"],
        "animation" => &[
            "ui_keys",
            "ui_anim_in",
            "ui_anim_out",
            "ui_anim_loop",
            "ui_text_anim",
        ],
        "effects" => &["effects"],
        "layer" => &["ui_style"],
        "fill" => &["ui_fill"],
        "grade" => &["ui_grade"],
        "blend" => &["blend"],
        "chroma" => &["chroma"],
        _ => &[],
    }
}

fn paste_part(part: &str, from: &Clip, to: &mut Clip) {
    if part == "text" {
        let Some(Value::Object(style)) = from.extra.get("text") else {
            return;
        };
        let mut style = style.clone();
        if let Some(content) = to.extra.get("text").and_then(|t| t.get("content")) {
            style.insert("content".into(), content.clone());
        }
        style.remove("reveal");
        to.extra.insert("text".into(), Value::Object(style));
        return;
    }
    let mut set = Map::new();
    for &key in part_keys(part) {
        if key == "ui_text_anim" && !to.extra.contains_key("text") {
            continue;
        }
        let mut value = from.extra.get(key).cloned().unwrap_or(Value::Null);
        if key == "ui_keys" {
            // Penanda di luar panjang klip tujuan tidak ikut.
            if let Some(list) = value.as_array_mut() {
                list.retain(|k| k["at"].as_i64().is_some_and(|at| at <= to.duration));
            }
        }
        set.insert(key.into(), value);
    }
    apply_patch(to, &set);
}

impl Editor {
    /// Ubah properti beberapa klip. `gesture_ms` diisi saat slider digeser
    /// supaya jadi satu langkah urungkan.
    pub fn patch(&mut self, ids: &[&str], set: &Map<String, Value>, gesture_ms: Option<u64>) {
        self.change(gesture_ms, |tracks| {
            for clip in tracks.iter_mut().flat_map(|t| &mut t.clips) {
                if ids.contains(&clip.id.as_str()) {
                    apply_patch(clip, set);
                }
            }
        });
    }

    /// Tautkan klip ke null `parent`, dengan `bind` = posisi null saat ini
    /// supaya klip tidak melompat. `parent` None melepas tautan; `keep`
    /// menerapkan gerak warisan ke klip itu sendiri supaya tetap di tempat.
    pub fn set_parent(
        &mut self,
        ids: &[&str],
        parent: Option<(&str, Value)>,
        keep: impl Fn(&mut Clip),
    ) -> Result<(), String> {
        if let Some((parent, _)) = &parent {
            let doc = self.document();
            let target = doc.clip(parent).ok_or("Induk tidak ditemukan")?;
            if target.extra.get("rig").and_then(Value::as_str) != Some("Null") {
                return Err("Induk harus null object".into());
            }
            // Null tidak boleh mengikuti turunannya sendiri.
            let mut next = Some(parent.to_string());
            for _ in 0..=doc.tracks.iter().map(|t| t.clips.len()).sum::<usize>() {
                let Some(id) = next else { break };
                if ids.contains(&id.as_str()) {
                    return Err("Tautan akan melingkar".into());
                }
                next = doc
                    .clip(&id)
                    .and_then(|c| c.extra.get("parent")?.as_str().map(String::from));
            }
        }
        self.change(None, |tracks| {
            for track in tracks {
                let audio = track.is_audio();
                for clip in &mut track.clips {
                    if audio || !ids.contains(&clip.id.as_str()) {
                        continue;
                    }
                    if clip.extra.remove("parent").is_some() {
                        keep(clip);
                        clip.extra.remove("parent_bind");
                    }
                    if let Some((parent, bind)) = &parent {
                        clip.extra.insert("parent".into(), (*parent).into());
                        clip.extra.insert("parent_bind".into(), bind.clone());
                    }
                }
            }
        });
        Ok(())
    }

    /// Klip teks atau bentuk di `start`, pada baris sejenis yang kosong di situ.
    pub fn add_layer(
        &mut self,
        start: i64,
        duration: i64,
        extra: Map<String, Value>,
    ) -> Option<String> {
        let (source, kind, name, row_kind) = if extra.contains_key("rig") {
            ("rig", "Video", "Null & kamera", "Rig")
        } else if extra.contains_key("text") {
            ("text", "Text", "Teks", "Text")
        } else if extra.contains_key("shape") {
            ("shape", "Video", "Bentuk", "Shape")
        } else {
            return None;
        };
        let id = new_id("clip");
        let clip = Clip {
            id: id.clone(),
            source_id: format!("{source}:{id}"),
            start_at: start.max(0),
            duration: duration.max(MIN_CLIP_US),
            source_in: 0,
            extra,
        };
        self.change(None, |tracks| {
            let free = tracks
                .iter()
                .position(|t| t.row_kind() == row_kind && t.is_free(clip.start_at, clip.duration));
            match free {
                Some(index) => tracks[index].clips.push(clip),
                None => tracks.push(Track {
                    id: new_id("track"),
                    kind: kind.into(),
                    name: name.into(),
                    clips: vec![clip],
                    extra: Default::default(),
                }),
            }
        });
        Some(id)
    }

    /// Taruh klip suara di baris audio yang kosong di waktu itu.
    fn place_audio(tracks: &mut Vec<Track>, clip: Clip) {
        let free = tracks
            .iter()
            .position(|t| t.is_audio() && t.is_free(clip.start_at, clip.duration));
        match free {
            Some(index) => tracks[index].clips.push(clip),
            None => tracks.push(Track {
                id: new_id("track"),
                kind: AUDIO.into(),
                name: AUDIO.into(),
                clips: vec![clip],
                extra: Default::default(),
            }),
        }
    }

    /// Klip suara baru mulai `start` (musik atau rekaman).
    pub fn add_audio_at(&mut self, source_id: &str, start: i64, duration: i64) -> String {
        let id = new_id("clip");
        let clip = Clip {
            id: id.clone(),
            source_id: source_id.into(),
            start_at: start.max(0),
            duration: duration.max(MIN_CLIP_US),
            source_in: 0,
            extra: Default::default(),
        };
        self.change(None, |tracks| Self::place_audio(tracks, clip));
        id
    }

    /// Pindahkan suara video ke baris audio; videonya dibisukan.
    pub fn detach_audio(&mut self, id: &str) -> Option<String> {
        let (t, c) = self.document().locate(id)?;
        let clip = self.document().tracks[t].clips[c].clone();
        let sound_id = new_id("clip");
        let mut sound = Clip {
            id: sound_id.clone(),
            extra: Default::default(),
            ..clip.clone()
        };
        for key in ["ui_volume", "ui_fade_in", "ui_fade_out", "speed"] {
            if let Some(value) = clip.extra.get(key) {
                sound.extra.insert(key.into(), value.clone());
            }
        }
        self.change(None, |tracks| {
            let video = &mut tracks[t].clips[c].extra;
            video.insert("ui_volume".into(), 0.into());
            video.insert("ui_fade_in".into(), 0.into());
            video.insert("ui_fade_out".into(), 0.into());
            Self::place_audio(tracks, sound);
        });
        Some(sound_id)
    }

    /// Sisipkan gambar beku `source_id` di `at`; klip sesudahnya mundur.
    pub fn freeze(&mut self, id: &str, at: i64, source_id: &str, length: i64) -> Option<String> {
        let (t, c) = self.document().locate(id)?;
        let clip = self.document().tracks[t].clips[c].clone();
        if at < clip.start_at || at > clip.end() {
            return None;
        }
        let raw = at - clip.start_at;
        let offset = if raw <= MIN_CLIP_US {
            0
        } else if raw >= clip.duration - MIN_CLIP_US {
            clip.duration
        } else {
            raw
        };
        let still_id = new_id("clip");
        let mut still = Clip {
            id: still_id.clone(),
            source_id: source_id.into(),
            start_at: clip.start_at + offset,
            duration: length,
            source_in: 0,
            extra: Default::default(),
        };
        for key in [
            "ui_x",
            "ui_y",
            "ui_scale",
            "ui_rotation",
            "ui_opacity",
            "effects",
            "framing",
            "blend",
            "chroma",
            "ui_style",
            "ui_fill",
            "style",
            "fill",
        ] {
            if let Some(value) = clip.extra.get(key) {
                still.extra.insert(key.into(), value.clone());
            }
        }
        // Klip beranimasi: gambar beku memakai posisi saat itu.
        if clip.extra.contains_key("ui_keys") {
            let pose = crate::motion::pose_at(&clip, offset);
            for (key, value) in [
                ("ui_x", pose.x),
                ("ui_y", pose.y),
                ("ui_scale", pose.scale),
                ("ui_rotation", pose.rotation),
                ("ui_opacity", pose.opacity),
            ] {
                still.extra.insert(key.into(), value.into());
            }
        }
        let parts = if offset == 0 {
            vec![still, {
                let mut rest = clip.clone();
                rest.start_at += length;
                rest
            }]
        } else if offset == clip.duration {
            vec![clip.clone(), still]
        } else {
            let (left, mut right) = crate::edit::halves(&clip, offset);
            right.start_at += length;
            vec![left, still, right]
        };
        self.change(None, |tracks| {
            for other in &mut tracks[t].clips {
                if other.id != clip.id && other.start_at >= clip.start_at + offset {
                    other.start_at += length;
                }
            }
            tracks[t].clips.splice(c..=c, parts);
        });
        Some(still_id)
    }

    /// Warna latar video; tidak ikut riwayat.
    pub fn set_background(&mut self, value: &str) {
        self.doc_mut()
            .extra
            .insert("background".into(), value.into());
    }

    /// Tempel gaya klip `from` ke klip `ids`.
    pub fn paste_style(&mut self, ids: &[&str], from: &Clip, parts: &[String]) {
        self.change(None, |tracks| {
            for track in tracks {
                let audio = track.is_audio();
                for clip in track.clips.iter_mut() {
                    if !ids.contains(&clip.id.as_str()) {
                        continue;
                    }
                    for part in parts {
                        if part_fits(part, clip, audio) {
                            paste_part(part, from, clip);
                        }
                    }
                }
            }
        });
    }

    /// Tempel di `at`: klip paling awal di papan klip mulai di situ.
    pub fn paste_at(&mut self, rows: &[Track], at: i64) -> Vec<String> {
        let Some(first) = rows.iter().flat_map(|t| &t.clips).map(|c| c.start_at).min() else {
            return Vec::new();
        };
        self.paste(rows, at - first, false)
    }

    /// Ganti kurva penanda pada `offset` (posisi), atau semua penanda.
    pub fn set_key_curve(&mut self, id: &str, offset: Option<i64>, curve: &str) {
        let Some((t, c)) = self.document().locate(id) else {
            return;
        };
        self.change(None, |tracks| {
            let extra = &mut tracks[t].clips[c].extra;
            let Some(keys) = extra.get_mut("ui_keys").and_then(Value::as_array_mut) else {
                return;
            };
            for key in keys {
                let near = |at: i64| key["at"].as_i64().is_some_and(|k| (k - at).abs() <= 50_000);
                if offset.is_none_or(near) {
                    key["curve"] = curve.into();
                }
            }
        });
    }
}
