//! SVG to PDF through svg2pdf, one page at 72 dpi (one SVG pixel is one point).

use crate::ExportError;
use crate::fonts::FAMILY;

/// Deterministic PDF: text is converted to outlines. With embedded fonts svg2pdf 0.13 orders
/// font objects by `HashMap` iteration, so bytes change between runs; see `svg_to_pdf_with_text`.
pub fn svg_to_pdf(svg: &str) -> Result<Vec<u8>, ExportError> {
    convert(svg, false)
}

/// PDF with selectable, embedded text. Not byte-stable between runs.
pub fn svg_to_pdf_with_text(svg: &str) -> Result<Vec<u8>, ExportError> {
    convert(svg, true)
}

fn convert(svg: &str, embed_text: bool) -> Result<Vec<u8>, ExportError> {
    let mut options = svg2pdf::usvg::Options {
        font_family: FAMILY.to_string(),
        ..Default::default()
    };
    options.fontdb_mut().load_system_fonts();
    let tree = svg2pdf::usvg::Tree::from_str(svg, &options)
        .map_err(|e| ExportError::Svg(e.to_string()))?;
    svg2pdf::to_pdf(
        &tree,
        svg2pdf::ConversionOptions {
            embed_text,
            ..Default::default()
        },
        svg2pdf::PageOptions::default(),
    )
    .map_err(|e| ExportError::Render(e.to_string()))
}
