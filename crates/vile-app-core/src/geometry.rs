//! Board geometry: rotation, hit testing, ranges and zoom.
//!
//! Ports `app/src/lib/interactions.ts` (`unrotate`, `rotate`, `hitKey`) with the same semantics.
//! Coordinates are key units, x to the right, y down; `r` is degrees clockwise about (`rx`, `ry`).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use vile_session::dto::BoardKeyDto;

/// A point in key units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

fn turn(key: &BoardKeyDto, r: f64, p: Point) -> Point {
    let a = -r * std::f64::consts::PI / 180.0;
    let (x, y) = (p.x - key.rx, p.y - key.ry);
    Point {
        x: x * a.cos() - y * a.sin() + key.rx,
        y: x * a.sin() + y * a.cos() + key.ry,
    }
}

/// Maps a board point into the key's unrotated frame.
pub fn unrotate(key: &BoardKeyDto, p: Point) -> Point {
    turn(key, key.r, p)
}

/// Maps a point in the key's unrotated frame onto the board.
pub fn rotate(key: &BoardKeyDto, p: Point) -> Point {
    turn(key, -key.r, p)
}

/// The id of the topmost key under `p`: the last key in `keys` whose rectangle or secondary
/// rectangle contains `p` (edges inclusive).
pub fn hit_key(keys: &[BoardKeyDto], p: Point) -> Option<String> {
    keys.iter()
        .rev()
        .find(|key| {
            let q = unrotate(key, p);
            let main = q.x >= key.x && q.x <= key.x + key.w && q.y >= key.y && q.y <= key.y + key.h;
            main || key.secondary.as_ref().is_some_and(|s| {
                q.x >= key.x + s.x
                    && q.x <= key.x + s.x + s.w
                    && q.y >= key.y + s.y
                    && q.y <= key.y + s.y + s.h
            })
        })
        .map(|key| key.id.clone())
}

/// An axis-aligned rectangle in key units: top-left (`x`, `y`) and size `w` by `h`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The rectangles of a key: its main rectangle at the origin, then its secondary one when present.
fn key_rects(key: &BoardKeyDto) -> Vec<Rect> {
    let mut rects = vec![Rect {
        x: 0.0,
        y: 0.0,
        w: key.w,
        h: key.h,
    }];
    rects.extend(key.secondary.as_ref().map(|s| Rect {
        x: s.x,
        y: s.y,
        w: s.w,
        h: s.h,
    }));
    rects
}

/// Ids of the keys whose outline the marquee from `a` to `b` touches, in key order. Rotated keys are
/// tested with separating axes: the marquee's own two and the key's two rotated ones.
pub fn marquee_keys(keys: &[BoardKeyDto], a: Point, b: Point) -> Vec<String> {
    let left = a.x.min(b.x);
    let right = a.x.max(b.x);
    let top = a.y.min(b.y);
    let bottom = a.y.max(b.y);
    let marquee = [
        Point { x: left, y: top },
        Point { x: right, y: top },
        Point {
            x: right,
            y: bottom,
        },
        Point { x: left, y: bottom },
    ];
    keys.iter()
        .filter(|key| {
            key_rects(key).iter().any(|rect| {
                let corners: Vec<Point> =
                    [(0.0, 0.0), (rect.w, 0.0), (rect.w, rect.h), (0.0, rect.h)]
                        .iter()
                        .map(|&(dx, dy)| {
                            rotate(
                                key,
                                Point {
                                    x: key.x + rect.x + dx,
                                    y: key.y + rect.y + dy,
                                },
                            )
                        })
                        .collect();
                let ang = key.r * std::f64::consts::PI / 180.0;
                let axes = [
                    Point { x: 1.0, y: 0.0 },
                    Point { x: 0.0, y: 1.0 },
                    Point {
                        x: ang.cos(),
                        y: ang.sin(),
                    },
                    Point {
                        x: -ang.sin(),
                        y: ang.cos(),
                    },
                ];
                axes.iter().all(|axis| {
                    let (k_min, k_max) = span(&corners, *axis);
                    let (m_min, m_max) = span(&marquee, *axis);
                    m_min < k_max && m_max > k_min
                })
            })
        })
        .map(|key| key.id.clone())
        .collect()
}

