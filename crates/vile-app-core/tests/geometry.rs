//! Ports of the geometry vitest files: `interactions`, `grid`, `range`, `matrix`, `zoom`, `reveal`.
//!
//! Skipped vitest cases (see the report): the `macro action reorder` case (`moveAction` lives in
//! `macros.ts`, not ported here), and the storage cases of `matrix.test.ts` and `zoom.test.ts`.

use serde::Deserialize;
use vile_app_core::geometry::{
    Box, Dir, FitCap, GridPosition, MAX_ZOOM, MIN_ZOOM, Point, REVEAL_MARGIN, RevealRect, Shift,
    Size, bounds, clamp_center, clamp_scale, empty_matrix_cells, fit_scale, free_rects,
    grid_coordinates, hit_key, inset_rect, keyboard_range, marquee_keys, matrix_geometry,
    matrix_grid, matrix_label, matrix_range, nearest_key, neighbor, next_step, reveal_shift,
    view_box_for, zoom_at,
};
use vile_core::board::KeyRect;
use vile_session::dto::BoardKeyDto;

fn key(id: &str, row: usize, col: usize, x: f64, y: f64, w: f64, h: f64) -> BoardKeyDto {
    BoardKeyDto {
        id: id.into(),
        row,
        col,
        x,
        y,
        w,
        h,
        r: 0.0,
        rx: 0.0,
        ry: 0.0,
        secondary: None,
        name: None,
    }
}

fn unit(id: &str, row: usize, col: usize, x: f64, y: f64) -> BoardKeyDto {
    key(id, row, col, x, y, 1.0, 1.0)
}

fn expect_ids(ids: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    v.sort();
    v
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn assert_close(a: f64, b: f64) {
    assert!(close(a, b), "{a} is not close to {b}");
}

// ---- interactions.test.ts ------------------------------------------------------------------------

fn two_keys() -> Vec<BoardKeyDto> {
    vec![unit("a", 0, 0, 0.0, 0.0), unit("b", 0, 1, 2.0, 0.0)]
}

/// vitest: lib/interactions.test.ts "board geometry interactions > keeps holes empty and selects keys the marquee touches"
#[test]
fn keeps_holes_empty_and_selects_keys_the_marquee_touches() {
    let keys = two_keys();
    assert_eq!(hit_key(&keys, Point { x: 1.5, y: 0.5 }), None);
    assert_eq!(
        marquee_keys(&keys, Point { x: -0.1, y: -0.1 }, Point { x: 1.1, y: 1.1 }),
        ["a"]
    );
    assert_eq!(
        marquee_keys(&keys, Point { x: 0.9, y: 0.9 }, Point { x: 2.1, y: 1.5 }),
        ["a", "b"]
    );
    assert!(marquee_keys(&keys, Point { x: 1.1, y: 0.0 }, Point { x: 1.9, y: 1.0 }).is_empty());
}

/// vitest: lib/interactions.test.ts "board geometry interactions > touches rotated and secondary rectangles by their bounds"
#[test]
fn touches_rotated_and_secondary_rectangles_by_their_bounds() {
    let base = unit("a", 0, 0, 0.0, 0.0);
    // The rotated square's bounding box contains this point, but the square does not.
    let rotated = BoardKeyDto {
        r: 45.0,
        ..base.clone()
    };
    assert!(
        marquee_keys(
            std::slice::from_ref(&rotated),
            Point { x: 0.6, y: 0.05 },
            Point { x: 0.7, y: 0.15 }
        )
        .is_empty()
    );
    assert_eq!(
        marquee_keys(
            std::slice::from_ref(&rotated),
            Point { x: 0.0, y: 0.6 },
            Point { x: 0.1, y: 0.7 }
        ),
        ["a"]
    );
    let iso = BoardKeyDto {
        secondary: Some(KeyRect {
            x: 0.0,
            y: 1.0,
            w: 1.0,
            h: 1.0,
        }),
        ..base
    };
    assert_eq!(
        marquee_keys(
            std::slice::from_ref(&iso),
            Point { x: 0.5, y: 1.5 },
            Point { x: 0.6, y: 1.6 }
        ),
        ["a"]
    );
}

/// vitest: lib/interactions.test.ts "board geometry interactions > hits rotated and secondary key rectangles"
#[test]
fn hits_rotated_and_secondary_key_rectangles() {
    let rotated = BoardKeyDto {
        r: 90.0,
        secondary: Some(KeyRect {
            x: 1.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }),
        ..unit("a", 0, 0, 0.0, 0.0)
    };
    let keys = std::slice::from_ref(&rotated);
    assert_eq!(
        hit_key(keys, Point { x: -0.5, y: 1.5 }),
        Some("a".to_string())
    );
    assert_eq!(hit_key(keys, Point { x: 0.5, y: 0.5 }), None);
    assert_close(bounds(keys).x, -1.0);
}

// ---- grid.test.ts --------------------------------------------------------------------------------

#[derive(Deserialize)]
struct FixtureKey {
    id: String,
    row: usize,
    col: usize,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    #[serde(default)]
    r: f64,
    #[serde(default)]
    rx: f64,
    #[serde(default)]
    ry: f64,
    #[serde(default)]
    secondary: Option<KeyRect>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct FixtureBoard {
    keys: Vec<FixtureKey>,
}

/// The Corne v4.1 geometry fixture shared with the TS tests.
fn corne_fixture() -> Vec<BoardKeyDto> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/corne-geometry.json"
    );
    let text = std::fs::read_to_string(path).expect("read corne-geometry.json");
    let board: FixtureBoard = serde_json::from_str(&text).expect("parse corne-geometry.json");
    board
        .keys
        .into_iter()
        .map(|k| BoardKeyDto {
            id: k.id,
            row: k.row,
            col: k.col,
            x: k.x,
            y: k.y,
            w: k.w,
            h: k.h,
            r: k.r,
            rx: k.rx,
            ry: k.ry,
            secondary: k.secondary,
            name: k.name,
        })
        .collect()
}

