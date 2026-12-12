//! Board painting: one `canvas` pass draws every keycap (fill, outline, labels, caption, change
//! mark) and the marquee, from data computed once per render (`Keyboard.svelte`, `canvas.css`).
//! Rotated keys are rotated outlines with upright labels at the rotated centre (PD10).

use gpui::{
    App, BorderStyle, Bounds, Corners, Edges, Hsla, PathBuilder, Pixels, Rgba, SharedString,
    TextAlign, TextRun, Window, point, px, quad, size,
};
use vile_app_core::app::AppModel;
use vile_app_core::geometry::{
    self, Box as VBox, FitCap, GridPosition, Point, Size, fit_scale, matrix_label,
};
use vile_app_core::settings::BoardView;
use vile_app_core::slots::ComboOverlay;
use vile_session::dto::{BoardKeyDto, KeyCellDto, ViewModel};
use vile_ui::theme::ThemeColors;

use super::hit::{GAP, RADIUS, U};

/// The CSS caps of the fitted board (`fit` in `App.svelte`, `.keyboard` in `canvas.css`).
pub const FIT_CAP: FitCap = FitCap {
    max_width: 1040.0,
    max_height: 455.0,
};

/// Maps SVG units to px inside the board area: the fit, or a zoomed and panned view box
/// (`view_box_for`, `zoom_at`, `clamp_center`). Painting, hit testing and markers read only this.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewTransform {
    /// px per SVG unit.
    pub scale: f64,
    /// Where SVG (0, 0) sits, in px from the area's top-left.
    pub offset: Point,
}

impl ViewTransform {
    /// The fit of `content` (SVG units) centred in an area of `area` px.
    pub fn fit(content: VBox, area: Size) -> Self {
        let mut scale = fit_scale(content, area, FIT_CAP);
        if scale <= 0.0 {
            scale = 0.9;
        }
        Self {
            scale,
            offset: Point {
                x: (area.w - content.w * scale) / 2.0 - content.x * scale,
                y: (area.h - content.h * scale) / 2.0 - content.y * scale,
            },
        }
    }

    /// The view box `vb` (SVG units) shown at `scale` px per SVG unit.
    pub fn view_box(vb: VBox, scale: f64) -> Self {
        Self {
            scale,
            offset: Point {
                x: -vb.x * scale,
                y: -vb.y * scale,
            },
        }
    }

    /// Key units to area px.
    pub fn to_px(&self, p: Point) -> Point {
        Point {
            x: self.offset.x + p.x * U * self.scale,
            y: self.offset.y + p.y * U * self.scale,
        }
    }

    /// Area px to key units.
    pub fn to_units(&self, p: Point) -> Point {
        Point {
            x: (p.x - self.offset.x) / self.scale / U,
            y: (p.y - self.offset.y) / self.scale / U,
        }
    }
}

/// The board content box in SVG units (`content` in `Keyboard.svelte`).
pub fn content(keys: &[BoardKeyDto]) -> VBox {
    let b = geometry::bounds(keys);
    VBox {
        x: b.x * U,
        y: b.y * U,
        w: b.w * U + GAP,
        h: b.h * U + GAP,
    }
}

/// The keys the board shows: the definition's, or the matrix grid in matrix view.
pub fn board_keys(model: &AppModel) -> Vec<BoardKeyDto> {
    let keys = model
        .view()
        .and_then(|v| v.board.as_ref())
        .map(|b| b.keys.clone())
        .unwrap_or_default();
    if model.settings.board_view == BoardView::Matrix {
        geometry::matrix_geometry(&keys)
    } else {
        keys
    }
}

/// The accessible name of a board key on the current layer: `name: description`, plus
/// `, changed` (the `aria-label` in `Keyboard.svelte`).
pub fn key_aria_label(model: &AppModel, key: &BoardKeyDto) -> String {
    let cell = model
        .view()
        .and_then(|v| v.layers.get(model.ui.layer))
        .and_then(|c| c.iter().find(|c| c.id == key.id));
    format!(
        "{}: {}{}",
        key.name.as_deref().unwrap_or(&key.id),
        cell.map_or("", |c| c.description.as_str()),
        if cell.is_some_and(|c| c.changed) {
            ", changed"
        } else {
            ""
        }
    )
}

/// One key, ready to paint.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyPaint {
    /// The key's geometry.
    pub key: BoardKeyDto,
    /// Legend lines, in drawing order (hold line first for mod-tap and layer-tap).
    pub lines: Vec<String>,
    /// The first line is the small muted hold line.
    pub hold: bool,
    /// The macro or tap dance caption.
    pub caption: Option<String>,
    /// The keycap kind id (`KeyCellDto::kind`).
    pub kind: String,
    /// Changed against the comparison point.
    pub changed: bool,
    /// In the selection.
    pub selected: bool,
    /// The cursor key.
    pub cursor: bool,
}

