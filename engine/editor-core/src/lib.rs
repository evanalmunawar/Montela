//! Logika editing Montela, dipindah dari editor Android (Kotlin) supaya semua
//! UI (Flutter: Android/Linux/Windows) memakai aturan yang sama.
//!
//! Hanya mengurus waktu dan susunan. Properti klip yang tidak disentuh di sini
//! (teks, bentuk, efek, `ui_*`) dibawa utuh lewat [`Clip::extra`], jadi proyek
//! lama tidak kehilangan data saat dibuka lalu disimpan.
//!
//! Field engine (`transform`, `volume`, `style`, `fill`, `reveal`) diturunkan
//! dari `ui_*` lewat [`Document::to_engine_json`].

mod bake;
mod curve;
mod edit;
mod history;
mod layout;
mod model;
mod motion;
mod ops;

pub use edit::{Editor, MIN_CLIP_US};
pub use layout::{
    display_tracks, move_to_row, move_track, place_clip, push_overlaps, replace_and_close,
    snap_delta,
};
pub use model::{Clip, Document, Track};
pub use motion::{map_poses, pose_at, Canvas, Pose};
pub use ops::STYLE_PARTS;

#[cfg(test)]
mod tests;
