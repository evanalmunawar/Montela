//! Montela Engine Core
//!
//! Inti engine video Montela: timeline model, compositing, dan rendering.
//! Dirancang portable — dipakai di web (via WASM), desktop (via Tauri/FFI),
//! dan mobile (via FFI) dari satu codebase yang sama.
//!
//! Lihat /docs/architecture.md untuk gambaran arsitektur lengkap.

use wasm_bindgen::prelude::*;

pub mod audio_fx;
pub mod audio_mixer;
pub mod chroma;
pub mod compositor;
// Export project jadi file video (MP4 H.264+AAC) -- native only (butuh
// filesystem + encoder FFmpeg), sama pola seperti project_file.rs.
pub mod effects;
#[cfg(not(target_arch = "wasm32"))]
pub mod export;
pub mod fill;
pub mod grade;
pub mod keyframe;
pub mod layer_style;
pub mod mask;
pub mod media;
// Save/load Project ke/dari file JSON di disk, lewat path relatif/absolut
// (std::fs penuh). Native only -- browser tidak punya filesystem, dan di
// WASM pemanggilan SourceRegistry::register (path, juga native-only) di
// dalam modul ini akan gagal compile. Untuk web, lihat wasm_api.rs
// (loadProjectJson/projectJson lewat string JSON + registerSource lewat
// bytes in-memory).
#[cfg(not(target_arch = "wasm32"))]
pub mod project_file;
pub mod rig;
pub mod timeline;
pub mod transition;
pub mod wasm_api;

/// Placeholder: mengembalikan versi engine saat ini.
/// Akan diganti dengan API nyata (timeline, clip, render) seiring progress.
#[wasm_bindgen]
pub fn engine_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_not_empty() {
        assert!(!engine_version().is_empty());
    }
}
