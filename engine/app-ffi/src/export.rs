//! Ekspor proyek ke MP4 (H.264 + AAC), dengan progress dan pembatalan.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use std::io::Write;

use montela_engine_core::compositor::Compositor;
use montela_engine_core::media::{Dimensions, SourceRegistry};
use serde::Deserialize;
use serde_json::json;

use crate::sound::Snapshot;

#[derive(Debug, Deserialize)]
pub struct ExportRequest {
    /// Folder tujuan.
    pub dir: PathBuf,
    /// Nama file tanpa ekstensi.
    pub name: String,
    /// Sisi pendek video, misal 720 atau 1080.
    pub short_side: u32,
    pub fps: u32,
    /// "video" (MP4), "audio" (MP3), atau "frames" (ZIP gambar).
    #[serde(default)]
    pub kind: Kind,
    #[serde(default = "default_kbps")]
    pub kbps: u32,
    /// Format gambar ZIP: PNG, selain itu JPG.
    #[serde(default)]
    pub png: bool,
    /// Rentang ZIP dalam mikrodetik.
    #[serde(default)]
    pub from: i64,
    #[serde(default)]
    pub to: Option<i64>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Video,
    Audio,
    Frames,
}

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Kind::Video => "mp4",
            Kind::Audio => "mp3",
            Kind::Frames => "zip",
        }
    }
}

fn default_kbps() -> u32 {
    192
}

#[derive(Default)]
pub struct Exporter {
    running: AtomicBool,
    cancel: AtomicBool,
    /// 0-1000.
    progress: AtomicU32,
}

/// Ukuran hasil: rasio proyek, sisi pendek `short_side`, genap untuk YUV420.
fn output_size(project: Dimensions, short_side: u32) -> Dimensions {
    let scale = short_side as f64 / project.width.min(project.height).max(1) as f64;
    let even = |v: u32| ((v as f64 * scale / 2.0).round() as u32 * 2).max(2);
    Dimensions {
        width: even(project.width),
        height: even(project.height),
    }
}

/// Buang karakter yang dilarang di nama file.
fn file_stem(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean: String = clean.trim_matches([' ', '.']).chars().take(80).collect();
    if clean.is_empty() {
        "Montela".into()
    } else {
        clean
    }
}

/// `nama.mp4`, `nama (2).mp4`, ... yang belum ada.
fn free_path(dir: &Path, stem: &str, extension: &str) -> PathBuf {
    (1..)
        .map(|n| {
            dir.join(if n == 1 {
                format!("{stem}.{extension}")
            } else {
                format!("{stem} ({n}).{extension}")
            })
        })
        .find(|path| !path.exists())
        .expect("deret tak berhingga")
}

