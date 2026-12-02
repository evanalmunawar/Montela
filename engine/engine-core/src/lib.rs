//! Montela Engine Core
//!
//! Inti engine video Montela: timeline model, compositing, dan rendering.
//! Dirancang portable — dipakai di web (via WASM), desktop (via Tauri/FFI),
//! dan mobile (via FFI) dari satu codebase yang sama.
//!
//! Lihat /docs/architecture.md untuk gambaran arsitektur lengkap.

use wasm_bindgen::prelude::*;

pub mod compositor;
pub mod keyframe;
pub mod mask;
pub mod media;
pub mod project_file;
pub mod timeline;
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