macro_rules! neighbor_case {
    ($(#[$m:meta])* $name:ident, $from:expr, $dir:ident, $to:expr) => {
        $(#[$m])*
        #[test]
        fn $name() {
            assert_eq!(neighbor(&corne_fixture(), $from, Dir::$dir), $to);
        }
    };
}

neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > home-left-index right -> home-left-inner"
    neighbor_home_left_index_right,
    "home-left-index",
    Right,
    "home-left-inner"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > home-left-inner right -> home-left-extra"
    neighbor_home_left_inner_right,
    "home-left-inner",
    Right,
    "home-left-extra"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > home-left-extra right -> home-right-extra"
    neighbor_home_left_extra_right,
    "home-left-extra",
    Right,
    "home-right-extra"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > home-right-extra left -> home-left-extra"
    neighbor_home_right_extra_left,
    "home-right-extra",
    Left,
    "home-left-extra"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > home-left-middle left -> home-left-ring"
    neighbor_home_left_middle_left,
    "home-left-middle",
    Left,
    "home-left-ring"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > home-right-inner right -> home-right-index"
    neighbor_home_right_inner_right,
    "home-right-inner",
    Right,
    "home-right-index"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > home-right-inner left -> home-right-extra"
    neighbor_home_right_inner_left,
    "home-right-inner",
    Left,
    "home-right-extra"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > top-left-inner right -> top-left-extra"
    neighbor_top_left_inner_right,
    "top-left-inner",
    Right,
    "top-left-extra"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > top-left-outer down -> home-left-outer"
    neighbor_top_left_outer_down,
    "top-left-outer",
    Down,
    "home-left-outer"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > top-left-middle down -> home-left-middle"
    neighbor_top_left_middle_down,
    "top-left-middle",
    Down,
    "home-left-middle"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > top-left-extra down -> home-left-extra"
    neighbor_top_left_extra_down,
    "top-left-extra",
    Down,
    "home-left-extra"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > home-left-extra down -> thumb-left-inner"
    neighbor_home_left_extra_down,
    "home-left-extra",
    Down,
    "thumb-left-inner"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > bottom-left-index down -> thumb-left-outer"
    neighbor_bottom_left_index_down,
    "bottom-left-index",
    Down,
    "thumb-left-outer"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > bottom-left-inner down -> thumb-left-mid"
    neighbor_bottom_left_inner_down,
    "bottom-left-inner",
    Down,
    "thumb-left-mid"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > bottom-left-inner right -> home-left-extra"
    neighbor_bottom_left_inner_right,
    "bottom-left-inner",
    Right,
    "home-left-extra"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > thumb-left-outer up -> bottom-left-index"
    neighbor_thumb_left_outer_up,
    "thumb-left-outer",
    Up,
    "bottom-left-index"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > thumb-left-inner up -> home-left-extra"
    neighbor_thumb_left_inner_up,
    "thumb-left-inner",
    Up,
    "home-left-extra"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > thumb-right-outer up -> bottom-right-index"
    neighbor_thumb_right_outer_up,
    "thumb-right-outer",
    Up,
    "bottom-right-index"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > thumb-left-mid right -> thumb-left-inner"
    neighbor_thumb_left_mid_right,
    "thumb-left-mid",
    Right,
    "thumb-left-inner"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > thumb-left-inner right -> thumb-right-inner"
    neighbor_thumb_left_inner_right,
    "thumb-left-inner",
    Right,
    "thumb-right-inner"
);
neighbor_case!(
    /// vitest: lib/grid.test.ts "neighbor > thumb-right-inner left -> thumb-left-inner"
    neighbor_thumb_right_inner_left,
    "thumb-right-inner",
    Left,
    "thumb-left-inner"
);

/// vitest: lib/grid.test.ts "neighbor > stays put at the edges"
#[test]
fn neighbor_stays_put_at_the_edges() {
    let keys = corne_fixture();
    assert_eq!(neighbor(&keys, "top-left-outer", Dir::Up), "top-left-outer");
    assert_eq!(
        neighbor(&keys, "top-left-outer", Dir::Left),
        "top-left-outer"
    );
    assert_eq!(
        neighbor(&keys, "top-right-outer", Dir::Right),
        "top-right-outer"
    );
    assert_eq!(
        neighbor(&keys, "thumb-left-outer", Dir::Down),
        "thumb-left-outer"
    );
}

/// vitest: lib/grid.test.ts "neighbor > returns the input for an unknown id"
#[test]
fn neighbor_returns_the_input_for_an_unknown_id() {
    assert_eq!(neighbor(&corne_fixture(), "nope", Dir::Left), "nope");
}

// ---- range.test.ts -------------------------------------------------------------------------------

/// A 3x4 grid of unit keys, row-major, id r{row}c{col}.
fn grid_keys(rows: usize, cols: usize) -> Vec<BoardKeyDto> {
    let mut keys = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            keys.push(unit(
                &format!("r{row}c{col}"),
                row,
                col,
                col as f64,
                row as f64,
            ));
        }
    }
    keys
}

