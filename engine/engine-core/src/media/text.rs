//! Rendering teks ke frame RGBA.
//!
//! Berbeda dari `image.rs`/`vector.rs`/`video.rs`, teks BUKAN decoder untuk
//! file eksternal (tidak ada "source_id" yang di-resolve lewat
//! `SourceRegistry`) -- kontennya (string, font, warna, ukuran) didefinisikan
//! langsung di timeline lewat `TextLayer` (lihat `timeline.rs`), sama seperti
//! `Transform`/`Mask` yang melekat ke `Clip`. Karena itu modul ini tidak
//! mengimplementasikan trait `FrameDecoder` -- cukup satu fungsi murni
//! `render_text_layer()` yang dipanggil langsung oleh `compositor.rs`.
//!
//! Pendekatan rendering: bangun dokumen SVG `<text>` secara programatik dari
//! `TextLayer`, lalu rasterisasi pakai `resvg` (yang sama dipakai
//! `vector.rs`) -- bukan menambah dependency font-rendering baru. `resvg`
//! (lewat `usvg`) sudah membawa `fontdb` sebagai dependency transitif untuk
//! keperluan ini.
//!
//! Font HARUS di-embed di binary (`include_bytes!`), bukan dibaca dari
//! font sistem: font sistem tidak bisa diandalkan ada di semua
//! environment (server CI, browser WASM) -- lihat `FONT_INTER_VARIABLE`.
//! Custom font upload oleh user adalah peningkatan lanjutan (belum ada).

use resvg::tiny_skia;
use resvg::usvg::{fontdb, Options, Transform as UsvgTransform, Tree};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use super::source::{Dimensions, Frame, MediaError};
use crate::timeline::{RevealKind, TextAlign, TextLayer, TimeUs};

/// Font default: Inter (variable font, SIL Open Font License) di-embed
/// langsung di binary supaya rendering teks konsisten di semua platform
/// (native, WASM) tanpa bergantung font sistem yang mungkin tidak ada.
/// Lisensi lengkap di `assets/fonts/Inter-OFL.txt`.
static FONT_INTER_VARIABLE: &[u8] = include_bytes!("../../assets/fonts/Inter-Variable.ttf");

/// Rasterisasi sebuah `TextLayer` jadi `Frame` RGBA berukuran `target_size`.
///
/// Dipanggil langsung oleh `compositor.rs` untuk clip yang punya field
/// `text: Some(..)` -- tidak lewat `SourceResolver` sama sekali, karena
/// tidak ada file eksternal yang perlu di-resolve.
pub fn render_text_layer(layer: &TextLayer, target_size: Dimensions) -> Result<Frame, MediaError> {
    render_text_layer_at(layer, target_size, 0)
}

/// Seperti [`render_text_layer`], pada waktu `time` (relatif ke awal klip)
/// supaya animasi per huruf ikut bergerak.
pub fn render_text_layer_at(
    layer: &TextLayer,
    target_size: Dimensions,
    time: TimeUs,
) -> Result<Frame, MediaError> {
    // Lebar blok teks hanya perlu diukur untuk kotak latar dan rata blok.
    let needs_width =
        layer.background.is_some() || (layer.block && layer.align != TextAlign::Center);
    let block_width = if needs_width {
        let probe = TextLayer {
            align: TextAlign::Center,
            outline: None,
            shadow: None,
            background: None,
            block: false,
            reveal: None,
            ..layer.clone()
        };
        parse(&build_svg(&probe, target_size, 0.0, 0))?
            .root()
            .abs_bounding_box()
            .width() as f64
    } else {
        0.0
    };
    rasterize(
        &build_svg(layer, target_size, block_width, time),
        target_size,
    )
}

fn parse(svg: &str) -> Result<Tree, MediaError> {
    let options = Options {
        fontdb: fonts().read().unwrap().clone(),
        ..Options::default()
    };
    Tree::from_str(svg, &options)
        .map_err(|e| MediaError::DecodeFailed(format!("Gagal parse SVG: {e}")))
}

