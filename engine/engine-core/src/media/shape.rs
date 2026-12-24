//! Bentuk vektor (`ShapeLayer`) ke frame RGBA, lewat SVG + resvg seperti teks.

use super::source::{Dimensions, Frame, MediaError};
use super::text::{paint, rasterize};
use crate::timeline::ShapeLayer;

/// Gambar bentuk di tengah kanvas seukuran `target_size`.
pub fn render_shape_layer(layer: &ShapeLayer, target_size: Dimensions) -> Result<Frame, MediaError> {
    let Dimensions { width, height } = target_size;
    let side = layer.size.max(0.0) * width.min(height) as f64;
    let (cx, cy) = (width as f64 / 2.0, height as f64 / 2.0);
    let path = place_path(&layer.path, side * layer.stretch / 100.0, side / 100.0, cx, cy)?;

    let fill = layer.fill.map_or_else(|| r#"fill="none""#.to_string(), |c| paint("fill", c));
    let stroke = layer.stroke.map_or_else(String::new, |s| {
        format!(
            r#"{} stroke-width="{}" stroke-linejoin="round" stroke-linecap="round""#,
            paint("stroke", s.color),
            s.width * side,
        )
    });
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><path d="{path}" transform="rotate({} {cx} {cy})" {fill} {stroke}/></svg>"#,
        layer.rotation,
    );
    rasterize(&svg, target_size)
}

/// Pindahkan path dari kotak 100x100 ke kanvas. Koordinatnya yang diubah (bukan
/// lewat transform SVG) supaya tebal garis tidak ikut gepeng saat dilebarkan.
fn place_path(path: &str, scale_x: f64, scale_y: f64, cx: f64, cy: f64) -> Result<String, MediaError> {
    let mut out = String::with_capacity(path.len() * 2);
    let mut is_x = true;
    for token in path.split_whitespace() {
        if matches!(token, "M" | "L" | "C" | "Q" | "Z") {
            out.push_str(token);
        } else {
            let value: f64 = token
                .parse()
                .map_err(|_| MediaError::DecodeFailed(format!("path bentuk tidak valid: {token}")))?;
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
    fn draws_stretched_shape_in_the_middle() {
        let layer = ShapeLayer {
            path: "M 0 0 L 100 0 L 100 100 L 0 100 Z".to_string(),
            size: 0.2,
            stretch: 3.0,
            rotation: 0.0,
            fill: Some([255, 0, 0, 255]),
            stroke: Some(Stroke { color: [0, 0, 255, 255], width: 0.1 }),
        };
        let frame = render_shape_layer(&layer, Dimensions { width: 200, height: 100 }).unwrap();
        let pixel = |x: usize, y: usize| frame.rgba[(y * 200 + x) * 4..(y * 200 + x) * 4 + 4].to_vec();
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
