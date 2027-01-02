//! Satu proyek terbuka: editor, daftar media, dan render preview.
//! Format folder sama dengan editor Android (`manifest.json` + `sources/`).

use std::fs;
use std::path::{Path, PathBuf};

use montela_editor_core::{
    display_tracks, map_poses, pose_at, Clip, Document, Editor, Pose, Track, STYLE_PARTS,
};
use montela_engine_core::compositor::Compositor;
use montela_engine_core::media::image::ImageDecoder;
use montela_engine_core::media::{Dimensions, FrameDecoder, MediaMetadata, SourceRegistry};
use montela_engine_core::rig;
use montela_engine_core::timeline::Project;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::sound::Snapshot;

/// Posisi klip (`x`, `y` = pojok kiri-atas frame berukuran `size`) sesudah
/// transform turunan.
fn moved(pose: Pose, size: (f64, f64), over: rig::Place) -> Pose {
    let center = (
        pose.x + size.0 * pose.scale / 2.0,
        pose.y + size.1 * pose.scale / 2.0,
    );
    let (x, y) = over.apply(center);
    let scale = pose.scale * over.scale;
    Pose {
        x: x - size.0 * scale / 2.0,
        y: y - size.1 * scale / 2.0,
        scale,
        rotation: pose.rotation + over.rotation,
        opacity: pose.opacity,
    }
}

const IMAGE_US: i64 = 5_000_000;
const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];
const VIDEO_EXTENSIONS: [&str; 6] = ["mp4", "mov", "mkv", "webm", "avi", "3gp"];
const AUDIO_EXTENSIONS: [&str; 6] = ["mp3", "wav", "aac", "m4a", "ogg", "flac"];
const LAYER_US: i64 = 3_000_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    source_id: String,
    display_name: String,
    extension: String,
    duration_us: i64,
    kind: String,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    output_width: u32,
    output_height: u32,
    project_name: String,
    project_json: String,
    imported_media: Vec<Media>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Folder Video milik pengguna (desktop).
    VideosDir,
    /// Daftar proyek di folder `root`.
    List {
        root: PathBuf,
    },
    Create {
        root: PathBuf,
        name: String,
        width: u32,
        height: u32,
    },
    Rename {
        root: PathBuf,
        id: String,
        name: String,
    },
    Remove {
        root: PathBuf,
        id: String,
    },
    Open {
        dir: PathBuf,
    },
    State,
    Import {
        path: PathBuf,
        name: String,
        /// `false`: hanya didaftarkan (misalnya pengisi warna).
        #[serde(default = "yes")]
        place: bool,
        /// Panjang klip gambar baru.
        #[serde(default)]
        image_us: Option<i64>,
        /// Rekaman suara: mulai di posisi ini.
        #[serde(default)]
        at: Option<i64>,
    },
    /// Graf node global; tanpa `graph` berarti dihapus.
    Graph {
        #[serde(default)]
        graph: Option<Value>,
        #[serde(default)]
        now: Option<u64>,
    },
    /// Preview hanya klip ini (tanpa warna global); tanpa `id` kembali semua.
    /// Pengaturan mixer satu baris; tanpa `track` = master.
    Mix {
        track: Option<String>,
        set: Map<String, Value>,
        now: Option<u64>,
    },
    Solo {
        #[serde(default)]
        id: Option<String>,
    },
    Patch {
        ids: Vec<String>,
        set: Map<String, Value>,
        #[serde(default)]
        now: Option<u64>,
    },
    Speed {
        id: String,
        speed: f64,
    },
    CutLeft {
        id: String,
        at: i64,
    },
    CutRight {
        id: String,
        at: i64,
    },
    Duplicate {
        ids: Vec<String>,
    },
    Copy {
        ids: Vec<String>,
    },
    Paste {
        at: i64,
    },
    PasteStyle {
        ids: Vec<String>,
        parts: Vec<String>,
    },
    MoveMany {
        ids: Vec<String>,
        anchor: String,
        start: i64,
        playhead: i64,
        snap: i64,
        now: u64,
    },
    MoveRow {
        id: String,
        rows: i64,
    },
    MoveTrack {
        id: String,
        rows: i64,
    },
    Marker {
        at: i64,
        #[serde(default)]
        playing: bool,
    },
    JumpCut {
        from: i64,
        forward: bool,
    },
    /// Posisi klip pada waktu `at` (tidak mengubah apa-apa).
    PoseAt {
        id: String,
        at: i64,
    },
    /// Tautkan klip ke null object; `parent` kosong = lepas tautan.
    Parent {
        ids: Vec<String>,
        #[serde(default)]
        parent: Option<String>,
        at: i64,
    },
    SetPose {
        id: String,
        at: i64,
        x: f64,
        y: f64,
        scale: f64,
        rotation: f64,
        opacity: f64,
        now: u64,
    },
    ToggleKey {
        id: String,
        at: i64,
    },
    KeyCurve {
        id: String,
        #[serde(default)]
        offset: Option<i64>,
        curve: String,
    },
    AddLayer {
        at: i64,
        #[serde(default)]
        duration: Option<i64>,
        data: Map<String, Value>,
    },
    DetachAudio {
        id: String,
    },
    Freeze {
        id: String,
        at: i64,
        #[serde(default)]
        image_us: Option<i64>,
    },
    Background {
        value: String,
    },
    /// Sembunyikan klip dari preview (selagi titiknya diedit).
    Hide {
        #[serde(default)]
        id: Option<String>,
    },
    /// Daftarkan semua font di folder ini (dipakai teks).
    Fonts {
        dir: PathBuf,
    },
    Split {
        id: String,
        at: i64,
    },
    Delete {
        ids: Vec<String>,
    },
    Move {
        id: String,
        start: i64,
        playhead: i64,
        snap: i64,
        now: u64,
    },
    Trim {
        id: String,
        left: bool,
        to: i64,
        playhead: i64,
        snap: i64,
        now: u64,
    },
    Undo,
    Redo,
}