impl KeyPaint {
    fn new(key: &BoardKeyDto, cell: Option<&KeyCellDto>, selected: bool) -> Self {
        let kind = cell.map_or("no", |c| c.kind.as_str()).to_string();
        let hold = kind == "modTap" || kind == "layerTap";
        let mut lines: Vec<String> = cell
            .map(|c| c.label.split('\n').map(str::to_string).collect())
            .unwrap_or_default();
        if hold {
            lines.reverse();
        }
        Self {
            key: key.clone(),
            lines,
            hold,
            caption: None,
            kind,
            changed: cell.is_some_and(|c| c.changed),
            selected,
            cursor: false,
        }
    }
}

/// Every key of the current layer.
pub fn keys(model: &AppModel, keys: &[BoardKeyDto]) -> Vec<KeyPaint> {
    let cells = model.view().and_then(|v| v.layers.get(model.ui.layer));
    let selection = model.combo_selection();
    keys.iter()
        .map(|key| {
            let cell = cells.and_then(|c| c.iter().find(|c| c.id == key.id));
            KeyPaint {
                caption: model.key_caption(&key.id),
                cursor: model.ui.cursor == key.id,
                ..KeyPaint::new(key, cell, selection.contains(&key.id))
            }
        })
        .collect()
}

/// Read-only keycaps on a feature preview's layer.
pub fn preview_keys(
    view: Option<&ViewModel>,
    layer: usize,
    keys: &[BoardKeyDto],
    highlight: &[String],
) -> Vec<KeyPaint> {
    let cells = view.and_then(|view| view.layers.get(layer));
    keys.iter()
        .map(|key| {
            let cell = cells.and_then(|cells| cells.iter().find(|cell| cell.id == key.id));
            KeyPaint::new(key, cell, highlight.contains(&key.id))
        })
        .collect()
}

fn key_rects(key: &BoardKeyDto) -> impl Iterator<Item = (f64, f64, f64, f64)> {
    std::iter::once((key.x, key.y, key.w, key.h)).chain(
        key.secondary
            .as_ref()
            .map(|sec| (key.x + sec.x, key.y + sec.y, sec.w, sec.h)),
    )
}

/// The bounds of both key rectangles after rotation, in SVG units.
pub(crate) fn key_bounds(key: &BoardKeyDto) -> VBox {
    let mut left = f64::INFINITY;
    let mut top = f64::INFINITY;
    let mut right = f64::NEG_INFINITY;
    let mut bottom = f64::NEG_INFINITY;
    for (x, y, w, h) in key_rects(key) {
        for (x, y) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
            let p = geometry::rotate(key, Point { x, y });
            left = left.min(p.x);
            top = top.min(p.y);
            right = right.max(p.x);
            bottom = bottom.max(p.y);
        }
    }
    VBox {
        x: left * U,
        y: top * U,
        w: (right - left) * U,
        h: (bottom - top) * U,
    }
}

/// The keycap fill for a kind id (`.kind-*` rules).
pub fn kind_fill(c: &ThemeColors, kind: &str) -> Hsla {
    match kind {
        "trns" => c.key_trns,
        "no" => c.key_no,
        "layer" => c.key_layer,
        "layerTap" => c.key_layer_tap,
        "layerMod" => c.key_layer_mod,
        "modifier" => c.key_modifier,
        "modTap" => c.key_mod_tap,
        "mods" => c.key_mods,
        "oneShotMod" => c.key_one_shot_mod,
        "macro" => c.key_macro,
        "tapDance" => c.key_tap_dance,
        "media" => c.key_media,
        "mouse" => c.key_mouse,
        "user" => c.key_user,
        "basic" => c.key_basic,
        _ => c.key_other,
    }
}

/// `color-mix(in srgb, a, b t)`.
pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    Hsla::from(Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    })
}

/// Everything one paint pass needs.
pub struct Scene {
    /// The keys.
    pub keys: Vec<KeyPaint>,
    /// SVG units to area px.
    pub view: ViewTransform,
    /// The theme colours.
    pub colors: ThemeColors,
    /// The board has focus: the cursor key gets the focus stroke (`:focus-visible`).
    pub focused: bool,
    /// The drop target of a key drag.
    pub drop: Option<String>,
    /// The marquee corners in key units.
    pub marquee: Option<(Point, Point)>,
    /// Combo overlays enabled for the current layer.
    pub combo_overlays: Vec<ComboOverlay>,
    /// Render Matrix view (`row, col` corner labels and dashed empty cells).
    pub matrix: bool,
    /// Empty matrix positions rendered in Matrix view (`row, col` grid labels).
    pub matrix_empties: Vec<GridPosition>,
}