/// Minimum and maximum of the projections of `points` onto `axis`.
fn span(points: &[Point], axis: Point) -> (f64, f64) {
    points
        .iter()
        .map(|p| p.x * axis.x + p.y * axis.y)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        })
}

/// The box that holds every painted corner of every key. The origin is included in the minimum, and
/// each size is at least 1 unit (the maximum is clamped to 1), as in the TS.
pub fn bounds(keys: &[BoardKeyDto]) -> Rect {
    let mut points = Vec::new();
    for key in keys {
        for rect in key_rects(key) {
            for (dx, dy) in [(0.0, 0.0), (rect.w, 0.0), (0.0, rect.h), (rect.w, rect.h)] {
                points.push(rotate(
                    key,
                    Point {
                        x: key.x + rect.x + dx,
                        y: key.y + rect.y + dy,
                    },
                ));
            }
        }
    }
    let x = points.iter().fold(0.0_f64, |m, p| m.min(p.x));
    let y = points.iter().fold(0.0_f64, |m, p| m.min(p.y));
    let max_x = points.iter().fold(1.0_f64, |m, p| m.max(p.x));
    let max_y = points.iter().fold(1.0_f64, |m, p| m.max(p.y));
    Rect {
        x,
        y,
        w: max_x - x,
        h: max_y - y,
    }
}

/// A keyboard navigation direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    /// The TS string for this direction.
    pub fn id(&self) -> &'static str {
        match self {
            Dir::Left => "left",
            Dir::Right => "right",
            Dir::Up => "up",
            Dir::Down => "down",
        }
    }
}

/// Rounds to two decimals, as `Math.round(v * 100) / 100` does (halves go up).
fn r2(v: f64) -> f64 {
    (v * 100.0 + 0.5).floor() / 100.0
}

struct Candidate<'a> {
    index: usize,
    key: &'a BoardKeyDto,
    p: f64,
    s: f64,
}

/// The key reached from `from_id` in direction `dir`, or `from_id` itself when there is none or the id
/// is unknown. Keys ahead by more than half a unit qualify; those within 0.75 units across are
/// preferred, nearest first, and otherwise the nearest by distance wins.
pub fn neighbor(keys: &[BoardKeyDto], from_id: &str, dir: Dir) -> String {
    let Some(start) = keys.iter().find(|k| k.id == from_id) else {
        return from_id.to_string();
    };
    let c = rotate(
        start,
        Point {
            x: start.x + start.w / 2.0,
            y: start.y + start.h / 2.0,
        },
    );
    let mut candidates: Vec<Candidate> = Vec::new();
    for (index, key) in keys.iter().enumerate() {
        if key.id == from_id {
            continue;
        }
        let center = rotate(
            key,
            Point {
                x: key.x + key.w / 2.0,
                y: key.y + key.h / 2.0,
            },
        );
        let dx = center.x - c.x;
        let dy = center.y - c.y;
        let (p, s) = match dir {
            Dir::Right => (dx, dy),
            Dir::Left => (-dx, dy),
            Dir::Down => (dy, dx),
            Dir::Up => (-dy, dx),
        };
        let p = r2(p);
        let s = r2(s.abs());
        if p > 0.5 {
            candidates.push(Candidate { index, key, p, s });
        }
    }
    if candidates.is_empty() {
        return from_id.to_string();
    }

    let same_row = |k: &BoardKeyDto| usize::from(k.row != start.row);
    let mut aligned: Vec<&Candidate> = candidates.iter().filter(|c| c.s <= 0.75).collect();
    if !aligned.is_empty() {
        aligned.sort_by(|a, b| {
            a.p.total_cmp(&b.p)
                .then(a.s.total_cmp(&b.s))
                .then(same_row(a.key).cmp(&same_row(b.key)))
                .then(a.index.cmp(&b.index))
        });
        return aligned[0].key.id.clone();
    }
    let mut scored: Vec<(f64, &Candidate)> = candidates
        .iter()
        .map(|c| (r2(c.p * c.p + c.s * c.s), c))
        .collect();
    scored.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then(same_row(a.1.key).cmp(&same_row(b.1.key)))
            .then(a.1.index.cmp(&b.1.index))
    });
    scored[0].1.key.id.clone()
}

