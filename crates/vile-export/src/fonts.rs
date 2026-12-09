//! System fonts and text measuring from the same fontdb the renderer uses.

use std::sync::Arc;

use usvg::fontdb::{Database, Family, Query, Stretch, Style, Weight as FontWeight};

use crate::plan::{Measure, Weight};

/// Family the export asks for. The app's own UI font (`-apple-system`) is not loadable
/// through fontdb, so the export uses Helvetica Neue and falls back to the default sans-serif.
pub const FAMILY: &str = "Helvetica Neue";

pub fn system_fontdb() -> Arc<Database> {
    let mut db = Database::new();
    db.load_system_fonts();
    Arc::new(db)
}

/// Measures advance widths from the face fontdb picks for `FAMILY`. Kerning is not applied.
pub struct FontMeasure {
    db: Arc<Database>,
}

impl FontMeasure {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

impl Measure for FontMeasure {
    fn text_width(&self, text: &str, size: f32, weight: Weight) -> f32 {
        let weight = match weight {
            Weight::Regular => FontWeight(400),
            Weight::Semibold => FontWeight(600),
        };
        let query = Query {
            families: &[Family::Name(FAMILY), Family::SansSerif],
            weight,
            stretch: Stretch::Normal,
            style: Style::Normal,
        };
        let Some(id) = self.db.query(&query) else {
            return text.chars().count() as f32 * size * 0.55;
        };
        self.db
            .with_face_data(id, |data, index| {
                let face = ttf_parser::Face::parse(data, index).ok()?;
                let scale = size / f32::from(face.units_per_em());
                let units: u32 = text
                    .chars()
                    .map(|c| {
                        let glyph = face.glyph_index(c).unwrap_or(ttf_parser::GlyphId(0));
                        u32::from(face.glyph_hor_advance(glyph).unwrap_or(0))
                    })
                    .sum();
                Some(units as f32 * scale)
            })
            .flatten()
            .unwrap_or(text.chars().count() as f32 * size * 0.55)
    }
}
