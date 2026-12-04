//! Modul media: decode dan metadata untuk video, gambar, vektor, dan audio.
//!
//! Dipecah per jenis media ke submodule sendiri supaya tiap file tetap
//! kecil dan mudah dirawat:
//! - `source` — tipe & trait umum yang dipakai media VISUAL (video/gambar/vektor)
//! - `image` — decode foto/gambar (JPEG, PNG, WebP, dst)
//! - `vector` — rasterisasi grafik vektor (SVG) via resvg
//! - `video` — decode video (MP4/MOV/MKV, H.264/H.265/VP9) via FFmpeg
//! - `audio` — decode audio (MP3/WAV/AAC/OGG, dst) via FFmpeg, native-only
//!   (feature `ffmpeg`). Trait & tipe terpisah dari media visual (`AudioDecoder`/
//!   `AudioData`, bukan `FrameDecoder`/`Frame`) karena audio tidak punya
//!   konsep "satu frame pada satu posisi waktu" -- lihat komentar di
//!   `audio.rs`. Jalur web menangani audio di sisi JS (Web Audio API),
//!   BUKAN lewat modul ini -- lihat `docs/architecture.md`.
//! - `registry` — `SourceRegistry`, menghubungkan `source_id` di timeline ke
//!   decoder konkret yang tepat (otomatis dipilih dari ekstensi file).
//!   Scope saat ini: hanya media visual (image/vector/video) -- audio belum
//!   diintegrasikan ke registry/compositor, lihat `docs/roadmap.md`.
//!
//! Semua decoder VISUAL mengimplementasikan trait `FrameDecoder` (lihat
//! `source.rs`) supaya compositing/timeline tidak perlu tahu detail decoder
//! yang dipakai. Ini penting karena target decoder beda-beda per platform:
//! native (FFmpeg) untuk desktop, kemungkinan WebCodecs API untuk web nantinya.

pub mod audio;
pub mod image;
pub mod registry;
pub mod source;
pub mod vector;
pub mod video;

pub use audio::{AudioData, AudioDecoder, AudioError, AudioMetadata};
pub use registry::SourceRegistry;
pub use source::{Dimensions, FrameDecoder, MediaError, MediaKind, MediaMetadata};
