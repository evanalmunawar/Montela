//! Save/load `Project` ke/dari file JSON.
//!
//! File project (`.montela` secara konvensi, isinya JSON biasa) menyimpan
//! dua hal:
//! - `project`: timeline lengkap (`Project` dari `timeline.rs`)
//! - `sources`: daftar `source_id` -> path file media yang dipakai timeline
//!   ini, supaya saat project dibuka lagi, `SourceRegistry` (lihat
//!   `media/registry.rs`) bisa langsung dibangun ulang tanpa perlu
//!   mencari file media manual satu-satu.
//!
//! Path media disimpan relatif terhadap lokasi file project (bukan path
//! absolut), supaya folder project tetap bisa dipindah/dicopy ke komputer
//! lain tanpa merusak referensi ke file medianya.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::media::SourceRegistry;
use crate::timeline::Project;

/// Error yang mungkin terjadi saat menyimpan atau membuka file project.
#[derive(Debug)]
pub enum ProjectFileError {
    Io(std::io::Error),
    Json(serde_json::Error),
    /// Path media menunjuk ke lokasi yang berada di luar folder project
    /// (lihat `to_relative` di bawah) sehingga tidak bisa disimpan sebagai
    /// path relatif yang aman dipindah bersama folder project.
    SourcePathOutsideProject(PathBuf),
}

impl From<std::io::Error> for ProjectFileError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for ProjectFileError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

/// Representasi file project di disk: timeline + referensi source media.
#[derive(Debug, Serialize, Deserialize)]
struct ProjectFile {
    /// Nomor versi format file, untuk migrasi kalau skema berubah di masa depan.
    format_version: u32,
    project: Project,
    /// source_id -> path relatif (terhadap folder file project) ke file media.
    /// `BTreeMap` dipakai (bukan `HashMap`) supaya urutan key di JSON stabil
    /// antar save, membuat diff file project lebih mudah dibaca kalau
    /// nanti dipakai dengan version control.
    sources: BTreeMap<String, PathBuf>,
}

const CURRENT_FORMAT_VERSION: u32 = 1;

/// Simpan `project` beserta daftar source media-nya ke sebuah file JSON.
///
/// `sources` adalah daftar (source_id, path absolut ke file media) yang
/// dipakai project ini — biasanya diambil dari `SourceRegistry` yang sedang
/// dipakai di sesi edit saat ini.
pub fn save_project(
    path: impl AsRef<Path>,
    project: &Project,
    sources: &[(String, PathBuf)],
) -> Result<(), ProjectFileError> {
    let path = path.as_ref();
    let project_dir = path.parent().unwrap_or_else(|| Path::new("."));

    let mut relative_sources = BTreeMap::new();
    for (source_id, abs_path) in sources {
        let rel = to_relative(project_dir, abs_path)?;
        relative_sources.insert(source_id.clone(), rel);
    }

    let file = ProjectFile {
        format_version: CURRENT_FORMAT_VERSION,
        project: project.clone(),
        sources: relative_sources,
    };

    let json = serde_json::to_string_pretty(&file)?;
    fs::write(path, json)?;
    Ok(())
}

/// Buka file project JSON, mengembalikan `Project` siap pakai (dengan
/// index internal sudah direkonstruksi) dan `SourceRegistry` yang sudah
/// terisi semua source media-nya (path diresolusi relatif terhadap lokasi
/// file project, lalu dijadikan absolut).
pub fn load_project(
    path: impl AsRef<Path>,
    vector_target_size: crate::media::Dimensions,
) -> Result<(Project, SourceRegistry), ProjectFileError> {
    let path = path.as_ref();
    let project_dir = path.parent().unwrap_or_else(|| Path::new("."));

    let json = fs::read_to_string(path)?;
    let file: ProjectFile = serde_json::from_str(&json)?;

    let mut project = file.project;
    project.rebuild_index();

    let mut registry = SourceRegistry::new(vector_target_size);
    for (source_id, rel_path) in file.sources {
        registry.register(source_id, project_dir.join(rel_path));
    }

    Ok((project, registry))
}