/// Gambar dokumen SVG ke frame seukuran `target_size`.
pub(super) fn rasterize(svg: &str, target_size: Dimensions) -> Result<Frame, MediaError> {
    let tree = parse(svg)?;
    let mut pixmap = tiny_skia::Pixmap::new(target_size.width, target_size.height)
        .ok_or_else(|| MediaError::DecodeFailed("ukuran target tidak valid".to_string()))?;
    resvg::render(&tree, UsvgTransform::identity(), &mut pixmap.as_mut());
    Ok(Frame {
        dimensions: target_size,
        rgba: unpremultiply(pixmap.take()),
    })
}

/// Atribut SVG `fill`/`stroke` beserta opacity-nya.
pub(super) fn paint(name: &str, [r, g, b, a]: [u8; 4]) -> String {
    format!(
        r##"{name}="#{r:02x}{g:02x}{b:02x}" {name}-opacity="{}""##,
        a as f64 / 255.0
    )
}

/// Font dimuat sekali saja, bukan tiap frame.
fn fonts() -> &'static RwLock<Arc<fontdb::Database>> {
    static FONTS: OnceLock<RwLock<Arc<fontdb::Database>>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut fontdb = fontdb::Database::new();
        fontdb.load_font_data(FONT_INTER_VARIABLE.to_vec());
        RwLock::new(Arc::new(fontdb))
    })
}

static FONT_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Berubah tiap ada font baru; dipakai untuk membuang hasil gambar lama.
pub(crate) fn font_generation() -> u64 {
    FONT_GENERATION.load(Ordering::Relaxed)
}

/// Daftarkan file font (TTF/OTF) dan kembalikan nama keluarganya, untuk diisi
/// ke `TextLayer::font`.
pub fn register_font(bytes: Vec<u8>) -> Result<String, MediaError> {
    let mut guard = fonts().write().unwrap();
    let mut updated = (**guard).clone();
    let ids = updated.load_font_source(fontdb::Source::Binary(Arc::new(bytes)));
    let family = ids
        .first()
        .and_then(|id| updated.face(*id))
        .and_then(|face| face.families.first())
        .map(|(name, _)| name.clone())
        .ok_or_else(|| MediaError::DecodeFailed("file font tidak valid".to_string()))?;
    *guard = Arc::new(updated);
    FONT_GENERATION.fetch_add(1, Ordering::Relaxed);
    Ok(family)
}

/// Apakah keluarga ini punya file tebal sendiri.
fn has_bold_face(family: &str) -> bool {
    let db = fonts().read().unwrap().clone();
    let found = db
        .faces()
        .any(|face| face.weight.0 >= 600 && face.families.iter().any(|(name, _)| name == family));
    found
}