struct OpenProject {
    dir: PathBuf,
    output: Dimensions,
    editor: Editor,
    media: Vec<Media>,
    registry: SourceRegistry,
    /// Proyek versi engine; dibuang tiap dokumen berubah.
    cache: Option<Project>,
    hidden: Option<String>,
    /// Klip yang sedang diedit sendirian dari kanvas node.
    solo: Option<String>,
}

#[derive(Default)]
pub struct App {
    project: Option<OpenProject>,
    /// Papan klip bertahan walau pindah proyek.
    clipboard: Vec<Track>,
}

fn yes() -> bool {
    true
}

/// Frame RGBA hasil render.
pub struct Rendered {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn text<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[cfg(feature = "ffmpeg")]
fn audio_duration(path: &Path) -> Result<i64, String> {
    use montela_engine_core::media::audio::{AudioDecoder, FfmpegAudioDecoder};
    FfmpegAudioDecoder::new(path)
        .metadata()
        .ok()
        .and_then(|m| m.duration)
        .ok_or_else(|| "File ini tidak punya suara".into())
}

#[cfg(not(feature = "ffmpeg"))]
fn audio_duration(_path: &Path) -> Result<i64, String> {
    Err("Build ini tanpa FFmpeg, suara tidak bisa dibuka".into())
}

/// Simpan frame video pada `position` sebagai JPG berukuran `size`.
#[cfg(feature = "ffmpeg")]
fn save_frame(video: &Path, position: i64, target: &Path) -> Result<(u32, u32), String> {
    use montela_engine_core::media::video::FfmpegVideoDecoder;
    let frame = FfmpegVideoDecoder::new(video)
        .decode_at(position.max(0))
        .map_err(|e| format!("Frame tidak bisa diambil: {e:?}"))?;
    let (width, height) = (frame.dimensions.width, frame.dimensions.height);
    let image = image::RgbaImage::from_raw(width, height, frame.rgba).ok_or("frame rusak")?;
    image::DynamicImage::ImageRgba8(image)
        .to_rgb8()
        .save(target)
        .map_err(text)?;
    Ok((width, height))
}

#[cfg(not(feature = "ffmpeg"))]
fn save_frame(_video: &Path, _position: i64, _target: &Path) -> Result<(u32, u32), String> {
    Err("Build ini tanpa FFmpeg, frame tidak bisa diambil".into())
}

fn stamp() -> Result<u128, String> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(text)?
        .as_nanos())
}

fn probe(path: &Path, image: bool) -> Result<MediaMetadata, String> {
    if image {
        return ImageDecoder::new(path)
            .and_then(|d| d.metadata())
            .map_err(|e| format!("{e:?}"));
    }
    probe_video(path)
}

#[cfg(feature = "ffmpeg")]
fn probe_video(path: &Path) -> Result<MediaMetadata, String> {
    montela_engine_core::media::video::FfmpegVideoDecoder::new(path)
        .metadata()
        .map_err(|e| format!("{e:?}"))
}

#[cfg(not(feature = "ffmpeg"))]
fn probe_video(_path: &Path) -> Result<MediaMetadata, String> {
    Err("Build ini tanpa FFmpeg, video tidak bisa dibuka".into())
}

