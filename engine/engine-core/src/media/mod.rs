//! Modul media: decode dan metadata untuk video, gambar, dan vektor.
//!
//! Dipecah per jenis media ke submodule sendiri supaya tiap file tetap
//! kecil dan mudah dirawat:
//! - `source` — tipe & trait umum yang dipakai semua jenis media
//! - `image` — decode foto/gambar (JPEG, PNG, WebP, dst)
//! - `vector` — rasterisasi grafik vektor (SVG) via resvg
//! - `video` — decode video (MP4/MOV/MKV, H.264/H.265/VP9) via FFmpeg
//! - `registry` — `SourceRegistry`, menghubungkan `source_id` di timeline ke
//!   decoder konkret yang tepat (otomatis dipilih dari ekstensi file)
//!
//! Semua decoder mengimplementasikan trait `FrameDecoder` (lihat `source.rs`)
//! supaya compositing/timeline tidak perlu tahu detail decoder yang dipakai.
//! Ini penting karena target decoder beda-beda per platform: native (FFmpeg)
//! untuk desktop, kemungkinan WebCodecs API untuk web nantinya.

pub mod image;
pub mod registry;
pub mod source;
pub mod vector;
pub mod video;

pub use registry::SourceRegistry;
pub use source::{Dimensions, FrameDecoder, MediaError, MediaKind, MediaMetadata};