/// Bangun dokumen SVG dari `TextLayer`: kotak latar, lalu (dengan bayangan)
/// garis tepi dan isi huruf. Tiap baris jadi elemen `<text>` sendiri.
/// `block_width` = lebar baris terpanjang, lihat `render_text_layer`.
fn build_svg(layer: &TextLayer, target_size: Dimensions, block_width: f64, time: TimeUs) -> String {
    let Dimensions { width, height } = target_size;
    let size = layer.font_size;
    let center = width as f64 / 2.0;
    let (anchor, x) = match layer.align {
        TextAlign::Left => (
            "start",
            if layer.block {
                center - block_width / 2.0
            } else {
                0.0
            },
        ),
        TextAlign::Center => ("middle", center),
        TextAlign::Right => (
            "end",
            if layer.block {
                center + block_width / 2.0
            } else {
                width as f64
            },
        ),
    };

    let weight = if layer.bold { "700" } else { "400" };
    let style = if layer.italic { "italic" } else { "normal" };
    let family = layer
        .font
        .as_deref()
        .unwrap_or("Inter")
        .replace(['\'', '"'], "");
    // Tanpa file tebal (termasuk font variable): tebalkan dengan garis tepi.
    let embolden = if layer.bold && !has_bold_face(&family) {
        size * 0.035
    } else {
        0.0
    };
    let family = escape_xml(&family);

    let lines: Vec<&str> = layer.content.split('\n').collect();
    let line_height = size * 1.2;
    let top = height as f64 / 2.0 - line_height * (lines.len() - 1) as f64 / 2.0;
    let letters = reveal_letters(layer, &lines, time);
    // `fill_alpha`/`stroke_alpha`: opacity dasar, dikalikan opacity tiap huruf.
    let draw = |attributes: &str, fill_alpha: f64, stroke_alpha: f64| -> String {
        lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                format!(
                    r#"<text x="{x}" y="{y}" font-family="'{family}', Inter" font-size="{size}" font-weight="{weight}" font-style="{style}" letter-spacing="{spacing}" text-anchor="{anchor}" dominant-baseline="central" xml:space="preserve" {attributes}>{text}</text>"#,
                    y = top + line_height * i as f64,
                    spacing = layer.letter_spacing * size,
                    text = match &letters {
                        Some(letters) => spans(line, &letters[i], fill_alpha, stroke_alpha),
                        None => escape_xml(line),
                    },
                )
            })
            .collect()
    };

    let mut glyphs = String::new();
    if let Some(outline) = layer.outline {
        // Setengah garis tertutup isi huruf, jadi lebarnya digandakan.
        glyphs += &draw(
            &format!(
                r#"{} {} stroke-width="{}" stroke-linejoin="round""#,
                paint("fill", outline.color),
                paint("stroke", outline.color),
                outline.width * size * 2.0 + embolden,
            ),
            outline.color[3] as f64 / 255.0,
            outline.color[3] as f64 / 255.0,
        );
    }
    let stroke = if embolden > 0.0 {
        format!(
            r#" {} stroke-width="{embolden}""#,
            paint("stroke", layer.color)
        )
    } else {
        String::new()
    };
    let alpha = layer.color[3] as f64 / 255.0;
    glyphs += &draw(
        &format!("{}{stroke}", paint("fill", layer.color)),
        alpha,
        alpha,
    );

    if let Some(shadow) = layer.shadow {
        let [r, g, b, a] = shadow.color;
        glyphs = format!(
            r##"<filter id="s" filterUnits="userSpaceOnUse" x="0" y="0" width="{width}" height="{height}"><feDropShadow dx="{dx}" dy="{dy}" stdDeviation="{blur}" flood-color="#{r:02x}{g:02x}{b:02x}" flood-opacity="{opacity}"/></filter><g filter="url(#s)">{glyphs}</g>"##,
            dx = shadow.dx * size,
            dy = shadow.dy * size,
            blur = shadow.blur.max(0.0) * size,
            opacity = a as f64 / 255.0,
        );
    }

    let background = layer.background.map_or_else(String::new, |color| {
        let box_width = block_width + size * 0.6;
        let box_height = line_height * lines.len() as f64 + size * 0.2;
        format!(
            r#"<rect x="{}" y="{}" width="{box_width}" height="{box_height}" rx="{}" {}/>"#,
            center - box_width / 2.0,
            (height as f64 - box_height) / 2.0,
            size * 0.2,
            paint("fill", color),
        )
    });

    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">{background}{glyphs}</svg>"#
    )
}

/// Keadaan satu huruf: seberapa tampak (0..1) dan geser turunnya dalam pixel.
#[derive(Clone, Copy)]
struct Letter {
    alpha: f64,
    dy: f64,
}

