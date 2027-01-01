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
//!
//! Catatan: modul ini HANYA menangani visual (video/image/teks). Mixdown
//! audio tidak ada di engine Rust ini -- dikerjakan di sisi web/TypeScript
//! (lihat `audioMixdown.ts`/`audioPlaybackScheduler.ts`), karena itu
//! `Track::muted` sengaja TIDAK dicek di `render_at` (hanya `Track::hidden`
//! yang relevan untuk compositing visual).

use rayon::prelude::*;

use crate::chroma::apply_chroma_key;
use crate::effects::{apply_effects, resolve_effects, ResolvedEffects};
use crate::mask::{apply_mask, evaluate_mask, Mask};
use crate::media::shape::render_shape_layer_at;
use crate::media::source::{Dimensions, Frame, FrameDecoder, MediaError};
use std::sync::Mutex;

use crate::fill::{apply_fill, apply_media_fill, bounds, cover_scale, Fill, FillKind};
use crate::layer_style::apply_layer_style;
use crate::media::text::{font_generation, render_text_layer_at};
use crate::timeline::{
    Background, BlendMode, Clip, Framing, Project, ShapeLayer, TextLayer, TimeUs, Transform,
};
use crate::transition::{transition_progress, TransitionIn};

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
    /// Skala render preview (1.0 = penuh). Posisi & skala clip ikut dikalikan
    /// supaya komposisi preview identik dengan export.
    preview_scale: f64,
    /// Ukuran komposisi penuh; layer teks selalu dirender di ukuran ini.
    full_size: Dimensions,
}

impl Compositor {
    pub fn new(output_size: Dimensions) -> Self {
        Self {
            output_size,
            preview_scale: 1.0,
            full_size: output_size,
        }
    }

    /// Compositor preview: kanvas `full_size * scale`.
    pub fn preview(full_size: Dimensions, scale: f64) -> Self {
        let shrink = |v: u32| ((v as f64 * scale).round() as u32).max(1);
        let output_size = Dimensions {
            width: shrink(full_size.width),
            height: shrink(full_size.height),
        };
        Self {
            output_size,
            preview_scale: scale,
            full_size,
        }
    }

    /// Komposisi `full_size` yang dirender ke ukuran `output_size` (rasio sama),
    /// mis. export 720p dari project 1080p.
    pub fn scaled(full_size: Dimensions, output_size: Dimensions) -> Self {
        let preview_scale = output_size.width as f64 / full_size.width.max(1) as f64;
        Self {
            output_size,
            preview_scale,
            full_size,
        }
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
        fill_background(&mut canvas, project.background);
        // Disimpan hanya kalau ada Mask/Exclude: yang dibuang kembali ke latar.
        let masking = project.tracks().iter().any(|track| {
            !track.hidden
                && track
                    .clips()
                    .iter()
                    .any(|clip| matches!(clip.blend, BlendMode::Mask | BlendMode::Exclude))
        });
        let backdrop = masking.then(|| canvas.clone());

        for track in project.tracks() {
            // Track disembunyikan (`hidden`): di-skip seluruhnya dari
            // compositing, seolah-olah tidak ada -- berlaku untuk preview
            // MAUPUN export, karena keduanya sama-sama lewat `render_at` ini.
            // (`muted` TIDAK dicek di sini -- itu urusan mixdown audio, yang
            // tidak ada di engine Rust ini, lihat catatan modul di atas.)
            if track.hidden {
                continue;
            }

            // Track Audio tidak punya representasi visual sama sekali --
            // clip-nya mereferensikan source audio (lewat `source_id`) yang
            // belum tentu (dan secara desain TIDAK PERNAH) terdaftar di
            // resolver VISUAL (`SourceResolver`, beda dari
            // `AudioSourceResolver` yang dipakai `audio_mixer::mixdown`).
            // Sebelumnya ini tidak pernah jadi masalah nyata karena jalur
            // web juga tidak pernah mendaftarkan source audio ke resolver
            // visual -- tapi diam-diam berarti compositor akan mencoba
            // resolve clip audio sebagai visual dan gagal (`SourceNotResolved`)
            // kalau pernah benar-benar dipanggil dengan project yang punya
            // clip audio aktif pada posisi itu. Ditemukan saat implementasi
            // export native (Fase 6) yang pertama kali memanggil
            // `render_at` pada project dengan track Audio berisi clip
            // sungguhan. Track Text TIDAK di-skip di sini -- clip teks
            // (`clip.text`) memang dirender visual, lihat `render_clip_frame`.
            if track.kind == crate::timeline::TrackKind::Audio {
                continue;
            }

            let Some(clip) = active_clip_at(track.clips(), position) else {
                continue;
            };
            if clip.rig.is_some() {
                continue;
            }
            // Induk dan kamera dihitung pada waktu sekarang, juga untuk frame
            // beku klip sebelumnya saat transisi.
            let full = (self.full_size.width as f64, self.full_size.height as f64);

            let relative_time = clip.relative_time(position);
            let (mut transformed, resolved, anchor_offset) = render_clip_frame(
                clip,
                position,
                self.full_size,
                self.preview_scale,
                crate::rig::inherited(project, clip, position, full),
                resolver,
            )?;

            // Transisi MASUK: selama `duration` pertama clip ini. Clip
            // sebelumnya digambar beku pada frame terakhirnya, jadi clip
            // tidak perlu saling tumpang di data timeline.
            let mut shift = (0.0, 0.0);
            let mut wipe = 1.0;
            if let Some(transition) = &clip.transition_in {
                let progress = transition_progress(relative_time, transition.duration());
                if progress < 1.0 {
                    let eased = progress * progress * (3.0 - 2.0 * progress);
                    let (width, height) = (
                        canvas.dimensions.width as f64,
                        canvas.dimensions.height as f64,
                    );
                    let blur = 0.03 * width.min(height);
                    // Arah dorong: clip baru datang dari sisi ini.
                    let push = match transition {
                        TransitionIn::SlideLeft { .. } => (width, 0.0),
                        TransitionIn::SlideRight { .. } => (-width, 0.0),
                        TransitionIn::SlideUp { .. } => (0.0, height),
                        _ => (0.0, 0.0),
                    };
                    let previous = previous_clip_in_track(track.clips(), clip)
                        .filter(|_| !matches!(transition, TransitionIn::FadeFromBlack { .. }));
                    if let Some(previous) = previous {
                        let (mut frame, place, anchor) = render_clip_frame(
                            previous,
                            previous.end_at().saturating_sub(1).max(previous.start_at),
                            self.full_size,
                            self.preview_scale,
                            crate::rig::inherited(project, previous, position, full),
                            resolver,
                        )?;
                        match transition {
                            TransitionIn::Crossfade { .. } | TransitionIn::Zoom { .. } => {
                                frame = multiply_opacity(frame, 1.0 - progress);
                            }
                            TransitionIn::Blur { .. } => {
                                frame = multiply_opacity(
                                    blurred(&frame, blur * progress),
                                    1.0 - progress,
                                );
                            }
                            _ => {}
                        }
                        blend_onto(
                            &mut canvas,
                            &frame,
                            place.position_x - anchor.x - push.0 * eased,
                            place.position_y - anchor.y - push.1 * eased,
                            // Mask/Exclude cukup dari klip yang baru.
                            match previous.blend {
                                BlendMode::Mask | BlendMode::Exclude => BlendMode::Normal,
                                mode => mode,
                            },
                        );
                    }
                    shift = (push.0 * (1.0 - eased), push.1 * (1.0 - eased));
                    match transition {
                        TransitionIn::Crossfade { .. } | TransitionIn::FadeFromBlack { .. } => {
                            transformed = multiply_opacity(transformed, progress);
                        }
                        TransitionIn::Zoom { .. } => {
                            // Membesar dari 130% ke ukuran asli, pusat tetap.
                            let factor = 1.0 + 0.3 * (1.0 - eased);
                            let before = transformed.dimensions;
                            transformed =
                                multiply_opacity(scale_frame(&transformed, factor), progress);
                            shift.0 =
                                (before.width as f64 - transformed.dimensions.width as f64) / 2.0;
                            shift.1 =
                                (before.height as f64 - transformed.dimensions.height as f64) / 2.0;
                        }
                        TransitionIn::Blur { .. } => {
                            transformed = multiply_opacity(
                                blurred(&transformed, blur * (1.0 - progress)),
                                progress,
                            );
                        }
                        TransitionIn::Wipe { .. } => wipe = eased,
                        TransitionIn::SlideLeft { .. }
                        | TransitionIn::SlideRight { .. }
                        | TransitionIn::SlideUp { .. } => {}
                    }
                }
            }

            // Transisi KELUAR: selama `duration` terakhir clip ini, fade ke
            // hitam. Dihitung dari sisa waktu menuju akhir clip (bukan dari
            // relative_time langsung) supaya progress 0 di awal window
            // transisi dan 1 tepat di akhir clip.
            if let Some(transition) = &clip.transition_out {
                let time_until_end = clip.end_at().saturating_sub(position);
                let progress = 1.0 - transition_progress(time_until_end, transition.duration());
                transformed = multiply_opacity(transformed, 1.0 - progress);
            }

            let x = resolved.position_x - anchor_offset.x + shift.0;
            let y = resolved.position_y - anchor_offset.y + shift.1;
            if wipe < 1.0 {
                wipe_from_left(&mut transformed, x, wipe * canvas.dimensions.width as f64);
            }
            match (&backdrop, clip.blend) {
                (Some(backdrop), BlendMode::Mask | BlendMode::Exclude) => {
                    mask_onto(
                        &mut canvas,
                        backdrop,
                        &transformed,
                        x,
                        y,
                        clip.blend == BlendMode::Exclude,
                    );
                }
                _ => blend_onto(&mut canvas, &transformed, x, y, clip.blend),
            }
        }

        Ok(canvas)
    }
}