/// Ubah path absolut menjadi relatif terhadap `base_dir`. Dipakai supaya
/// file project tidak menyimpan path absolut (yang akan rusak kalau folder
/// project dipindah ke komputer lain).
fn to_relative(base_dir: &Path, abs_path: &Path) -> Result<PathBuf, ProjectFileError> {
    pathdiff(abs_path, base_dir)
        .ok_or_else(|| ProjectFileError::SourcePathOutsideProject(abs_path.to_path_buf()))
}

/// Implementasi sederhana "path diff": hitung path relatif dari `base` ke
/// `target`, dengan asumsi keduanya sudah dalam bentuk yang sebanding
/// (absolut, atau sama-sama relatif terhadap direktori kerja yang sama).
///
/// Catatan: ini bukan tujuan untuk menangani semua kasus edge path di semua
/// OS (symlink, UNC path Windows, dst) — cukup untuk kebutuhan menyimpan
/// referensi source media di dalam/berdekatan dengan folder project.
fn pathdiff(target: &Path, base: &Path) -> Option<PathBuf> {
    let target_components: Vec<_> = target.components().collect();
    let base_components: Vec<_> = base.components().collect();

    let common_len = target_components
        .iter()
        .zip(base_components.iter())
        .take_while(|(a, b)| a == b)
        .count();

    // Tidak ada prefix yang sama sama sekali (mis. beda drive di Windows,
    // atau salah satu bukan path absolut) -> anggap tidak bisa direlasikan.
    if common_len == 0 && !base_components.is_empty() && !target_components.is_empty() {
        // Masih mungkin valid jika salah satunya root ("/"), jadi hanya
        // tolak kalau benar-benar tidak ada overlap sama sekali dan
        // keduanya adalah absolute path yang berbeda total.
        if base.is_absolute() && target.is_absolute() && base_components[0] != target_components[0]
        {
            return None;
        }
    }

    let mut result = PathBuf::new();
    for _ in &base_components[common_len..] {
        result.push("..");
    }
    for comp in &target_components[common_len..] {
        result.push(comp.as_os_str());
    }

    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{Clip, Track, TrackKind};

    fn sample_project() -> Project {
        let mut project = Project::new("Test Project");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "photo", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(track);
        project
    }

    #[test]
    fn save_then_load_round_trips_project_data() {
        let dir = std::env::temp_dir().join("montela_test_project_roundtrip");
        fs::create_dir_all(&dir).unwrap();
        let project_path = dir.join("test.montela");
        let photo_path = dir.join("assets").join("photo.png");
        fs::create_dir_all(photo_path.parent().unwrap()).unwrap();
        fs::write(&photo_path, b"fake png bytes").unwrap();

        let project = sample_project();
        save_project(
            &project_path,
            &project,
            &[("photo".to_string(), photo_path.clone())],
        )
        .unwrap();

        let (loaded_project, registry) = load_project(
            &project_path,
            crate::media::Dimensions {
                width: 100,
                height: 100,
            },
        )
        .unwrap();

        assert_eq!(loaded_project.name, "Test Project");
        assert_eq!(loaded_project.tracks().len(), 1);
        assert_eq!(loaded_project.tracks()[0].clips().len(), 1);
        assert_eq!(loaded_project.tracks()[0].clips()[0].source_id, "photo");
        assert!(registry.contains("photo"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_rebuilds_track_index_so_track_mut_works() {
        let dir = std::env::temp_dir().join("montela_test_project_index_rebuild");
        fs::create_dir_all(&dir).unwrap();
        let project_path = dir.join("test.montela");

        let project = sample_project();
        save_project(&project_path, &project, &[]).unwrap();

        let (mut loaded_project, _registry) = load_project(
            &project_path,
            crate::media::Dimensions {
                width: 100,
                height: 100,
            },
        )
        .unwrap();

        // Kalau track_index tidak direkonstruksi, track_mut akan selalu
        // gagal walau track "t1" jelas ada di file yang baru di-load.
        let track = loaded_project.track_mut("t1");
        assert!(
            track.is_ok(),
            "track_index seharusnya direkonstruksi saat load"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn source_paths_are_stored_relative_to_project_file() {
        let dir = std::env::temp_dir().join("montela_test_project_relative_path");
        fs::create_dir_all(&dir).unwrap();
        let project_path = dir.join("test.montela");
        let photo_path = dir.join("assets").join("photo.png");
        fs::create_dir_all(photo_path.parent().unwrap()).unwrap();
        fs::write(&photo_path, b"fake png bytes").unwrap();

        let project = sample_project();
        save_project(
            &project_path,
            &project,
            &[("photo".to_string(), photo_path)],
        )
        .unwrap();

        let raw_json = fs::read_to_string(&project_path).unwrap();
        // Path di dalam file JSON harus relatif ("assets/photo.png"),
        // bukan path absolut penuh (yang akan rusak kalau folder dipindah).
        assert!(raw_json.contains("assets"));
        assert!(!raw_json.contains(dir.to_str().unwrap()));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_fails_gracefully_for_nonexistent_file() {
        let result = load_project(
            "/tmp/montela-test-does-not-exist.montela",
            crate::media::Dimensions {
                width: 100,
                height: 100,
            },
        );
        assert!(matches!(result, Err(ProjectFileError::Io(_))));
    }

    /// Regresi penting: file project yang disimpan SEBELUM field `transform`
    /// ditambahkan ke `Clip` harus tetap bisa dibuka. Tanpa `#[serde(default)]`
    /// pada field itu, file lama ini akan gagal deserialize dan project
    /// pengguna yang sudah ada jadi tidak bisa dibuka lagi.
    #[test]
    fn load_handles_old_format_file_without_transform_field() {
        let dir = std::env::temp_dir().join("montela_test_project_old_format");
        fs::create_dir_all(&dir).unwrap();
        let project_path = dir.join("old.montela");

        // JSON ini meniru persis file yang dihasilkan sebelum field
        // `transform` ada di Clip — sengaja ditulis manual, bukan lewat
        // save_project(), supaya benar-benar mensimulasikan file lama.
        let old_format_json = r#"{
            "format_version": 1,
            "project": {
                "name": "Old Project",
                "tracks": [
                    {
                        "id": "t1",
                        "kind": "Video",
                        "name": "Video 1",
                        "clips": [
                            {
                                "id": "c1",
                                "source_id": "photo",
                                "start_at": 0,
                                "duration": 1000,
                                "source_in": 0
                            }
                        ]
                    }
                ]
            },
            "sources": {}
        }"#;
        fs::write(&project_path, old_format_json).unwrap();

        let result = load_project(
            &project_path,
            crate::media::Dimensions {
                width: 100,
                height: 100,
            },
        );
        let (project, _registry) = result.expect("file format lama harus tetap bisa di-load");
        let clip = &project.tracks()[0].clips()[0];
        // Transform yang hilang dari JSON harus terisi default (identity),
        // bukan menyebabkan error atau nilai yang tidak terduga.
        assert_eq!(clip.transform, crate::timeline::Transform::identity());
        // Field `speed` juga belum ada di format lama ini (ditambahkan
        // belakangan setelah `transform`) — harus terisi default 1.0x
        // konstan, bukan menyebabkan error deserialize.
        assert_eq!(clip.speed.value_at(0), Some(1.0));
        // Field `mask` (ditambahkan paling belakangan) juga belum ada di
        // format lama ini — harus terisi default None (clip tampil penuh
        // tanpa masking), bukan menyebabkan error deserialize.
        assert_eq!(clip.mask, None);
        // Field `group_id` (ditambahkan paling belakangan dari semuanya)
        // juga belum ada di format lama ini — harus terisi default None
        // (clip tidak tergabung grup apapun), bukan menyebabkan error
        // deserialize.
        assert_eq!(clip.group_id, None);

        let _ = fs::remove_dir_all(&dir);
    }
}
