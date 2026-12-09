//! Layer sheet plan, feature cards and display list, checked against `lib/layer-export.test.ts`.
//! The canvas tests there check the calls made to a 2D context. Here the same cases check the
//! display list that the SVG, PNG and PDF backends draw.

use std::collections::BTreeMap;
use std::iter::once;

use vile_export::ExportError;
use vile_export::cards::{Combo, FeatureName, Features, Keycode, MacroAction, MacroSlot, TapDance};
use vile_export::display::{self, DisplayList, Item};
use vile_export::plan::{
    BoardKey, Cell, LayerExportView, LayerView, Measure, Rect, SCALE, Sheet, Theme, Weight, bounds,
    mix_hex, plan_layer_sheet, rotate_point,
};

/// Every glyph is 12 px wide, whatever the size and weight (the TypeScript `measure`).
struct Measure12;

impl Measure for Measure12 {
    fn text_width(&self, text: &str, _size: f32, _weight: Weight) -> f32 {
        text.chars().count() as f32 * 12.0
    }
}

fn keys() -> Vec<BoardKey> {
    vec![
        BoardKey {
            id: "a".into(),
            x: -1.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
            r: 0.0,
            rx: 0.0,
            ry: 0.0,
            secondary: None,
        },
        BoardKey {
            id: "b".into(),
            x: 1.0,
            y: 1.0,
            w: 1.5,
            h: 1.0,
            r: 35.0,
            rx: 1.0,
            ry: 0.0,
            secondary: Some(Rect {
                x: -0.5,
                y: 0.5,
                w: 1.0,
                h: 1.0,
            }),
        },
    ]
}

/// The TypeScript test theme. `no` and `transparent` are the blends of `key` and `background`.
fn test_theme() -> Theme {
    Theme {
        background: "#1c1c1e".into(),
        foreground: "#f2f2f7".into(),
        muted: "#8e8e93".into(),
        no: "#222224".into(),
        transparent: "#272729".into(),
        key: "#2c2c2e".into(),
        key_foreground: "#f2f2f7".into(),
        border: "#48484a".into(),
        layer: "#233457".into(),
        modifier: "#4a3b1f".into(),
        macro_color: "#3b2d57".into(),
        media: "#1f4440".into(),
        font: "sans-serif".into(),
    }
}

fn cell(id: &str, code: u16, label: &str) -> Cell {
    let kind = match code {
        0 => "no",
        1 => "trns",
        _ => "basic",
    };
    cell_kind(id, code, label, kind)
}

fn cell_kind(id: &str, code: u16, label: &str, kind: &str) -> Cell {
    Cell {
        id: id.into(),
        kind: kind.into(),
        label: label.into(),
        code,
    }
}

/// The layout with one layer per entry of `layers`. Layers 0 and 3 are named "Base" and "Symbols".
fn view(layers: Vec<Vec<Cell>>) -> LayerExportView {
    LayerExportView {
        keyboard_name: "Test board".into(),
        keys: keys(),
        layers: layers
            .into_iter()
            .enumerate()
            .map(|(index, cells)| LayerView {
                index,
                name: match index {
                    0 => Some("Base".into()),
                    3 => Some("Symbols".into()),
                    _ => None,
                },
                cells,
            })
            .collect(),
        theme: test_theme(),
        features: Features::default(),
    }
}