/// Render satu clip pada posisi waktu `position`: decode/render frame
/// (media biasa atau teks), terapkan mask, lalu resolve+terapkan transform
/// (scale+opacity, TANPA posisi -- posisi dikembalikan terpisah untuk
/// dipakai pemanggil saat `blend_onto`). Diekstrak dari `render_at` supaya
/// bisa dipakai ulang untuk merender clip SEBELUMNYA saat crossfade (lihat
/// `TransitionIn::Crossfade` di atas).
fn render_clip_frame(
    clip: &Clip,
    position: TimeUs,
    output_size: Dimensions,
    preview_scale: f64,
    inherited: crate::rig::Place,
    resolver: &mut dyn SourceResolver,
) -> Result<(Frame, ResolvedTransform, AnchorOffset), CompositeError> {
    // Clip teks (`clip.text: Some(..)`) dirender langsung dari
    // konten/style yang disimpan di timeline, TIDAK lewat
    // SourceResolver -- tidak ada file eksternal untuk di-resolve,
    // `source_id`-nya diabaikan di sini (lihat dokumentasi
    // `Clip::text` di timeline.rs). Ukuran frame teks selalu
    // mengikuti `output_size` compositor (bukan ukuran source
    // intrinsik seperti video/gambar), supaya posisi/alignment-nya
    // konsisten dengan kanvas output.
    // Preview: video boleh langsung dikecilkan saat decode. Tidak dipakai
    // kalau ada mask/efek, karena keduanya dihitung dalam pixel source.
    let wanted_scale = if preview_scale != 1.0 && clip.mask.is_none() {
        resolve_transform(&clip.transform, clip.relative_time(position)).scale
            * inherited.scale
            * preview_scale
    } else {
        1.0
    };
    let mut decoded_scale = 1.0;

    let frame = if let Some(text_layer) = &clip.text {
        if preview_scale != 1.0 && clip.mask.is_none() && clip.effects.is_none() {
            // Preview: gambar teks langsung di ukuran preview (lebih ringan dan halus).
            let shrink = |v: u32| ((v as f64 * preview_scale).round() as u32).max(1);
            let size = Dimensions {
                width: shrink(output_size.width),
                height: shrink(output_size.height),
            };
            let mut small = text_layer.clone();
            small.font_size *= preview_scale;
            decoded_scale = preview_scale;
            filled_text(
                &small,
                size,
                clip.fill.as_ref(),
                clip.relative_time(position),
                resolver,
            )?
        } else {
            filled_text(
                text_layer,
                output_size,
                clip.fill.as_ref(),
                clip.relative_time(position),
                resolver,
            )?
        }
    } else if let Some(shape) = &clip.shape {
        // Semua ukuran bentuk relatif terhadap kanvas, jadi preview tinggal digambar kecil.
        let size = if preview_scale != 1.0 && clip.mask.is_none() && clip.effects.is_none() {
            let shrink = |v: u32| ((v as f64 * preview_scale).round() as u32).max(1);
            decoded_scale = preview_scale;
            Dimensions {
                width: shrink(output_size.width),
                height: shrink(output_size.height),
            }
        } else {
            output_size
        };
        filled_shape(
            shape,
            size,
            clip.fill.as_ref(),
            clip.relative_time(position),
            resolver,
        )?
    } else {
        let decoder =
            resolver
                .resolve(&clip.source_id)
                .ok_or_else(|| CompositeError::SourceNotResolved {
                    source_id: clip.source_id.clone(),
                })?;

        // Posisi di source media: memperhitungkan titik trim (source_in)
        // DAN speed ramping lewat integrasi kurva speed (lihat
        // Clip::source_position_at di timeline.rs). Tanpa speed ramping
        // (speed konstan 1.0x), ini setara dengan kalkulasi linear biasa
        // (posisi timeline - start_at + source_in).
        let source_position = clip.source_position_at(position);
        let (frame, applied) = decoder
            .decode_at_scaled(source_position, wanted_scale)
            .map_err(CompositeError::Decode)?;
        decoded_scale = applied;
        let mut frame = frame;
        if let Some(key) = &clip.chroma {
            apply_chroma_key(&mut frame, key);
        }
        frame
    };

    // Evaluasi keyframe transform pada waktu relatif terhadap clip
    // (bukan waktu absolut project) — lihat dokumentasi `Transform`
    // di timeline.rs untuk alasannya.
    let relative_time = clip.relative_time(position);

    // Mask (jika ada) diterapkan pada frame ASLI (sebelum scale),
    // karena geometrinya didefinisikan relatif terhadap dimensi
    // source frame — konsisten dengan `position_x/y` yang juga
    // relatif terhadap posisi asal, bukan terhadap hasil scale.
    let masked = if let Some(mask) = &clip.mask {
        apply_clip_mask(&frame, mask, relative_time, resolver)?
    } else {
        frame
    };

    // Efek warna/blur (jika ada) diterapkan pada frame ASLI (sebelum
    // scale), sama alasannya seperti mask: blur beroperasi di resolusi
    // pixel source, bukan hasil scale, supaya radius blur dalam pixel
    // konsisten tidak peduli berapapun scale clip-nya.
    let with_effects = if let Some(effects) = &clip.effects {
        let mut resolved_effects = resolve_effects(effects, relative_time);
        // Radius blur dalam pixel source; ikut mengecil kalau frame sudah dikecilkan.
        resolved_effects.blur *= decoded_scale;
        apply_effects(&masked, &resolved_effects)
    } else {
        masked
    };

    let mut graded = with_effects;
    if let Some(grade) = &clip.grade {
        crate::grade::apply_grade(&mut graded, grade, relative_time);
    }

    let mut with_effects = match &clip.framing {
        Some(framing) => apply_framing(graded, framing),
        None => graded,
    };
    // Bentuk dan teks sudah diisi saat digambar.
    if let Some(fill) = clip
        .fill
        .as_ref()
        .filter(|_| clip.text.is_none() && clip.shape.is_none())
    {
        apply_fill(&mut with_effects, fill, relative_time, false);
    }

    let mut resolved = resolve_transform(&clip.transform, relative_time);
    let mut center_pivot = clip.transform.center_pivot;
    if inherited != crate::rig::Place::IDENTITY {
        // Pusat klip (sebelum pengecilan decoder) dipindah oleh induk/kamera,
        // lalu klip diletakkan berporos di pusat barunya.
        let size = (
            with_effects.dimensions.width as f64 / decoded_scale,
            with_effects.dimensions.height as f64 / decoded_scale,
        );
        if center_pivot {
            resolved.anchor_x = 0.5;
            resolved.anchor_y = 0.5;
            resolved.position_x += size.0 * resolved.scale / 2.0;
            resolved.position_y += size.1 * resolved.scale / 2.0;
        }
        let turn = crate::rig::Place {
            x: resolved.position_x,
            y: resolved.position_y,
            scale: 1.0,
            rotation: resolved.rotation,
        };
        let center = turn.apply((
            (0.5 - resolved.anchor_x) * size.0 * resolved.scale,
            (0.5 - resolved.anchor_y) * size.1 * resolved.scale,
        ));
        (resolved.position_x, resolved.position_y) = inherited.apply(center);
        resolved.scale *= inherited.scale;
        resolved.rotation += inherited.rotation;
        resolved.anchor_x = 0.5;
        resolved.anchor_y = 0.5;
        center_pivot = false;
    }
    resolved.position_x *= preview_scale;
    resolved.position_y *= preview_scale;
    resolved.scale *= preview_scale;
    // Bagian yang sudah dikecilkan decoder tidak dikecilkan lagi.
    resolved.scale /= decoded_scale;
    if center_pivot {
        // Pusat frame yang sudah di-scale jadi titik putar; posisinya digeser
        // setengah ukuran supaya `position_x/y` tetap berarti pojok kiri-atas.
        resolved.anchor_x = 0.5;
        resolved.anchor_y = 0.5;
        resolved.position_x += with_effects.dimensions.width as f64 * resolved.scale / 2.0;
        resolved.position_y += with_effects.dimensions.height as f64 * resolved.scale / 2.0;
    }
    let Some(style) = &clip.style else {
        let (transformed, anchor_offset) = apply_transform(&with_effects, &resolved);
        return Ok((transformed, resolved, anchor_offset));
    };
    // Border dan bayangan digambar sebelum opacity, supaya ikut memudar utuh.
    let opacity = std::mem::replace(&mut resolved.opacity, 1.0);
    let (transformed, mut anchor_offset) = apply_transform(&with_effects, &resolved);
    let (mut styled, pad) = apply_layer_style(&transformed, style, relative_time, preview_scale);
    anchor_offset.x += pad as f64;
    anchor_offset.y += pad as f64;
    if (opacity - 1.0).abs() > f64::EPSILON {
        styled = multiply_opacity(styled, opacity);
    }
    Ok((styled, resolved, anchor_offset))
}

/// Beberapa hasil gambar terakhir, dicocokkan dengan isi lapisannya.
type RenderCache<T> = Mutex<Vec<(T, Dimensions, Frame)>>;

const RENDER_CACHE: usize = 6;

fn cached<T: PartialEq + Clone>(
    cache: &RenderCache<T>,
    layer: &T,
    size: Dimensions,
    draw: impl FnOnce() -> Result<Frame, MediaError>,
) -> Result<Frame, CompositeError> {
    let mut entries = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, _, frame)) = entries.iter().find(|(l, s, _)| l == layer && *s == size) {
        return Ok(frame.clone());
    }
    let frame = draw().map_err(CompositeError::Decode)?;
    if entries.len() >= RENDER_CACHE {
        entries.remove(0);
    }
    entries.push((layer.clone(), size, frame.clone()));
    Ok(frame)
}

fn text_frame(layer: &TextLayer, size: Dimensions, time: TimeUs) -> Result<Frame, CompositeError> {
    static CACHE: RenderCache<(u64, TextLayer)> = Mutex::new(Vec::new());
    // Animasi per huruf berubah tiap frame.
    if layer.reveal.is_some() {
        return render_text_layer_at(layer, size, time).map_err(CompositeError::Decode);
    }
    cached(&CACHE, &(font_generation(), layer.clone()), size, || {
        render_text_layer_at(layer, size, time)
    })
}

fn shape_frame(
    layer: &ShapeLayer,
    size: Dimensions,
    time: TimeUs,
) -> Result<Frame, CompositeError> {
    static CACHE: RenderCache<ShapeLayer> = Mutex::new(Vec::new());
    if layer.stroke_width.is_some() {
        return render_shape_layer_at(layer, size, time).map_err(CompositeError::Decode);
    }
    cached(&CACHE, layer, size, || {
        render_shape_layer_at(layer, size, time)
    })
}

/// Isi teks/bentuk: warna, gradasi, atau foto/video.
fn paint(
    frame: &mut Frame,
    fill: &Fill,
    time: TimeUs,
    resolver: &mut dyn SourceResolver,
) -> Result<(), CompositeError> {
    if fill.kind != FillKind::Media {
        apply_fill(frame, fill, time, true);
        return Ok(());
    }
    // Sumber hilang: warna aslinya dibiarkan, preview tetap jalan.
    let Some(media) = &fill.media else {
        return Ok(());
    };
    let Some(decoder) = resolver.resolve(&media.source_id) else {
        return Ok(());
    };
    let metadata = decoder.metadata().map_err(CompositeError::Decode)?;
    let (_, _, w, h) = bounds(frame);
    let zoom = media.zoom.value_at(time).unwrap_or(1.0) as f32;
    let factor = cover_scale(
        (metadata.dimensions.width, metadata.dimensions.height),
        (w, h),
        zoom,
    )
    .min(1.0);
    // Video pengisi diulang kalau lebih pendek dari klipnya.
    let position = match metadata.duration {
        Some(duration) if duration > 0 => (media.start_at + time) % duration,
        _ => 0,
    };
    let (source, _) = decoder
        .decode_at_scaled(position, factor as f64)
        .map_err(CompositeError::Decode)?;
    apply_media_fill(frame, &source, fill, time);
    Ok(())
}