fn rot(key: &BoardKeyDto, p: Point) -> Point {
    geometry::rotate(key, p)
}

/// A rounded rect in the key's unrotated frame (SVG units), as a polygon in key units.
fn rounded(x: f64, y: f64, w: f64, h: f64) -> Vec<Point> {
    let r = RADIUS.min(w / 2.0).min(h / 2.0);
    let corners = [
        (x + w - r, y + r, -90.0),
        (x + w - r, y + h - r, 0.0),
        (x + r, y + h - r, 90.0),
        (x + r, y + r, 180.0),
    ];
    let mut pts = Vec::with_capacity(28);
    for (cx, cy, start) in corners {
        for i in 0..=6 {
            let a = (start + f64::from(i) * 15.0f64).to_radians();
            pts.push(Point {
                x: (cx + r * a.cos()) / U,
                y: (cy + r * a.sin()) / U,
            });
        }
    }
    pts
}

impl Scene {
    fn gp(&self, origin: gpui::Point<Pixels>, p: Point) -> gpui::Point<Pixels> {
        let q = self.view.to_px(p);
        origin + point(px(q.x as f32), px(q.y as f32))
    }

    /// Paints the board into `bounds` (the board area).
    pub fn paint(self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let s = self.view.scale as f32;
        let c = &self.colors;
        let o = bounds.origin;
        let font = window.text_style().font();
        if !self.matrix_empties.is_empty() {
            let mut empty_stroke = c.border;
            empty_stroke.a *= 0.9;
            let empty_text = c.text_muted;
            let (w, h) = (U - GAP, U - GAP);
            let fs = px((9.0 * self.view.scale) as f32);
            let lh = fs * 1.25;
            for &pos in &self.matrix_empties {
                let x = pos.col as f64 * U + GAP;
                let y = pos.row as f64 * U + GAP;
                let tl = self.gp(o, Point { x: x / U, y: y / U });
                window.paint_quad(quad(
                    Bounds::new(tl, size(px(w as f32 * s), px(h as f32 * s))),
                    Corners::all(px(RADIUS as f32 * s)),
                    gpui::transparent_black(),
                    Edges::all(px(1.0 * s)),
                    empty_stroke,
                    BorderStyle::Dashed,
                ));
                let label = matrix_label(pos);
                let run = TextRun {
                    len: label.len(),
                    font: font.clone(),
                    color: empty_text,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped =
                    window
                        .text_system()
                        .shape_line(SharedString::from(label), fs, &[run], None);
                let pos_tl = self.gp(
                    o,
                    Point {
                        x: (x + 5.0) / U,
                        y: (y + 12.0) / U,
                    },
                );
                let _ = shaped.paint(
                    point(pos_tl.x, pos_tl.y - fs * 0.85),
                    lh,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        }
        for k in &self.keys {
            let key = &k.key;
            let base = kind_fill(c, &k.kind);
            let drop = self.drop.as_deref() == Some(key.id.as_str());
            let fill = if k.selected || drop {
                mix(base, c.accent, 0.3)
            } else {
                base
            };
            let (stroke, width) = if drop {
                (c.accent, 4.0)
            } else if k.selected {
                (c.accent, 2.5)
            } else if k.cursor && self.focused {
                (c.accent, 2.0)
            } else {
                (c.key_border, 0.9)
            };
            for (x, y, w, h) in key_rects(key) {
                let (x, y, w, h) = (x * U + GAP, y * U + GAP, w * U - GAP, h * U - GAP);
                if key.r == 0.0 {
                    let a = self.gp(o, Point { x: x / U, y: y / U });
                    window.paint_quad(quad(
                        Bounds::new(a, size(px(w as f32 * s), px(h as f32 * s))),
                        Corners::all(px(RADIUS as f32 * s)),
                        fill,
                        Edges::all(px(width * s)),
                        stroke,
                        BorderStyle::Solid,
                    ));
                } else {
                    let pts: Vec<_> = rounded(x, y, w, h)
                        .into_iter()
                        .map(|p| self.gp(o, rot(key, p)))
                        .collect();
                    let mut f = PathBuilder::fill();
                    f.add_polygon(&pts, true);
                    if let Ok(path) = f.build() {
                        window.paint_path(path, fill);
                    }
                    let mut st = PathBuilder::stroke(px(width * s));
                    st.add_polygon(&pts, true);
                    if let Ok(path) = st.build() {
                        window.paint_path(path, stroke);
                    }
                }
            }
            // Labels stay upright at the rotated centre (PD10).
            let centre = rot(
                key,
                Point {
                    x: key.x + key.w / 2.0,
                    y: key.y + key.h / 2.0,
                },
            );
            let cpx = self.gp(o, centre);
            let half = GAP / 2.0 * self.view.scale;
            let (cx_px, cy_px) = (cpx.x + px(half as f32), cpx.y + px(half as f32));
            let wide = px(((key.w * U - GAP) * self.view.scale) as f32);
            let n = k.lines.len() as f64;
            let lift = if k.caption.is_some() { 4.0 } else { 0.0 };
            let text_line = |text: &str,
                             size_svg: f64,
                             color: Hsla,
                             baseline: Pixels,
                             window: &mut Window,
                             cx: &mut App| {
                if text.is_empty() {
                    return;
                }
                let fs = px((size_svg * self.view.scale) as f32);
                let run = TextRun {
                    len: text.len(),
                    font: font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = window.text_system().shape_line(
                    SharedString::from(text.to_string()),
                    fs,
                    &[run],
                    None,
                );
                let lh = fs * 1.25;
                let top = baseline - fs * 0.85;
                let _ = line.paint(
                    point(cx_px - wide / 2.0, top),
                    lh,
                    TextAlign::Center,
                    Some(wide),
                    window,
                    cx,
                );
            };
            let fg = if k.selected { c.text } else { c.key_text };
            for (li, line) in k.lines.iter().enumerate() {
                let small = k.hold && li == 0;
                let dy = (li as f64 - (n - 1.0) / 2.0) * 17.0 + 5.0 - lift;
                let baseline = cy_px + px((dy * self.view.scale) as f32);
                let (size_svg, color) = if small {
                    (10.0, if k.selected { c.text } else { c.text_muted })
                } else {
                    (15.0, fg)
                };
                text_line(line, size_svg, color, baseline, window, cx);
            }
            if let Some(caption) = &k.caption {
                let bottom = self.gp(
                    o,
                    rot(
                        key,
                        Point {
                            x: key.x + key.w / 2.0,
                            y: key.y + key.h - 6.0 / U,
                        },
                    ),
                );
                text_line(caption, 9.0, c.text_muted, bottom.y, window, cx);
            }
            if self.matrix {
                let label = matrix_label(GridPosition {
                    row: key.row,
                    col: key.col,
                });
                let fs = px((9.0 * self.view.scale) as f32);
                let run = TextRun {
                    len: label.len(),
                    font: font.clone(),
                    color: c.text_muted,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped =
                    window
                        .text_system()
                        .shape_line(SharedString::from(label), fs, &[run], None);
                let pos_tl = self.gp(
                    o,
                    rot(
                        key,
                        Point {
                            x: (key.x * U + GAP + 5.0) / U,
                            y: (key.y * U + GAP + 12.0) / U,
                        },
                    ),
                );
                let _ = shaped.paint(
                    point(pos_tl.x, pos_tl.y - fs * 0.85),
                    fs * 1.25,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            if k.changed {
                let m = self.gp(
                    o,
                    rot(
                        key,
                        Point {
                            x: key.x + key.w - 7.0 / U,
                            y: key.y + 10.0 / U,
                        },
                    ),
                );
                let r = px(3.0 * s);
                window.paint_quad(quad(
                    Bounds::new(m - point(r, r), size(r * 2.0, r * 2.0)),
                    Corners::all(r),
                    c.changed_marker,
                    Edges::all(px(0.)),
                    c.changed_marker,
                    BorderStyle::Solid,
                ));
            }
        }
        if !self.combo_overlays.is_empty() {
            let mut line_color = c.accent;
            line_color.a *= 0.65;
            for ov in &self.combo_overlays {
                let center = self.gp(o, Point { x: ov.cx, y: ov.cy });
                for id in &ov.key_ids {
                    if let Some(k) = self.keys.iter().find(|kp| &kp.key.id == id) {
                        let key_center = self.gp(
                            o,
                            rot(
                                &k.key,
                                Point {
                                    x: k.key.x + k.key.w / 2.0,
                                    y: k.key.y + k.key.h / 2.0,
                                },
                            ),
                        );
                        let mut b = PathBuilder::stroke(px((1.75 * s).max(1.25)));
                        b.move_to(key_center);
                        b.line_to(center);
                        if let Ok(path) = b.build() {
                            window.paint_path(path, line_color);
                        }
                    }
                }
            }
        }
        if let Some((a, b)) = self.marquee {
            let (p, q) = (self.gp(o, a), self.gp(o, b));
            let tl = point(p.x.min(q.x), p.y.min(q.y));
            let br = point(p.x.max(q.x), p.y.max(q.y));
            let mut fill = c.selection;
            fill.a *= 0.25;
            window.paint_quad(quad(
                Bounds::from_corners(tl, br),
                Corners::all(px(0.)),
                fill,
                Edges::all(px(1.)),
                c.accent,
                BorderStyle::Solid,
            ));
        }
    }
}