const STAGGER: [f64; 7] = [0.375, 0.125, 0.0, 0.0, 0.125, 0.25, 0.75];

/// A corne-like board: two halves of three rows by seven columns, staggered, right half mirrored in x,
/// thumbs in their own row (electrical rows 0-2 left, 4-6 right).
fn corne() -> Vec<BoardKeyDto> {
    let mut keys = Vec::new();
    for row in 0..3 {
        for (col, stagger) in STAGGER.iter().enumerate() {
            let y = row as f64 + 1.0 + stagger;
            keys.push(unit(&format!("L{row}{col}"), row, col, col as f64 + 0.5, y));
            keys.push(unit(
                &format!("R{row}{col}"),
                row + 4,
                col,
                15.0 - col as f64,
                y,
            ));
        }
    }
    keys
}

fn left_half(keys: Vec<BoardKeyDto>) -> Vec<BoardKeyDto> {
    keys.into_iter().filter(|k| k.id.starts_with('L')).collect()
}

/// vitest: lib/range.test.ts "gridCoordinates > numbers columns left to right over both halves, the right half reversed in x"
#[test]
fn grid_coordinates_numbers_columns_over_both_halves() {
    let g = grid_coordinates(&corne());
    assert_eq!(g.get("L00"), Some(&GridPosition { row: 0, col: 0 }));
    assert_eq!(g.get("L11"), Some(&GridPosition { row: 1, col: 1 }));
    // The right half's electrical column 0 sits at the far right: visual column 13 of 14.
    assert_eq!(g.get("R00"), Some(&GridPosition { row: 0, col: 13 }));
    // Electrical column 6 of the right half sits next to the left half's column 6 across the gap.
    assert_eq!(g.get("R06"), Some(&GridPosition { row: 0, col: 7 }));
}

/// vitest: lib/range.test.ts "gridCoordinates > keeps staggered keys of one row in one row"
#[test]
fn grid_coordinates_keeps_staggered_keys_of_one_row_in_one_row() {
    let g = grid_coordinates(&corne());
    let rows: Vec<usize> = ["L00", "L01", "L02", "L03", "L04", "L05", "L06"]
        .iter()
        .map(|id| g[*id].row)
        .collect();
    assert!(rows.iter().all(|&r| r == 0));
}

