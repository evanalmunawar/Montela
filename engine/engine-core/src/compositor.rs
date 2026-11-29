//! Compositing: menggabungkan frame dari beberapa track pada satu posisi
//! waktu tertentu menjadi satu frame output.
//!
//! Alur kerja compositor:
//! 1. Untuk posisi waktu `t`, cari clip yang aktif di tiap track (lihat `timeline.rs`)
//! 2. Decode frame dari masing-masing clip yang aktif, lewat `FrameDecoder`-nya
//! 3. Gabungkan (blend) frame-frame itu dari track paling bawah ke atas
//!
//! Compositor tidak tahu dan tidak peduli jenis decoder yang dipakai
//! (image/vector/video) — ia hanya bergantung pada trait `FrameDecoder`.
//! Pencarian decoder per `source_id` diserahkan ke pemanggil lewat
//! trait `SourceResolver`, supaya compositor ini tetap independen dari
//! cara project menyimpan koleksi source media-nya.

use crate::media::source::{Dimensions, Frame, FrameDecoder, MediaError};
use crate::timeline::{Clip, Project, TimeUs};

/// Menyediakan akses ke `FrameDecoder` berdasarkan `source_id` sebuah clip.
///
/// Diimplementasikan oleh pemanggil (mis. sesuatu yang menyimpan koleksi
/// `ImageDecoder`/`VectorDecoder`/dst per project), bukan oleh compositor
/// itu sendiri — supaya compositor tidak perlu tahu bagaimana source media
/// disimpan atau di-cache.
pub trait SourceResolver {
    fn resolve(&mut self, source_id: &str) -> Option<&mut dyn FrameDecoder>;
}

/// Error yang mungkin terjadi saat compositing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompositeError {
    /// Decoder untuk source_id milik sebuah clip tidak ditemukan lewat SourceResolver.
    SourceNotResolved { source_id: String },
    /// Decode frame dari source gagal.
    Decode(MediaError),
}

/// Compositor: merender satu posisi waktu timeline menjadi satu frame output.
pub struct Compositor {
    pub output_size: Dimensions,
}

impl Compositor {
    pub fn new(output_size: Dimensions) -> Self {
        Self { output_size }
    }

    /// Render frame output pada posisi waktu `position` di dalam `project`.
    ///
    /// Track dengan index lebih rendah di-render lebih dulu (di "bawah"),
    /// track berikutnya ditumpuk (alpha blend) di atasnya — konvensi umum
    /// video editor (mirip urutan layer di Photoshop/After Effects).
    pub fn render_at(
        &self,
        project: &Project,
        position: TimeUs,
        resolver: &mut dyn SourceResolver,
    ) -> Result<Frame, CompositeError> {
        let mut canvas = blank_canvas(self.output_size);

        for track in project.tracks() {
            let Some(clip) = active_clip_at(track.clips(), position) else {
                continue;
            };

            let decoder = resolver
                .resolve(&clip.source_id)
                .ok_or_else(|| CompositeError::SourceNotResolved {
                    source_id: clip.source_id.clone(),
                })?;

            // Posisi dalam source media = posisi di timeline dikurangi start_at
            // clip, ditambah titik trim in dari source aslinya.
            let source_position = (position - clip.start_at) + clip.source_in;
            let frame = decoder
                .decode_at(source_position)
                .map_err(CompositeError::Decode)?;

            blend_onto(&mut canvas, &frame);
        }

        Ok(canvas)
    }
}

/// Cari clip yang aktif (mencakup `position`) di dalam sebuah track.
/// Karena `Track::add_clip` menolak overlap, paling banyak ada satu clip aktif.
fn active_clip_at(clips: &[Clip], position: TimeUs) -> Option<&Clip> {
    clips
        .iter()
        .find(|c| position >= c.start_at && position < c.end_at())
}

/// Buat canvas kosong (transparan penuh) berukuran tertentu.
fn blank_canvas(size: Dimensions) -> Frame {
    let pixel_count = size.width as usize * size.height as usize;
    Frame {
        dimensions: size,
        rgba: vec![0u8; pixel_count * 4],
    }
}

