//! Display list: the sheet as drawing items in CSS pixels, drawn in order.

use crate::plan::{
    BoardKey, GAP, HEADING_LINE, HEADING_SIZE, KEY_RADIUS, Measure, PADDING, Rect, Sheet,
    TILE_RADIUS, UNIT, Weight, rotate_point,
};

/// Baseline offsets, as a share of the font size, that reproduce the canvas
/// `textBaseline` values for Helvetica Neue (ascent 0.952, descent 0.213).
const TOP_BASELINE: f32 = 0.87;
const MIDDLE_BASELINE: f32 = 0.37;
const CORNER_SEGMENTS: usize = 6;

#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub color: String,
    pub width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill: Option<String>,
        stroke: Option<Stroke>,
    },
    RoundRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: Option<String>,
        stroke: Option<Stroke>,
    },
    /// A closed polygon, used for rotated keys.
    Path {
        points: Vec<(f32, f32)>,
        fill: Option<String>,
        stroke: Option<Stroke>,
    },
    /// `y` is the alphabetic baseline. `max_width` squeezes wider text, as canvas `fillText` does.
    /// `rotate` turns the text by degrees around `(x, y)`.
    Text {
        x: f32,
        y: f32,
        text: String,
        size: f32,
        weight: Weight,
        color: String,
        anchor: Anchor,
        max_width: Option<f32>,
        rotate: f32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct DisplayList {
    pub width: f32,
    pub height: f32,
    pub background: String,
    pub font: String,
    pub title: String,
    pub items: Vec<Item>,
}

fn key_outline(key: &BoardKey, rect: Rect, ox: f64, oy: f64) -> Item {
    let x = (key.x + rect.x) * UNIT + GAP;
    let y = (key.y + rect.y) * UNIT + GAP;
    let w = f64::max(1.0, rect.w * UNIT - GAP);
    let h = f64::max(1.0, rect.h * UNIT - GAP);
    let radius = KEY_RADIUS.min(w / 2.0).min(h / 2.0);
    let (fill, stroke) = (None, None);
    if key.r == 0.0 {
        return Item::RoundRect {
            x: (x + ox) as f32,
            y: (y + oy) as f32,
            w: w as f32,
            h: h as f32,
            radius: radius as f32,
            fill,
            stroke,
        };
    }
    // Rotate in board space around the key pivot (in pixels), then place in the tile.
    let pivot = BoardKey {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
        secondary: None,
        id: String::new(),
        r: key.r,
        rx: key.rx * UNIT,
        ry: key.ry * UNIT,
    };
    let mut points = Vec::new();
    let corners = [
        (x + w - radius, y + radius, -90.0_f64),
        (x + w - radius, y + h - radius, 0.0),
        (x + radius, y + h - radius, 90.0),
        (x + radius, y + radius, 180.0),
    ];
    for (cx, cy, start) in corners {
        for step in 0..=CORNER_SEGMENTS {
            let angle = (start + 90.0 * step as f64 / CORNER_SEGMENTS as f64).to_radians();
            let (px, py) =
                rotate_point(&pivot, cx + radius * angle.cos(), cy + radius * angle.sin());
            points.push(((px + ox) as f32, (py + oy) as f32));
        }
    }
    Item::Path {
        points,
        fill,
        stroke,
    }
}

fn styled(item: Item, fill: &str, border: &str) -> Item {
    let fill = Some(fill.to_string());
    let stroke = Some(Stroke {
        color: border.to_string(),
        width: 1.5,
    });
    match item {
        Item::RoundRect {
            x, y, w, h, radius, ..
        } => Item::RoundRect {
            x,
            y,
            w,
            h,
            radius,
            fill,
            stroke,
        },
        Item::Path { points, .. } => Item::Path {
            points,
            fill,
            stroke,
        },
        other => other,
    }
}

/// Builds the display list. `measure` finds the labels that need squeezing.
pub fn build(sheet: &Sheet, _measure: &dyn Measure) -> DisplayList {
    let theme = &sheet.theme;
    let mut items = Vec::new();
    for tile in &sheet.tiles {
        items.push(Item::RoundRect {
            x: tile.x as f32,
            y: tile.y as f32,
            w: sheet.tile_width as f32,
            h: sheet.tile_height as f32,
            radius: TILE_RADIUS as f32,
            fill: None,
            stroke: Some(Stroke {
                color: theme.border.clone(),
                width: 1.0,
            }),
        });
        for (i, line) in tile.lines.iter().enumerate() {
            items.push(Item::Text {
                x: (tile.x + PADDING) as f32,
                y: (tile.y + PADDING + i as f64 * HEADING_LINE) as f32
                    + HEADING_SIZE * TOP_BASELINE,
                text: line.clone(),
                size: HEADING_SIZE,
                weight: Weight::Semibold,
                color: theme.foreground.clone(),
                anchor: Anchor::Start,
                max_width: None,
                rotate: 0.0,
            });
        }
        let ox = tile.x + (sheet.tile_width - sheet.board_width) / 2.0 - sheet.bounds.x * UNIT;
        let oy = tile.y + sheet.heading_height + PADDING - sheet.bounds.y * UNIT;
        let cells: std::collections::HashMap<&str, &crate::plan::Cell> =
            tile.cells.iter().map(|c| (c.id.as_str(), c)).collect();
        for key in &sheet.keys {
            let cell = cells.get(key.id.as_str());
            let kind = cell.map_or("", |c| c.kind.as_str());
            let primary = Rect {
                x: 0.0,
                y: 0.0,
                w: key.w,
                h: key.h,
            };
            for rect in std::iter::once(primary).chain(key.secondary) {
                items.push(styled(
                    key_outline(key, rect, ox, oy),
                    theme.key_color(kind),
                    &theme.border,
                ));
            }
            let hold = kind == "modTap" || kind == "layerTap";
            let label = cell.map_or("", |c| c.label.as_str());
            let mut lines: Vec<&str> = label.split('\n').collect();
            if hold {
                lines.reverse();
            }
            let count = lines.len() as f64;
            let line_height = f64::min(17.0, (key.h * UNIT - 12.0) / count);
            for (index, line) in lines.iter().enumerate() {
                let small = hold && index == 0;
                let size = if small {
                    line_height.min(10.0)
                } else {
                    line_height.min(16.0)
                } as f32;
                let cx = (key.x + key.w / 2.0) * UNIT + GAP / 2.0;
                let cy = (key.y + key.h / 2.0) * UNIT
                    + GAP / 2.0
                    + (index as f64 - (count - 1.0) / 2.0) * line_height;
                let (px, py) = rotate_point(
                    &BoardKey {
                        rx: key.rx * UNIT,
                        ry: key.ry * UNIT,
                        ..key.clone()
                    },
                    cx,
                    cy,
                );
                items.push(Item::Text {
                    x: (px + ox) as f32,
                    y: (py + oy) as f32 + size * MIDDLE_BASELINE,
                    text: (*line).to_string(),
                    size,
                    weight: Weight::Regular,
                    color: if small {
                        theme.muted.clone()
                    } else {
                        theme.key_foreground.clone()
                    },
                    anchor: Anchor::Middle,
                    max_width: Some(f64::max(1.0, key.w * UNIT - 14.0) as f32),
                    rotate: key.r as f32,
                });
            }
        }
    }
    DisplayList {
        width: sheet.width as f32,
        height: sheet.height as f32,
        background: theme.background.clone(),
        font: theme.font.clone(),
        title: format!("{} layers", sheet.keyboard_name),
        items,
    }
}
