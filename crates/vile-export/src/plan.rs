//! Layer sheet plan, ported from `planLayerSheet` in `app/src/lib/layer-export.ts`.
//! Layout numbers and texts match the TypeScript. The feature cards are in `cards.rs`.

use crate::ExportError;
use crate::cards::{Features, Section, layout_features};

pub const UNIT: f64 = 60.0;
pub const GAP: f64 = 4.0;
pub const PADDING: f64 = 24.0;
pub const SCALE: f64 = 2.0;
pub const KEY_RADIUS: f64 = 7.0;
pub const TILE_RADIUS: f64 = 12.0;
pub const HEADING_SIZE: f32 = 20.0;
pub const HEADING_LINE: f64 = 26.0;
const MAX_DIMENSION: u64 = 16384;
const MAX_PIXELS: u64 = 16_777_216;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Semibold,
}

/// The advance width of text, in the same font the export renders with.
pub trait Measure {
    fn text_width(&self, text: &str, size: f32, weight: Weight) -> f32;
}

/// Colors as `#rrggbb`, plus the CSS font family.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub background: String,
    pub foreground: String,
    pub muted: String,
    pub no: String,
    pub transparent: String,
    pub key: String,
    pub key_foreground: String,
    pub border: String,
    pub layer: String,
    pub modifier: String,
    pub macro_color: String,
    pub media: String,
    pub font: String,
}

/// Blends two `#rrggbb` colors; `t` is the share of `a` (mirrors `mixHex`).
pub fn mix_hex(a: &str, b: &str, t: f64) -> String {
    let parse = |hex: &str| {
        let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
        [channel(1), channel(3), channel(5)]
    };
    let (a, b) = (parse(a), parse(b));
    let mixed = |i: usize| (f64::from(a[i]) * t + f64::from(b[i]) * (1.0 - t)).round() as u8;
    format!("#{:02x}{:02x}{:02x}", mixed(0), mixed(1), mixed(2))
}

impl Theme {
    fn build(
        [
            bg,
            fg,
            muted,
            key,
            key_fg,
            border,
            layer,
            modifier,
            macro_color,
            media,
        ]: [&str; 10],
    ) -> Self {
        Self {
            background: bg.into(),
            foreground: fg.into(),
            muted: muted.into(),
            no: mix_hex(key, bg, 0.35),
            transparent: mix_hex(key, bg, 0.675),
            key: key.into(),
            key_foreground: key_fg.into(),
            border: border.into(),
            layer: layer.into(),
            modifier: modifier.into(),
            macro_color: macro_color.into(),
            media: media.into(),
            // The app uses the system UI font. "Helvetica Neue" is the nearest font fontdb can load.
            font: "Helvetica Neue, sans-serif".into(),
        }
    }

    /// The dark tokens from `app/src/canvas.css`.
    pub fn dark() -> Self {
        Self::build([
            "#141416", "#efeff2", "#a2a2ab", "#2c2d33", "#efeff2", "#45464f", "#27394e", "#423a2b",
            "#3c304d", "#1f4440",
        ])
    }

    /// The light tokens from `app/src/canvas.css`.
    pub fn light() -> Self {
        Self::build([
            "#f5f5f7", "#242429", "#676771", "#ffffff", "#282830", "#ccccd6", "#e1e9f5", "#f1e9db",
            "#eae1f2", "#d5eeea",
        ])
    }