/// The corne fixture: combos 0-3 and macros 0, 2 and 3 are set; every other feature is empty.
fn with_fixture_features(mut model: LayerExportView) -> LayerExportView {
    let action = |kind: &str, keys: &[&str], text: &str, delay: u32| MacroAction {
        kind: kind.into(),
        keys: keys.iter().map(|key| key.to_string()).collect(),
        text: text.into(),
        delay,
    };
    model.features = Features {
        layer_count: model.layers.len(),
        keycodes: BTreeMap::from([
            (
                "combo[0][0]".to_string(),
                Keycode {
                    code: 4,
                    category: "Basic".into(),
                    label: "A".into(),
                },
            ),
            (
                "combo[0][4]".to_string(),
                Keycode {
                    code: 41,
                    category: "Basic".into(),
                    label: "Esc".into(),
                },
            ),
            (
                "macro[0][0][1]".to_string(),
                Keycode {
                    code: 11,
                    category: "Basic".into(),
                    label: "H".into(),
                },
            ),
        ]),
        combos: (0..4)
            .map(|index| Combo {
                index,
                keys: vec!["KC_A".into(), "KC_S".into(), "KC_NO".into(), "KC_NO".into()],
                output: "KC_ESC".into(),
                output_label: "Esc".into(),
            })
            .collect(),
        macros: [0, 2, 3]
            .into_iter()
            .map(|index| MacroSlot {
                index,
                actions: vec![
                    action("tap", &["KC_H"], "", 0),
                    action("text", &[], "hi", 0),
                    action("delay", &[], "", 120),
                ],
            })
            .collect(),
        ..Features::default()
    };
    model
}

fn test_light_theme() -> Theme {
    Theme {
        background: "#ffffff".into(),
        foreground: "#1c1c1e".into(),
        key: "#f2f2f7".into(),
        key_foreground: "#1c1c1e".into(),
        ..test_theme()
    }
}