/// Ukuran bidang yang diisi (lebar, tinggi) pada kanvas penuh; dipakai layar crop.
pub fn content_size(
    clip: &Clip,
    canvas: Dimensions,
    time: TimeUs,
) -> Result<(u32, u32), CompositeError> {
    let frame = if let Some(text) = &clip.text {
        text_frame(
            &TextLayer {
                background: None,
                ..text.clone()
            },
            canvas,
            time,
        )?
    } else if let Some(shape) = &clip.shape {
        shape_frame(
            &ShapeLayer {
                fill: Some([255; 4]),
                stroke: None,
                ..shape.clone()
            },
            canvas,
            time,
        )?
    } else {
        return Ok((canvas.width, canvas.height));
    };
    let (_, _, w, h) = bounds(&frame);
    Ok((w as u32, h as u32))
}

fn filled_text(
    layer: &TextLayer,
    size: Dimensions,
    fill: Option<&Fill>,
    time: TimeUs,
    resolver: &mut dyn SourceResolver,
) -> Result<Frame, CompositeError> {
    let Some(fill) = fill else {
        return text_frame(layer, size, time);
    };
    // Huruf diisi sendiri; kotak latarnya tetap berwarna asli.
    let glyphs = TextLayer {
        background: None,
        ..layer.clone()
    };
    let mut frame = text_frame(&glyphs, size, time)?;
    paint(&mut frame, fill, time, resolver)?;
    if layer.background.is_none() {
        return Ok(frame);
    }
    let mut hidden = layer.clone();
    hidden.color[3] = 0;
    let mut result = text_frame(&hidden, size, time)?;
    blend_onto(&mut result, &frame, 0.0, 0.0, BlendMode::Normal);
    Ok(result)
}

fn filled_shape(
    layer: &ShapeLayer,
    size: Dimensions,
    fill: Option<&Fill>,
    time: TimeUs,
    resolver: &mut dyn SourceResolver,
) -> Result<Frame, CompositeError> {
    let Some(fill) = fill else {
        return shape_frame(layer, size, time);
    };
    // Bidang diisi dulu, garisnya digambar di atasnya dengan warnanya sendiri.
    let area = ShapeLayer {
        fill: Some([255, 255, 255, 255]),
        stroke: None,
        ..layer.clone()
    };
    let mut frame = shape_frame(&area, size, time)?;
    paint(&mut frame, fill, time, resolver)?;
    if layer.stroke.is_some() {
        let line = ShapeLayer {
            fill: None,
            ..layer.clone()
        };
        blend_onto(
            &mut frame,
            &shape_frame(&line, size, time)?,
            0.0,
            0.0,
            BlendMode::Normal,
        );
    }
    Ok(frame)
}

/// Putar kelipatan 90°, balik, lalu potong tepi.
fn apply_framing(frame: Frame, framing: &Framing) -> Frame {
    if *framing == Framing::default() {
        return frame;
    }
    let (width, height) = (
        frame.dimensions.width as usize,
        frame.dimensions.height as usize,
    );
    let turns = framing.quarter_turns % 4;
    let (rot_w, rot_h) = if turns % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    };
    let cut =
        |side: usize, fraction: f64| (side as f64 * fraction.clamp(0.0, 1.0)).round() as usize;
    let left = cut(rot_w, framing.crop_left).min(rot_w.saturating_sub(1));
    let top = cut(rot_h, framing.crop_top).min(rot_h.saturating_sub(1));
    let new_w = rot_w
        .saturating_sub(left + cut(rot_w, framing.crop_right))
        .max(1);
    let new_h = rot_h
        .saturating_sub(top + cut(rot_h, framing.crop_bottom))
        .max(1);

    let mut rgba = vec![0u8; new_w * new_h * 4];
    for y in 0..new_h {
        for x in 0..new_w {
            let mut rx = left + x;
            let mut ry = top + y;
            if framing.flip_horizontal {
                rx = rot_w - 1 - rx;
            }
            if framing.flip_vertical {
                ry = rot_h - 1 - ry;
            }
            let (sx, sy) = match turns {
                1 => (ry, height - 1 - rx),
                2 => (width - 1 - rx, height - 1 - ry),
                3 => (width - 1 - ry, rx),
                _ => (rx, ry),
            };
            let src = (sy * width + sx) * 4;
            let dst = (y * new_w + x) * 4;
            rgba[dst..dst + 4].copy_from_slice(&frame.rgba[src..src + 4]);
        }
    }
    Frame {
        dimensions: Dimensions {
            width: new_w as u32,
            height: new_h as u32,
        },
        rgba,
    }
}

/// Cari clip SEBELUMNYA di track yang sama relatif terhadap `clip` --
/// clip dengan `end_at()` terbesar yang masih `<= clip.start_at` (karena
/// `Track::add_clip` menolak overlap, ini selalu clip yang tepat berakhir
/// sebelum `clip` dimulai, atau lebih jauh sebelumnya kalau ada celah).
fn previous_clip_in_track<'a>(clips: &'a [Clip], clip: &Clip) -> Option<&'a Clip> {
    clips
        .iter()
        .filter(|c| c.id != clip.id && c.end_at() <= clip.start_at)
        .max_by_key(|c| c.end_at())
}

/// Nilai transform yang sudah dievaluasi (bukan lagi keyframe, tapi angka
/// konkret) pada satu posisi waktu tertentu.
struct ResolvedTransform {
    opacity: f64,
    position_x: f64,
    position_y: f64,
    scale: f64,
    /// Derajat, searah jarum jam. 0.0 = tidak dirotasi (jalur cepat di
    /// `apply_transform` melewati seluruh raster rotasi sama sekali).
    rotation: f64,
    /// Fraksi 0.0..=1.0 dari lebar/tinggi frame SEBELUM scale -- lihat
    /// dokumentasi `Transform::anchor_x` di timeline.rs.
    anchor_x: f64,
    anchor_y: f64,
}

/// Evaluasi semua `AnimatedValue` di dalam `Transform` pada `relative_time`.
/// Memakai nilai default (identity) kalau untuk suatu alasan `value_at`
/// mengembalikan `None` (seharusnya tidak pernah terjadi karena
/// `Transform::identity()` selalu diisi sebagai nilai awal clip).
fn resolve_transform(transform: &Transform, relative_time: TimeUs) -> ResolvedTransform {
    ResolvedTransform {
        opacity: transform.opacity.value_at(relative_time).unwrap_or(1.0),
        position_x: transform.position_x.value_at(relative_time).unwrap_or(0.0),
        position_y: transform.position_y.value_at(relative_time).unwrap_or(0.0),
        scale: transform.scale.value_at(relative_time).unwrap_or(1.0),
        rotation: transform.rotation.value_at(relative_time).unwrap_or(0.0),
        anchor_x: transform.anchor_x.value_at(relative_time).unwrap_or(0.0),
        anchor_y: transform.anchor_y.value_at(relative_time).unwrap_or(0.0),
    }
}

/// Evaluasi mask sebuah clip pada `relative_time` (ukuran = dimensi
/// `frame` yang di-mask) lalu kalikan ke alpha channel-nya.
///
/// Untuk `MaskShape::Vector`, source SVG mask-nya di-resolve lewat
/// `SourceResolver` yang sama dipakai untuk source_id clip utama — berarti
/// mask vector harus didaftarkan sebagai source biasa (mis. lewat
/// `SourceRegistry::register`) seperti source media lainnya.
///
/// Untuk `MaskShape::Track`, decoder clip mask di-`decode_at` langsung pakai
/// `relative_time` clip yang DI-MASK (bukan `source_position_at` milik clip
/// mask itu sendiri) — artinya versi saat ini belum memperhitungkan
/// `source_in`/`speed` milik clip yang dipakai sebagai mask. Cukup untuk
/// kasus umum (clip mask dimulai dari awal source-nya, tanpa speed ramping
/// sendiri); dukungan penuh (clip mask py `Clip` asli dengan source_in/speed
/// sendiri) adalah peningkatan lanjutan jika dibutuhkan.
fn apply_clip_mask(
    frame: &Frame,
    mask: &Mask,
    relative_time: TimeUs,
    resolver: &mut dyn SourceResolver,
) -> Result<Frame, CompositeError> {
    let alpha = evaluate_mask(mask, frame.dimensions, relative_time, |source_id, time| {
        let decoder = resolver.resolve(source_id)?;
        decoder.decode_at(time).ok()
    });
    Ok(apply_mask(frame, &alpha))
}

/// Posisi titik anchor (dalam pixel) di dalam frame HASIL AKHIR
/// `apply_transform` (sudah di-scale dan, kalau ada rotasi, sudah di-rotate
/// ke bounding-box barunya). Dipakai pemanggil (`render_at`) untuk menghitung
/// offset `blend_onto` yang benar: pojok kiri-atas frame harus ditempatkan di
/// `(position_x - anchor_offset.x, position_y - anchor_offset.y)` supaya
/// titik anchor itu sendiri yang jatuh tepat di `(position_x, position_y)`
/// pada canvas -- lihat dokumentasi `Transform::position_x` di timeline.rs.
struct AnchorOffset {
    x: f64,
    y: f64,
}

/// Terapkan scale, rotasi (di sekitar anchor), dan opacity ke sebuah frame,
/// menghasilkan frame baru beserta posisi anchor di dalamnya. Posisi
/// (x/y) akhir di CANVAS tidak diterapkan di sini — itu dipakai sebagai
/// offset saat blending ke canvas (lihat `blend_onto`), bukan mengubah isi
/// frame.
fn apply_transform(frame: &Frame, transform: &ResolvedTransform) -> (Frame, AnchorOffset) {
    let scaled = if (transform.scale - 1.0).abs() > f64::EPSILON {
        scale_frame(frame, transform.scale)
    } else {
        frame.clone()
    };

    // Anchor dalam pixel DI DALAM frame yang sudah di-scale (fraksi x
    // dimensi scaled) -- lihat dokumentasi `Transform::anchor_x`.
    let anchor_px = transform.anchor_x * scaled.dimensions.width as f64;
    let anchor_py = transform.anchor_y * scaled.dimensions.height as f64;

    let (rotated, anchor_offset) = if transform.rotation.rem_euclid(360.0).abs() > f64::EPSILON {
        rotate_frame(&scaled, transform.rotation, anchor_px, anchor_py)
    } else {
        (
            scaled,
            AnchorOffset {
                x: anchor_px,
                y: anchor_py,
            },
        )
    };

    let result = if (transform.opacity - 1.0).abs() > f64::EPSILON {
        multiply_opacity(rotated, transform.opacity)
    } else {
        rotated
    };

    (result, anchor_offset)
}