/// A cell in a grid: a row and a column. In keyboard view these are visual bands; in matrix view they
/// are electrical positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridPosition {
    pub row: usize,
    pub col: usize,
}

/// Rows of keys whose centres lie within this many units of a row's first (highest) key share that row.
const ROW_BAND: f64 = 0.9;
/// Columns of keys whose centres lie within this many units of a column's first key share that column.
const COL_BAND: f64 = 0.25;

/// The rotated centre of a key, where it paints.
fn centre(key: &BoardKeyDto) -> Point {
    rotate(
        key,
        Point {
            x: key.x + key.w / 2.0,
            y: key.y + key.h / 2.0,
        },
    )
}

/// The band index of each value. Values are sorted, and a value starts a new band once it lies more
/// than `band` past the band's first value.
fn band_indices(values: &[f64], band: f64) -> Vec<usize> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| values[a].partial_cmp(&values[b]).unwrap_or(Ordering::Equal));
    let mut out = vec![0usize; values.len()];
    let mut index: isize = -1;
    let mut start = f64::NEG_INFINITY;
    for i in order {
        if values[i] > start + band {
            index += 1;
            start = values[i];
        }
        out[i] = index as usize;
    }
    out
}

/// The visual grid of the physical layout: rows are bands of rotated centre y, columns are bands of
/// rotated centre x, numbered left to right over the whole board. Matrix positions play no part.
pub fn grid_coordinates(keys: &[BoardKeyDto]) -> HashMap<String, GridPosition> {
    let at: Vec<Point> = keys.iter().map(centre).collect();
    let ys: Vec<f64> = at.iter().map(|p| p.y).collect();
    let xs: Vec<f64> = at.iter().map(|p| p.x).collect();
    let rows = band_indices(&ys, ROW_BAND);
    let cols = band_indices(&xs, COL_BAND);
    keys.iter()
        .enumerate()
        .map(|(i, key)| {
            (
                key.id.clone(),
                GridPosition {
                    row: rows[i],
                    col: cols[i],
                },
            )
        })
        .collect()
}

/// Keyboard view: every key whose visual grid row and column lie in the ranges spanned by the anchor's
/// and the cursor's cells. Empty when the cursor is unknown; the cursor alone when the anchor is unknown.
pub fn keyboard_range(keys: &[BoardKeyDto], anchor_id: &str, cursor_id: &str) -> Vec<String> {
    let grid = grid_coordinates(keys);
    let Some(cursor) = grid.get(cursor_id).copied() else {
        return Vec::new();
    };
    let Some(anchor) = grid.get(anchor_id).copied() else {
        return vec![cursor_id.to_string()];
    };
    let rows = (anchor.row.min(cursor.row), anchor.row.max(cursor.row));
    let cols = (anchor.col.min(cursor.col), anchor.col.max(cursor.col));
    keys.iter()
        .filter(|key| {
            grid.get(&key.id).is_some_and(|cell| {
                cell.row >= rows.0 && cell.row <= rows.1 && cell.col >= cols.0 && cell.col <= cols.1
            })
        })
        .map(|key| key.id.clone())
        .collect()
}

/// Matrix view: every key whose row and column lie in the ranges spanned by anchor and cursor. Empty
/// when the cursor is unknown; the cursor alone when the anchor is unknown.
pub fn matrix_range(keys: &[BoardKeyDto], anchor_id: &str, cursor_id: &str) -> Vec<String> {
    let Some(cursor) = keys.iter().find(|k| k.id == cursor_id) else {
        return Vec::new();
    };
    let Some(anchor) = keys.iter().find(|k| k.id == anchor_id) else {
        return vec![cursor.id.clone()];
    };
    let rows = (anchor.row.min(cursor.row), anchor.row.max(cursor.row));
    let cols = (anchor.col.min(cursor.col), anchor.col.max(cursor.col));
    keys.iter()
        .filter(|k| k.row >= rows.0 && k.row <= rows.1 && k.col >= cols.0 && k.col <= cols.1)
        .map(|k| k.id.clone())
        .collect()
}