/// Keadaan tiap huruf per baris; `None` kalau teksnya tidak dianimasikan.
fn reveal_letters(layer: &TextLayer, lines: &[&str], time: TimeUs) -> Option<Vec<Vec<Letter>>> {
    let reveal = layer.reveal.as_ref()?;
    let size = layer.font_size;
    let progress = reveal
        .progress
        .value_at(time)
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    let total: usize = lines.iter().map(|line| line.chars().count()).sum();
    let words: usize = lines
        .iter()
        .map(|line| line.split_whitespace().count())
        .sum();
    let (mut letter, mut word) = (0usize, 0usize);
    let result = lines
        .iter()
        .map(|line| {
            let mut in_word = false;
            line.chars()
                .map(|c| {
                    let i = letter;
                    letter += 1;
                    if c.is_whitespace() {
                        in_word = false;
                    } else if !in_word {
                        in_word = true;
                        word += 1;
                    }
                    match reveal.kind {
                        RevealKind::Typewriter => {
                            let shown = (progress * total as f64 + 1e-9).floor() as usize;
                            Letter {
                                alpha: if i < shown { 1.0 } else { 0.0 },
                                dy: 0.0,
                            }
                        }
                        RevealKind::Rise => {
                            // Tiga huruf bergerak bersamaan.
                            let alpha =
                                ((progress * (total + 2) as f64 - i as f64) / 3.0).clamp(0.0, 1.0);
                            Letter {
                                alpha,
                                dy: (1.0 - alpha).powi(2) * size * 0.6,
                            }
                        }
                        RevealKind::Words => {
                            // Spasi ikut kata sebelumnya, tidak terlihat juga.
                            let index = word.saturating_sub(1);
                            let alpha = (progress * words as f64 - index as f64).clamp(0.0, 1.0);
                            Letter {
                                alpha,
                                dy: (1.0 - alpha).powi(2) * size * 0.3,
                            }
                        }
                        RevealKind::Wave => {
                            let turns = time as f64 / reveal.period.max(1) as f64;
                            let dy = (std::f64::consts::TAU * turns - i as f64 * 0.5).sin()
                                * size
                                * 0.15;
                            Letter { alpha: 1.0, dy }
                        }
                    }
                })
                .collect()
        })
        .collect();
    Some(result)
}

/// Tiap huruf jadi `<tspan>`; huruf tersembunyi tetap makan tempat.
fn spans(line: &str, letters: &[Letter], fill_alpha: f64, stroke_alpha: f64) -> String {
    // `dy` di SVG menumpuk, jadi yang ditulis selisih dari huruf sebelumnya.
    let mut previous = 0.0;
    line.chars()
        .zip(letters)
        .map(|(c, letter)| {
            let dy = letter.dy - previous;
            previous = letter.dy;
            let hidden = if letter.alpha <= 0.0 {
                r#" visibility="hidden""#
            } else {
                ""
            };
            format!(
                r#"<tspan dy="{dy}" fill-opacity="{}" stroke-opacity="{}"{hidden}>{}</tspan>"#,
                fill_alpha * letter.alpha,
                stroke_alpha * letter.alpha,
                escape_xml(&c.to_string()),
            )
        })
        .collect()
}

