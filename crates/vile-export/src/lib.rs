//! Layout export: plans, display lists, SVG, PNG and PDF, with no web view.

pub mod display;
pub mod fonts;
pub mod pdf;
pub mod plan;
pub mod png;
pub mod svg;

// Used once the export modules gain code.
use vile_app_core as _;

/// Why an export failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// The layout has no keyboard geometry, or no layer with a key that is set.
    Empty(String),
    /// The image would exceed 16384 pixels per side or 16 megapixels.
    TooLarge { width: u64, height: u64 },
    /// The SVG could not be parsed.
    Svg(String),
    /// Rendering or encoding failed.
    Render(String),
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty(why) => f.write_str(why),
            Self::TooLarge { width, height } => write!(
                f,
                "The layer sheet is too large to export ({width} × {height} pixels). The limit is 16 megapixels and 16384 pixels per side."
            ),
            Self::Svg(why) => write!(f, "Could not read the SVG: {why}"),
            Self::Render(why) => write!(f, "Could not render the export: {why}"),
        }
    }
}

impl std::error::Error for ExportError {}