/// The candidate whose centre is nearest `p`, in key units. An empty `candidate_ids` means every key.
/// Ties go to the earlier key. Returns `None` when there is nothing to choose from.
pub fn nearest_key(keys: &[BoardKeyDto], p: Point, candidate_ids: &[&str]) -> Option<String> {
    let mut best: Option<(&str, f64)> = None;
    for key in keys {
        if !candidate_ids.is_empty() && !candidate_ids.contains(&key.id.as_str()) {
            continue;
        }
        let c = centre(key);
        let d = (c.x - p.x).hypot(c.y - p.y);
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((key.id.as_str(), d));
        }
    }
    best.map(|(id, _)| id.to_string())
}

/// The size of a matrix: one more than the largest row and column index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatrixGrid {
    pub rows: usize,
    pub cols: usize,
}

/// The size of the matrix that the keys occupy.
pub fn matrix_grid(keys: &[BoardKeyDto]) -> MatrixGrid {
    let mut rows = 0;
    let mut cols = 0;
    for key in keys {
        rows = rows.max(key.row + 1);
        cols = cols.max(key.col + 1);
    }
    MatrixGrid { rows, cols }
}

/// Grid positions inside the matrix that no key occupies, in row-major order.
pub fn empty_matrix_cells(keys: &[BoardKeyDto]) -> Vec<GridPosition> {
    let grid = matrix_grid(keys);
    let taken: HashSet<(usize, usize)> = keys.iter().map(|k| (k.row, k.col)).collect();
    let mut empty = Vec::new();
    for row in 0..grid.rows {
        for col in 0..grid.cols {
            if !taken.contains(&(row, col)) {
                empty.push(GridPosition { row, col });
            }
        }
    }
    empty
}

/// The same keys in matrix geometry, in the same order: each a unit cell at (col, row), unrotated.
pub fn matrix_geometry(keys: &[BoardKeyDto]) -> Vec<BoardKeyDto> {
    keys.iter()
        .map(|key| BoardKeyDto {
            x: key.col as f64,
            y: key.row as f64,
            w: 1.0,
            h: 1.0,
            r: 0.0,
            rx: 0.0,
            ry: 0.0,
            secondary: None,
            ..key.clone()
        })
        .collect()
}

/// The label of a matrix cell, `row,col`.
pub fn matrix_label(position: GridPosition) -> String {
    format!("{},{}", position.row, position.col)
}

/// A size in CSS px or SVG units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

/// A view box in SVG units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Box {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The largest fit allowed, in CSS px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FitCap {
    pub max_width: f64,
    pub max_height: f64,
}

/// Smallest zoom scale.
pub const MIN_ZOOM: f64 = 0.25;
/// Largest zoom scale.
pub const MAX_ZOOM: f64 = 4.0;
/// Zoom presets, in ascending order.
pub const ZOOM_STEPS: [f64; 15] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0,
];

/// CSS px per SVG unit that fits content in the viewport, never larger than the caps. Zero before the
/// viewport or content has a size.
pub fn fit_scale(content: Box, size: Size, cap: FitCap) -> f64 {
    if content.w <= 0.0 || content.h <= 0.0 || size.w <= 0.0 || size.h <= 0.0 {
        return 0.0;
    }
    (size.w / content.w)
        .min(size.h / content.h)
        .min(cap.max_width / content.w)
        .min(cap.max_height / content.h)
}

/// The view box centred on `center`, filling the viewport at `scale`.
pub fn view_box_for(center: Point, size: Size, scale: f64) -> Box {
    let w = size.w / scale;
    let h = size.h / scale;
    Box {
        x: center.x - w / 2.0,
        y: center.y - h / 2.0,
        w,
        h,
    }
}