fn texts(list: &DisplayList) -> Vec<String> {
    list.items
        .iter()
        .filter_map(|item| match item {
            Item::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The fills of the key and tile shapes in drawing order. Each shape's fill is `Some` or `None`.
fn fills(list: &DisplayList) -> Vec<String> {
    list.items
        .iter()
        .filter_map(|item| match item {
            Item::RoundRect { fill, .. } | Item::Path { fill, .. } => fill.clone(),
            Item::Text { .. } | Item::Rect { .. } => None,
        })
        .collect()
}

fn render(model: &LayerExportView) -> DisplayList {
    let sheet = plan_layer_sheet(model, &Measure12);
    sheet.validate().expect("the sheet should be drawable");
    display::build(&sheet, &Measure12)
}

fn plan(model: &LayerExportView) -> Sheet {
    plan_layer_sheet(model, &Measure12)
}

/// vitest: lib/layer-export.test.ts "layer PNG composition > skips blank, transparent and mixed blank/transparent layers while retaining original indexes"
#[test]
fn skips_blank_transparent_and_mixed_layers_while_retaining_original_indexes() {
    let model = view(vec![
        vec![cell("a", 4, "A"), cell("b", 0, "")],
        vec![cell("a", 0, ""), cell("b", 0, "")],
        vec![cell("a", 1, ""), cell("b", 0, "")],
        vec![cell("a", 1, ""), cell("b", 5, "B")],
        vec![cell("a", 1, ""), cell("b", 1, "")],
    ]);
    let sheet = plan(&model);
    let tiles: Vec<(usize, String)> = sheet
        .tiles
        .iter()
        .map(|tile| (tile.index, tile.lines.join("")))
        .collect();
    assert_eq!(
        tiles,
        vec![
            (0, "Layer 0 · Base".into()),
            (3, "Layer 3 · Symbols".into())
        ]
    );
    assert_eq!(plan(&model), sheet);
    // The TypeScript throws here. The Rust plan returns and `validate` reports the error.
    let blank = plan(&view(vec![vec![cell("a", 0, ""), cell("b", 1, "")]]));
    match blank.validate() {
        Err(ExportError::Empty(why)) => {
            assert!(why.contains("Every layer contains only blank or transparent keys"))
        }
        other => panic!("expected an empty-layout error, got {other:?}"),
    }
}

/// vitest: lib/layer-export.test.ts "layer PNG composition > lays out every tile without overlap and contains rotated and secondary geometry"
#[test]
fn lays_out_every_tile_without_overlap_and_contains_rotated_and_secondary_geometry() {
    let mut model = view(
        (0..9)
            .map(|_| vec![cell("a", 4, "A"), cell("b", 5, "B")])
            .collect(),
    );
    model.layers[0].name = Some("A".repeat(100));
    let sheet = plan(&model);
    assert_eq!(sheet.tiles.len(), 9);
    assert_eq!(
        sheet.tiles[0].lines.join(""),
        format!("Layer 0 · {}", "A".repeat(100))
    );
    let geometry = bounds(&keys());
    let (pixel_width, pixel_height) = sheet.pixel_size();
    let (tw, th) = (sheet.tile_width, sheet.tile_height);
    for (index, tile) in sheet.tiles.iter().enumerate() {
        assert!(tile.x > 0.0);
        assert!((tile.x + tw) * SCALE < pixel_width);
        assert!((tile.y + th) * SCALE < pixel_height);
        for other in &sheet.tiles[index + 1..] {
            assert!(
                tile.x + tw <= other.x
                    || other.x + tw <= tile.x
                    || tile.y + th <= other.y
                    || other.y + th <= tile.y
            );
        }
        for key in keys() {
            let rects = once(Rect {
                x: 0.0,
                y: 0.0,
                w: key.w,
                h: key.h,
            })
            .chain(key.secondary);
            for rect in rects {
                for (dx, dy) in [(0.0, 0.0), (rect.w, 0.0), (0.0, rect.h), (rect.w, rect.h)] {
                    let (px, py) = rotate_point(&key, key.x + rect.x + dx, key.y + rect.y + dy);
                    assert!(px >= geometry.x - 1e-10);
                    assert!(px <= geometry.x + geometry.w + 1e-10);
                    assert!(py >= geometry.y - 1e-10);
                    assert!(py <= geometry.y + geometry.h + 1e-10);
                }
            }
        }
    }
}

/// vitest: lib/layer-export.test.ts "layer PNG composition > rejects image sizes before allocating a bitmap"
#[test]
fn rejects_image_sizes_before_allocating_a_bitmap() {
    let mut model = view(vec![vec![cell("a", 4, "A"), cell("b", 5, "B")]]);
    model.keys = vec![BoardKey {
        w: 1000.0,
        ..keys()[0].clone()
    }];
    match plan(&model).validate() {
        Err(error @ ExportError::TooLarge { .. }) => {
            assert!(error.to_string().contains("too large to export"))
        }
        other => panic!("expected a too-large error, got {other:?}"),
    }
}

/// vitest: lib/layer-export.test.ts "layer PNG rendering > renders KC_NO at the old transparent fill and KC_TRNS halfway to a normal key"
#[test]
fn renders_kc_no_at_the_old_transparent_fill_and_kc_trns_halfway_to_a_normal_key() {
    let theme = test_theme();
    let mut model = view(vec![vec![
        cell("a", 0, ""),
        cell("b", 1, ""),
        cell("c", 4, "A"),
    ]]);
    model.keys.push(BoardKey {
        id: "c".into(),
        x: 2.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
        r: 0.0,
        rx: 0.0,
        ry: 0.0,
        secondary: None,
    });
    let list = render(&model);
    assert_eq!(
        fills(&list),
        vec![
            theme.no.clone(),
            theme.transparent.clone(),
            theme.transparent.clone(),
            theme.key.clone()
        ]
    );
    assert_eq!(theme.no, mix_hex(&theme.key, &theme.background, 0.35));
    assert_eq!(
        theme.transparent,
        mix_hex(&theme.key, &theme.background, 0.675)
    );
}

/// vitest: lib/layer-export.test.ts "layer PNG rendering > renders all layers by key ID, with hold labels, geometry and theme colors but no edit markers"
#[test]
fn renders_all_layers_by_key_id_with_hold_labels_geometry_and_theme_colors() {
    let theme = test_theme();
    let model = view(vec![
        vec![
            cell_kind("b", 5, "Mouse", "mouse"),
            cell_kind("a", 4, "S\nCtrl", "modTap"),
        ],
        vec![cell("a", 0, ""), cell("b", 1, "▽")],
        vec![cell("a", 4, "X"), cell("b", 1, "▽")],
    ]);
    let before = model.clone();
    let list = render(&model);
    assert_eq!(
        fills(&list),
        vec![
            theme.modifier.clone(),
            theme.media.clone(),
            theme.media.clone(),
            theme.key.clone(),
            theme.transparent.clone(),
            theme.transparent.clone()
        ]
    );
    assert_eq!(
        texts(&list),
        vec!["Layer 0 · Base", "Ctrl", "S", "Mouse", "Layer 2", "X", "▽"]
    );
    // The canvas test counts 8 `roundRect` calls: two tile outlines and six key rectangles.
    // Rotated keys are paths here, so the same count is outlines plus paths.
    let shapes = list
        .items
        .iter()
        .filter(|item| matches!(item, Item::RoundRect { .. } | Item::Path { .. }))
        .count();
    assert_eq!(shapes, 8);
    let ctrl = list
        .items
        .iter()
        .find(|item| matches!(item, Item::Text { text, .. } if text == "Ctrl"))
        .unwrap();
    match ctrl {
        Item::Text { size, color, .. } => {
            assert_eq!(*size, 10.0);
            assert_eq!(color, &theme.muted);
        }
        _ => unreachable!(),
    }
    for name in ["Mouse", "▽"] {
        let found = list
            .items
            .iter()
            .find(|item| matches!(item, Item::Text { text, .. } if text == name))
            .unwrap();
        assert!(matches!(found, Item::Text { color, .. } if color == &theme.key_foreground));
    }
    assert!(
        list.items
            .iter()
            .any(|item| matches!(item, Item::Path { .. }))
    );
    assert_eq!(model, before);
}

/// vitest: lib/layer-export.test.ts "layer PNG rendering > paints compact two-line mouse labels without copying hover paragraphs into the image"
#[test]
fn paints_compact_two_line_mouse_labels() {
    let theme = test_theme();
    let speed = cell_kind("a", 0xdd, "Speed\n0", "mouse");
    let click = cell_kind("b", 0xd1, "Left\nclick", "mouse");
    let list = render(&view(vec![vec![speed, click]]));
    assert_eq!(
        texts(&list),
        vec!["Layer 0 · Base", "Speed", "0", "Left", "click"]
    );
    for item in &list.items {
        if let Item::Text { text, color, .. } = item {
            assert!(color == &theme.key_foreground || text.starts_with("Layer"));
        }
    }
}

/// vitest: lib/layer-export.test.ts "feature sections in the PNG > adds Combos and Macros sections with exactly the set entries and no other feature sections"
#[test]
fn adds_combos_and_macros_sections_with_exactly_the_set_entries() {
    let model = with_fixture_features(view(vec![vec![cell("a", 4, "A"), cell("b", 5, "B")]]));
    let sheet = plan(&model);
    let features: Vec<FeatureName> = sheet.sections.iter().map(|s| s.feature).collect();
    assert_eq!(features, vec![FeatureName::Combo, FeatureName::Macro]);
    let headings: Vec<&str> = sheet.sections.iter().map(|s| s.heading).collect();
    assert_eq!(headings, vec!["Combos", "Macros"]);
    let combo_indexes: Vec<usize> = sheet.sections[0].entries.iter().map(|e| e.index).collect();
    assert_eq!(combo_indexes, vec![0, 1, 2, 3]);
    let macro_indexes: Vec<usize> = sheet.sections[1].entries.iter().map(|e| e.index).collect();
    assert_eq!(macro_indexes, vec![0, 2, 3]);
    assert_eq!(sheet.sections[0].entries[0].title, vec!["Combo 0"]);
}

/// vitest: lib/layer-export.test.ts "feature sections in the PNG > keeps the layer grid size and position identical with or without feature sections"
#[test]
fn keeps_the_layer_grid_identical_with_or_without_feature_sections() {
    let base = view(vec![
        vec![cell("a", 4, "A"), cell("b", 5, "B")],
        vec![cell("a", 4, "A"), cell("b", 0, "")],
    ]);
    let without = plan(&base);
    let with = plan(&with_fixture_features(base.clone()));
    assert_eq!(with.tiles, without.tiles);
    assert_eq!(with.width, without.width);
    assert_eq!(with.tile_height, without.tile_height);
    assert!(with.height > without.height);
    let layer_bottom = with
        .tiles
        .iter()
        .map(|tile| tile.y + with.tile_height)
        .fold(f64::NEG_INFINITY, f64::max);
    for section in &with.sections {
        assert!(section.y >= layer_bottom);
    }
    // The TypeScript compares with `height / 2` because its height is in pixels. Here height is in CSS pixels.
    assert_eq!(with.sections[0].y, without.height);
}

/// vitest: lib/layer-export.test.ts "feature sections in the PNG > skips features with no set entries and does not change the plan for an empty model"
#[test]
fn skips_features_with_no_set_entries() {
    let model = view(vec![vec![cell("a", 4, "A"), cell("b", 5, "B")]]);
    assert!(plan(&model).sections.is_empty());
    let mut with_tap_dance = model.clone();
    with_tap_dance.features.tap_dances = vec![TapDance {
        index: 0,
        on_tap: "KC_NO".into(),
        on_hold: "KC_NO".into(),
        on_double_tap: "KC_NO".into(),
        on_tap_hold: "KC_NO".into(),
        tapping_term: 200,
    }];
    assert!(plan(&with_tap_dance).sections.is_empty());
}

/// vitest: lib/layer-export.test.ts "feature sections in the PNG > renders the feature text in dark and light themes without changing the layer tiles"
#[test]
fn renders_the_feature_text_in_dark_and_light_themes() {
    let model = with_fixture_features(view(vec![vec![cell("a", 4, "A"), cell("b", 5, "B")]]));
    let dark = render(&model);
    let dark_texts = texts(&dark);
    for expected in [
        "Combos", "Macros", "Combo 0", "A", "Esc", "Macro 3", "\"hi\"", "120 ms",
    ] {
        assert!(
            dark_texts.iter().any(|text| text == expected),
            "missing {expected}"
        );
    }
    for absent in ["Tap dances", "Key overrides", "Alt repeat"] {
        assert!(
            !dark_texts.iter().any(|text| text == absent),
            "unexpected {absent}"
        );
    }
    assert!(fills(&dark).contains(&test_theme().key));

    let light_model = LayerExportView {
        theme: test_light_theme(),
        ..model.clone()
    };
    let light = render(&light_model);
    assert_eq!(plan(&light_model).tiles.len(), plan(&model).tiles.len());
    assert_eq!(texts(&light), dark_texts);
    let esc = light
        .items
        .iter()
        .find(|item| matches!(item, Item::Text { text, .. } if text == "Esc"))
        .unwrap();
    assert!(matches!(esc, Item::Text { color, .. } if color == &test_light_theme().key_foreground));
}

/// vitest: lib/layer-export.test.ts "mixHex > blends channels by the share of the first color"
#[test]
fn blends_channels_by_the_share_of_the_first_color() {
    assert_eq!(mix_hex("#ffffff", "#000000", 0.5), "#808080");
    assert_eq!(mix_hex("#a2a2ab", "#2c2d33", 1.0), "#a2a2ab");
    assert_eq!(mix_hex("#a2a2ab", "#2c2d33", 0.0), "#2c2d33");
}

// vitest-skip: lib/layer-export.test.ts "layer PNG rendering > reports encoding and canvas failures" browser canvas API
