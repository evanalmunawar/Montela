//! Bentuk vektor (`ShapeLayer`) ke frame RGBA, lewat SVG + resvg seperti teks.

use super::source::{Dimensions, Frame, MediaError};
use super::text::{paint, rasterize};
use crate::timeline::{LineCap, LineEnd, LineJoin, ShapeLayer, TimeUs};

/// Gambar bentuk di tengah kanvas seukuran `target_size`.
pub fn render_shape_layer(
    layer: &ShapeLayer,
    target_size: Dimensions,
) -> Result<Frame, MediaError> {
    render_shape_layer_at(layer, target_size, 0)
}

/// Seperti [`render_shape_layer`] pada waktu `time` (relatif ke awal klip).
pub fn render_shape_layer_at(
    layer: &ShapeLayer,
    target_size: Dimensions,
    time: TimeUs,
) -> Result<Frame, MediaError> {
    let Dimensions { width, height } = target_size;
    let side = layer.size.max(0.0) * width.min(height) as f64;
    let (cx, cy) = (width as f64 / 2.0, height as f64 / 2.0);
    let path = place_path(
        &layer.path,
        side * layer.stretch / 100.0,
        side / 100.0,
        cx,
        cy,
    )?;

    let fill = layer
        .fill
        .map_or_else(|| r#"fill="none""#.to_string(), |c| paint("fill", c));
    let line = layer.stroke.map(|stroke| {
        let width = layer
            .stroke_width
            .as_ref()
            .and_then(|w| w.value_at(time))
            .unwrap_or(stroke.width);
        (stroke.color, (width * side).max(0.0))
    });
    // Garis dan hiasannya digambar padat lalu ditransparankan sekaligus,
    // supaya bagian yang bertumpuk tidak jadi lebih pekat.
    let stroke = line.filter(|(_, width)| *width > 0.0).map_or_else(String::new, |([r, g, b, a], width)| {
        let color = paint("fill", [r, g, b, 255]);
        let cap = match layer.cap {
            LineCap::Butt => "butt",
            LineCap::Round => "round",
            LineCap::Square => "square",
        };
        let join = match layer.join {
            LineJoin::Bevel => "bevel",
            LineJoin::Round => "round",
            LineJoin::Miter => "miter",
        };
        let ends: String = open_ends(&path)
            .iter()
            .flat_map(|(start, end)| [decoration(layer.start_end, *start, width), decoration(layer.end_end, *end, width)])
            .map(|d| if d.is_empty() { d } else { format!(r#"<path d="{d}" {color}/>"#) })
            .collect();
        format!(
            r#"<g opacity="{}"><path d="{path}" fill="none" {} stroke-width="{width}" stroke-linejoin="{join}" stroke-linecap="{cap}"/>{ends}</g>"#,
            a as f64 / 255.0,
            paint("stroke", [r, g, b, 255]),
        )
    });
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><g transform="rotate({} {cx} {cy})"><path d="{path}" {fill}/>{stroke}</g></svg>"#,
        layer.rotation,
    );
    rasterize(&svg, target_size)
}

/// Ujung garis: titiknya dan arah keluar (panjang 1).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Tip {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
}

/// Arah keluar di `points[0]`, dilihat dari titik kontrol berikutnya yang berbeda.
fn tip<'a>(mut points: impl Iterator<Item = &'a (f64, f64)>) -> Option<Tip> {
    let &(x, y) = points.next()?;
    let &(px, py) = points.find(|(px, py)| (px - x).hypot(py - y) > 0.01)?;
    let length = (x - px).hypot(y - py);
    Some(Tip {
        x,
        y,
        dx: (x - px) / length,
        dy: (y - py) / length,
    })
}

/// Awal dan akhir tiap subpath yang tidak ditutup `Z`.
fn open_ends(path: &str) -> Vec<(Tip, Tip)> {
    let mut out = Vec::new();
    for part in path.split('M').filter(|p| !p.trim().is_empty()) {
        if part.contains('Z') {
            continue;
        }
        let numbers: Vec<f64> = part
            .split_whitespace()
            .filter_map(|t| t.parse().ok())
            .collect();
        let points: Vec<(f64, f64)> = numbers
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[x, y]| (x, y))
            .collect();
        if let (Some(start), Some(end)) = (tip(points.iter()), tip(points.iter().rev())) {
            out.push((start, end));
        }
    }
    out
}