/// Escape karakter spesial XML supaya konten teks user tidak merusak
/// struktur SVG (mis. kalau isinya mengandung `<`, `&`, dst).
fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Sama seperti `vector.rs::unpremultiply` -- `tiny_skia::Pixmap` memakai
/// premultiplied alpha, `Frame` di seluruh engine memakai straight alpha.
/// Duplikat kecil (bukan di-share) untuk alasan sama seperti
/// `timebase_to_us` di `video.rs`/`audio.rs`: helper sekecil ini tidak
/// sepadan dipindah ke modul shared hanya demi 1 duplikasi.
fn unpremultiply(mut rgba: Vec<u8>) -> Vec<u8> {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let a = pixel[3];
        if a == 0 || a == 255 {
            continue;
        }
        let alpha = a as f32 / 255.0;
        for channel in pixel.iter_mut().take(3) {
            *channel = (*channel as f32 / alpha).round().min(255.0) as u8;
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::TextAlign;

    fn layer(content: &str) -> TextLayer {
        TextLayer {
            content: content.to_string(),
            font_size: 10.0,
            color: [255, 0, 0, 255],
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
        }
    }

    fn visible(layer: &TextLayer, time: i64) -> usize {
        let size = Dimensions {
            width: 200,
            height: 60,
        };
        let frame = render_text_layer_at(layer, size, time).unwrap();
        frame.rgba.chunks(4).filter(|p| p[3] > 0).count()
    }

    #[test]
    fn reveal_follows_progress() {
        use crate::keyframe::{AnimatedValue, Easing, Keyframe};
        use crate::timeline::TextReveal;
        for kind in [RevealKind::Typewriter, RevealKind::Rise, RevealKind::Words] {
            let mut progress = AnimatedValue::new();
            progress.add_keyframe(Keyframe::new(0, 0.0, Easing::Linear));
            progress.add_keyframe(Keyframe::new(1000, 1.0, Easing::Linear));
            let mut text = layer("halo dunia");
            text.font_size = 24.0;
            text.reveal = Some(TextReveal {
                kind,
                progress,
                period: 0,
            });
            let (none, half, full) = (visible(&text, 0), visible(&text, 500), visible(&text, 1000));
            assert_eq!(none, 0, "{kind:?}");
            assert!(half > 0 && half < full, "{kind:?}: {half} {full}");
        }
    }

    #[test]
    fn wave_moves_letters_over_time() {
        use crate::timeline::TextReveal;
        let mut text = layer("halo dunia");
        text.font_size = 24.0;
        text.reveal = Some(TextReveal {
            kind: RevealKind::Wave,
            progress: Default::default(),
            period: 1000,
        });
        let size = Dimensions {
            width: 200,
            height: 60,
        };
        let a = render_text_layer_at(&text, size, 0).unwrap();
        let b = render_text_layer_at(&text, size, 250).unwrap();
        assert_ne!(a.rgba, b.rgba);
    }

    #[test]
    fn render_text_layer_produces_frame_at_target_size() {
        let frame = render_text_layer(
            &layer("Hi"),
            Dimensions {
                width: 40,
                height: 20,
            },
        )
        .unwrap();
        assert_eq!(
            frame.dimensions,
            Dimensions {
                width: 40,
                height: 20
            }
        );
        assert_eq!(frame.rgba.len(), 40 * 20 * 4);
    }

    #[test]
    fn render_text_layer_draws_visible_pixels_for_nonempty_text() {
        // Teks merah solid di kanvas kosong -- harus ada pixel dengan alpha
        // signifikan di suatu tempat (bukan semuanya transparan).
        let frame = render_text_layer(
            &layer("A"),
            Dimensions {
                width: 50,
                height: 30,
            },
        )
        .unwrap();
        let has_visible_pixel = frame.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 10);
        assert!(
            has_visible_pixel,
            "teks seharusnya menghasilkan pixel yang terlihat"
        );
    }

    #[test]
    fn render_text_layer_empty_string_produces_fully_transparent_frame() {
        let frame = render_text_layer(
            &layer(""),
            Dimensions {
                width: 20,
                height: 20,
            },
        )
        .unwrap();
        assert!(frame.rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn render_text_layer_escapes_xml_special_characters() {
        // Konten dengan karakter spesial XML tidak boleh membuat parse SVG
        // gagal (dulu bisa merusak struktur dokumen kalau tidak di-escape).
        let result = render_text_layer(
            &layer("<b>&\"'"),
            Dimensions {
                width: 50,
                height: 20,
            },
        );
        assert!(
            result.is_ok(),
            "konten dengan karakter spesial XML harus tetap bisa di-render"
        );
    }

    #[test]
    fn render_text_layer_output_is_straight_alpha_not_premultiplied() {
        let mut l = layer("A");
        l.color = [255, 0, 0, 128]; // merah, alpha ~50%
        let frame = render_text_layer(
            &l,
            Dimensions {
                width: 50,
                height: 30,
            },
        )
        .unwrap();

        // Cari pixel yang paling terlihat (alpha tertinggi) -- straight alpha
        // berarti channel merahnya harus tetap tinggi (~255), bukan teredam
        // ke arah setengah (~127) seperti premultiplied.
        let pixel = frame
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .max_by_key(|p| p[3])
            .unwrap();
        if pixel[3] > 50 {
            assert!(
                pixel[0] > 200,
                "R harus straight alpha (~255), didapat: {}",
                pixel[0]
            );
        }
    }

    #[test]
    fn registered_font_is_used_and_bold_changes_pixels() {
        let family = register_font(FONT_INTER_VARIABLE.to_vec()).unwrap();
        let mut l = layer("MM");
        l.font = Some(family);
        l.font_size = 20.0;
        let ink = |l: &TextLayer| {
            let frame = render_text_layer(
                l,
                Dimensions {
                    width: 60,
                    height: 30,
                },
            )
            .unwrap();
            frame.rgba.chunks(4).map(|p| p[3] as u64).sum::<u64>()
        };
        let regular = ink(&l);
        l.bold = true;
        assert!(ink(&l) > regular);
        assert!(register_font(vec![1, 2, 3]).is_err());
    }

    #[test]
    fn build_svg_respects_bold_and_italic_flags() {
        let mut l = layer("X");
        l.bold = true;
        l.italic = true;
        let svg = build_svg(
            &l,
            Dimensions {
                width: 10,
                height: 10,
            },
            0.0,
            0,
        );
        assert!(svg.contains("font-weight=\"700\""));
        assert!(svg.contains("font-style=\"italic\""));
    }

    #[test]
    fn build_svg_maps_text_align_to_svg_anchor() {
        let mut l = layer("X");
        l.align = TextAlign::Left;
        assert!(build_svg(
            &l,
            Dimensions {
                width: 10,
                height: 10
            },
            0.0,
            0
        )
        .contains("text-anchor=\"start\""));

        l.align = TextAlign::Right;
        assert!(build_svg(
            &l,
            Dimensions {
                width: 10,
                height: 10
            },
            0.0,
            0
        )
        .contains("text-anchor=\"end\""));

        l.align = TextAlign::Center;
        assert!(build_svg(
            &l,
            Dimensions {
                width: 10,
                height: 10
            },
            0.0,
            0
        )
        .contains("text-anchor=\"middle\""));
    }
}

#[cfg(test)]
mod style_tests {
    use super::*;
    use crate::timeline::{Stroke, TextShadow};

    #[test]
    fn renders_multiline_outline_shadow_and_background() {
        let size = Dimensions {
            width: 300,
            height: 200,
        };
        let painted = |layer: &TextLayer| {
            let frame = render_text_layer(layer, size).unwrap();
            frame.rgba.chunks(4).filter(|p| p[3] > 0).count()
        };
        let mut layer = TextLayer::new("Ab", 30.0);
        let plain = painted(&layer);
        layer.content = "Ab\nCd".to_string();
        let two_lines = painted(&layer);
        assert!(two_lines > plain);
        layer.outline = Some(Stroke {
            color: [255, 0, 0, 255],
            width: 0.1,
        });
        let outlined = painted(&layer);
        assert!(outlined > two_lines);
        layer.shadow = Some(TextShadow {
            color: [0, 0, 0, 255],
            dx: 0.2,
            dy: 0.2,
            blur: 0.05,
        });
        assert!(painted(&layer) > outlined);
        layer.background = Some([0, 0, 0, 255]);
        layer.block = true;
        layer.align = TextAlign::Left;
        assert!(painted(&layer) > 60 * 72);
    }
}
