//! SVG to PNG through resvg, at twice the SVG size.

use std::path::Path;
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

/// Rejects empty, oversized or non-PNG images before they are written (`validate_png` in `app/src-tauri/src/layer_export.rs`).
pub fn validate_png(png: &[u8]) -> Result<(), String> {
    if png.len() < 45
        || png.len() > 64 * 1024 * 1024
        || !png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || !png.ends_with(b"\0\0\0\0IEND\xaeB`\x82")
    {
        return Err("The export did not produce a PNG image".into());
    }
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
    if width == 0
        || height == 0
        || u64::from(width) > MAX_DIMENSION
        || u64::from(height) > MAX_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return Err("The exported PNG exceeds the image size limit".into());
    }
    Ok(())
}

/// Writes a validated PNG to `path`. The name must end in `.png`, and `path` must not be the open
/// layout file `source` (`write_png` in `app/src-tauri/src/layer_export.rs`).
pub fn write_png(path: &Path, source: Option<&Path>, png: &[u8]) -> Result<(), String> {
    validate_png(png)?;
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
    {
        return Err("Choose a filename ending in .png".into());
    }
    if let Some(source) = source
        && (path == source
            || path
                .canonicalize()
                .ok()
                .zip(source.canonicalize().ok())
                .is_some_and(|(target, layout)| target == layout))
    {
        return Err("Choose a PNG path other than the open layout file".into());
    }
    vile_core::io::write_atomic(path, png)
        .map_err(|error| format!("Could not export {}: {error}", path.display()))
}