impl OpenProject {
    fn open(dir: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(dir.join("sources")).map_err(text)?;
        let manifest = match fs::read_to_string(dir.join("manifest.json")) {
            Ok(data) => serde_json::from_str::<Manifest>(&data)
                .map_err(|e| format!("manifest rusak: {e}"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                empty_manifest("Proyek baru", 1080, 1920)
            }
            Err(e) => return Err(text(e)),
        };
        let output = Dimensions {
            width: manifest.output_width,
            height: manifest.output_height,
        };
        let mut doc = Document::from_json(&manifest.project_json).map_err(text)?;
        doc.name = manifest.project_name;
        let mut registry = SourceRegistry::new(output);
        for media in &manifest.imported_media {
            registry.register(media.source_id.clone(), source_path(&dir, media));
        }
        Ok(Self {
            dir,
            output,
            editor: Editor::new(doc),
            media: manifest.imported_media,
            registry,
            cache: None,
            hidden: None,
            solo: None,
        })
    }

    fn media(&self, source_id: &str) -> Option<&Media> {
        self.media.iter().find(|m| m.source_id == source_id)
    }

    /// Ukuran frame klip pada skala 1 (dipakai animasi yang membesar dari tengah).
    fn frame_of(&self, clip: &Clip) -> (f64, f64) {
        let canvas = (self.output.width as f64, self.output.height as f64);
        if ["text", "shape", "rig"]
            .iter()
            .any(|k| clip.extra.contains_key(*k))
        {
            return canvas;
        }
        let Some(media) = self
            .media(&clip.source_id)
            .filter(|m| m.width > 0 && m.height > 0)
        else {
            return canvas;
        };
        let framing = clip.extra.get("framing").cloned().unwrap_or_default();
        let number = |key: &str| framing[key].as_f64().unwrap_or(0.0);
        let turned = framing["quarter_turns"].as_i64().unwrap_or(0) % 2 != 0;
        let (w, h) = if turned {
            (media.height, media.width)
        } else {
            (media.width, media.height)
        };
        (
            w as f64 * (1.0 - number("crop_left") - number("crop_right")),
            h as f64 * (1.0 - number("crop_top") - number("crop_bottom")),
        )
    }

    fn engine_json(&self) -> String {
        self.engine_json_of(self.editor.document())
    }

    fn engine_json_of(&self, doc: &Document) -> String {
        let output = (self.output.width as f64, self.output.height as f64);
        doc.to_engine_json(output, |clip| self.frame_of(clip), false)
    }

    /// `only`: hanya klip itu (beserta null/kamera), dengan atau tanpa warna global.
    fn preview_project(&self, only: Option<&str>, globals: bool) -> Result<Project, String> {
        let engine = if globals {
            self.engine_json()
        } else {
            let mut doc = self.editor.document().clone();
            doc.extra.remove("ui_graph");
            self.engine_json_of(&doc)
        };
        let mut json: Value = serde_json::from_str(&engine).map_err(text)?;
        if let Some(only) = only {
            for track in json["tracks"].as_array_mut().into_iter().flatten() {
                if let Some(clips) = track["clips"].as_array_mut() {
                    clips.retain(|c| c["id"] == only || !c["rig"].is_null());
                }
            }
        }
        if let Some(hidden) = &self.hidden {
            for track in json["tracks"].as_array_mut().into_iter().flatten() {
                if let Some(clips) = track["clips"].as_array_mut() {
                    clips.retain(|c| c["id"] != hidden.as_str());
                }
            }
        }
        let mut project: Project = serde_json::from_value(json).map_err(text)?;
        project.rebuild_index();
        Ok(project)
    }

    fn save(&mut self) -> Result<(), String> {
        self.cache = None;
        let manifest = Manifest {
            output_width: self.output.width,
            output_height: self.output.height,
            project_name: self.editor.document().name.clone(),
            project_json: self.engine_json(),
            imported_media: self.media.clone(),
        };
        write_manifest(&self.dir, &manifest)
    }

    fn snapshot(&self) -> Result<Snapshot, String> {
        let output = (self.output.width as f64, self.output.height as f64);
        let doc = self.editor.document();
        let json = doc.to_engine_json(output, |clip| self.frame_of(clip), true);
        let mut project: Project = serde_json::from_str(&json).map_err(text)?;
        project.rebuild_index();
        let used = |id: &str| {
            doc.tracks
                .iter()
                .any(|t| t.clips.iter().any(|c| c.source_id == id))
        };
        let path_of = |m: &Media| (m.source_id.clone(), source_path(&self.dir, m));
        let sources = self
            .media
            .iter()
            .filter(|m| m.kind != "IMAGE" && used(&m.source_id))
            .map(path_of)
            .collect();
        let media = self.media.iter().map(path_of).collect();
        Ok(Snapshot {
            project,
            output: self.output,
            media,
            sources,
        })
    }

    /// Salin file ke proyek. Kalau `place`, langsung ditaruh di timeline dan
    /// mengembalikan id klip; selain itu id medianya.
    fn import(
        &mut self,
        path: &Path,
        name: String,
        place: bool,
        image_us: Option<i64>,
        at: Option<i64>,
    ) -> Result<String, String> {
        let extension = Path::new(&name)
            .extension()
            .or_else(|| path.extension())
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let is = |list: &[&str]| list.contains(&extension.as_str());
        let (image, audio) = (is(&IMAGE_EXTENSIONS), is(&AUDIO_EXTENSIONS));
        if !image && !audio && !is(&VIDEO_EXTENSIONS) {
            return Err(format!("Jenis file .{extension} belum didukung"));
        }
        let kind = if image {
            "IMAGE"
        } else if audio {
            "AUDIO"
        } else {
            "VIDEO"
        };
        let mut media = Media {
            source_id: format!("media-{}", stamp()?),
            display_name: name,
            extension,
            duration_us: image_us.filter(|_| image).unwrap_or(IMAGE_US),
            kind: kind.into(),
            width: 0,
            height: 0,
        };
        let target = source_path(&self.dir, &media);
        fs::copy(path, &target).map_err(|e| format!("Gagal menyalin file: {e}"))?;
        let probed = if audio {
            audio_duration(&target).map(|d| media.duration_us = d)
        } else {
            probe(&target, image).map(|meta| {
                media.width = meta.dimensions.width;
                media.height = meta.dimensions.height;
                if let Some(duration) = meta.duration.filter(|_| !image) {
                    media.duration_us = duration;
                }
            })
        };
        if let Err(e) = probed {
            let _ = fs::remove_file(&target);
            return Err(e);
        }
        self.registry.register(media.source_id.clone(), target);
        let size = (media.width as f64, media.height as f64);
        let canvas = (self.output.width as f64, self.output.height as f64);
        let (source_id, duration) = (media.source_id.clone(), media.duration_us);
        self.media.push(media);
        Ok(match (place, at) {
            (false, _) => source_id,
            (true, Some(at)) if audio => self.editor.add_audio_at(&source_id, at, duration),
            (true, _) => {
                let fit = (!audio).then_some((size, canvas));
                self.editor.add_media(&source_id, duration, audio, fit)
            }
        })
    }

    fn freeze(&mut self, id: &str, at: i64, length: i64) -> Result<Option<String>, String> {
        let clip = self
            .editor
            .document()
            .clip(id)
            .ok_or("klip tidak ditemukan")?;
        let video = self
            .media(&clip.source_id)
            .filter(|m| m.kind == "VIDEO")
            .ok_or("Hanya video yang bisa dibekukan")?;
        if at < clip.start_at || at > clip.end() {
            return Err("Taruh playhead di dalam klip dulu".into());
        }
        // Frame terakhir sering tidak ada, jadi mundur sedikit dari ujung.
        let offset = (at - clip.start_at).min(clip.duration - 33_000).max(0);
        let position = clip.source_in + clip.to_source_us(offset);
        let media = Media {
            source_id: format!("media-{}", stamp()?),
            display_name: "Freeze.jpg".into(),
            extension: "jpg".into(),
            duration_us: length,
            kind: "IMAGE".into(),
            width: 0,
            height: 0,
        };
        let target = source_path(&self.dir, &media);
        let (width, height) = save_frame(&source_path(&self.dir, video), position, &target)?;
        self.registry.register(media.source_id.clone(), target);
        let source_id = media.source_id.clone();
        self.media.push(Media {
            width,
            height,
            ..media
        });
        Ok(self.editor.freeze(id, at, &source_id, length))
    }

    fn detach(&mut self, id: &str) -> Result<Option<String>, String> {
        let source = &self
            .editor
            .document()
            .clip(id)
            .ok_or("klip tidak ditemukan")?
            .source_id;
        let video = self.media(source).ok_or("Klip ini tidak punya suara")?;
        audio_duration(&source_path(&self.dir, video))
            .map_err(|_| "Video ini tidak punya suara".to_string())?;
        Ok(self.editor.detach_audio(id))
    }

    fn pose(&self, id: &str, at: i64) -> Result<Value, String> {
        let clip = self
            .editor
            .document()
            .clip(id)
            .ok_or("klip tidak ditemukan")?;
        let pose = pose_at(clip, (at - clip.start_at).clamp(0, clip.duration));
        let (width, height) = self.frame_of(clip);
        // Posisi di layar setelah induk dan kamera, untuk menggeser lewat preview.
        let project = self.preview_project(None, true)?;
        let canvas = (self.output.width as f64, self.output.height as f64);
        let over = project
            .tracks()
            .iter()
            .flat_map(|t| t.clips())
            .find(|c| c.id == id)
            .map_or(rig::Place::IDENTITY, |c| {
                rig::inherited(&project, c, at, canvas)
            });
        let world = moved(pose, (width, height), over);
        Ok(json!({
            "x": pose.x, "y": pose.y, "scale": pose.scale,
            "rotation": pose.rotation, "opacity": pose.opacity,
            "width": width, "height": height,
            "world": {"x": world.x, "y": world.y, "scale": world.scale, "rotation": world.rotation},
            "over": {"scale": over.scale, "rotation": over.rotation},
        }))
    }

    fn set_parent(&mut self, ids: &[&str], parent: Option<&str>, at: i64) -> Result<(), String> {
        let project = self.preview_project(None, true)?;
        let canvas = (self.output.width as f64, self.output.height as f64);
        // Posisi null saat ini jadi titik acuan supaya klip tidak melompat.
        let bind = match parent {
            Some(id) => {
                let place = rig::world(&project, id, at, canvas).ok_or("Induk tidak ditemukan")?;
                Some((id, serde_json::to_value(place).map_err(text)?))
            }
            None => None,
        };
        // Saat tautan lama dilepas, geraknya diterapkan ke klip itu sendiri.
        let kept: Vec<(String, rig::Place, (f64, f64))> = ids
            .iter()
            .filter_map(|&id| {
                let clip = self.editor.document().clip(id)?;
                let over = rig::followed(&project, id, at, canvas);
                Some((id.to_string(), over, self.frame_of(clip)))
            })
            .collect();
        self.editor.set_parent(ids, bind, |clip| {
            if let Some((_, over, size)) = kept.iter().find(|k| k.0 == clip.id) {
                if *over != rig::Place::IDENTITY {
                    map_poses(clip, |pose| moved(pose, *size, *over));
                }
            }
        })
    }

    fn state(&self) -> Value {
        let doc = self.editor.document();
        // Urutan layar: baris paling depan di atas, lalu baris suara.
        // Null diberi nomor supaya bisa dibedakan saat memilih induk.
        let mut nulls = 0;
        let tracks: Vec<Value> = display_tracks(&doc.tracks)
            .into_iter()
            .map(|track| {
                let clips: Vec<Value> = track
                    .clips
                    .iter()
                    .map(|clip| {
                        let media = self.media(&clip.source_id);
                        let rig = clip.extra.get("rig").and_then(Value::as_str);
                        let (kind, label) = if rig == Some("Camera") {
                            ("camera", "Kamera".to_string())
                        } else if rig.is_some() {
                            nulls += 1;
                            ("null", format!("Null {nulls}"))
                        } else if let Some(t) = clip.extra.get("text") {
                            ("text", t["content"].as_str().unwrap_or("Teks").to_string())
                        } else if clip.extra.contains_key("shape") {
                            ("shape", "Bentuk".to_string())
                        } else {
                            let kind = if track.kind == "Audio" {
                                "audio"
                            } else if media.is_some_and(|m| m.kind == "IMAGE") {
                                "image"
                            } else {
                                "video"
                            };
                            (kind, media.map_or("?".into(), |m| m.display_name.clone()))
                        };
                        json!({
                            "id": clip.id, "start": clip.start_at, "duration": clip.duration,
                            "kind": kind, "label": label, "sourceId": clip.source_id,
                            "sourceIn": clip.source_in, "data": clip.extra,
                        })
                    })
                    .collect();
                json!({
                    "id": track.id, "kind": track.kind, "clips": clips,
                    "mix": track.extra.get("ui_mix"),
                    "muted": track.extra.get("muted"), "solo": track.extra.get("solo"),
                })
            })
            .collect();
        json!({
            "name": doc.name,
            "width": self.output.width,
            "height": self.output.height,
            "duration": doc.duration(),
            "canUndo": self.editor.can_undo(),
            "canRedo": self.editor.can_redo(),
            "tracks": tracks,
            "markers": doc.markers,
            "graph": doc.extra.get("ui_graph"),
            "master": doc.extra.get("ui_master"),
            "background": doc.extra.get("background").and_then(Value::as_str).unwrap_or("Empty"),
            "media": self.media,
        })
    }

    /// Mengembalikan id klip yang sebaiknya dipilih.
    fn run(
        &mut self,
        command: Command,
        clipboard: &mut Vec<Track>,
    ) -> Result<Option<String>, String> {
        let selected = match command {
            Command::State
            | Command::VideosDir
            | Command::Open { .. }
            | Command::List { .. }
            | Command::Create { .. }
            | Command::Rename { .. }
            | Command::Remove { .. }
            | Command::Fonts { .. }
            | Command::JumpCut { .. }
            | Command::PoseAt { .. } => return Ok(None),
            Command::Copy { ids } => {
                *clipboard = self.editor.copy(&refs(&ids));
                return Ok(None);
            }
            Command::Solo { id } => {
                self.solo = id;
                self.cache = None;
                return Ok(None);
            }
            Command::Hide { id } => {
                self.hidden = id;
                self.cache = None;
                return Ok(None);
            }
            Command::Import {
                path,
                name,
                place,
                image_us,
                at,
            } => Some(self.import(&path, name, place, image_us, at)?),
            Command::Graph { graph, now } => {
                self.editor.set_graph(graph.filter(|g| !g.is_null()), now);
                None
            }
            Command::Mix { track, set, now } => {
                self.editor.set_mix(track.as_deref(), &set, now);
                None
            }
            Command::Patch { ids, set, now } => {
                self.editor.patch(&refs(&ids), &set, now);
                ids.into_iter().next()
            }
            Command::Speed { id, speed } => {
                self.editor.set_speed(&id, speed);
                Some(id)
            }
            Command::CutLeft { id, at } => self.editor.cut_left(&id, at),
            Command::CutRight { id, at } => self.editor.cut_right(&id, at),
            Command::Duplicate { ids } => {
                let rows = self.editor.copy(&refs(&ids));
                self.editor.paste(&rows, 0, true).into_iter().next()
            }
            Command::Paste { at } => self.editor.paste_at(clipboard, at).into_iter().next(),
            Command::PasteStyle { ids, parts } => {
                let source = clipboard.iter().flat_map(|t| &t.clips).next();
                let source = source.ok_or("Salin klip dulu")?.clone();
                if let Some(part) = parts.iter().find(|p| !STYLE_PARTS.contains(&p.as_str())) {
                    return Err(format!("gaya tidak dikenal: {part}"));
                }
                self.editor.paste_style(&refs(&ids), &source, &parts);
                None
            }
            Command::MoveMany {
                ids,
                anchor,
                start,
                playhead,
                snap,
                now,
            } => {
                self.editor
                    .move_clips(&refs(&ids), &anchor, start, playhead, snap, now);
                None
            }
            Command::MoveRow { id, rows } => {
                self.editor.move_to_row(&id, rows);
                Some(id)
            }
            Command::MoveTrack { id, rows } => {
                self.editor.move_track(&id, rows);
                None
            }
            Command::Marker { at, playing } => {
                self.editor.toggle_marker(at, playing);
                None
            }
            Command::SetPose {
                id,
                at,
                x,
                y,
                scale,
                rotation,
                opacity,
                now,
            } => {
                let pose = Pose {
                    x,
                    y,
                    scale,
                    rotation,
                    opacity,
                };
                self.editor.set_pose(&id, at, pose, now);
                Some(id)
            }
            Command::ToggleKey { id, at } => {
                self.editor.toggle_key(&id, at);
                Some(id)
            }
            Command::KeyCurve { id, offset, curve } => {
                self.editor.set_key_curve(&id, offset, &curve);
                Some(id)
            }
            Command::Parent { ids, parent, at } => {
                self.set_parent(&refs(&ids), parent.as_deref(), at)?;
                None
            }
            Command::AddLayer {
                at,
                duration,
                mut data,
            } => {
                if data.contains_key("rig") {
                    // Posisi dasar dicatat supaya transform ikut ditulis.
                    for (key, value) in [("ui_x", 0.0), ("ui_y", 0.0), ("ui_scale", 1.0)] {
                        data.entry(key).or_insert(value.into());
                    }
                }
                self.editor
                    .add_layer(at, duration.unwrap_or(LAYER_US), data)
            }
            Command::DetachAudio { id } => self.detach(&id)?,
            Command::Freeze { id, at, image_us } => {
                self.freeze(&id, at, image_us.unwrap_or(IMAGE_US))?
            }
            Command::Background { value } => {
                self.editor.set_background(&value);
                None
            }
            Command::Split { id, at } => self.editor.split(&id, at),
            Command::Delete { ids } => {
                self.editor.delete(&refs(&ids));
                None
            }
            Command::Move {
                id,
                start,
                playhead,
                snap,
                now,
            } => {
                self.editor.move_clip(&id, start, playhead, snap, now);
                Some(id)
            }
            Command::Trim {
                id,
                left,
                to,
                playhead,
                snap,
                now,
            } => {
                // Gambar, teks, dan bentuk boleh dipanjangkan sesukanya.
                let endless = self.editor.document().clip(&id).is_some_and(|c| {
                    c.extra.contains_key("text")
                        || c.extra.contains_key("shape")
                        || self.media(&c.source_id).is_some_and(|m| m.kind == "IMAGE")
                });
                let limit = self.editor.document().clip(&id).and_then(|c| {
                    let media = self.media(&c.source_id).filter(|_| !endless && !left)?;
                    let rest = (media.duration_us - c.source_in) as f64 / c.speed();
                    Some(c.start_at + rest as i64)
                });
                let to = limit.map_or(to, |max| to.min(max));
                self.editor
                    .trim(&id, left, to, endless, playhead, snap, now);
                Some(id)
            }
            Command::Undo => {
                self.editor.undo();
                None
            }
            Command::Redo => {
                self.editor.redo();
                None
            }
        };
        self.save()?;
        Ok(selected)
    }

    /// Gambar kecil satu klip untuk kanvas node; tidak menyentuh cache preview.
    fn render_clip(
        &mut self,
        id: &str,
        time: i64,
        max_side: u32,
        globals: bool,
    ) -> Result<Rendered, String> {
        let project = self.preview_project(Some(id), globals)?;
        self.frame(&project, time, max_side)
    }

    fn render(&mut self, time: i64, max_side: u32) -> Result<Rendered, String> {
        if self.cache.is_none() {
            let solo = self.solo.as_deref();
            self.cache = Some(self.preview_project(solo, solo.is_none())?);
        }
        let project = self.cache.take().expect("baru diisi");
        let frame = self.frame(&project, time, max_side);
        self.cache = Some(project);
        frame
    }

    fn frame(&mut self, project: &Project, time: i64, max_side: u32) -> Result<Rendered, String> {
        let short = self.output.width.min(self.output.height).max(1);
        let scale = (max_side as f64 / short as f64).clamp(0.05, 1.0);
        let last = (project.duration() - 1).max(0);
        let frame = Compositor::preview(self.output, scale)
            .render_at(project, time.clamp(0, last), &mut self.registry)
            .map_err(|e| format!("{e:?}"))?;
        Ok(Rendered {
            width: frame.dimensions.width,
            height: frame.dimensions.height,
            rgba: frame.rgba,
        })
    }
}

fn refs(ids: &[String]) -> Vec<&str> {
    ids.iter().map(String::as_str).collect()
}

fn write_manifest(dir: &Path, manifest: &Manifest) -> Result<(), String> {
    let temp = dir.join("manifest.tmp");
    fs::write(&temp, serde_json::to_string(manifest).map_err(text)?).map_err(text)?;
    fs::rename(temp, dir.join("manifest.json")).map_err(text)
}

fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let data = fs::read_to_string(dir.join("manifest.json")).map_err(text)?;
    serde_json::from_str(&data).map_err(|e| format!("manifest rusak: {e}"))
}

