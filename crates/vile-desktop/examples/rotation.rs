//! Experiment E1: paint rotated keys as outlines and hit-test them with
//! `vile_app_core::geometry::hit_key`. Reads the parity fixtures of vile-app-core.
//!
//! Outlines are `PathBuilder` paths painted in a `canvas`; labels are upright
//! divs at each key's rotated centre (GPUI has no glyph transform, PD10).

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use gpui::{
    App, Bounds, Context, Hsla, MouseMoveEvent, PathBuilder, Pixels, Render, Window, WindowBounds,
    WindowOptions, canvas, div, point, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use vile_app_core::geometry::{Point, hit_key, rotate};
use vile_core::board::KeyRect;
use vile_session::dto::BoardKeyDto;

const UNIT: f64 = 54.0;
const MARGIN: f64 = 20.0;
const BOARDS: [&str; 2] = ["corne", "corne-owner"];

struct Board {
    name: &'static str,
    keys: Vec<BoardKeyDto>,
    /// Board-local top-left in key units.
    min: Point,
    /// Canvas-local top-left of the board in px.
    origin: Point,
}

impl Board {
    fn to_px(&self, p: Point) -> Point {
        Point {
            x: self.origin.x + (p.x - self.min.x) * UNIT,
            y: self.origin.y + (p.y - self.min.y) * UNIT,
        }
    }

    fn to_units(&self, p: Point) -> Point {
        Point {
            x: (p.x - self.origin.x) / UNIT + self.min.x,
            y: (p.y - self.origin.y) / UNIT + self.min.y,
        }
    }
}

fn corners(key: &BoardKeyDto) -> [Point; 4] {
    let (x, y, w, h) = (key.x, key.y, key.w, key.h);
    [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(x, y)| rotate(key, Point { x, y }))
}

fn load(name: &str) -> Vec<BoardKeyDto> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../vile-app-core/tests/fixtures")
        .join(format!("keys_{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let value: serde_json::Value = serde_json::from_str(&text).expect("keys JSON");
    let num = |v: &serde_json::Value, k: &str| {
        v.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0)
    };
    value
        .as_array()
        .expect("array of keys")
        .iter()
        .map(|v| BoardKeyDto {
            id: v["id"].as_str().unwrap_or_default().to_owned(),
            row: num(v, "row") as usize,
            col: num(v, "col") as usize,
            x: num(v, "x"),
            y: num(v, "y"),
            w: num(v, "w"),
            h: num(v, "h"),
            r: num(v, "r"),
            rx: num(v, "rx"),
            ry: num(v, "ry"),
            secondary: v
                .get("secondary")
                .filter(|s| !s.is_null())
                .map(|s| KeyRect {
                    x: num(s, "x"),
                    y: num(s, "y"),
                    w: num(s, "w"),
                    h: num(s, "h"),
                }),
            name: v.get("name").and_then(|n| n.as_str()).map(str::to_owned),
        })
        .collect()
}

struct Rotation {
    boards: Rc<Vec<Board>>,
    /// (board index, key id) under the cursor.
    hover: Option<(usize, String)>,
    canvas_origin: Rc<Cell<gpui::Point<Pixels>>>,
    height: f64,
    width: f64,
}

impl Rotation {
    fn new() -> Self {
        let mut boards = Vec::new();
        let mut top = MARGIN;
        let mut width: f64 = 0.0;
        for name in BOARDS {
            let keys = load(name);
            let pts = keys.iter().flat_map(corners);
            let (mut min, mut max) = (
                Point {
                    x: f64::MAX,
                    y: f64::MAX,
                },
                Point {
                    x: f64::MIN,
                    y: f64::MIN,
                },
            );
            for p in pts {
                min = Point {
                    x: min.x.min(p.x),
                    y: min.y.min(p.y),
                };
                max = Point {
                    x: max.x.max(p.x),
                    y: max.y.max(p.y),
                };
            }
            boards.push(Board {
                name,
                keys,
                min,
                origin: Point {
                    x: MARGIN,
                    y: top + 18.0,
                },
            });
            top += 18.0 + (max.y - min.y) * UNIT + MARGIN;
            width = width.max((max.x - min.x) * UNIT + 2.0 * MARGIN);
        }
        Self {
            boards: Rc::new(boards),
            hover: None,
            canvas_origin: Rc::new(Cell::new(point(px(0.), px(0.)))),
            height: top,
            width,
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let o = self.canvas_origin.get();
        let local = Point {
            x: f64::from(f32::from(event.position.x - o.x)),
            y: f64::from(f32::from(event.position.y - o.y)),
        };
        let hover = self
            .boards
            .iter()
            .enumerate()
            .find_map(|(i, b)| hit_key(&b.keys, b.to_units(local)).map(|id| (i, id)));
        if hover != self.hover {
            self.hover = hover;
            cx.notify();
        }
    }
}

fn gpx(p: Point) -> gpui::Point<Pixels> {
    point(px(p.x as f32), px(p.y as f32))
}

impl Render for Rotation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let boards = self.boards.clone();
        let hover = self.hover.clone();
        let origin_cell = self.canvas_origin.clone();
        let text: Hsla = rgb(0xcdd6f4).into();
        let status = match &self.hover {
            Some((i, id)) => format!("hover: {} / {id}", self.boards[*i].name),
            None => "hover: none".to_owned(),
        };
        let mut labels = Vec::new();
        for b in boards.iter() {
            labels.push(
                div()
                    .absolute()
                    .left(px(b.origin.x as f32))
                    .top(px((b.origin.y - 18.0) as f32))
                    .text_color(rgb(0x89b4fa))
                    .text_sm()
                    .child(b.name),
            );
            for k in &b.keys {
                let c = b.to_px(rotate(
                    k,
                    Point {
                        x: k.x + k.w / 2.0,
                        y: k.y + k.h / 2.0,
                    },
                ));
                labels.push(
                    div()
                        .absolute()
                        .left(px((c.x - 27.0) as f32))
                        .top(px((c.y - 8.0) as f32))
                        .w(px(54.))
                        .h(px(16.))
                        .flex()
                        .justify_center()
                        .text_xs()
                        .text_color(text)
                        .child(k.id.clone()),
                );
            }
        }
        let board_canvas = canvas(
            move |bounds: Bounds<Pixels>, _, _| origin_cell.set(bounds.origin),
            move |bounds, _, window, _| {
                for (i, b) in boards.iter().enumerate() {
                    for k in &b.keys {
                        let pts = corners(k).map(|p| bounds.origin + gpx(b.to_px(p)));
                        let hot = hover
                            .as_ref()
                            .is_some_and(|(hi, id)| *hi == i && *id == k.id);
                        if hot {
                            let mut fill = PathBuilder::fill();
                            fill.move_to(pts[0]);
                            for p in &pts[1..] {
                                fill.line_to(*p);
                            }
                            fill.close();
                            if let Ok(path) = fill.build() {
                                window.paint_path(path, rgb(0x2a3a5a));
                            }
                        }
                        let mut stroke = PathBuilder::stroke(px(if hot { 2.5 } else { 1.5 }));
                        stroke.move_to(pts[0]);
                        for p in &pts[1..] {
                            stroke.line_to(*p);
                        }
                        stroke.close();
                        if let Ok(path) = stroke.build() {
                            let color = if hot { rgb(0x89b4fa) } else { rgb(0x6c7086) };
                            window.paint_path(path, color);
                        }
                    }
                }
            },
        )
        .absolute()
        .size_full();
        div()
            .size_full()
            .bg(rgb(0x1e1e2e))
            .flex()
            .flex_col()
            .child(
                div()
                    .px_4()
                    .py_2()
                    .bg(rgb(0x181825))
                    .text_color(text)
                    .child(status),
            )
            .child(
                div()
                    .id("boards")
                    .relative()
                    .w(px(self.width as f32))
                    .h(px(self.height as f32))
                    .on_mouse_move(cx.listener(Self::mouse_move))
                    .child(board_canvas)
                    .children(labels),
            )
    }
}

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1000.), px(860.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|_| Rotation::new()),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