/// vitest: lib/range.test.ts "gridCoordinates > puts a thumb in its own row, below the main rows"
#[test]
fn grid_coordinates_puts_a_thumb_in_its_own_row() {
    let thumb = key("t", 3, 0, 1.5, 4.25, 1.0, 1.0);
    let mut keys = left_half(corne());
    keys.push(thumb);
    let g = grid_coordinates(&keys);
    assert_eq!(g["t"].row, 3);
    assert_eq!(g["L21"].row, 2);
}

/// vitest: lib/range.test.ts "gridCoordinates > places a rotated thumb by its painted centre, not its stored one"
#[test]
fn grid_coordinates_places_a_rotated_thumb_by_its_painted_centre() {
    // Stored centre (3, 4.75). Rotated 90 degrees about its top-left corner (2.5, 4.25), it paints at (2, 4.75).
    let thumb = BoardKeyDto {
        r: 90.0,
        rx: 2.5,
        ry: 4.25,
        ..key("t", 3, 0, 2.5, 4.25, 1.0, 1.0)
    };
    let mut keys = left_half(corne());
    keys.push(thumb);
    let g = grid_coordinates(&keys);
    assert_eq!(g["t"].col, g["L01"].col);
}

/// vitest: lib/range.test.ts "keyboardRange on a corne-like board > selects the block inside the left half"
#[test]
fn keyboard_range_selects_the_block_inside_the_left_half() {
    // Row 1 to row 2, columns 1 to 3: exactly six keys.
    assert_eq!(
        sorted(keyboard_range(&corne(), "L11", "L23")),
        expect_ids(&["L11", "L12", "L13", "L21", "L22", "L23"])
    );
}

/// vitest: lib/range.test.ts "keyboardRange on a corne-like board > selects a block that spans both halves, the way it looks"
#[test]
fn keyboard_range_selects_a_block_that_spans_both_halves() {
    // From the left half's column 1 across the gap to the right half's electrical column 2 (visual column 11).
    assert_eq!(
        sorted(keyboard_range(&corne(), "L11", "R12")),
        expect_ids(&[
            "L11", "L12", "L13", "L14", "L15", "L16", "R16", "R15", "R14", "R13", "R12"
        ])
    );
}

/// vitest: lib/range.test.ts "keyboardRange on a corne-like board > shrinks back when the cursor returns past the anchor"
#[test]
fn keyboard_range_shrinks_back_when_the_cursor_returns_past_the_anchor() {
    let keys = corne();
    assert_eq!(
        sorted(keyboard_range(&keys, "L11", "L13")),
        expect_ids(&["L11", "L12", "L13"])
    );
    assert_eq!(
        sorted(keyboard_range(&keys, "L11", "L12")),
        expect_ids(&["L11", "L12"])
    );
    assert_eq!(
        sorted(keyboard_range(&keys, "L11", "L10")),
        expect_ids(&["L10", "L11"])
    );
    assert_eq!(keyboard_range(&keys, "L11", "L11"), ["L11"]);
}

/// vitest: lib/range.test.ts "keyboardRange on a corne-like board > takes thumbs whose painted column lies in the block, and no others"
#[test]
fn keyboard_range_takes_thumbs_whose_painted_column_lies_in_the_block() {
    let thumbs = vec![
        key("tA", 3, 0, 1.5, 4.25, 1.0, 1.0),
        key("tB", 3, 1, 2.5, 4.25, 1.0, 1.0),
        // Stored centre (3, 4.75); rotated 90 about its top-left corner (2.5, 4.25), it paints at (2, 4.75): column 1.
        BoardKeyDto {
            r: 90.0,
            rx: 2.5,
            ry: 4.25,
            ..key("tC", 3, 2, 2.5, 4.25, 1.0, 1.0)
        },
    ];
    let mut keys = left_half(corne());
    keys.extend(thumbs);
    // Column 2 only (from L12 to tB): tB joins, tC (painted in column 1) does not.
    assert_eq!(
        sorted(keyboard_range(&keys, "L12", "tB")),
        expect_ids(&["L12", "L22", "tB"])
    );
    // Columns 1 to 2: all three thumbs join the block.
    assert_eq!(
        sorted(keyboard_range(&keys, "L11", "tB")),
        expect_ids(&["L11", "L12", "L21", "L22", "tA", "tB", "tC"])
    );
}