/// Clamps a scale to `MIN_ZOOM..=MAX_ZOOM`.
pub fn clamp_scale(s: f64) -> f64 {
    MAX_ZOOM.min(MIN_ZOOM.max(s))
}

/// The next preset above (`dir > 0`) or below (`dir < 0`) `s`, clamped to the range. The TS passes
/// `1` or `-1`.
pub fn next_step(s: f64, dir: i8) -> f64 {
    if dir > 0 {
        ZOOM_STEPS
            .iter()
            .copied()
            .find(|&v| v > s + 0.001)
            .unwrap_or(MAX_ZOOM)
    } else {
        ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|&v| v < s - 0.001)
            .unwrap_or(MIN_ZOOM)
    }
}

/// Keeps the SVG point `p` under the pointer while the scale changes from `s0` to `s1`. Returns the new
/// view centre.
pub fn zoom_at(c: Point, p: Point, s0: f64, s1: f64) -> Point {
    Point {
        x: p.x + ((c.x - p.x) * s0) / s1,
        y: p.y + ((c.y - p.y) * s0) / s1,
    }
}

/// Keeps the view centre `c` inside the content at scale `s`. An axis where the content fits the viewport
/// is centred on the content. Otherwise the content edge may move at most `margin` CSS px inside the
/// viewport (the TS default is 24).
pub fn clamp_center(c: Point, content: Box, size: Size, s: f64, margin: f64) -> Point {
    let axis = |v: f64, start: f64, len: f64, view: f64| -> f64 {
        if len * s <= view {
            return start + len / 2.0;
        }
        let half = view / s / 2.0;
        let m = margin / s;
        v.max(start + half - m).min(start + len - half + m)
    };
    Point {
        x: axis(c.x, content.x, content.w, size.w),
        y: axis(c.y, content.y, content.h, size.h),
    }
}

/// Gap kept between a revealed key and the edge of the visible area or an occluder, in CSS px (`--space-4`).
pub const REVEAL_MARGIN: f64 = 16.0;

/// A client-pixel rectangle given by its left, top, right and bottom edges (y grows down). Named
/// `RevealRect` because `Rect` is taken by the key-unit rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RevealRect {
    pub l: f64,
    pub t: f64,
    pub r: f64,
    pub b: f64,
}

/// The move that `reveal_shift` returns, in client px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shift {
    pub dx: f64,
    pub dy: f64,
}

fn overlaps(a: RevealRect, b: RevealRect) -> bool {
    a.l < b.r && a.r > b.l && a.t < b.b && a.b > b.t
}

fn non_empty(a: RevealRect) -> bool {
    a.r > a.l && a.b > a.t
}

/// The rectangles of `area` that no occluder overlaps. Each occluder cuts every piece it touches into up
/// to four pieces (left, right, above, below), so the pieces cover every free placement.
pub fn free_rects(area: RevealRect, occluders: &[RevealRect]) -> Vec<RevealRect> {
    let mut pieces = if non_empty(area) {
        vec![area]
    } else {
        Vec::new()
    };
    for &o in occluders {
        let mut next = Vec::new();
        for p in pieces {
            if !overlaps(p, o) {
                next.push(p);
                continue;
            }
            if o.l > p.l {
                next.push(RevealRect {
                    l: p.l,
                    t: p.t,
                    r: o.l.min(p.r),
                    b: p.b,
                });
            }
            if o.r < p.r {
                next.push(RevealRect {
                    l: o.r.max(p.l),
                    t: p.t,
                    r: p.r,
                    b: p.b,
                });
            }
            if o.t > p.t {
                next.push(RevealRect {
                    l: p.l,
                    t: p.t,
                    r: p.r,
                    b: o.t.min(p.b),
                });
            }
            if o.b < p.b {
                next.push(RevealRect {
                    l: p.l,
                    t: o.b.max(p.t),
                    r: p.r,
                    b: p.b,
                });
            }
        }
        pieces = next;
    }
    pieces.into_iter().filter(|&p| non_empty(p)).collect()
}