/// Data path hiasan ujung; ukurannya mengikuti tebal garis.
fn decoration(kind: LineEnd, tip: Tip, width: f64) -> String {
    // (maju, samping) relatif ke ujung garis, dalam kelipatan tebal.
    let shape = |points: &[(f64, f64)]| {
        let mut d = String::new();
        for (i, (along, side)) in points.iter().enumerate() {
            let x = tip.x + (tip.dx * along - tip.dy * side) * width;
            let y = tip.y + (tip.dy * along + tip.dx * side) * width;
            d.push_str(&format!(
                "{} {x:.2} {y:.2} ",
                if i == 0 { "M" } else { "L" }
            ));
        }
        d.push('Z');
        d
    };
    match kind {
        LineEnd::None => String::new(),
        LineEnd::Arrow => shape(&[(2.5, 0.0), (-1.5, 2.0), (-1.5, -2.0)]),
        LineEnd::Square => shape(&[(1.5, 1.5), (-1.5, 1.5), (-1.5, -1.5), (1.5, -1.5)]),
        LineEnd::Diamond => shape(&[(2.2, 0.0), (0.0, 2.2), (-2.2, 0.0), (0.0, -2.2)]),
        LineEnd::Bar => shape(&[(0.5, 2.5), (-0.5, 2.5), (-0.5, -2.5), (0.5, -2.5)]),
        LineEnd::Circle => {
            let r = 1.75 * width;
            format!(
                "M {:.2} {:.2} a {r:.2} {r:.2} 0 1 0 {:.2} 0 a {r:.2} {r:.2} 0 1 0 {:.2} 0 Z",
                tip.x - r,
                tip.y,
                2.0 * r,
                -2.0 * r
            )
        }
    }
}

/// Pindahkan path dari kotak 100x100 ke kanvas. Koordinatnya yang diubah (bukan
/// lewat transform SVG) supaya tebal garis tidak ikut gepeng saat dilebarkan.
fn place_path(
    path: &str,
    scale_x: f64,
    scale_y: f64,
    cx: f64,
    cy: f64,
) -> Result<String, MediaError> {
    let mut out = String::with_capacity(path.len() * 2);
    let mut is_x = true;
    for token in path.split_whitespace() {
        if matches!(token, "M" | "L" | "C" | "Q" | "Z") {
            out.push_str(token);
        } else {
            let value: f64 = token.parse().map_err(|_| {
                MediaError::DecodeFailed(format!("path bentuk tidak valid: {token}"))
            })?;
            let (scale, center) = if is_x { (scale_x, cx) } else { (scale_y, cy) };
            out.push_str(&format!("{:.2}", (value - 50.0) * scale + center));
            is_x = !is_x;
        }
        out.push(' ');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::Stroke;

    #[test]
    fn open_lines_get_end_decorations() {
        let mut layer = ShapeLayer {
            path: "M 0 50 L 100 50".to_string(),
            size: 0.5,
            stretch: 1.0,
            rotation: 0.0,
            fill: None,
            stroke: Some(Stroke {
                color: [255, 255, 255, 255],
                width: 0.05,
            }),
            stroke_width: None,
            cap: LineCap::Butt,
            join: LineJoin::Round,
            start_end: LineEnd::None,
            end_end: LineEnd::None,
        };
        let size = Dimensions {
            width: 100,
            height: 100,
        };
        let count = |layer: &ShapeLayer| {
            render_shape_layer(layer, size)
                .unwrap()
                .rgba
                .chunks(4)
                .filter(|p| p[3] > 0)
                .count()
        };
        let plain = count(&layer);
        for end in [
            LineEnd::Arrow,
            LineEnd::Circle,
            LineEnd::Square,
            LineEnd::Diamond,
            LineEnd::Bar,
        ] {
            layer.end_end = end;
            assert!(count(&layer) > plain, "{end:?}");
        }
        assert!(open_ends("M 0 0 L 1 0 L 1 1 Z").is_empty());
    }

    #[test]
    fn draws_stretched_shape_in_the_middle() {
        let layer = ShapeLayer {
            path: "M 0 0 L 100 0 L 100 100 L 0 100 Z".to_string(),
            size: 0.2,
            stretch: 3.0,
            rotation: 0.0,
            fill: Some([255, 0, 0, 255]),
            stroke: Some(Stroke {
                color: [0, 0, 255, 255],
                width: 0.1,
            }),
            stroke_width: None,
            cap: Default::default(),
            join: Default::default(),
            start_end: Default::default(),
            end_end: Default::default(),
        };
        let frame = render_shape_layer(
            &layer,
            Dimensions {
                width: 200,
                height: 100,
            },
        )
        .unwrap();
        let pixel =
            |x: usize, y: usize| frame.rgba[(y * 200 + x) * 4..(y * 200 + x) * 4 + 4].to_vec();
        assert_eq!(pixel(100, 50), [255, 0, 0, 255]);
        // Lebar 60 piksel (20 x 3), tinggi 20.
        assert_eq!(pixel(75, 50), [255, 0, 0, 255]);
        assert_eq!(pixel(100, 30)[3], 0);
        assert_eq!(pixel(60, 50)[3], 0);
    }

    #[test]
    fn rejects_unknown_path_tokens() {
        assert!(place_path("M 0 0 <", 1.0, 1.0, 0.0, 0.0).is_err());
    }
}
