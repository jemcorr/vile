//! Board geometry: rotation, hit testing, ranges and zoom.
//!
//! Ports `app/src/lib/interactions.ts` (`unrotate`, `rotate`, `hitKey`) with the same semantics.
//! Coordinates are key units, x to the right, y down; `r` is degrees clockwise about (`rx`, `ry`).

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