/// vitest: lib/range.test.ts "matrixRange > selects whole row and column ranges and shrinks past the anchor"
#[test]
fn matrix_range_selects_whole_row_and_column_ranges() {
    let keys = grid_keys(3, 4);
    assert_eq!(
        sorted(matrix_range(&keys, "r1c1", "r2c3")),
        expect_ids(&["r1c1", "r1c2", "r1c3", "r2c1", "r2c2", "r2c3"])
    );
    assert_eq!(
        sorted(matrix_range(&keys, "r1c1", "r2c0")),
        expect_ids(&["r1c0", "r1c1", "r2c0", "r2c1"])
    );
    assert_eq!(matrix_range(&keys, "r1c1", "r1c1"), ["r1c1"]);
}

/// vitest: lib/range.test.ts "nearestKey > picks the candidate whose centre is closest to the point"
#[test]
fn nearest_key_picks_the_candidate_whose_centre_is_closest() {
    let keys = grid_keys(3, 4);
    assert_eq!(
        nearest_key(&keys, Point { x: 2.9, y: 1.1 }, &["r0c0", "r1c3", "r2c3"]),
        Some("r1c3".to_string())
    );
    assert_eq!(
        nearest_key(&keys, Point { x: 0.4, y: 0.4 }, &[]),
        Some("r0c0".to_string())
    );
    assert_eq!(nearest_key(&[], Point { x: 0.0, y: 0.0 }, &[]), None);
}

// ---- matrix.test.ts ------------------------------------------------------------------------------

/// A matrix-test key: unrotated fields are non-zero so the tests can see them reset.
fn matrix_key(id: &str, row: usize, col: usize, x: f64, y: f64) -> BoardKeyDto {
    BoardKeyDto {
        r: 0.5,
        rx: 2.0,
        ry: 3.0,
        name: Some(id.into()),
        ..unit(id, row, col, x, y)
    }
}

fn matrix_keys() -> Vec<BoardKeyDto> {
    vec![
        matrix_key("r0c0", 0, 0, 0.0, 0.0),
        matrix_key("r0c2", 0, 2, 3.0, 0.0),
        matrix_key("r1c1", 1, 1, 1.5, 1.2),
    ]
}

/// vitest: lib/matrix.test.ts "matrix cells > sizes the grid from the largest row and column"
#[test]
fn matrix_grid_sizes_from_the_largest_row_and_column() {
    assert_eq!(
        matrix_grid(&matrix_keys()),
        vile_app_core::geometry::MatrixGrid { rows: 2, cols: 3 }
    );
    assert_eq!(
        matrix_grid(&[]),
        vile_app_core::geometry::MatrixGrid { rows: 0, cols: 0 }
    );
}

/// vitest: lib/matrix.test.ts "matrix cells > lists unoccupied positions in row-major order, including the empty cells"
#[test]
fn empty_matrix_cells_lists_unoccupied_positions_in_row_major_order() {
    assert_eq!(
        empty_matrix_cells(&matrix_keys()),
        [
            GridPosition { row: 0, col: 1 },
            GridPosition { row: 1, col: 0 },
            GridPosition { row: 1, col: 2 },
        ]
    );
}

/// vitest: lib/matrix.test.ts "matrix cells > reports no empty cells for a full grid"
#[test]
fn empty_matrix_cells_reports_none_for_a_full_grid() {
    let keys = vec![
        unit("a", 0, 0, 0.0, 0.0),
        unit("b", 0, 1, 1.0, 0.0),
        unit("c", 1, 0, 0.0, 1.0),
        unit("d", 1, 1, 1.0, 1.0),
    ];
    assert!(empty_matrix_cells(&keys).is_empty());
}

/// vitest: lib/matrix.test.ts "matrix cells > places each key at its column and row as a unit cell, keeping ids and order"
#[test]
fn matrix_geometry_places_each_key_as_a_unit_cell() {
    let geometry = matrix_geometry(&matrix_keys());
    let ids: Vec<&str> = geometry.iter().map(|k| k.id.as_str()).collect();
    assert_eq!(ids, ["r0c0", "r0c2", "r1c1"]);
    let boxes: Vec<[f64; 4]> = geometry.iter().map(|k| [k.x, k.y, k.w, k.h]).collect();
    assert_eq!(
        boxes,
        [
            [0.0, 0.0, 1.0, 1.0],
            [2.0, 0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0, 1.0]
        ]
    );
    let first = &geometry[0];
    assert_eq!(
        (first.r, first.rx, first.ry, first.row, first.col),
        (0.0, 0.0, 0.0, 0, 0)
    );
    assert!(first.secondary.is_none());
}

/// vitest: lib/matrix.test.ts "matrix cells > labels a cell as row,col"
#[test]
fn matrix_label_labels_a_cell_as_row_col() {
    assert_eq!(matrix_label(GridPosition { row: 3, col: 6 }), "3,6");
}