/// Shrinks a rectangle by `margin` on every side, or `None` when nothing is left.
pub fn inset_rect(a: RevealRect, margin: f64) -> Option<RevealRect> {
    let inner = RevealRect {
        l: a.l + margin,
        t: a.t + margin,
        r: a.r - margin,
        b: a.b - margin,
    };
    non_empty(inner).then_some(inner)
}

/// The shift along one axis that puts `[a0, a1]` inside `[b0, b1]`; centred when it is wider.
fn axis_shift(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    if a1 - a0 > b1 - b0 {
        return (b0 + b1) / 2.0 - (a0 + a1) / 2.0;
    }
    if a0 < b0 {
        return b0 - a0;
    }
    if a1 > b1 {
        return b1 - a1;
    }
    0.0
}

/// The smallest move (client px) that puts `key` fully inside a free part of `area`, inset by `margin`
/// from the area's edges and from each occluder. A key already inside gets (0, 0). When no free part
/// holds the key, it is centred on the largest free part along each axis where it does not fit.
pub fn reveal_shift(
    key: RevealRect,
    area: RevealRect,
    occluders: &[RevealRect],
    margin: f64,
) -> Shift {
    let w = key.r - key.l;
    let h = key.b - key.t;
    let inners: Vec<RevealRect> = free_rects(area, occluders)
        .into_iter()
        .filter_map(|piece| inset_rect(piece, margin))
        .collect();
    let mut best: Option<(Shift, f64)> = None;
    for inner in &inners {
        if inner.r - inner.l < w || inner.b - inner.t < h {
            continue;
        }
        let dx = axis_shift(key.l, key.r, inner.l, inner.r);
        let dy = axis_shift(key.t, key.b, inner.t, inner.b);
        let cost = dx.abs() + dy.abs();
        if best.is_none_or(|(_, c)| cost < c) {
            best = Some((Shift { dx, dy }, cost));
        }
    }
    if let Some((shift, _)) = best {
        return shift;
    }
    let mut largest: Option<RevealRect> = None;
    for inner in &inners {
        let area_of = |r: &RevealRect| (r.r - r.l) * (r.b - r.t);
        if largest.is_none_or(|l| area_of(inner) > area_of(&l)) {
            largest = Some(*inner);
        }
    }
    match largest {
        None => Shift { dx: 0.0, dy: 0.0 },
        Some(l) => Shift {
            dx: axis_shift(key.l, key.r, l.l, l.r),
            dy: axis_shift(key.t, key.b, l.t, l.b),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(r: f64, rx: f64, ry: f64) -> BoardKeyDto {
        BoardKeyDto {
            id: "k".into(),
            row: 0,
            col: 0,
            x: 1.0,
            y: 2.0,
            w: 1.5,
            h: 1.0,
            r,
            rx,
            ry,
            secondary: None,
            name: None,
        }
    }

    #[test]
    fn rotate_inverts_unrotate() {
        for (r, rx, ry) in [
            (0.0, 0.0, 0.0),
            (15.0, 2.0, 3.0),
            (-30.0, 7.5, 1.25),
            (90.0, 0.0, 4.0),
        ] {
            let k = key(r, rx, ry);
            for p in [
                Point { x: 0.0, y: 0.0 },
                Point { x: 3.3, y: -1.7 },
                Point { x: 12.0, y: 5.5 },
            ] {
                let back = rotate(&k, unrotate(&k, p));
                assert!((back.x - p.x).abs() < 1e-9 && (back.y - p.y).abs() < 1e-9);
                let back = unrotate(&k, rotate(&k, p));
                assert!((back.x - p.x).abs() < 1e-9 && (back.y - p.y).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn later_keys_win_on_overlap() {
        let mut a = key(0.0, 0.0, 0.0);
        a.id = "a".into();
        let mut b = a.clone();
        b.id = "b".into();
        assert_eq!(
            hit_key(&[a, b], Point { x: 1.5, y: 2.5 }).as_deref(),
            Some("b")
        );
    }
}