/// Rotasi `frame` sejauh `degrees` (searah jarum jam) di sekitar titik
/// `(anchor_px, anchor_py)` (dalam pixel, relatif pojok kiri-atas `frame`).
/// Memakai nearest-neighbor INVERSE mapping (untuk tiap pixel TUJUAN, cari
/// pixel ASAL yang sesuai lewat rotasi balik) supaya tidak ada "lubang" di
/// hasil rotasi (beda dari forward mapping yang bisa meninggalkan pixel
/// kosong) -- pola sama seperti `scale_frame`, konsisten kualitas nearest-
/// neighbor di seluruh compositor ini (lihat komentar di `scale_frame`).
///
/// Ukuran frame hasil dihitung dari bounding-box rotasi frame ASLI (supaya
/// sudut-sudutnya tidak terpotong), dan anchor baru dikembalikan relatif ke
/// pojok kiri-atas bounding-box baru itu.
fn rotate_frame(
    frame: &Frame,
    degrees: f64,
    anchor_px: f64,
    anchor_py: f64,
) -> (Frame, AnchorOffset) {
    let radians = degrees.to_radians();
    let (sin, cos) = radians.sin_cos();

    let width = frame.dimensions.width as f64;
    let height = frame.dimensions.height as f64;

    // Rotasikan ke-4 sudut frame ASLI (relatif anchor) untuk menemukan
    // bounding-box frame hasil rotasi.
    let corners = [(0.0, 0.0), (width, 0.0), (0.0, height), (width, height)];
    let mut min_x = f64::MAX;
    let mut max_x = f64::MIN;
    let mut min_y = f64::MAX;
    let mut max_y = f64::MIN;
    for (cx, cy) in corners {
        let dx = cx - anchor_px;
        let dy = cy - anchor_py;
        let rx = dx * cos - dy * sin;
        let ry = dx * sin + dy * cos;
        min_x = min_x.min(rx);
        max_x = max_x.max(rx);
        min_y = min_y.min(ry);
        max_y = max_y.max(ry);
    }

    let new_width = (max_x - min_x).round().max(1.0) as u32;
    let new_height = (max_y - min_y).round().max(1.0) as u32;
    // Anchor baru: posisi (anchor_px, anchor_py) ASLI jatuh di (0,0) relatif
    // dirinya sendiri setelah dirotasi (titik pusat rotasi tidak berpindah
    // relatif ke dirinya sendiri) -- jadi di bounding-box baru, anchor ada
    // di `-min_x, -min_y` (offset dari pojok kiri-atas bounding-box baru ke
    // titik pusat rotasi).
    let new_anchor_px = -min_x;
    let new_anchor_py = -min_y;

    let mut rgba = vec![0u8; new_width as usize * new_height as usize * 4];
    // Inverse mapping: untuk tiap pixel tujuan, rotasi BALIK (-degrees) untuk
    // menemukan koordinat di frame asli.
    rgba.par_chunks_mut(new_width as usize * 4)
        .enumerate()
        .for_each(|(dst_y, row)| {
            for (dst_x, out) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                // Posisi pixel tujuan relatif anchor baru.
                let rx = dst_x as f64 - new_anchor_px;
                let ry = dst_y as f64 - new_anchor_py;
                // Rotasi balik (transpose matriks rotasi = rotasi dengan sudut negatif).
                let src_dx = rx * cos + ry * sin;
                let src_dy = -rx * sin + ry * cos;
                let src_x = (src_dx + anchor_px).round() as i64;
                let src_y = (src_dy + anchor_py).round() as i64;

                if src_x < 0
                    || src_y < 0
                    || src_x >= frame.dimensions.width as i64
                    || src_y >= frame.dimensions.height as i64
                {
                    continue; // Di luar frame asli -- biarkan transparan (sudah diinisialisasi 0).
                }

                let src_idx =
                    (src_y as usize * frame.dimensions.width as usize + src_x as usize) * 4;
                out.copy_from_slice(&frame.rgba[src_idx..src_idx + 4]);
            }
        });

    (
        Frame {
            dimensions: Dimensions {
                width: new_width,
                height: new_height,
            },
            rgba,
        },
        AnchorOffset {
            x: new_anchor_px,
            y: new_anchor_py,
        },
    )
}

/// Resize frame memakai nearest-neighbor sampling. Sederhana dan cukup
/// untuk fase awal — bisa diganti interpolasi bilinear/bicubic nanti kalau
/// kualitas visual perlu ditingkatkan.
fn scale_frame(frame: &Frame, factor: f64) -> Frame {
    let new_width = ((frame.dimensions.width as f64) * factor).round().max(1.0) as u32;
    let new_height = ((frame.dimensions.height as f64) * factor).round().max(1.0) as u32;

    let mut rgba = vec![0u8; new_width as usize * new_height as usize * 4];
    // Kolom sumber sama untuk semua baris: hitung sekali.
    let columns: Vec<usize> = (0..new_width)
        .map(|x| {
            ((x as f64 / factor) as u32).min(frame.dimensions.width.saturating_sub(1)) as usize * 4
        })
        .collect();
    let source_row = frame.dimensions.width as usize * 4;
    rgba.par_chunks_mut(new_width as usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let src_y = ((y as f64 / factor) as u32).min(frame.dimensions.height.saturating_sub(1))
                as usize;
            let source = &frame.rgba[src_y * source_row..(src_y + 1) * source_row];
            for (out, &x) in row.as_chunks_mut::<4>().0.iter_mut().zip(&columns) {
                out.copy_from_slice(&source[x..x + 4]);
            }
        });

    Frame {
        dimensions: Dimensions {
            width: new_width,
            height: new_height,
        },
        rgba,
    }
}

/// Kalikan channel alpha tiap pixel dengan `opacity` (0.0..=1.0).
fn multiply_opacity(mut frame: Frame, opacity: f64) -> Frame {
    let opacity = opacity.clamp(0.0, 1.0);
    frame
        .rgba
        .as_chunks_mut::<4>()
        .0
        .par_iter_mut()
        .with_min_len(4096)
        .for_each(|pixel| {
            pixel[3] = (pixel[3] as f64 * opacity).round() as u8;
        });
    frame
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

fn fill_background(canvas: &mut Frame, background: Background) {
    let color = match background {
        Background::Empty => return,
        Background::Black => [0, 0, 0],
        Background::White | Background::Checker => [255, 255, 255],
        Background::LightGray => [211, 211, 211],
        Background::Green => [0, 177, 64],
        Background::Blue => [0, 71, 187],
    };
    let width = (canvas.dimensions.width as usize).max(1);
    // Ukuran kotak relatif terhadap kanvas, jadi preview sama dengan export.
    let cell = (canvas.dimensions.width.min(canvas.dimensions.height) as usize / 24).max(1);
    canvas
        .rgba
        .as_chunks_mut::<4>()
        .0
        .par_iter_mut()
        .with_min_len(4096)
        .enumerate()
        .for_each(|(index, pixel)| {
            let dark = background == Background::Checker
                && (index % width / cell + index / width / cell) % 2 == 1;
            let [r, g, b] = if dark { [204, 204, 204] } else { color };
            *pixel = [r, g, b, 255];
        });
}

/// Blur memakai efek blur yang sudah ada.
fn blurred(frame: &Frame, radius: f64) -> Frame {
    let only_blur = ResolvedEffects {
        brightness: 0.0,
        contrast: 1.0,
        saturation: 1.0,
        grayscale: 0.0,
        blur: radius,
        temperature: 0.0,
        fade: 0.0,
        vignette: 0.0,
    };
    apply_effects(frame, &only_blur)
}

/// Sembunyikan piksel di kanan `edge` (koordinat kanvas).
fn wipe_from_left(frame: &mut Frame, offset_x: f64, edge: f64) {
    let width = (frame.dimensions.width as usize).max(1);
    for (index, pixel) in frame.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if offset_x + (index % width) as f64 >= edge {
            pixel[3] = 0;
        }
    }
}

/// Hasil campur satu channel: `s` lapisan atas, `d` lapisan bawah (0..1).
fn blend_channel(mode: BlendMode, s: f32, d: f32) -> f32 {
    match mode {
        BlendMode::Normal => s,
        BlendMode::Multiply => s * d,
        BlendMode::Screen => s + d - s * d,
        BlendMode::Overlay if d <= 0.5 => 2.0 * s * d,
        BlendMode::Overlay => 1.0 - 2.0 * (1.0 - s) * (1.0 - d),
        BlendMode::Add => (s + d).min(1.0),
        BlendMode::Darken => s.min(d),
        BlendMode::Lighten => s.max(d),
        BlendMode::SoftLight if s <= 0.5 => d - (1.0 - 2.0 * s) * d * (1.0 - d),
        BlendMode::SoftLight => {
            let g = if d <= 0.25 {
                ((16.0 * d - 12.0) * d + 4.0) * d
            } else {
                d.sqrt()
            };
            d + (2.0 * s - 1.0) * (g - d)
        }
        BlendMode::Difference => (s - d).abs(),
        BlendMode::ColorBurn if d >= 1.0 => 1.0,
        BlendMode::ColorBurn if s <= 0.0 => 0.0,
        BlendMode::ColorBurn => 1.0 - ((1.0 - d) / s).min(1.0),
        BlendMode::LinearBurn => (s + d - 1.0).max(0.0),
        BlendMode::ColorDodge if d <= 0.0 => 0.0,
        BlendMode::ColorDodge if s >= 1.0 => 1.0,
        BlendMode::ColorDodge => (d / (1.0 - s)).min(1.0),
        // Overlay dengan lapisan atas dan bawah ditukar.
        BlendMode::HardLight => blend_channel(BlendMode::Overlay, d, s),
        BlendMode::SoftOverlay => d + (blend_channel(BlendMode::SoftLight, s, d) - d) * 0.5,
        BlendMode::VividLight if s <= 0.5 => blend_channel(BlendMode::ColorBurn, 2.0 * s, d),
        BlendMode::VividLight => blend_channel(BlendMode::ColorDodge, 2.0 * s - 1.0, d),
        BlendMode::LinearLight => (d + 2.0 * s - 1.0).clamp(0.0, 1.0),
        BlendMode::PinLight if s <= 0.5 => d.min(2.0 * s),
        BlendMode::PinLight => d.max(2.0 * s - 1.0),
        BlendMode::Exclusion => s + d - 2.0 * s * d,
        BlendMode::Subtract => (d - s).max(0.0),
        BlendMode::Divide if s <= 0.0 => 1.0,
        BlendMode::Divide => (d / s).min(1.0),
        // Dihitung per warna utuh di `blend_rgb`, atau lewat `mask_onto`.
        BlendMode::DarkerColor
        | BlendMode::LighterColor
        | BlendMode::Hue
        | BlendMode::Saturation
        | BlendMode::Color
        | BlendMode::Luminosity
        | BlendMode::Mask
        | BlendMode::Exclude => s,
    }
}

/// Campur satu piksel RGB (0..1). Mode warna butuh ketiga channel sekaligus.
pub(crate) fn blend_rgb(mode: BlendMode, s: [f32; 3], d: [f32; 3]) -> [f32; 3] {
    match mode {
        BlendMode::DarkerColor => {
            if luminance(s) < luminance(d) {
                s
            } else {
                d
            }
        }
        BlendMode::LighterColor => {
            if luminance(s) > luminance(d) {
                s
            } else {
                d
            }
        }
        BlendMode::Hue => set_luminance(set_saturation(s, saturation(d)), luminance(d)),
        BlendMode::Saturation => set_luminance(set_saturation(d, saturation(s)), luminance(d)),
        BlendMode::Color => set_luminance(s, luminance(d)),
        BlendMode::Luminosity => set_luminance(d, luminance(s)),
        _ => std::array::from_fn(|i| blend_channel(mode, s[i], d[i])),
    }
}

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.3 * r + 0.59 * g + 0.11 * b
}