// ---- zoom.test.ts --------------------------------------------------------------------------------

/// vitest: lib/zoom.test.ts "fitScale > fills the viewport up to the caps"
#[test]
fn fit_scale_fills_the_viewport_up_to_the_caps() {
    let content = Box {
        x: 0.0,
        y: 0.0,
        w: 1000.0,
        h: 320.0,
    };
    let cap = FitCap {
        max_width: 1040.0,
        max_height: 455.0,
    };
    assert_close(
        fit_scale(
            content,
            Size {
                w: 1084.0,
                h: 631.0,
            },
            cap,
        ),
        1.04,
    );
}

/// vitest: lib/zoom.test.ts "fitScale > is limited by a narrow viewport"
#[test]
fn fit_scale_is_limited_by_a_narrow_viewport() {
    let content = Box {
        x: 0.0,
        y: 0.0,
        w: 1000.0,
        h: 320.0,
    };
    let cap = FitCap {
        max_width: 1040.0,
        max_height: 455.0,
    };
    assert_close(fit_scale(content, Size { w: 500.0, h: 631.0 }, cap), 0.5);
}

/// vitest: lib/zoom.test.ts "fitScale > is zero before the viewport has a size"
#[test]
fn fit_scale_is_zero_before_the_viewport_has_a_size() {
    let content = Box {
        x: 0.0,
        y: 0.0,
        w: 1000.0,
        h: 320.0,
    };
    let cap = FitCap {
        max_width: 1040.0,
        max_height: 455.0,
    };
    assert_eq!(fit_scale(content, Size { w: 0.0, h: 0.0 }, cap), 0.0);
}

/// vitest: lib/zoom.test.ts "viewBoxFor > centres the view on the given point at the given scale"
#[test]
fn view_box_for_centres_the_view_on_the_given_point() {
    let b = view_box_for(
        Point { x: 500.0, y: 160.0 },
        Size {
            w: 1084.0,
            h: 631.0,
        },
        1.04,
    );
    assert_close(b.x + b.w / 2.0, 500.0);
    assert_close(b.y + b.h / 2.0, 160.0);
    assert_close(b.w, 1084.0 / 1.04);
    assert_close(b.h, 631.0 / 1.04);
}

/// vitest: lib/zoom.test.ts "zoom steps > moves one preset up or down and stops at the limits"
#[test]
fn next_step_moves_one_preset_and_stops_at_the_limits() {
    assert_close(next_step(1.0, 1), 1.1);
    assert_close(next_step(1.0, -1), 0.9);
    assert_close(next_step(4.0, 1), 4.0);
    assert_close(next_step(0.25, -1), 0.25);
    assert_close(next_step(1.04, -1), 1.0);
}

/// vitest: lib/zoom.test.ts "zoom steps > clamps to the range"
#[test]
fn clamp_scale_clamps_to_the_range() {
    assert_close(clamp_scale(9.0), 4.0);
    assert_close(clamp_scale(0.1), 0.25);
    assert_close(clamp_scale(1.5), 1.5);
    assert_close(MAX_ZOOM, 4.0);
    assert_close(MIN_ZOOM, 0.25);
}

/// vitest: lib/zoom.test.ts "zoomAt > keeps the point under the pointer fixed"
#[test]
fn zoom_at_keeps_the_point_under_the_pointer_fixed() {
    let c = Point { x: 500.0, y: 160.0 };
    let p = Point { x: 300.0, y: 90.0 };
    let next = zoom_at(c, p, 1.0, 2.5);
    assert_close(p.x + (next.x - p.x) * 2.5, p.x + (c.x - p.x) * 1.0);
    assert_close(p.y + (next.y - p.y) * 2.5, p.y + (c.y - p.y) * 1.0);
}

/// vitest: lib/zoom.test.ts "clampCenter > centres an axis where the content fits"
#[test]
fn clamp_center_centres_an_axis_where_the_content_fits() {
    let content = Box {
        x: 0.0,
        y: 0.0,
        w: 1000.0,
        h: 320.0,
    };
    let c = clamp_center(
        Point { x: 10.0, y: 10.0 },
        content,
        Size {
            w: 1084.0,
            h: 631.0,
        },
        1.0,
        24.0,
    );
    assert_close(c.x, 500.0);
    assert_close(c.y, 160.0);
}

