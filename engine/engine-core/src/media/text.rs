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

use std::sync::{Arc, OnceLock, RwLock};
use resvg::tiny_skia;
use resvg::usvg::{fontdb, Options, Transform as UsvgTransform, Tree};

use super::source::{Dimensions, Frame, MediaError};
use crate::timeline::{TextAlign, TextLayer};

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
    let svg = build_svg(layer, target_size);

    let options = Options {
        fontdb: fonts().read().unwrap().clone(),
        ..Options::default()
    };

    let tree = Tree::from_str(&svg, &options)
        .map_err(|e| MediaError::DecodeFailed(format!("Gagal parse SVG teks: {e}")))?;

    let Dimensions { width, height } = target_size;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| MediaError::DecodeFailed("ukuran target tidak valid".to_string()))?;

    resvg::render(&tree, UsvgTransform::identity(), &mut pixmap.as_mut());

    Ok(Frame {
        dimensions: target_size,
        rgba: unpremultiply(pixmap.take()),
    })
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

/// Bangun dokumen SVG dari `TextLayer`. `font-family="Inter"` cocok dengan
/// nama keluarga yang terbaca `fontdb` dari `FONT_INTER_VARIABLE` -- resvg
/// mencari font lewat family name ini, bukan lewat path/embed langsung di SVG.
///
/// `text-anchor`+`x` dipakai untuk horizontal alignment (`TextAlign`),
/// `dominant-baseline="central"` + `y` dihitung manual untuk mendekati
/// vertical-center yang konsisten lintas ukuran font.
fn build_svg(layer: &TextLayer, target_size: Dimensions) -> String {
    let Dimensions { width, height } = target_size;
    let (anchor, x) = match layer.align {
        TextAlign::Left => ("start", 0.0),
        TextAlign::Center => ("middle", width as f64 / 2.0),
        TextAlign::Right => ("end", width as f64),
    };
    let y = height as f64 / 2.0;

    let [r, g, b, a] = layer.color;
    let fill = format!("#{r:02x}{g:02x}{b:02x}");
    let fill_opacity = a as f64 / 255.0;

    let weight = if layer.bold { "700" } else { "400" };
    let style = if layer.italic { "italic" } else { "normal" };

    let family = layer.font.as_deref().unwrap_or("Inter").replace(['\'', '"'], "");
    // Tanpa file tebal (termasuk font variable): tebalkan dengan garis tepi.
    let stroke = if layer.bold && !has_bold_face(&family) {
        format!(r#" stroke="{fill}" stroke-width="{}" stroke-opacity="{fill_opacity}""#, layer.font_size * 0.035)
    } else {
        String::new()
    };

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">
    <text x="{x}" y="{y}" font-family="'{family}', Inter" font-size="{font_size}"{stroke} font-weight="{weight}" font-style="{style}" fill="{fill}" fill-opacity="{fill_opacity}" text-anchor="{anchor}" dominant-baseline="central" xml:space="preserve">{escaped}</text>
</svg>"##,
        font_size = layer.font_size,
        family = escape_xml(&family),
        escaped = escape_xml(&layer.content),
    )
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
            italic: false,            font: None,
        }
    }

    #[test]
    fn render_text_layer_produces_frame_at_target_size() {
        let frame = render_text_layer(&layer("Hi"), Dimensions { width: 40, height: 20 }).unwrap();
        assert_eq!(frame.dimensions, Dimensions { width: 40, height: 20 });
        assert_eq!(frame.rgba.len(), 40 * 20 * 4);
    }

    #[test]
    fn render_text_layer_draws_visible_pixels_for_nonempty_text() {
        // Teks merah solid di kanvas kosong -- harus ada pixel dengan alpha
        // signifikan di suatu tempat (bukan semuanya transparan).
        let frame = render_text_layer(&layer("A"), Dimensions { width: 50, height: 30 }).unwrap();
        let has_visible_pixel = frame.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 10);
        assert!(has_visible_pixel, "teks seharusnya menghasilkan pixel yang terlihat");
    }

    #[test]
    fn render_text_layer_empty_string_produces_fully_transparent_frame() {
        let frame = render_text_layer(&layer(""), Dimensions { width: 20, height: 20 }).unwrap();
        assert!(frame.rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn render_text_layer_escapes_xml_special_characters() {
        // Konten dengan karakter spesial XML tidak boleh membuat parse SVG
        // gagal (dulu bisa merusak struktur dokumen kalau tidak di-escape).
        let result = render_text_layer(&layer("<b>&\"'"), Dimensions { width: 50, height: 20 });
        assert!(result.is_ok(), "konten dengan karakter spesial XML harus tetap bisa di-render");
    }

    #[test]
    fn render_text_layer_output_is_straight_alpha_not_premultiplied() {
        let mut l = layer("A");
        l.color = [255, 0, 0, 128]; // merah, alpha ~50%
        let frame = render_text_layer(&l, Dimensions { width: 50, height: 30 }).unwrap();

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
            assert!(pixel[0] > 200, "R harus straight alpha (~255), didapat: {}", pixel[0]);
        }
    }

    #[test]
    fn registered_font_is_used_and_bold_changes_pixels() {
        let family = register_font(FONT_INTER_VARIABLE.to_vec()).unwrap();
        let mut l = layer("MM");
        l.font = Some(family);
        l.font_size = 20.0;
        let ink = |l: &TextLayer| {
            let frame = render_text_layer(l, Dimensions { width: 60, height: 30 }).unwrap();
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
        let svg = build_svg(&l, Dimensions { width: 10, height: 10 });
        assert!(svg.contains("font-weight=\"700\""));
        assert!(svg.contains("font-style=\"italic\""));
    }

    #[test]
    fn build_svg_maps_text_align_to_svg_anchor() {
        let mut l = layer("X");
        l.align = TextAlign::Left;
        assert!(build_svg(&l, Dimensions { width: 10, height: 10 }).contains("text-anchor=\"start\""));

        l.align = TextAlign::Right;
        assert!(build_svg(&l, Dimensions { width: 10, height: 10 }).contains("text-anchor=\"end\""));

        l.align = TextAlign::Center;
        assert!(build_svg(&l, Dimensions { width: 10, height: 10 }).contains("text-anchor=\"middle\""));
    }
}