fn empty_manifest(name: &str, width: u32, height: u32) -> Manifest {
    Manifest {
        output_width: width,
        output_height: height,
        project_name: name.into(),
        project_json: json!({"name": name, "tracks": []}).to_string(),
        imported_media: Vec::new(),
    }
}

/// Folder proyek `id` di dalam `root`; `id` tidak boleh keluar dari sana.
fn project_dir(root: &Path, id: &str) -> Result<PathBuf, String> {
    let mut parts = Path::new(id).components();
    let single = matches!(
        (parts.next(), parts.next()),
        (Some(std::path::Component::Normal(_)), None)
    );
    let dir = root.join(id);
    if !single || !dir.join("manifest.json").is_file() {
        return Err("proyek tidak ditemukan".into());
    }
    Ok(dir)
}

/// Proyek di `root`, yang terakhir diubah paling atas.
fn list_projects(root: &Path) -> Value {
    let mut found: Vec<(u64, Value)> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let dir = entry.path();
            let manifest = read_manifest(&dir).ok()?;
            let modified = fs::metadata(dir.join("manifest.json"))
                .and_then(|m| m.modified())
                .ok()?;
            let updated = modified
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_millis() as u64;
            let project = json!({
                "id": entry.file_name().to_string_lossy(),
                "name": manifest.project_name,
                "width": manifest.output_width,
                "height": manifest.output_height,
                "updatedAt": updated,
            });
            Some((updated, project))
        })
        .collect();
    found.sort_by_key(|(updated, _)| std::cmp::Reverse(*updated));
    Value::Array(found.into_iter().map(|(_, project)| project).collect())
}