/// vitest: lib/zoom.test.ts "clampCenter > limits pan on an axis where the content overflows"
#[test]
fn clamp_center_limits_pan_on_an_axis_where_the_content_overflows() {
    // Scale 2, viewport 400x300 px: visible 200x150 units. Half-views 100 and 75 units,
    // margin 12 units (24 px). The centre may reach 100 - 12 = 88 on x and 320 - 75 + 12 = 257 on y.
    let content = Box {
        x: 0.0,
        y: 0.0,
        w: 1000.0,
        h: 320.0,
    };
    let c = clamp_center(
        Point {
            x: -5000.0,
            y: 5000.0,
        },
        content,
        Size { w: 400.0, h: 300.0 },
        2.0,
        24.0,
    );
    assert_close(c.x, 88.0);
    assert_close(c.y, 257.0);
}

// ---- reveal.test.ts ------------------------------------------------------------------------------

fn area() -> RevealRect {
    RevealRect {
        l: 0.0,
        t: 0.0,
        r: 1000.0,
        b: 600.0,
    }
}

/// A client rectangle from its left, top, width and height.
fn lt(l: f64, t: f64, w: f64, h: f64) -> RevealRect {
    RevealRect {
        l,
        t,
        r: l + w,
        b: t + h,
    }
}

fn assert_shift(s: Shift, dx: f64, dy: f64) {
    assert_close(s.dx, dx);
    assert_close(s.dy, dy);
}

