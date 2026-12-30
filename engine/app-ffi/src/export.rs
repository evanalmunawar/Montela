//! Ekspor proyek ke MP4 (H.264 + AAC), dengan progress dan pembatalan.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[cfg(any(feature = "ffmpeg", test))]
use montela_engine_core::media::Dimensions;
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
}

#[derive(Default)]
pub struct Exporter {
    running: AtomicBool,
    cancel: AtomicBool,
    /// 0-1000.
    progress: AtomicU32,
}

/// Ukuran hasil: rasio proyek, sisi pendek `short_side`, genap untuk YUV420.
#[cfg(any(feature = "ffmpeg", test))]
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
fn free_path(dir: &Path, stem: &str) -> PathBuf {
    (1..)
        .map(|n| {
            dir.join(if n == 1 {
                format!("{stem}.mp4")
            } else {
                format!("{stem} ({n}).mp4")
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
        let partial = request.dir.join(format!("{stem}.part.mp4"));
        let finished = self.encode(snapshot, request, &partial);
        if self.cancel.load(Ordering::SeqCst) {
            let _ = fs::remove_file(&partial);
            return Ok(None);
        }
        if let Err(error) = finished {
            let _ = fs::remove_file(&partial);
            return Err(error);
        }
        let target = free_path(&request.dir, &stem);
        fs::rename(&partial, &target).map_err(|e| e.to_string())?;
        self.progress.store(1000, Ordering::SeqCst);
        Ok(Some(target))
    }

    #[cfg(feature = "ffmpeg")]
    fn encode(
        &self,
        snapshot: Snapshot,
        request: &ExportRequest,
        path: &Path,
    ) -> Result<(), String> {
        use montela_engine_core::export::{export_from, ExportSettings};
        use montela_engine_core::media::SourceRegistry;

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
