//! Satu proyek terbuka: editor, daftar media, dan render preview.
//! Format folder sama dengan editor Android (`manifest.json` + `sources/`).

use std::fs;
use std::path::{Path, PathBuf};

use montela_editor_core::{Clip, Document, Editor};
use montela_engine_core::compositor::Compositor;
use montela_engine_core::media::image::ImageDecoder;
use montela_engine_core::media::{Dimensions, FrameDecoder, MediaMetadata, SourceRegistry};
use montela_engine_core::timeline::Project;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::sound::Snapshot;

const IMAGE_US: i64 = 5_000_000;
const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];
const VIDEO_EXTENSIONS: [&str; 6] = ["mp4", "mov", "mkv", "webm", "avi", "3gp"];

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
}

#[derive(Default)]
pub struct App {
    project: Option<OpenProject>,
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
        })
    }

    fn media(&self, source_id: &str) -> Option<&Media> {
        self.media.iter().find(|m| m.source_id == source_id)
    }

    /// Ukuran frame klip pada skala 1 (dipakai animasi yang membesar dari tengah).
    fn frame_of(&self, clip: &Clip) -> (f64, f64) {
        let canvas = (self.output.width as f64, self.output.height as f64);
        if clip.extra.contains_key("text") || clip.extra.contains_key("shape") {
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
        let output = (self.output.width as f64, self.output.height as f64);
        self.editor
            .document()
            .to_engine_json(output, |clip| self.frame_of(clip), false)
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

    /// Salin file ke proyek lalu taruh di ujung timeline.
    fn import(&mut self, path: &Path, name: String) -> Result<String, String> {
        let extension = Path::new(&name)
            .extension()
            .or_else(|| path.extension())
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let image = IMAGE_EXTENSIONS.contains(&extension.as_str());
        if !image && !VIDEO_EXTENSIONS.contains(&extension.as_str()) {
            return Err(format!("Jenis file .{extension} belum didukung"));
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(text)?
            .as_nanos();
        let mut media = Media {
            source_id: format!("media-{stamp}"),
            display_name: name,
            extension,
            duration_us: IMAGE_US,
            kind: if image { "IMAGE" } else { "VIDEO" }.into(),
            width: 0,
            height: 0,
        };
        let target = source_path(&self.dir, &media);
        fs::copy(path, &target).map_err(|e| format!("Gagal menyalin file: {e}"))?;
        let meta = match probe(&target, image) {
            Ok(meta) => meta,
            Err(e) => {
                let _ = fs::remove_file(&target);
                return Err(e);
            }
        };
        media.width = meta.dimensions.width;
        media.height = meta.dimensions.height;
        if let Some(duration) = meta.duration.filter(|_| !image) {
            media.duration_us = duration;
        }
        self.registry.register(media.source_id.clone(), target);
        let size = (media.width as f64, media.height as f64);
        let canvas = (self.output.width as f64, self.output.height as f64);
        let (source_id, duration) = (media.source_id.clone(), media.duration_us);
        self.media.push(media);
        Ok(self
            .editor
            .add_media(&source_id, duration, false, Some((size, canvas))))
    }

    fn state(&self) -> Value {
        let doc = self.editor.document();
        let tracks: Vec<Value> = doc
            .tracks
            .iter()
            .map(|track| {
                let clips: Vec<Value> = track
                    .clips
                    .iter()
                    .map(|clip| {
                        let media = self.media(&clip.source_id);
                        let (kind, label) = if let Some(t) = clip.extra.get("text") {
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
                        json!({"id": clip.id, "start": clip.start_at, "duration": clip.duration, "kind": kind, "label": label})
                    })
                    .collect();
                json!({"id": track.id, "kind": track.kind, "clips": clips})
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
        })
    }

    /// Mengembalikan id klip yang sebaiknya dipilih.
    fn run(&mut self, command: Command) -> Result<Option<String>, String> {
        let selected = match command {
            Command::State
            | Command::VideosDir
            | Command::Open { .. }
            | Command::List { .. }
            | Command::Create { .. }
            | Command::Rename { .. }
            | Command::Remove { .. } => return Ok(None),
            Command::Import { path, name } => Some(self.import(&path, name)?),
            Command::Split { id, at } => self.editor.split(&id, at),
            Command::Delete { ids } => {
                self.editor
                    .delete(&ids.iter().map(String::as_str).collect::<Vec<_>>());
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

    fn render(&mut self, time: i64, max_side: u32) -> Result<Rendered, String> {
        if self.cache.is_none() {
            let mut project: Project = serde_json::from_str(&self.engine_json()).map_err(text)?;
            project.rebuild_index();
            self.cache = Some(project);
        }
        let project = self.cache.as_ref().expect("baru diisi");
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
            _ => {}
        }
        let project = self.project.as_mut().ok_or("belum ada proyek dibuka")?;
        let selected = project.run(command)?;
        Ok(json!({"state": project.state(), "selected": selected}))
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
}
