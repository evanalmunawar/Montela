//! Logika editing Montela, dipindah dari editor Android (Kotlin) supaya semua
//! UI (Flutter: Android/Linux/Windows) memakai aturan yang sama.
//!
//! Hanya mengurus waktu dan susunan. Properti klip yang tidak disentuh di sini
//! (teks, bentuk, efek, `ui_*`) dibawa utuh lewat [`Clip::extra`], jadi proyek
//! lama tidak kehilangan data saat dibuka lalu disimpan.
//!
//! Belum dipindah: baking animasi (`transform`, `style`, `fill`, `reveal`) dan
//! pergeseran keyframe teks/gaya/isi/bentuk saat klip dipotong.

mod edit;
mod history;
mod layout;
mod model;

pub use edit::{Editor, MIN_CLIP_US};
pub use layout::{display_tracks, move_to_row, move_track, place_clip, push_overlaps, replace_and_close, snap_delta};
pub use model::{Clip, Document, Track};

#[cfg(test)]
mod tests;