    /// `keyColor` from the TypeScript.
    pub fn key_color(&self, kind: &str) -> &str {
        match kind {
            "no" => &self.no,
            "trns" => &self.transparent,
            "layer" | "layerTap" | "layerMod" => &self.layer,
            "modifier" | "modTap" | "mods" | "oneShotMod" => &self.modifier,
            "macro" | "tapDance" => &self.macro_color,
            "media" | "mouse" => &self.media,
            _ => &self.key,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BoardKey {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub r: f64,
    pub rx: f64,
    pub ry: f64,
    pub secondary: Option<Rect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub code: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerView {
    pub index: usize,
    pub name: Option<String>,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LayerExportView {
    pub keyboard_name: String,
    pub keys: Vec<BoardKey>,
    pub layers: Vec<LayerView>,
    pub theme: Theme,
    pub features: Features,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub index: usize,
    pub x: f64,
    pub y: f64,
    pub lines: Vec<String>,
    pub cells: Vec<Cell>,
}

/// The planned sheet. `width` and `height` are in CSS pixels; the image is `SCALE` times larger.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub keyboard_name: String,
    pub theme: Theme,
    pub keys: Vec<BoardKey>,
    pub tiles: Vec<Tile>,
    /// Feature card sections below the layer grid, in editor order.
    pub sections: Vec<Section>,
    pub bounds: Rect,
    pub board_width: f64,
    pub tile_width: f64,
    pub tile_height: f64,
    pub heading_height: f64,
    pub width: f64,
    pub height: f64,
}

impl Sheet {
    /// The size of the PNG in pixels (`width * SCALE`).
    pub fn pixel_size(&self) -> (f64, f64) {
        (self.width * SCALE, self.height * SCALE)
    }

    /// The errors the TypeScript raises: nothing to draw, or an image that is too large.
    pub fn validate(&self) -> Result<(), ExportError> {
        if self.keys.is_empty() {
            return Err(ExportError::Empty(
                "Open a layout with keyboard geometry first".into(),
            ));
        }
        if self.tiles.is_empty() {
            return Err(ExportError::Empty(
                "No layers to export. Every layer contains only blank or transparent keys.".into(),
            ));
        }
        let (width, height) = self.pixel_size();
        let too_large = !(width * height).is_finite()
            || width > MAX_DIMENSION as f64
            || height > MAX_DIMENSION as f64
            || width * height > MAX_PIXELS as f64;
        if too_large {
            return Err(ExportError::TooLarge {
                width: width.ceil() as u64,
                height: height.ceil() as u64,
            });
        }
        Ok(())
    }
}

/// Rotates `(x, y)` by the key's angle around its pivot (`rotate` in `interactions.ts`).
pub fn rotate_point(key: &BoardKey, x: f64, y: f64) -> (f64, f64) {
    let a = key.r.to_radians();
    let (dx, dy) = (x - key.rx, y - key.ry);
    (
        dx * a.cos() - dy * a.sin() + key.rx,
        dx * a.sin() + dy * a.cos() + key.ry,
    )
}

/// Bounding box of all key corners in key units (`bounds` in `interactions.ts`).
pub fn bounds(keys: &[BoardKey]) -> Rect {
    let mut points = Vec::new();
    for key in keys {
        let primary = Rect {
            x: 0.0,
            y: 0.0,
            w: key.w,
            h: key.h,
        };
        for rect in std::iter::once(primary).chain(key.secondary) {
            for (dx, dy) in [(0.0, 0.0), (rect.w, 0.0), (0.0, rect.h), (rect.w, rect.h)] {
                points.push(rotate_point(key, key.x + rect.x + dx, key.y + rect.y + dy));
            }
        }
    }
    let min = |f: fn(&(f64, f64)) -> f64| points.iter().map(f).fold(0.0, f64::min);
    let max = |f: fn(&(f64, f64)) -> f64| points.iter().map(f).fold(1.0, f64::max);
    let (x, y) = (min(|p| p.0), min(|p| p.1));
    Rect {
        x,
        y,
        w: max(|p| p.0) - x,
        h: max(|p| p.1) - y,
    }
}

/// Wraps the complete title, also titles with no spaces, without truncation.
pub fn wrap_title(title: &str, width: f64, measure: &dyn Fn(&str) -> f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for character in title.chars() {
        if !line.is_empty() {
            let mut longer = line.clone();
            longer.push(character);
            if measure(&longer) > width {
                lines.push(std::mem::take(&mut line));
            }
        }
        line.push(character);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Plans the sheet. Check `Sheet::validate` before drawing it.
pub fn plan_layer_sheet(view: &LayerExportView, measure: &dyn Measure) -> Sheet {
    let layers: Vec<(&LayerView, String)> = view
        .layers
        .iter()
        .filter(|layer| layer.cells.iter().any(|c| c.code != 0 && c.code != 1))
        .map(|layer| {
            let title = match layer.name.as_deref() {
                Some(name) if !name.is_empty() => format!("Layer {} · {name}", layer.index),
                _ => format!("Layer {}", layer.index),
            };
            (layer, title)
        })
        .collect();
    let bounds = bounds(&view.keys);
    let board_width = (bounds.w * UNIT).ceil();
    let board_height = (bounds.h * UNIT).ceil();
    let tile_width = f64::max(360.0, board_width + 2.0 * PADDING);
    let measure_heading =
        |text: &str| f64::from(measure.text_width(text, HEADING_SIZE, Weight::Semibold));
    let tiles: Vec<(&LayerView, Vec<String>)> = layers
        .iter()
        .map(|(layer, title)| {
            (
                *layer,
                wrap_title(title, tile_width - 2.0 * PADDING, &measure_heading),
            )
        })
        .collect();
    let most_lines = tiles.iter().map(|t| t.1.len()).max().unwrap_or(0);
    let heading_height = most_lines as f64 * HEADING_LINE + PADDING;
    let tile_height = heading_height + board_height + 2.0 * PADDING;
    // Prefer a compact, roughly square sheet while keeping layer order row-major.
    let mut columns = 1usize;
    let mut best = f64::INFINITY;
    for count in 1..=tiles.len() {
        let width = count as f64 * tile_width + (count as f64 + 1.0) * PADDING;
        let rows = tiles.len().div_ceil(count) as f64;
        let height = rows * tile_height + (rows + 1.0) * PADDING;
        let score = (width / height).ln().abs();
        if score < best {
            best = score;
            columns = count;
        }
    }
    let rows = tiles.len().div_ceil(columns) as f64;
    let width = columns as f64 * tile_width + (columns as f64 + 1.0) * PADDING;
    let layer_bottom = rows * tile_height + (rows + 1.0) * PADDING;
    let (sections, height) = layout_features(&view.features, measure, width, layer_bottom);
    Sheet {
        keyboard_name: view.keyboard_name.clone(),
        theme: view.theme.clone(),
        keys: view.keys.clone(),
        sections,
        tiles: tiles
            .into_iter()
            .enumerate()
            .map(|(position, (layer, lines))| Tile {
                index: layer.index,
                x: PADDING + (position % columns) as f64 * (tile_width + PADDING),
                y: PADDING + (position / columns) as f64 * (tile_height + PADDING),
                lines,
                cells: layer.cells.clone(),
            })
            .collect(),
        bounds,
        board_width,
        tile_width,
        tile_height,
        heading_height,
        width,
        height,
    }
}