/// vitest: lib/reveal.test.ts "revealShift on an open area > does not move a key already inside the margin"
#[test]
fn reveal_shift_does_not_move_a_key_already_inside_the_margin() {
    assert_shift(
        reveal_shift(lt(100.0, 100.0, 60.0, 60.0), area(), &[], REVEAL_MARGIN),
        0.0,
        0.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift on an open area > moves a key off the left edge so its left edge sits one margin inside"
#[test]
fn reveal_shift_moves_a_key_off_the_left_edge() {
    assert_shift(
        reveal_shift(lt(-40.0, 200.0, 60.0, 60.0), area(), &[], REVEAL_MARGIN),
        56.0,
        0.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift on an open area > moves a key off the right edge"
#[test]
fn reveal_shift_moves_a_key_off_the_right_edge() {
    assert_shift(
        reveal_shift(lt(960.0, 200.0, 60.0, 60.0), area(), &[], REVEAL_MARGIN),
        -36.0,
        0.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift on an open area > moves a key off the top edge"
#[test]
fn reveal_shift_moves_a_key_off_the_top_edge() {
    assert_shift(
        reveal_shift(lt(300.0, -30.0, 60.0, 60.0), area(), &[], REVEAL_MARGIN),
        0.0,
        46.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift on an open area > moves a key off the bottom edge"
#[test]
fn reveal_shift_moves_a_key_off_the_bottom_edge() {
    assert_shift(
        reveal_shift(lt(300.0, 570.0, 60.0, 60.0), area(), &[], REVEAL_MARGIN),
        0.0,
        -46.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift on an open area > counts the selection ring margin: a key touching the edge still moves"
#[test]
fn reveal_shift_counts_the_selection_ring_margin() {
    assert_shift(
        reveal_shift(lt(0.0, 200.0, 60.0, 60.0), area(), &[], REVEAL_MARGIN),
        16.0,
        0.0,
    );
}

/// A floating card covers x 700 to 1000 for the full height.
fn card() -> RevealRect {
    RevealRect {
        l: 700.0,
        t: 0.0,
        r: 1000.0,
        b: 600.0,
    }
}

/// vitest: lib/reveal.test.ts "revealShift with occluders > moves a key left of an occluder on the right, keeping the margin"
#[test]
fn reveal_shift_moves_a_key_left_of_an_occluder() {
    assert_shift(
        reveal_shift(
            lt(650.0, 200.0, 100.0, 60.0),
            area(),
            &[card()],
            REVEAL_MARGIN,
        ),
        -66.0,
        0.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift with occluders > leaves a key alone when it already clears the occluder by the margin"
#[test]
fn reveal_shift_leaves_a_key_alone_when_it_clears_the_occluder() {
    assert_shift(
        reveal_shift(
            lt(560.0, 200.0, 100.0, 60.0),
            area(),
            &[card()],
            REVEAL_MARGIN,
        ),
        0.0,
        0.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift with occluders > moves a key up above a bottom bar"
#[test]
fn reveal_shift_moves_a_key_up_above_a_bottom_bar() {
    // A bar across the bottom: 500 to 1000 wide, y 540 to 600. A key at y 500 to 560 overlaps it.
    let bar = RevealRect {
        l: 0.0,
        t: 540.0,
        r: 1000.0,
        b: 600.0,
    };
    assert_shift(
        reveal_shift(lt(300.0, 500.0, 60.0, 60.0), area(), &[bar], REVEAL_MARGIN),
        0.0,
        -36.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift with occluders > moves a key to the free part that is nearest"
#[test]
fn reveal_shift_moves_a_key_to_the_nearest_free_part() {
    // A block covers x 700 to 1000, y 300 to 600. The top right part (y up to 300) is 126 px away, the left part 136 px.
    let block = RevealRect {
        l: 700.0,
        t: 300.0,
        r: 1000.0,
        b: 600.0,
    };
    assert_shift(
        reveal_shift(
            lt(720.0, 350.0, 100.0, 60.0),
            area(),
            &[block],
            REVEAL_MARGIN,
        ),
        0.0,
        -126.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift with occluders > keeps a key that already sits in a free part"
#[test]
fn reveal_shift_keeps_a_key_that_already_sits_in_a_free_part() {
    // Two occluders leave one free part, above the lower bar and right of the left one. The key is in it.
    let left = RevealRect {
        l: 0.0,
        t: 0.0,
        r: 200.0,
        b: 600.0,
    };
    let low = RevealRect {
        l: 200.0,
        t: 300.0,
        r: 1000.0,
        b: 600.0,
    };
    assert_shift(
        reveal_shift(
            lt(600.0, 100.0, 60.0, 60.0),
            area(),
            &[left, low],
            REVEAL_MARGIN,
        ),
        0.0,
        0.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift for a key larger than the free area > centres a key wider than the view and leaves the other axis alone"
#[test]
fn reveal_shift_centres_a_key_wider_than_the_view() {
    // A 1200 wide key on a 968 wide free part: its centre (600) moves to the part's centre (500).
    assert_shift(
        reveal_shift(lt(0.0, 200.0, 1200.0, 60.0), area(), &[], REVEAL_MARGIN),
        -100.0,
        0.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift for a key larger than the free area > centres a key taller than the view on the vertical axis"
#[test]
fn reveal_shift_centres_a_key_taller_than_the_view() {
    assert_shift(
        reveal_shift(lt(300.0, -200.0, 60.0, 1200.0), area(), &[], REVEAL_MARGIN),
        0.0,
        -100.0,
    );
}

/// vitest: lib/reveal.test.ts "revealShift for a key larger than the free area > does not pick a sliver between occluders that cannot hold the key"
#[test]
fn reveal_shift_does_not_pick_a_sliver_between_occluders() {
    // The gap between the two occluders is 50 px wide, too narrow for a 100 px key: the key moves into the
    // wider free part on the left instead of centring on the sliver.
    let wall = RevealRect {
        l: 600.0,
        t: 0.0,
        r: 650.0,
        b: 600.0,
    };
    assert_shift(
        reveal_shift(
            lt(650.0, 300.0, 100.0, 60.0),
            area(),
            &[card(), wall],
            REVEAL_MARGIN,
        ),
        -166.0,
        0.0,
    );
}

/// vitest: lib/reveal.test.ts "freeRects and insetRect > returns the whole area when nothing occludes it"
#[test]
fn free_rects_returns_the_whole_area_when_nothing_occludes_it() {
    assert_eq!(free_rects(area(), &[]), [area()]);
}

/// vitest: lib/reveal.test.ts "freeRects and insetRect > keeps every free rectangle clear of the occluder"
#[test]
fn free_rects_keeps_every_free_rectangle_clear_of_the_occluder() {
    let o = RevealRect {
        l: 300.0,
        t: 100.0,
        r: 500.0,
        b: 200.0,
    };
    for piece in free_rects(area(), &[o]) {
        let clear = piece.r <= o.l || piece.l >= o.r || piece.b <= o.t || piece.t >= o.b;
        assert!(clear, "{piece:?} overlaps {o:?}");
    }
}

/// vitest: lib/reveal.test.ts "freeRects and insetRect > insets a rectangle and returns null when nothing is left"
#[test]
fn inset_rect_insets_a_rectangle_and_returns_none_when_nothing_is_left() {
    assert_eq!(
        inset_rect(lt(0.0, 0.0, 100.0, 100.0), 16.0),
        Some(RevealRect {
            l: 16.0,
            t: 16.0,
            r: 84.0,
            b: 84.0
        })
    );
    assert_eq!(inset_rect(lt(0.0, 0.0, 20.0, 100.0), 16.0), None);
}