/// Daftarkan file `.ttf`/`.otf` di `dir` (termasuk satu tingkat subfolder).
/// Mengembalikan nama keluarga per folder.
fn register_fonts(dir: &Path) -> Value {
    let mut families = Map::new();
    let folders = fs::read_dir(dir).into_iter().flatten().flatten();
    for folder in folders.map(|e| e.path()).filter(|p| p.is_dir()) {
        let files = fs::read_dir(&folder).into_iter().flatten().flatten();
        for file in files.map(|e| e.path()) {
            let font = file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"));
            let Some(bytes) = font.then(|| fs::read(&file).ok()).flatten() else {
                continue;
            };
            if let Ok(family) = montela_engine_core::media::register_font(bytes) {
                let name = folder.file_name().unwrap_or_default().to_string_lossy();
                families.insert(name.into_owned(), family.into());
            }
        }
    }
    Value::Object(families)
}

fn source_path(dir: &Path, media: &Media) -> PathBuf {
    dir.join("sources")
        .join(format!("{}.{}", media.source_id, media.extension))
}

impl App {
    /// Jalankan perintah JSON; balasan `{ok, ...}` atau `{ok, error}`.
    pub fn call(&mut self, request: &str) -> String {
        match self.try_call(request) {
            Ok(mut reply) => {
                reply["ok"] = true.into();
                reply
            }
            Err(error) => json!({"ok": false, "error": error}),
        }
        .to_string()
    }

