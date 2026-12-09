//! The board's pointer controller (`down`/`move`/`up`/`cancel` in `Keyboard.svelte`), free of
//! GPUI so it can be tested directly. Points are key units; [`U`] SVG units make one key unit.
//!
//! A press on a painted key that is released without moving clicks it; moved, it drags the key
//! onto the key under the release point. A press in blank space released without moving is a blank
//! click; moved, it is a marquee. Shift or the platform toggle modifier makes clicks toggle and
//! marquees additive. Alt at release copies instead of swapping.

use vile_app_core::app::Command;
use vile_app_core::geometry::{Point, hit_key, marquee_keys, nearest_key, unrotate};
use vile_session::dto::BoardKeyDto;

/// SVG units per key unit (`U` in `Keyboard.svelte`).
pub const U: f64 = 60.0;
/// Gap between keycaps in SVG units (`GAP`).
pub const GAP: f64 = 4.0;
/// Keycap corner radius in SVG units (`rx="7"`).
pub const RADIUS: f64 = 7.0;
/// Travel in SVG units past which a press becomes a drag or marquee.
pub const MOVE_THRESHOLD: f64 = 6.0;

/// The rounded keycap rect, inset by the gap on its leading edges (`inKeycap`). Points in a
/// corner's curve are blank.
fn in_keycap(q: Point, x: f64, y: f64, w: f64, h: f64) -> bool {
    let (x0, y0, x1, y1) = (x + GAP / U, y + GAP / U, x + w, y + h);
    if q.x < x0 || q.x > x1 || q.y < y0 || q.y > y1 {
        return false;
    }
    let r = (RADIUS / U).min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
    let cx = q.x.max(x0 + r).min(x1 - r);
    let cy = q.y.max(y0 + r).min(y1 - r);
    (q.x - cx).hypot(q.y - cy) <= r
}

/// The topmost key whose painted keycap (main or secondary rect) contains `p` (`paintedKey`).
pub fn painted_key(keys: &[BoardKeyDto], p: Point) -> Option<String> {
    keys.iter()
        .rev()
        .find(|key| {
            let q = unrotate(key, p);
            in_keycap(q, key.x, key.y, key.w, key.h)
                || key
                    .secondary
                    .as_ref()
                    .is_some_and(|s| in_keycap(q, key.x + s.x, key.y + s.y, s.w, s.h))
        })
        .map(|k| k.id.clone())
}

/// One pointer gesture on the board, from press to release.
#[derive(Debug, Clone, PartialEq)]
pub struct Gesture {
    /// Where the press happened.
    pub start: Point,
    /// The latest pointer position.
    pub now: Point,
    /// The key pressed, `None` for blank space.
    pub key: Option<String>,
    /// Shift or the toggle modifier was down at the press.
    pub additive: bool,
    /// The pointer travelled past [`MOVE_THRESHOLD`].
    pub moved: bool,
}

impl Gesture {
    /// A press at `p`.
    pub fn press(keys: &[BoardKeyDto], p: Point, additive: bool) -> Self {
        Self {
            start: p,
            now: p,
            key: painted_key(keys, p),
            additive,
            moved: false,
        }
    }

    fn travel(&mut self, p: Point) {
        self.now = p;
        if (p.x - self.start.x).hypot(p.y - self.start.y) * U > MOVE_THRESHOLD {
            self.moved = true;
        }
    }

    /// The pointer moved to `p`. Returns the drop target while a key is dragged.
    pub fn move_to(&mut self, keys: &[BoardKeyDto], p: Point) -> Option<String> {
        self.travel(p);
        if self.moved && self.key.is_some() {
            hit_key(keys, p)
        } else {
            None
        }
    }

    /// The marquee rectangle (corners in key units) while one is drawn.
    pub fn marquee(&self) -> Option<(Point, Point)> {
        (self.moved && self.key.is_none()).then_some((self.start, self.now))
    }

    /// Release at `end`; `alt` was down at the release. The command it makes, if any.
    pub fn release(mut self, keys: &[BoardKeyDto], end: Point, alt: bool) -> Option<Command> {
        self.travel(end);
        if !self.moved {
            return Some(match self.key {
                Some(id) => Command::ClickKey {
                    id,
                    toggle: self.additive,
                },
                None => Command::BlankClick,
            });
        }
        if let Some(from) = self.key {
            let to = hit_key(keys, end)?;
            return (to != from).then_some(Command::DragKey {
                from,
                to,
                copy: alt,
            });
        }
        let ids = marquee_keys(keys, self.start, self.now);
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let end = nearest_key(keys, self.now, &refs);
        Some(Command::Marquee {
            ids,
            additive: self.additive,
            end,
        })
    }
}