impl Exporter {
    pub fn reset(&self) {
        self.cancel.store(false, Ordering::SeqCst);
        self.progress.store(0, Ordering::SeqCst);
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn progress(&self) -> u32 {
        self.progress.load(Ordering::SeqCst)
    }

    pub fn call(&self, snapshot: Result<Snapshot, String>, request: &str) -> String {
        let result = serde_json::from_str::<ExportRequest>(request)
            .map_err(|e| e.to_string())
            .and_then(|request| self.run(snapshot?, &request));
        match result {
            Ok(Some(path)) => json!({"ok": true, "path": path}),
            Ok(None) => json!({"ok": true, "cancelled": true}),
            Err(error) => json!({"ok": false, "error": error}),
        }
        .to_string()
    }

    /// `None` = dibatalkan.
    fn run(&self, snapshot: Snapshot, request: &ExportRequest) -> Result<Option<PathBuf>, String> {
        if !(1..=120).contains(&request.fps) || !(144..=4320).contains(&request.short_side) {
            return Err("pengaturan ekspor tidak sah".into());
        }
        if snapshot.project.duration() <= 0 {
            return Err("timeline masih kosong".into());
        }
        if self.running.swap(true, Ordering::SeqCst) {
            return Err("masih ada ekspor yang berjalan".into());
        }
        let result = self.write(snapshot, request);
        self.running.store(false, Ordering::SeqCst);
        result
    }

    fn write(
        &self,
        snapshot: Snapshot,
        request: &ExportRequest,
    ) -> Result<Option<PathBuf>, String> {
        fs::create_dir_all(&request.dir)
            .map_err(|e| format!("Folder tujuan tidak bisa dibuat: {e}"))?;
        let stem = file_stem(&request.name);
        // Ditulis ke file sementara supaya hasil setengah jadi tidak tertinggal.
        let extension = request.kind.extension();
        let partial = request.dir.join(format!("{stem}.part.{extension}"));
        let finished = match request.kind {
            Kind::Video => self.encode(snapshot, request, &partial),
            Kind::Audio => self.encode_audio(snapshot, request, &partial),
            Kind::Frames => self.write_frames(snapshot, request, &partial),
        };
        if self.cancel.load(Ordering::SeqCst) {
            let _ = fs::remove_file(&partial);
            return Ok(None);
        }
        if let Err(error) = finished {
            let _ = fs::remove_file(&partial);
            return Err(error);
        }
        let target = free_path(&request.dir, &stem, extension);
        fs::rename(&partial, &target).map_err(|e| e.to_string())?;
        self.progress.store(1000, Ordering::SeqCst);
        Ok(Some(target))
    }

    /// Satu gambar per frame dalam rentang, disimpan tanpa kompresi ulang di ZIP.
    fn write_frames(
        &self,
        snapshot: Snapshot,
        request: &ExportRequest,
        path: &Path,
    ) -> Result<(), String> {
        let size = output_size(snapshot.output, request.short_side);
        let scale = size.width as f64 / snapshot.output.width.max(1) as f64;
        let mut registry = SourceRegistry::new(snapshot.output);
        for (id, file) in &snapshot.media {
            registry.register(id.clone(), file.clone());
        }
        let duration = snapshot.project.duration();
        let from = request.from.clamp(0, duration - 1);
        let to = request.to.unwrap_or(duration).clamp(from + 1, duration);
        let step = 1_000_000.0 / request.fps as f64;
        let count = ((to - from) as f64 / step).ceil().max(1.0) as u64;

        let file = fs::File::create(path).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let compositor = Compositor::preview(snapshot.output, scale);
        for n in 0..count {
            if self.cancel.load(Ordering::SeqCst) {
                return Ok(());
            }
            let time = from + (n as f64 * step) as i64;
            let frame = compositor
                .render_at(&snapshot.project, time, &mut registry)
                .map_err(|e| format!("{e:?}"))?;
            let image = image::RgbaImage::from_raw(
                frame.dimensions.width,
                frame.dimensions.height,
                frame.rgba,
            )
            .ok_or("frame rusak")?;
            let mut bytes = std::io::Cursor::new(Vec::new());
            let (extension, written) = if request.png {
                ("png", image.write_to(&mut bytes, image::ImageFormat::Png))
            } else {
                let rgb = image::DynamicImage::ImageRgba8(image).to_rgb8();
                ("jpg", rgb.write_to(&mut bytes, image::ImageFormat::Jpeg))
            };
            written.map_err(|e| e.to_string())?;
            zip.start_file(format!("frame_{:05}.{extension}", n + 1), options)
                .map_err(|e| e.to_string())?;
            zip.write_all(bytes.get_ref()).map_err(|e| e.to_string())?;
            self.progress
                .store(((n + 1) * 990 / count) as u32, Ordering::SeqCst);
        }
        zip.finish().map_err(|e| e.to_string())?;
        Ok(())
    }

    #[cfg(feature = "ffmpeg")]
    fn encode_audio(
        &self,
        snapshot: Snapshot,
        request: &ExportRequest,
        path: &Path,
    ) -> Result<(), String> {
        use montela_engine_core::export::export_mp3;

        let mut registry = SourceRegistry::new(snapshot.output);
        for (id, file) in &snapshot.media {
            registry.register(id.clone(), file.clone());
        }
        let mut on_progress = |done: u64, total: u64| {
            self.progress
                .store((done * 990 / total.max(1)) as u32, Ordering::SeqCst);
            !self.cancel.load(Ordering::SeqCst)
        };
        export_mp3(
            &snapshot.project,
            path,
            request.kbps.clamp(64, 320),
            &mut registry,
            Some(&mut on_progress),
        )
        .map_err(|e| e.to_string())
    }

    #[cfg(not(feature = "ffmpeg"))]
    fn encode_audio(
        &self,
        _snapshot: Snapshot,
        _request: &ExportRequest,
        _path: &Path,
    ) -> Result<(), String> {
        Err("Build ini tanpa FFmpeg, tidak bisa ekspor".into())
    }

    #[cfg(feature = "ffmpeg")]
    fn encode(
        &self,
        snapshot: Snapshot,
        request: &ExportRequest,
        path: &Path,
    ) -> Result<(), String> {
        use montela_engine_core::export::{export_from, ExportSettings};

        if self.cancel.load(Ordering::SeqCst) {
            return Ok(());
        }
        let mut registry = SourceRegistry::new(snapshot.output);
        for (id, file) in &snapshot.media {
            registry.register(id.clone(), file.clone());
        }
        let mut audio = registry.fork_for_audio();
        let settings = ExportSettings {
            output_size: output_size(snapshot.output, request.short_side),
            fps: request.fps,
            output_path: path.to_path_buf(),
        };
        let mut on_progress = |done: u64, total: u64| {
            // Sisa 1% untuk menulis suara dan menutup file.
            self.progress
                .store((done * 990 / total.max(1)) as u32, Ordering::SeqCst);
            !self.cancel.load(Ordering::SeqCst)
        };
        export_from(
            &snapshot.project,
            snapshot.output,
            &settings,
            &mut registry,
            &mut audio,
            Some(&mut on_progress),
        )
        .map_err(|e| e.to_string())
    }

    #[cfg(not(feature = "ffmpeg"))]
    fn encode(
        &self,
        _snapshot: Snapshot,
        _request: &ExportRequest,
        _path: &Path,
    ) -> Result<(), String> {
        Err("Build ini tanpa FFmpeg, tidak bisa ekspor".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_even_and_keep_ratio() {
        let portrait = Dimensions {
            width: 1080,
            height: 1920,
        };
        assert_eq!(
            output_size(portrait, 720),
            Dimensions {
                width: 720,
                height: 1280
            }
        );
        assert_eq!(
            output_size(
                Dimensions {
                    width: 1920,
                    height: 1080
                },
                721
            )
            .height,
            722
        );
    }
}