/// Blend `overlay` ke atas `canvas` memakai alpha blending standar (source-over).
/// Jika ukuran `overlay` tidak sama dengan `canvas`, overlay diposisikan di
/// pojok kiri-atas dan bagian yang melebihi batas canvas diabaikan.
fn blend_onto(canvas: &mut Frame, overlay: &Frame) {
    let cw = canvas.dimensions.width as usize;
    let ch = canvas.dimensions.height as usize;
    let ow = overlay.dimensions.width as usize;
    let oh = overlay.dimensions.height as usize;

    let copy_h = oh.min(ch);
    let copy_w = ow.min(cw);

    for y in 0..copy_h {
        for x in 0..copy_w {
            let src_idx = (y * ow + x) * 4;
            let dst_idx = (y * cw + x) * 4;

            let src_a = overlay.rgba[src_idx + 3] as f32 / 255.0;
            if src_a <= 0.0 {
                continue;
            }

            for channel in 0..3 {
                let src_c = overlay.rgba[src_idx + channel] as f32;
                let dst_c = canvas.rgba[dst_idx + channel] as f32;
                // source-over: out = src*a + dst*(1-a)
                canvas.rgba[dst_idx + channel] = (src_c * src_a + dst_c * (1.0 - src_a)).round() as u8;
            }

            let dst_a = canvas.rgba[dst_idx + 3] as f32 / 255.0;
            let out_a = src_a + dst_a * (1.0 - src_a);
            canvas.rgba[dst_idx + 3] = (out_a * 255.0).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::source::{MediaKind, MediaMetadata};
    use crate::timeline::{Track, TrackKind};
    use std::collections::HashMap;

    /// Decoder palsu untuk testing: selalu mengembalikan frame solid warna tertentu.
    struct SolidColorDecoder {
        size: Dimensions,
        rgba: [u8; 4],
    }

    impl FrameDecoder for SolidColorDecoder {
        fn metadata(&self) -> Result<MediaMetadata, MediaError> {
            Ok(MediaMetadata {
                kind: MediaKind::Image,
                dimensions: self.size,
                duration: None,
                frame_rate: None,
            })
        }

        fn decode_at(&mut self, _position: TimeUs) -> Result<Frame, MediaError> {
            let pixel_count = self.size.width as usize * self.size.height as usize;
            let mut rgba = Vec::with_capacity(pixel_count * 4);
            for _ in 0..pixel_count {
                rgba.extend_from_slice(&self.rgba);
            }
            Ok(Frame { dimensions: self.size, rgba })
        }
    }

    /// SourceResolver sederhana berbasis HashMap untuk testing.
    struct TestResolver {
        decoders: HashMap<String, SolidColorDecoder>,
    }

    impl SourceResolver for TestResolver {
        fn resolve(&mut self, source_id: &str) -> Option<&mut dyn FrameDecoder> {
            self.decoders
                .get_mut(source_id)
                .map(|d| d as &mut dyn FrameDecoder)
        }
    }

    fn size() -> Dimensions {
        Dimensions { width: 4, height: 4 }
    }

    #[test]
    fn render_at_returns_transparent_canvas_when_no_clip_active() {
        let project = Project::new("Empty");
        let compositor = Compositor::new(size());
        let mut resolver = TestResolver { decoders: HashMap::new() };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        assert_eq!(frame.dimensions, size());
        assert!(frame.rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn render_at_returns_single_track_frame_unblended() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track.add_clip(Clip::new("c1", "red", 0, 1_000).unwrap()).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder { size: size(), rgba: [255, 0, 0, 255] },
            )]),
        };

        let frame = compositor.render_at(&project, 500, &mut resolver).unwrap();
        assert_eq!(&frame.rgba[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn render_at_blends_top_track_over_bottom_track() {
        let mut project = Project::new("Test");

        let mut bottom = Track::new("t1", TrackKind::Video, "Bottom");
        bottom.add_clip(Clip::new("c1", "red", 0, 1_000).unwrap()).unwrap();
        project.add_track(bottom);

        let mut top = Track::new("t2", TrackKind::Video, "Top");
        top.add_clip(Clip::new("c2", "blue-half", 0, 1_000).unwrap()).unwrap();
        project.add_track(top);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([
                ("red".to_string(), SolidColorDecoder { size: size(), rgba: [255, 0, 0, 255] }),
                // Biru dengan alpha 50% — hasil blend harus campuran merah+biru.
                ("blue-half".to_string(), SolidColorDecoder { size: size(), rgba: [0, 0, 255, 128] }),
            ]),
        };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        // Alpha 128/255 ~= 0.502. out_r = 0*0.502 + 255*0.498 ~= 127
        //                         out_b = 255*0.502 + 0*0.498 ~= 128
        let r = frame.rgba[0];
        let b = frame.rgba[2];
        assert!((120..=135).contains(&r), "unexpected red channel: {r}");
        assert!((120..=135).contains(&b), "unexpected blue channel: {b}");
    }

    #[test]
    fn render_at_skips_clips_outside_position() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track.add_clip(Clip::new("c1", "red", 0, 1_000).unwrap()).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder { size: size(), rgba: [255, 0, 0, 255] },
            )]),
        };

        // Posisi 2000 di luar durasi clip (0..1000) -> canvas tetap transparan.
        let frame = compositor.render_at(&project, 2_000, &mut resolver).unwrap();
        assert!(frame.rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn render_at_errors_when_source_not_resolved() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track.add_clip(Clip::new("c1", "missing", 0, 1_000).unwrap()).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver { decoders: HashMap::new() };

        let result = compositor.render_at(&project, 0, &mut resolver);
        match result {
            Err(CompositeError::SourceNotResolved { source_id }) => {
                assert_eq!(source_id, "missing");
            }
            other => panic!("expected SourceNotResolved error, got {other:?}"),
        }
    }

    /// Test integrasi end-to-end: timeline + SourceRegistry + file media asli
    /// (PNG & SVG di disk) + compositor, semuanya jalan bersama tanpa mock.
    /// Ini yang membuktikan "vector/image overlay integration" beneran bekerja,
    /// bukan cuma lewat decoder palsu seperti test-test di atas.
    #[test]
    fn render_at_composites_real_image_and_svg_overlay_end_to_end() {
        use crate::media::SourceRegistry;
        use std::fs;

        let png_path = std::env::temp_dir().join("montela_test_e2e_photo.png");
        let svg_path = std::env::temp_dir().join("montela_test_e2e_watermark.svg");

        // Background: foto solid hijau.
        let img = ::image::RgbaImage::from_pixel(4, 4, ::image::Rgba([0, 255, 0, 255]));
        img.save(&png_path).unwrap();

        // Overlay: watermark SVG merah setengah transparan (mensimulasikan logo).
        fs::write(
            &svg_path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="#ff0000" fill-opacity="0.5"/></svg>"##,
        )
        .unwrap();

        let mut registry = SourceRegistry::new(size());
        registry.register("photo", &png_path);
        registry.register("watermark", &svg_path);

        let mut project = Project::new("E2E");

        let mut bottom = Track::new("t1", TrackKind::Video, "Background");
        bottom.add_clip(Clip::new("c1", "photo", 0, 1_000).unwrap()).unwrap();
        project.add_track(bottom);

        let mut top = Track::new("t2", TrackKind::Video, "Watermark");
        top.add_clip(Clip::new("c2", "watermark", 0, 1_000).unwrap()).unwrap();
        project.add_track(top);

        let compositor = Compositor::new(size());
        let frame = compositor.render_at(&project, 500, &mut registry).unwrap();

        // Latar hijau solid di-blend dengan watermark merah 50% opacity:
        // hasil harus campuran hijau+merah, bukan hijau murni atau merah murni.
        let r = frame.rgba[0];
        let g = frame.rgba[1];
        assert!(r > 100, "watermark merah seharusnya terlihat, red channel: {r}");
        assert!(g > 100, "background hijau seharusnya masih terlihat, green channel: {g}");

        let _ = fs::remove_file(&png_path);
        let _ = fs::remove_file(&svg_path);
    }
}