    fn try_call(&mut self, request: &str) -> Result<Value, String> {
        let command: Command = serde_json::from_str(request).map_err(text)?;
        match &command {
            Command::VideosDir => {
                let dir = dirs::video_dir().or_else(|| dirs::home_dir().map(|h| h.join("Videos")));
                return Ok(json!({"path": dir.ok_or("folder Video tidak ditemukan")?}));
            }
            Command::List { root } => return Ok(json!({"projects": list_projects(root)})),
            Command::Rename { root, id, name } => {
                let dir = project_dir(root, id)?;
                self.project = None;
                let mut manifest = read_manifest(&dir)?;
                manifest.project_name = name.clone();
                write_manifest(&dir, &manifest)?;
                return Ok(json!({"projects": list_projects(root)}));
            }
            Command::Remove { root, id } => {
                let dir = project_dir(root, id)?;
                self.project = None;
                fs::remove_dir_all(dir).map_err(text)?;
                return Ok(json!({"projects": list_projects(root)}));
            }
            Command::Create {
                root,
                name,
                width,
                height,
            } => {
                if !(16..=8192).contains(width) || !(16..=8192).contains(height) {
                    return Err("ukuran video tidak sah".into());
                }
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(text)?;
                let dir = root.join(format!("proj-{}", stamp.as_millis()));
                fs::create_dir_all(&dir).map_err(text)?;
                write_manifest(&dir, &empty_manifest(name, *width, *height))?;
                self.project = Some(OpenProject::open(dir)?);
            }
            Command::Open { dir } => self.project = Some(OpenProject::open(dir.clone())?),
            Command::Fonts { dir } => return Ok(json!({"fonts": register_fonts(dir)})),
            _ => {}
        }
        let project = self.project.as_mut().ok_or("belum ada proyek dibuka")?;
        match &command {
            Command::PoseAt { id, at } => return Ok(json!({"pose": project.pose(id, *at)?})),
            Command::JumpCut { from, forward } => {
                return Ok(json!({"time": project.editor.jump_cut(*from, *forward)}))
            }
            _ => {}
        }
        let selected = project.run(command, &mut self.clipboard)?;
        Ok(json!({
            "state": project.state(),
            "selected": selected,
            "clipboard": self.clipboard.iter().map(|t| t.clips.len()).sum::<usize>(),
        }))
    }

    pub fn snapshot(&self) -> Result<Snapshot, String> {
        self.project
            .as_ref()
            .ok_or("belum ada proyek dibuka")?
            .snapshot()
    }

    pub fn render(&mut self, time: i64, max_side: u32) -> Result<Rendered, String> {
        self.project
            .as_mut()
            .ok_or("belum ada proyek dibuka")?
            .render(time, max_side)
    }

    pub fn render_clip(
        &mut self,
        id: &str,
        time: i64,
        max_side: u32,
        globals: bool,
    ) -> Result<Rendered, String> {
        self.project
            .as_mut()
            .ok_or("belum ada proyek dibuka")?
            .render_clip(id, time, max_side, globals)
    }
}
