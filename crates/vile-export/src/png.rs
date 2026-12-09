//! SVG to PNG through resvg, at twice the SVG size.

use std::sync::Arc;

use usvg::fontdb::Database;

use crate::ExportError;
use crate::fonts::FAMILY;

pub const SCALE: f32 = 2.0;
pub const MAX_DIMENSION: u64 = 16384;
pub const MAX_PIXELS: u64 = 16_777_216;

/// Rejects empty and oversized images (the limits of `layer_export.rs` in the Tauri app).
pub fn check_limits(width: u64, height: u64) -> Result<(), ExportError> {
    if width == 0
        || height == 0
        || width > MAX_DIMENSION
        || height > MAX_DIMENSION
        || width.saturating_mul(height) > MAX_PIXELS
    {
        return Err(ExportError::TooLarge { width, height });
    }
    Ok(())
}

pub fn svg_to_png(svg: &str, fontdb: Arc<Database>) -> Result<Vec<u8>, ExportError> {
    let options = usvg::Options {
        font_family: FAMILY.to_string(),
        ..usvg::Options::default()
    };
    let fonts = usvg::FontdbResolver::new(move || fontdb);
    let resolvers = usvg::Resolvers {
        font: &fonts,
        ..usvg::Resolvers::default()
    };
    let tree = usvg::Tree::from_str(svg, &options, &resolvers)
        .map_err(|e| ExportError::Svg(e.to_string()))?;
    let size = tree.size();
    let width = (f64::from(size.width()) * f64::from(SCALE)).ceil();
    let height = (f64::from(size.height()) * f64::from(SCALE)).ceil();
    // Check before allocating the pixmap. The `as` casts saturate for huge values.
    check_limits(width as u64, height as u64)?;
    let mut pixmap = tiny_skia::Pixmap::new(width as u32, height as u32)
        .ok_or_else(|| ExportError::Render("could not allocate the image".into()))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(SCALE, SCALE),
        &mut pixmap.as_mut(),
    );
    pixmap
        .encode_png()
        .map_err(|e| ExportError::Render(e.to_string()))
}