fn saturation(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_saturation(c: [f32; 3], value: f32) -> [f32; 3] {
    let low = c[0].min(c[1]).min(c[2]);
    let range = saturation(c);
    if range <= 0.0 {
        return [0.0; 3];
    }
    c.map(|v| (v - low) * value / range)
}

/// `SetLum` + `ClipColor` dari spesifikasi W3C compositing.
fn set_luminance(c: [f32; 3], value: f32) -> [f32; 3] {
    let shift = value - luminance(c);
    let mut c = c.map(|v| v + shift);
    let low = c[0].min(c[1]).min(c[2]);
    let high = c[0].max(c[1]).max(c[2]);
    if low < 0.0 {
        c = c.map(|v| value + (v - value) * value / (value - low));
    }
    if high > 1.0 {
        c = c.map(|v| value + (v - value) * (1.0 - value) / (high - value));
    }
    c
}

/// Mask/Exclude: di luar bentuk `overlay` (atau di dalamnya untuk `exclude`)
/// isi kanvas diganti kembali dengan `backdrop`.
fn mask_onto(
    canvas: &mut Frame,
    backdrop: &Frame,
    overlay: &Frame,
    offset_x: f64,
    offset_y: f64,
    exclude: bool,
) {
    let cw = (canvas.dimensions.width as i64).max(1);
    let ow = overlay.dimensions.width as i64;
    let oh = overlay.dimensions.height as i64;
    let offset_x = offset_x.round() as i64;
    let offset_y = offset_y.round() as i64;
    let below = backdrop.rgba.as_chunks::<4>().0;
    for (index, (dst, base)) in canvas
        .rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(below)
        .enumerate()
    {
        let x = index as i64 % cw - offset_x;
        let y = index as i64 / cw - offset_y;
        let inside = x >= 0 && x < ow && y >= 0 && y < oh;
        let alpha = if inside {
            overlay.rgba[(y * ow + x) as usize * 4 + 3] as f32 / 255.0
        } else {
            0.0
        };
        let keep = if exclude { 1.0 - alpha } else { alpha };
        if keep >= 1.0 {
            continue;
        }
        // Interpolasi premultiplied supaya latar transparan tidak menggelapkan warna.
        let top = dst[3] as f32 / 255.0 * keep;
        let bottom = base[3] as f32 / 255.0 * (1.0 - keep);
        let total = top + bottom;
        for channel in 0..3 {
            dst[channel] = if total > 0.0 {
                ((dst[channel] as f32 * top + base[channel] as f32 * bottom) / total).round() as u8
            } else {
                0
            };
        }
        dst[3] = (total * 255.0).round() as u8;
    }
}

/// Blend `overlay` ke atas `canvas` memakai alpha blending standar (source-over),
/// dengan `overlay` diposisikan pada offset (`offset_x`, `offset_y`) relatif
/// ke pojok kiri-atas canvas (hasil dari `Transform::position_x/y`). Bagian
/// overlay yang jatuh di luar batas canvas (termasuk offset negatif) diabaikan.
fn blend_onto(canvas: &mut Frame, overlay: &Frame, offset_x: f64, offset_y: f64, mode: BlendMode) {
    let cw = canvas.dimensions.width as i64;
    let ch = canvas.dimensions.height as i64;
    let ow = overlay.dimensions.width as i64;
    let oh = overlay.dimensions.height as i64;
    let offset_x = offset_x.round() as i64;
    let offset_y = offset_y.round() as i64;

    // Bagian overlay yang benar-benar jatuh di dalam canvas.
    let (left, right) = ((-offset_x).max(0), (cw - offset_x).min(ow));
    if left >= right || cw <= 0 || ch <= 0 {
        return;
    }

    canvas
        .rgba
        .par_chunks_mut(cw as usize * 4)
        .enumerate()
        .for_each(|(canvas_y, row)| {
            let y = canvas_y as i64 - offset_y;
            if y < 0 || y >= oh {
                return;
            }
            let source = &overlay.rgba[(y * ow + left) as usize * 4..(y * ow + right) as usize * 4];
            let target = &mut row[(left + offset_x) as usize * 4..(right + offset_x) as usize * 4];
            for (src, dst) in source
                .as_chunks::<4>()
                .0
                .iter()
                .zip(target.as_chunks_mut::<4>().0)
            {
                blend_pixel(dst, src, mode);
            }
        });
}

#[inline]
fn blend_pixel(dst: &mut [u8; 4], src: &[u8; 4], mode: BlendMode) {
    if src[3] == 0 {
        return;
    }
    // Jalur cepat: piksel padat mode normal cukup disalin.
    if src[3] == 255 && mode == BlendMode::Normal {
        *dst = *src;
        return;
    }
    let src_a = src[3] as f32 / 255.0;
    let backdrop = dst[3] as f32 / 255.0;
    let unit = |p: &[u8; 4]| {
        [
            p[0] as f32 / 255.0,
            p[1] as f32 / 255.0,
            p[2] as f32 / 255.0,
        ]
    };
    let mixed = (mode != BlendMode::Normal).then(|| blend_rgb(mode, unit(src), unit(dst)));
    for channel in 0..3 {
        let mut src_c = src[channel] as f32;
        let dst_c = dst[channel] as f32;
        // Mode campur hanya berlaku sejauh ada lapisan di bawahnya.
        if let Some(mixed) = mixed {
            src_c += (mixed[channel] * 255.0 - src_c) * backdrop;
        }
        // source-over: out = src*a + dst*(1-a)
        dst[channel] = (src_c * src_a + dst_c * (1.0 - src_a)).round() as u8;
    }
    dst[3] = ((src_a + backdrop * (1.0 - src_a)) * 255.0).round() as u8;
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
            Ok(Frame {
                dimensions: self.size,
                rgba,
            })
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

    /// Decoder palsu khusus untuk test speed ramping: mencatat setiap
    /// `position` (TimeUs) yang diminta lewat `decode_at`, supaya test bisa
    /// memverifikasi compositor benar-benar meminta posisi source media yang
    /// sudah dipercepat/diperlambat (bukan posisi timeline mentah).
    struct RecordingDecoder {
        size: Dimensions,
        requested_positions: std::cell::RefCell<Vec<TimeUs>>,
    }

    impl FrameDecoder for RecordingDecoder {
        fn metadata(&self) -> Result<MediaMetadata, MediaError> {
            Ok(MediaMetadata {
                kind: MediaKind::Image,
                dimensions: self.size,
                duration: None,
                frame_rate: None,
            })
        }

        fn decode_at(&mut self, position: TimeUs) -> Result<Frame, MediaError> {
            self.requested_positions.borrow_mut().push(position);
            let pixel_count = self.size.width as usize * self.size.height as usize;
            Ok(Frame {
                dimensions: self.size,
                rgba: [255, 0, 0, 255].repeat(pixel_count),
            })
        }
    }

    struct RecordingResolver {
        decoders: HashMap<String, RecordingDecoder>,
    }

    impl SourceResolver for RecordingResolver {
        fn resolve(&mut self, source_id: &str) -> Option<&mut dyn FrameDecoder> {
            self.decoders
                .get_mut(source_id)
                .map(|d| d as &mut dyn FrameDecoder)
        }
    }

    fn size() -> Dimensions {
        Dimensions {
            width: 4,
            height: 4,
        }
    }

    #[test]
    fn render_at_returns_transparent_canvas_when_no_clip_active() {
        let project = Project::new("Empty");
        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::new(),
        };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        assert_eq!(frame.dimensions, size());
        assert!(frame.rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn render_at_returns_single_track_frame_unblended() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "red", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder {
                    size: size(),
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        let frame = compositor.render_at(&project, 500, &mut resolver).unwrap();
        assert_eq!(&frame.rgba[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn render_at_blends_top_track_over_bottom_track() {
        let mut project = Project::new("Test");

        let mut bottom = Track::new("t1", TrackKind::Video, "Bottom");
        bottom
            .add_clip(Clip::new("c1", "red", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(bottom);

        let mut top = Track::new("t2", TrackKind::Video, "Top");
        top.add_clip(Clip::new("c2", "blue-half", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(top);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([
                (
                    "red".to_string(),
                    SolidColorDecoder {
                        size: size(),
                        rgba: [255, 0, 0, 255],
                    },
                ),
                // Biru dengan alpha 50% — hasil blend harus campuran merah+biru.
                (
                    "blue-half".to_string(),
                    SolidColorDecoder {
                        size: size(),
                        rgba: [0, 0, 255, 128],
                    },
                ),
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
        track
            .add_clip(Clip::new("c1", "red", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder {
                    size: size(),
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        // Posisi 2000 di luar durasi clip (0..1000) -> canvas tetap transparan.
        let frame = compositor
            .render_at(&project, 2_000, &mut resolver)
            .unwrap();
        assert!(frame.rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn render_at_skips_hidden_track() {
        let mut project = Project::new("Test");

        let mut bottom = Track::new("t1", TrackKind::Video, "Bottom");
        bottom
            .add_clip(Clip::new("c1", "red", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(bottom);

        let mut top = Track::new("t2", TrackKind::Video, "Top");
        top.hidden = true;
        top.add_clip(Clip::new("c2", "blue", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(top);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([
                (
                    "red".to_string(),
                    SolidColorDecoder {
                        size: size(),
                        rgba: [255, 0, 0, 255],
                    },
                ),
                (
                    "blue".to_string(),
                    SolidColorDecoder {
                        size: size(),
                        rgba: [0, 0, 255, 255],
                    },
                ),
            ]),
        };

        // Track "Top" disembunyikan (hidden) -> hasil akhir harus murni dari
        // track "Bottom" (merah), seolah-olah track Top tidak pernah ada.
        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        assert_eq!(&frame.rgba[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn render_at_errors_when_source_not_resolved() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "missing", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::new(),
        };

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
        bottom
            .add_clip(Clip::new("c1", "photo", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(bottom);

        let mut top = Track::new("t2", TrackKind::Video, "Watermark");
        top.add_clip(Clip::new("c2", "watermark", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(top);

        let compositor = Compositor::new(size());
        let frame = compositor.render_at(&project, 500, &mut registry).unwrap();

        // Latar hijau solid di-blend dengan watermark merah 50% opacity:
        // hasil harus campuran hijau+merah, bukan hijau murni atau merah murni.
        let r = frame.rgba[0];
        let g = frame.rgba[1];
        assert!(
            r > 100,
            "watermark merah seharusnya terlihat, red channel: {r}"
        );
        assert!(
            g > 100,
            "background hijau seharusnya masih terlihat, green channel: {g}"
        );

        let _ = fs::remove_file(&png_path);
        let _ = fs::remove_file(&svg_path);
    }

    #[test]
    fn render_at_applies_rect_mask_hiding_half_of_clip() {
        use crate::mask::{Mask, ShapeGeometry};

        // Clip solid merah 4x4, dengan rect mask hanya mencakup kolom x=0..2
        // (separuh kiri) — separuh kanan harus tersembunyi (alpha 0).
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "s1", 0, 1_000).unwrap();
        clip.mask = Some(Mask::rect(ShapeGeometry::new(0.0, 0.0, 2.0, 4.0)));
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "s1".to_string(),
                SolidColorDecoder {
                    size: size(),
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();

        // Pixel di baris 0, kolom 0 (dalam area mask) harus tampil. Indexing
        // alpha channel: (row * width + col) * 4 + 3, width=4.
        let left_pixel_alpha = frame.rgba[3];
        assert_eq!(
            left_pixel_alpha, 255,
            "pixel dalam area mask harus tampil penuh"
        );

        // Pixel di baris 0, kolom 3 (di luar area mask) harus tersembunyi.
        let right_pixel_alpha = frame.rgba[3 * 4 + 3];
        assert_eq!(
            right_pixel_alpha, 0,
            "pixel di luar area mask harus tersembunyi"
        );
    }

    /// Test integrasi end-to-end masking dengan custom vector path: clip
    /// solid di-mask oleh SVG yang di-resolve lewat SourceRegistry nyata
    /// (bukan mock) — membuktikan `MaskShape::Vector` benar-benar terhubung
    /// ke pipeline source resolution yang sama dipakai clip biasa.
    #[test]
    fn render_at_applies_vector_mask_from_real_svg_via_registry() {
        use crate::mask::Mask;
        use crate::media::SourceRegistry;
        use std::fs;

        let mask_svg_path = std::env::temp_dir().join("montela_test_vector_mask.svg");
        // Mask SVG: hanya separuh kiri yang opaque (fill-opacity 1), separuh
        // kanan transparan penuh -> alpha channel-nya jadi bentuk mask.
        fs::write(
            &mask_svg_path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
                <rect x="0" y="0" width="2" height="4" fill="#ffffff" fill-opacity="1"/>
                <rect x="2" y="0" width="2" height="4" fill="#ffffff" fill-opacity="0"/>
            </svg>"##,
        )
        .unwrap();

        let mut registry = SourceRegistry::new(size());
        registry.register("clip-source", "/does/not/matter.png"); // diisi manual di bawah
        registry.register("my-mask", &mask_svg_path);

        // Untuk clip utama dipakai TestResolver gabungan: kita perlu decoder
        // solid warna untuk "clip-source" DAN decoder vector asli untuk
        // "my-mask" lewat registry yang sama. Supaya satu `resolve()` bisa
        // melayani keduanya, pakai SourceRegistry langsung dan daftarkan
        // "clip-source" sebagai PNG solid merah nyata di disk.
        let png_path = std::env::temp_dir().join("montela_test_vector_mask_clip.png");
        let img = ::image::RgbaImage::from_pixel(4, 4, ::image::Rgba([255, 0, 0, 255]));
        img.save(&png_path).unwrap();
        registry.register("clip-source", &png_path);

        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "clip-source", 0, 1_000).unwrap();
        clip.mask = Some(Mask::vector("my-mask"));
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let frame = compositor.render_at(&project, 0, &mut registry).unwrap();

        // Baris 0, kolom 0 (area mask opaque) vs baris 0, kolom 3 (area mask
        // transparan) — indexing sama seperti test rect mask di atas.
        let left_pixel_alpha = frame.rgba[3];
        let right_pixel_alpha = frame.rgba[3 * 4 + 3];
        assert_eq!(
            left_pixel_alpha, 255,
            "area mask opaque harus menampilkan clip"
        );
        assert_eq!(
            right_pixel_alpha, 0,
            "area mask transparan harus menyembunyikan clip"
        );

        let _ = fs::remove_file(&mask_svg_path);
        let _ = fs::remove_file(&png_path);
    }

    /// Test integrasi end-to-end track mask: satu clip (PNG solid) jadi
    /// mask untuk clip lain (PNG solid juga) lewat SourceRegistry nyata,
    /// mode Alpha — membuktikan clip biasa bisa dipakai sebagai matte tanpa
    /// perlakuan khusus apapun selain didaftarkan sebagai source biasa.
    #[test]
    fn render_at_applies_track_mask_alpha_mode_from_real_clip() {
        use crate::mask::{Mask, TrackMaskMode};
        use crate::media::SourceRegistry;
        use std::fs;

        let clip_png_path = std::env::temp_dir().join("montela_test_track_mask_clip.png");
        let matte_png_path = std::env::temp_dir().join("montela_test_track_mask_matte.png");

        // Clip utama: solid merah opaque.
        let clip_img = ::image::RgbaImage::from_pixel(4, 4, ::image::Rgba([255, 0, 0, 255]));
        clip_img.save(&clip_png_path).unwrap();

        // Matte: separuh kiri alpha penuh, separuh kanan alpha 0.
        let mut matte_buf = ::image::RgbaImage::new(4, 4);
        for y in 0..4 {
            for x in 0..4 {
                let alpha = if x < 2 { 255 } else { 0 };
                matte_buf.put_pixel(x, y, ::image::Rgba([255, 255, 255, alpha]));
            }
        }
        matte_buf.save(&matte_png_path).unwrap();

        let mut registry = SourceRegistry::new(size());
        registry.register("clip-source", &clip_png_path);
        registry.register("matte-source", &matte_png_path);

        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "clip-source", 0, 1_000).unwrap();
        clip.mask = Some(Mask::track("matte-source", TrackMaskMode::Alpha));
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let frame = compositor.render_at(&project, 0, &mut registry).unwrap();

        // Baris 0, kolom 0 (area matte opaque) harus menampilkan clip merah;
        // baris 0, kolom 3 (area matte transparan) harus tersembunyi.
        assert_eq!(
            frame.rgba[3], 255,
            "area matte opaque harus menampilkan clip"
        );
        assert_eq!(
            frame.rgba[3 * 4 + 3],
            0,
            "area matte transparan harus menyembunyikan clip"
        );

        let _ = fs::remove_file(&clip_png_path);
        let _ = fs::remove_file(&matte_png_path);
    }

    /// Test integrasi end-to-end khusus video: timeline + SourceRegistry +
    /// file .mp4 asli (di-generate pakai binary ffmpeg) + compositor,
    /// dengan watermark SVG di track atas — membuktikan decoder FFmpeg
    /// nyata benar-benar terhubung lewat SourceRegistry ke compositor,
    /// bukan cuma lulus test terisolasi di `media/video.rs`.
    #[cfg(feature = "ffmpeg")]
    #[test]
    fn render_at_composites_real_video_and_svg_overlay_end_to_end() {
        use crate::media::SourceRegistry;
        use std::fs;
        use std::process::Command;

        let mp4_path = std::env::temp_dir().join("montela_test_e2e_video.mp4");
        let svg_path = std::env::temp_dir().join("montela_test_e2e_video_watermark.svg");

        // Pakai "lime" (#00FF00, hijau murni), BUKAN "green" (#008000,
        // setengah terang) — nama warna CSS/FFmpeg "green" gelap, yang akan
        // membuat ekspektasi hasil blend di bawah jadi salah hitung.
        let status = Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=lime:s=4x4:d=1:r=5",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                mp4_path.to_str().unwrap(),
            ])
            .output()
            .expect("binary ffmpeg harus ada di sistem untuk test ini");
        assert!(status.status.success());

        fs::write(
            &svg_path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="#ff0000" fill-opacity="0.5"/></svg>"##,
        )
        .unwrap();

        let mut registry = SourceRegistry::new(size());
        registry.register("video", &mp4_path);
        registry.register("watermark", &svg_path);

        let mut project = Project::new("E2E Video");

        let mut bottom = Track::new("t1", TrackKind::Video, "Background Video");
        bottom
            .add_clip(Clip::new("c1", "video", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(bottom);

        let mut top = Track::new("t2", TrackKind::Video, "Watermark");
        top.add_clip(Clip::new("c2", "watermark", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(top);

        let compositor = Compositor::new(size());
        let frame = compositor.render_at(&project, 500, &mut registry).unwrap();

        // Background video hijau (sedikit noise dari encoding YUV420) di-blend
        // dengan watermark merah 50% opacity: hasil harus campuran keduanya.
        let r = frame.rgba[0];
        let g = frame.rgba[1];
        assert!(
            r > 80,
            "watermark merah seharusnya terlihat, red channel: {r}"
        );
        assert!(
            g > 80,
            "background video hijau seharusnya masih terlihat, green channel: {g}"
        );

        let _ = fs::remove_file(&mp4_path);
        let _ = fs::remove_file(&svg_path);
    }

    #[test]
    fn render_at_applies_opacity_keyframe() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "red", 0, 1_000).unwrap();
        // Opacity 50% konstan.
        clip.transform.opacity = crate::keyframe::AnimatedValue::constant(0.5);
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder {
                    size: size(),
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        // Merah solid 100% alpha di-blend dengan opacity clip 50% di atas
        // canvas transparan: hasil alpha akhir harus ~50%, bukan 100%.
        let a = frame.rgba[3];
        assert!(
            (110..145).contains(&a),
            "alpha seharusnya ~50% (127), got {a}"
        );
    }

    #[test]
    fn render_at_applies_position_offset_keyframe() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "red", 0, 1_000).unwrap();
        clip.transform.position_x = crate::keyframe::AnimatedValue::constant(2.0);
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder {
                    size: size(),
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        // Digeser 2px ke kanan: pixel paling kiri (x=0,y=0) harus tetap
        // transparan (canvas kosong), bukan merah.
        assert_eq!(
            frame.rgba[3], 0,
            "pixel di x=0 seharusnya masih transparan setelah digeser"
        );
        // Pixel di x=2 (offset) harus merah solid.
        let shifted_idx = 2 * 4;
        assert_eq!(&frame.rgba[shifted_idx..shifted_idx + 4], &[255, 0, 0, 255]);
    }

    #[test]
    fn render_at_applies_scale_keyframe() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "red", 0, 1_000).unwrap();
        clip.transform.scale = crate::keyframe::AnimatedValue::constant(2.0);
        track.add_clip(clip).unwrap();
        project.add_track(track);

        // Canvas lebih besar supaya hasil scale 2x (dari 4x4 jadi 8x8) muat.
        let compositor = Compositor::new(Dimensions {
            width: 10,
            height: 10,
        });
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder {
                    size: size(),
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        // Dengan scale 2x dari frame 4x4, pixel di x=7 (dalam area 8x8 hasil
        // scale) harus tetap merah (masih dalam jangkauan setelah di-scale),
        // sedangkan tanpa scale (ukuran asli 4x4) pixel x=7 akan transparan.
        let idx = 7 * 4;
        assert_eq!(
            &frame.rgba[idx..idx + 4],
            &[255, 0, 0, 255],
            "area yang di-scale 2x seharusnya mencapai x=7"
        );
    }

    #[test]
    fn render_at_rotates_clip_around_center_anchor() {
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "red", 0, 1_000).unwrap();
        // Frame asli 4x2 (lebar > tinggi) -- rotasi 90 derajat di sekitar
        // anchor TENGAH (0.5, 0.5) harus menghasilkan bounding-box ~2x4
        // (tinggi > lebar), membuktikan rotasi + bounding-box baru bekerja.
        clip.transform.rotation = crate::keyframe::AnimatedValue::constant(90.0);
        clip.transform.anchor_x = crate::keyframe::AnimatedValue::constant(0.5);
        clip.transform.anchor_y = crate::keyframe::AnimatedValue::constant(0.5);
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(Dimensions {
            width: 10,
            height: 10,
        });
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder {
                    size: Dimensions {
                        width: 4,
                        height: 2,
                    },
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        // Hanya memastikan tidak panic dan menghasilkan beberapa pixel merah
        // (bukti rotasi menghasilkan frame valid, bukan kosong semua) --
        // verifikasi geometri presisi per-pixel dicek di
        // `rotate_frame_produces_bounding_box_sized_frame` (unit test
        // langsung ke `rotate_frame`, lebih mudah diverifikasi daripada
        // lewat seluruh pipeline render_at).
        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        let has_red_pixel = frame
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p == &[255, 0, 0, 255]);
        assert!(
            has_red_pixel,
            "hasil rotasi seharusnya tetap mengandung pixel merah solid"
        );
    }

    #[test]
    fn rotate_frame_produces_bounding_box_sized_frame() {
        // Frame 4x2 dirotasi 90 derajat di sekitar anchor TENGAH (2.0, 1.0)
        // -- bounding-box hasilnya harus mendekati 2x4 (lebar & tinggi
        // tertukar, karena rotasi 90 derajat tepat).
        let frame = Frame {
            dimensions: Dimensions {
                width: 4,
                height: 2,
            },
            rgba: vec![255u8; 4 * 2 * 4],
        };
        let (rotated, anchor_offset) = rotate_frame(&frame, 90.0, 2.0, 1.0);
        assert_eq!(
            rotated.dimensions.width, 2,
            "lebar hasil rotasi 90 derajat dari frame 4x2 seharusnya ~2"
        );
        assert_eq!(
            rotated.dimensions.height, 4,
            "tinggi hasil rotasi 90 derajat dari frame 4x2 seharusnya ~4"
        );
        // Anchor baru harus tetap di titik tengah bounding-box baru (karena
        // anchor asli juga di tengah frame asli).
        assert!((anchor_offset.x - 1.0).abs() < 0.001);
        assert!((anchor_offset.y - 2.0).abs() < 0.001);
    }

    #[test]
    fn rotation_zero_and_default_anchor_does_not_change_rendered_output() {
        // Regresi KRITIS: clip dengan rotation=0 (default) harus menghasilkan
        // output IDENTIK dengan sebelum fitur rotasi/anchor ditambahkan --
        // termasuk saat position_x/y dipakai (lihat
        // render_at_applies_position_offset_keyframe), karena default anchor
        // sengaja (0.0, 0.0) bukan (0.5, 0.5), persis supaya proyek lama
        // tidak bergeser posisinya (lihat dokumentasi `Transform::anchor_x`).
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "red", 0, 1_000).unwrap();
        clip.transform.position_x = crate::keyframe::AnimatedValue::constant(2.0);
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder {
                    size: size(),
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        assert_eq!(
            frame.rgba[3], 0,
            "pixel di x=0 seharusnya masih transparan setelah digeser"
        );
        let shifted_idx = 2 * 4;
        assert_eq!(&frame.rgba[shifted_idx..shifted_idx + 4], &[255, 0, 0, 255]);
    }

    #[test]
    fn transform_identity_does_not_change_rendered_output() {
        // Regresi: clip tanpa transform eksplisit (pakai Transform::identity()
        // default dari Clip::new) harus menghasilkan output identik dengan
        // sebelum fitur transform ditambahkan.
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "red", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder {
                    size: size(),
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        assert_eq!(&frame.rgba[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn render_at_uses_integrated_speed_curve_for_source_position() {
        // Clip dengan speed konstan 2x: pada waktu timeline 300 (relatif
        // terhadap start_at clip), posisi di source media seharusnya 600
        // (2x lebih cepat), bukan 300 seperti kalkulasi linear biasa.
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        let mut clip = Clip::new("c1", "vid", 0, 1_000).unwrap();
        clip.speed = crate::keyframe::AnimatedValue::constant(2.0);
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = RecordingResolver {
            decoders: HashMap::from([(
                "vid".to_string(),
                RecordingDecoder {
                    size: size(),
                    requested_positions: std::cell::RefCell::new(Vec::new()),
                },
            )]),
        };

        compositor.render_at(&project, 300, &mut resolver).unwrap();

        let requested = resolver.decoders["vid"].requested_positions.borrow();
        assert_eq!(requested.as_slice(), &[600]);
    }

    /// Test integrasi end-to-end: clip dengan `effects.grayscale = 1.0`
    /// harus menghasilkan output grayscale penuh lewat `render_at`, bukan
    /// cuma lewat pemanggilan langsung `apply_effects` -- membuktikan
    /// `render_clip_frame` benar-benar mengevaluasi & menerapkan `clip.effects`.
    #[test]
    fn render_at_applies_clip_effects_grayscale() {
        use crate::effects::Effects;
        use crate::keyframe::AnimatedValue;

        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "V1");
        let mut clip = Clip::new("c1", "orange", 0, 1_000).unwrap();
        clip.effects = Some(Effects {
            grayscale: AnimatedValue::constant(1.0),
            ..Effects::identity()
        });
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(Dimensions {
            width: 10,
            height: 10,
        });
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "orange".to_string(),
                SolidColorDecoder {
                    size: Dimensions {
                        width: 10,
                        height: 10,
                    },
                    rgba: [255, 128, 0, 255],
                },
            )]),
        };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        assert_eq!(
            frame.rgba[0], frame.rgba[1],
            "grayscale penuh: R harus sama dengan G di output akhir"
        );
        assert_eq!(
            frame.rgba[1], frame.rgba[2],
            "grayscale penuh: G harus sama dengan B di output akhir"
        );
    }

    /// Test integrasi crossfade: dua clip warna solid berbeda (merah lalu
    /// biru) bersebelahan TANPA overlap di data (lihat `transition.rs`),
    /// clip kedua punya `transition_in: Crossfade`. Di tengah-tengah window
    /// transisi, hasilnya harus campuran merah+biru (bukan murni salah satu).
    #[test]
    fn render_at_crossfade_blends_previous_and_current_clip() {
        use crate::transition::TransitionIn;

        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "V1");

        let mut first = Clip::new("c1", "red", 0, 1_000).unwrap();
        first.transition_out = None; // out tidak perlu diisi, in di clip kedua sudah cukup
        track.add_clip(first).unwrap();

        let mut second = Clip::new("c2", "blue", 1_000, 1_000).unwrap();
        second.transition_in = Some(TransitionIn::Crossfade { duration: 400 });
        track.add_clip(second).unwrap();

        project.add_track(track);

        let compositor = Compositor::new(Dimensions {
            width: 10,
            height: 10,
        });
        let mut resolver = TestResolver {
            decoders: HashMap::from([
                (
                    "red".to_string(),
                    SolidColorDecoder {
                        size: Dimensions {
                            width: 10,
                            height: 10,
                        },
                        rgba: [255, 0, 0, 255],
                    },
                ),
                (
                    "blue".to_string(),
                    SolidColorDecoder {
                        size: Dimensions {
                            width: 10,
                            height: 10,
                        },
                        rgba: [0, 0, 255, 255],
                    },
                ),
            ]),
        };

        // Posisi 1200 = 200us ke dalam window transisi 400us milik clip
        // kedua (progress 50%) -- hasil blend harus mengandung komponen
        // merah DAN biru, bukan salah satu murni.
        let frame = compositor
            .render_at(&project, 1_200, &mut resolver)
            .unwrap();
        let pixel = &frame.rgba[0..4];
        assert!(pixel[0] > 0, "harus ada sisa komponen merah (clip sebelumnya) saat progress transisi di tengah, didapat R={}", pixel[0]);
        assert!(pixel[2] > 0, "harus ada komponen biru (clip saat ini) saat progress transisi di tengah, didapat B={}", pixel[2]);

        // Di luar window transisi (progress 100%, cukup jauh dari awal clip
        // kedua), hasil harus murni biru -- transisi sudah selesai.
        let frame_after = compositor
            .render_at(&project, 1_900, &mut resolver)
            .unwrap();
        assert_eq!(
            &frame_after.rgba[0..4],
            &[0, 0, 255, 255],
            "setelah window transisi selesai, harus murni biru"
        );
    }

    /// Test fade-from-black: clip tanpa clip sebelumnya di track (clip
    /// pertama), `transition_in: FadeFromBlack`. Di awal clip (progress 0),
    /// opacity harus 0 (hasil blend dengan canvas transparan = tetap
    /// transparan di channel alpha hasil akhir).
    #[test]
    fn render_at_fade_from_black_ramps_opacity_from_zero() {
        use crate::transition::TransitionIn;

        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "V1");
        let mut clip = Clip::new("c1", "red", 0, 1_000).unwrap();
        clip.transition_in = Some(TransitionIn::FadeFromBlack { duration: 500 });
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(Dimensions {
            width: 10,
            height: 10,
        });
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder {
                    size: Dimensions {
                        width: 10,
                        height: 10,
                    },
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        // Tepat di posisi 0 (awal clip, progress transisi 0%): alpha harus 0.
        let frame_start = compositor.render_at(&project, 0, &mut resolver).unwrap();
        assert_eq!(
            frame_start.rgba[3], 0,
            "di awal fade-from-black, alpha harus 0 (belum terlihat)"
        );

        // Di akhir window transisi (500us): alpha sudah penuh (opaque).
        let frame_end = compositor.render_at(&project, 500, &mut resolver).unwrap();
        assert_eq!(
            frame_end.rgba[3], 255,
            "setelah window fade selesai, alpha harus penuh (255)"
        );
    }

    /// Test fade-to-black: clip dengan `transition_out`, opacity harus turun
    /// mendekati akhir clip.
    #[test]
    fn render_at_fade_to_black_ramps_opacity_to_zero() {
        use crate::transition::TransitionOut;

        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "V1");
        let mut clip = Clip::new("c1", "red", 0, 1_000).unwrap();
        clip.transition_out = Some(TransitionOut::FadeToBlack { duration: 500 });
        track.add_clip(clip).unwrap();
        project.add_track(track);

        let compositor = Compositor::new(Dimensions {
            width: 10,
            height: 10,
        });
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder {
                    size: Dimensions {
                        width: 10,
                        height: 10,
                    },
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        // Sebelum window fade-out dimulai (500us pertama dari 1000us total,
        // window fade dimulai di t=500): alpha masih penuh.
        let frame_before = compositor.render_at(&project, 300, &mut resolver).unwrap();
        assert_eq!(
            frame_before.rgba[3], 255,
            "sebelum window fade-to-black, alpha harus masih penuh"
        );

        // Tepat di akhir clip (t=999, 1us sebelum habis): alpha mendekati 0.
        let frame_end = compositor.render_at(&project, 999, &mut resolver).unwrap();
        assert!(
            frame_end.rgba[3] < 10,
            "di akhir clip, alpha harus mendekati 0 (hampir sepenuhnya fade), didapat {}",
            frame_end.rgba[3]
        );
    }

    /// Test integrasi end-to-end clip teks: compositor merender `TextLayer`
    /// langsung (tanpa lewat SourceResolver sama sekali, resolver kosong
    /// sengaja dipakai untuk membuktikan itu) dan hasilnya bisa di-blend
    /// bersama clip media biasa di track lain, sama seperti overlay lainnya.
    #[test]
    fn render_at_renders_text_clip_without_source_resolver() {
        use crate::timeline::{TextAlign, TextLayer};

        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Text, "Teks");
        let text = TextLayer {
            content: "Hi".to_string(),
            font_size: 20.0,
            color: [255, 255, 255, 255],
            align: TextAlign::Center,
            bold: false,
            italic: false,
            font: None,
            outline: None,
            shadow: None,
            background: None,
            letter_spacing: 0.0,
            block: false,
            reveal: None,
        };
        track
            .add_clip(Clip::new_text("c1", 0, 1_000, text).unwrap())
            .unwrap();
        project.add_track(track);

        let compositor = Compositor::new(Dimensions {
            width: 50,
            height: 30,
        });
        // Resolver kosong -- kalau compositor keliru memanggil resolve()
        // untuk clip teks, test ini akan gagal dengan SourceNotResolved.
        let mut resolver = TestResolver {
            decoders: HashMap::new(),
        };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        let has_visible_pixel = frame.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 10);
        assert!(
            has_visible_pixel,
            "teks seharusnya menghasilkan pixel yang terlihat di canvas output"
        );
    }

    /// Test integrasi: clip teks di track atas di-blend di atas clip media
    /// biasa di track bawah, membuktikan teks ikut pipeline blend_onto yang
    /// sama seperti overlay visual lainnya (image/vector/video).
    #[test]
    fn render_at_blends_text_clip_over_media_track() {
        use crate::timeline::{TextAlign, TextLayer};

        let mut project = Project::new("Test");

        let mut bottom = Track::new("t1", TrackKind::Video, "Background");
        bottom
            .add_clip(Clip::new("c1", "red", 0, 1_000).unwrap())
            .unwrap();
        project.add_track(bottom);

        let mut top = Track::new("t2", TrackKind::Text, "Teks");
        let text = TextLayer {
            content: "Overlay".to_string(),
            font_size: 15.0,
            color: [255, 255, 255, 255],
            align: TextAlign::Center,
            bold: false,
            italic: false,
            font: None,
            outline: None,
            shadow: None,
            background: None,
            letter_spacing: 0.0,
            block: false,
            reveal: None,
        };
        top.add_clip(Clip::new_text("c2", 0, 1_000, text).unwrap())
            .unwrap();
        project.add_track(top);

        let compositor = Compositor::new(Dimensions {
            width: 60,
            height: 30,
        });
        let mut resolver = TestResolver {
            decoders: HashMap::from([(
                "red".to_string(),
                SolidColorDecoder {
                    size: Dimensions {
                        width: 60,
                        height: 30,
                    },
                    rgba: [255, 0, 0, 255],
                },
            )]),
        };

        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        // Background merah harus tetap terlihat di pojok (area tanpa teks),
        // membuktikan background tidak tertimpa penuh oleh canvas teks.
        assert_eq!(
            &frame.rgba[0..4],
            &[255, 0, 0, 255],
            "background merah seharusnya tetap terlihat di pojok"
        );
    }

    #[test]
    fn render_at_without_speed_ramping_behaves_like_before() {
        // Regresi: clip tanpa speed eksplisit (default 1.0x dari Clip::new)
        // harus menghasilkan posisi source yang sama persis dengan kalkulasi
        // linear lama (posisi timeline - start_at + source_in), supaya clip
        // yang belum pernah di-keyframe speed-nya tidak berubah perilaku.
        let mut project = Project::new("Test");
        let mut track = Track::new("t1", TrackKind::Video, "Video 1");
        track
            .add_clip(Clip::new("c1", "vid", 100, 1_000).unwrap())
            .unwrap();
        project.add_track(track);

        let compositor = Compositor::new(size());
        let mut resolver = RecordingResolver {
            decoders: HashMap::from([(
                "vid".to_string(),
                RecordingDecoder {
                    size: size(),
                    requested_positions: std::cell::RefCell::new(Vec::new()),
                },
            )]),
        };

        compositor.render_at(&project, 400, &mut resolver).unwrap();

        // posisi timeline 400 - start_at 100 + source_in 0 = 300
        let requested = resolver.decoders["vid"].requested_positions.borrow();
        assert_eq!(requested.as_slice(), &[300]);
    }

    #[test]
    fn framing_rotates_flips_and_crops() {
        // 2x1: merah | biru.
        let frame = || Frame {
            dimensions: Dimensions {
                width: 2,
                height: 1,
            },
            rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
        };
        let red = [255, 0, 0, 255];
        let turned = apply_framing(
            frame(),
            &Framing {
                quarter_turns: 1,
                ..Default::default()
            },
        );
        assert_eq!((turned.dimensions.width, turned.dimensions.height), (1, 2));
        assert_eq!(&turned.rgba[0..4], &red);
        let flipped = apply_framing(
            frame(),
            &Framing {
                flip_horizontal: true,
                ..Default::default()
            },
        );
        assert_eq!(&flipped.rgba[4..8], &red);
        let cropped = apply_framing(
            frame(),
            &Framing {
                crop_left: 0.5,
                ..Default::default()
            },
        );
        assert_eq!(cropped.dimensions.width, 1);
        assert_eq!(&cropped.rgba[0..4], &[0, 0, 255, 255]);
    }

    #[test]
    fn preview_scale_matches_full_render_layout() {
        let size = Dimensions {
            width: 8,
            height: 8,
        };
        let mut registry = crate::media::registry::SourceRegistry::new(size);
        registry.register_raw_rgba("s", 4, 4, [255u8, 0, 0, 255].repeat(16));
        let mut clip = Clip::new("c", "s", 0, 1_000_000).unwrap();
        clip.transform.position_x = crate::keyframe::AnimatedValue::constant(4.0);
        let mut track = crate::timeline::Track::new("t", crate::timeline::TrackKind::Video, "V");
        track.add_clip(clip).unwrap();
        let mut project = Project::new("p");
        project.add_track(track);

        let frame = Compositor::preview(size, 0.5)
            .render_at(&project, 0, &mut registry)
            .unwrap();
        assert_eq!(
            frame.dimensions,
            Dimensions {
                width: 4,
                height: 4
            }
        );
        let alpha = |x: usize, y: usize| frame.rgba[(y * 4 + x) * 4 + 3];
        assert_eq!(
            (alpha(1, 0), alpha(2, 0), alpha(3, 1), alpha(2, 2)),
            (0, 255, 255, 0)
        );

        let small = Dimensions {
            width: 4,
            height: 4,
        };
        let exported = Compositor::scaled(size, small)
            .render_at(&project, 0, &mut registry)
            .unwrap();
        assert_eq!(exported.rgba, frame.rgba);
    }

    #[test]
    fn color_modes_and_mask_behave() {
        let (s, d) = ([0.9, 0.2, 0.4], [0.1, 0.6, 0.5]);
        assert!((luminance(blend_rgb(BlendMode::Color, s, d)) - luminance(d)).abs() < 0.01);
        assert!((luminance(blend_rgb(BlendMode::Luminosity, s, d)) - luminance(s)).abs() < 0.01);
        assert_eq!(blend_channel(BlendMode::Subtract, 0.75, 0.5), 0.0);
        assert_eq!(blend_channel(BlendMode::HardLight, 0.25, 0.5), 0.25);

        let size = Dimensions {
            width: 2,
            height: 1,
        };
        let solid = |rgba: [u8; 8]| Frame {
            dimensions: size,
            rgba: rgba.to_vec(),
        };
        let backdrop = solid([9, 9, 9, 255, 9, 9, 9, 255]);
        let shape = Frame {
            dimensions: Dimensions {
                width: 1,
                height: 1,
            },
            rgba: vec![0, 0, 0, 255],
        };
        for (exclude, expected) in [(false, [200, 9]), (true, [9, 200])] {
            let mut canvas = solid([200, 200, 200, 255, 200, 200, 200, 255]);
            mask_onto(&mut canvas, &backdrop, &shape, 0.0, 0.0, exclude);
            assert_eq!([canvas.rgba[0], canvas.rgba[4]], expected);
        }
    }

    #[test]
    fn blend_modes_mix_with_the_layer_below() {
        assert_eq!(blend_channel(BlendMode::Multiply, 0.5, 0.5), 0.25);
        assert_eq!(blend_channel(BlendMode::Screen, 0.5, 0.5), 0.75);
        assert_eq!(blend_channel(BlendMode::SoftLight, 0.5, 0.3), 0.3);
        let size = Dimensions {
            width: 1,
            height: 1,
        };
        let pixel = |rgba: [u8; 4]| Frame {
            dimensions: size,
            rgba: rgba.to_vec(),
        };
        let mut canvas = pixel([200, 100, 0, 255]);
        blend_onto(
            &mut canvas,
            &pixel([0, 255, 255, 255]),
            0.0,
            0.0,
            BlendMode::Multiply,
        );
        assert_eq!(canvas.rgba, [0, 100, 0, 255]);
        // Tanpa lapisan bawah, warna aslinya yang tampil.
        let mut empty = pixel([0, 0, 0, 0]);
        blend_onto(
            &mut empty,
            &pixel([10, 20, 30, 255]),
            0.0,
            0.0,
            BlendMode::Multiply,
        );
        assert_eq!(empty.rgba, [10, 20, 30, 255]);
    }

    #[test]
    fn wipe_hides_pixels_right_of_the_edge() {
        let size = Dimensions {
            width: 4,
            height: 1,
        };
        let mut frame = Frame {
            dimensions: size,
            rgba: vec![255; 16],
        };
        wipe_from_left(&mut frame, 0.0, 2.0);
        let alpha: Vec<u8> = frame.rgba.chunks(4).map(|p| p[3]).collect();
        assert_eq!(alpha, [255, 255, 0, 0]);
    }

    #[test]
    fn background_fills_canvas_and_checker_alternates() {
        let mut project = Project::new("bg");
        project.background = Background::Checker;
        let compositor = Compositor::new(Dimensions {
            width: 48,
            height: 48,
        });
        let mut resolver = TestResolver {
            decoders: HashMap::new(),
        };
        let frame = compositor.render_at(&project, 0, &mut resolver).unwrap();
        assert_eq!(&frame.rgba[0..4], [255, 255, 255, 255]);
        assert_eq!(&frame.rgba[8..12], [204, 204, 204, 255]);
    }
}
