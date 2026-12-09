//! Port of `lib/changes.test.ts`.

use std::collections::BTreeMap;

use vile_app_core::changes::{
    ChangeGroup, ChangeJump, ChangeRow, SlotSection, change_count, change_groups, changed_slots,
    compare_error_text, short_label,
};
use vile_app_core::modes::Panel;
use vile_core::metadata::Names;
use vile_core::{HoldBehavior, KeyParts};
use vile_session::dto::{
    BaselineDto, BoardDto, BoardKeyDto, ComboDto, DiffLineDto, IntentDto, KeyAtDto, KeyCellDto,
    KeyOverrideDto, KeycodeView, MacroActionDto, MacroDto, StoryDto, TapDanceDto, ViewModel,
};

fn kc_described(code: u16, label: &str, description: &str) -> KeycodeView {
    KeycodeView {
        code,
        wire: if label == "No key" {
            "KC_NO".to_string()
        } else {
            format!("KC_{label}")
        },
        label: label.to_string(),
        description: description.to_string(),
        tooltip: description.to_string(),
        category: "Basic".to_string(),
        parts: KeyParts::Tap {
            base: 4,
            wrap_mods: 0,
            hold: HoldBehavior::None,
        },
    }
}

fn kc(code: u16, label: &str) -> KeycodeView {
    kc_described(code, label, label)
}

fn no_key() -> KeycodeView {
    kc_described(0, "", "No key")
}

fn cell(id: &str, path: &str, value: &KeycodeView) -> KeyCellDto {
    KeyCellDto {
        id: id.to_string(),
        wire: value.wire.clone(),
        label: value.label.clone(),
        kind: "basic".to_string(),
        changed: false,
        path: path.to_string(),
        code: value.code,
        description: value.description.clone(),
        tooltip: value.tooltip.clone(),
        previous: "KC_NO".to_string(),
    }
}

fn board_key(id: &str, col: usize, x: f64) -> BoardKeyDto {
    BoardKeyDto {
        id: id.to_string(),
        row: 0,
        col,
        x,
        y: 0.0,
        w: 1.0,
        h: 1.0,
        r: 0.0,
        rx: 0.0,
        ry: 0.0,
        secondary: None,
        name: None,
    }
}

fn line(section: &str) -> DiffLineDto {
    DiffLineDto {
        section: section.to_string(),
        line: String::new(),
        layer: None,
        key_id: None,
        index: None,
        field: None,
        old: String::new(),
        new: String::new(),
        old_description: String::new(),
        new_description: String::new(),
    }
}

fn layout_line(
    key_id: &str,
    old: &str,
    new: &str,
    old_description: &str,
    new_description: &str,
) -> DiffLineDto {
    DiffLineDto {
        layer: Some(0),
        key_id: Some(key_id.to_string()),
        line: format!("L0 {key_id}"),
        old: old.to_string(),
        new: new.to_string(),
        old_description: old_description.to_string(),
        new_description: new_description.to_string(),
        ..line("layout")
    }
}

/// Two keys on layer 0 (r0c0, r0c1), one knob, one combo slot, names for layer 0.
fn make_view() -> ViewModel {
    let mut keycodes = BTreeMap::new();
    keycodes.insert("layout[0][0][0]".to_string(), kc(4, "A"));
    keycodes.insert("layout[0][0][1]".to_string(), no_key());
    let mut baseline_keycodes = BTreeMap::new();
    baseline_keycodes.insert("layout[0][0][0]".to_string(), kc(4, "A"));
    baseline_keycodes.insert("layout[0][0][1]".to_string(), kc(5, "B"));
    let mut layer_names = BTreeMap::new();
    layer_names.insert(0, "Base".to_string());
    ViewModel {
        revision: 0,
        names: Names {
            layers: layer_names,
            ..Names::default()
        },
        keycodes,
        pending_diff: Vec::new(),
        macro_bytes: 0,
        macro_capacity: None,
        geometry_source: String::new(),
        path: None,
        uid: String::new(),
        dirty: false,
        can_undo: false,
        can_redo: false,
        layer_count: 1,
        board: Some(BoardDto {
            id: "test".to_string(),
            name: "test".to_string(),
            keys: vec![board_key("r0c0", 0, 0.0), board_key("r0c1", 1, 1.0)],
            can_mirror: false,
            encoder_indices: None,
        }),
        layers: vec![vec![
            cell("r0c0", "layout[0][0][0]", &kc(4, "A")),
            cell("r0c1", "layout[0][0][1]", &no_key()),
        ]],
        diff: Vec::new(),
        diff_base: String::new(),
        baseline: BaselineDto {
            keycodes: baseline_keycodes,
            combos: Vec::new(),
            macros: Vec::new(),
            tap_dances: Vec::new(),
            key_overrides: Vec::new(),
            alt_repeat_keys: Vec::new(),
            names: Names::default(),
        },
        story: None,
        warnings: Vec::new(),
        combos: Vec::new(),
        macros: Vec::new(),
        tap_dances: Vec::new(),
        key_overrides: Vec::new(),
        alt_repeat_keys: Vec::new(),
        slot_uses: Vec::new(),
        clipboard: None,
        keyboard: None,
    }
}

/// A combo slot 0 with the given four triggers.
fn combo(keys: [&str; 4], output: &str, output_label: &str) -> ComboDto {
    ComboDto {
        index: 0,
        keys: keys.iter().map(|k| (*k).to_string()).collect(),
        output: output.to_string(),
        output_label: output_label.to_string(),
    }
}

fn macro_slot(index: usize, set: bool) -> MacroDto {
    MacroDto {
        index,
        actions: if set {
            vec![MacroActionDto {
                kind: "tap".to_string(),
                keys: vec!["KC_A".to_string()],
                text: String::new(),
                delay: 0,
            }]
        } else {
            Vec::new()
        },
    }
}

/// A story over `view`, with the rest and the reference taken from the view as it is now.
fn with_story(mut view: ViewModel, intents: Vec<IntentDto>, rest: Vec<DiffLineDto>) -> ViewModel {
    let reference = view.baseline.clone();
    view.story = Some(StoryDto {
        intents,
        rest,
        reference,
    });
    view
}

fn at(layer: usize, key_id: &str) -> KeyAtDto {
    KeyAtDto {
        layer,
        key_id: key_id.to_string(),
    }
}

fn find_group<'a>(groups: &'a [ChangeGroup], id: &str) -> &'a ChangeGroup {
    groups
        .iter()
        .find(|g| g.id == id)
        .unwrap_or_else(|| panic!("no group {id}"))
}

fn find_title<'a>(groups: &'a [ChangeGroup], title: &str) -> &'a ChangeGroup {
    groups
        .iter()
        .find(|g| g.title == title)
        .unwrap_or_else(|| panic!("no group titled {title}"))
}

fn texts(rows: &[ChangeRow]) -> Vec<&str> {
    rows.iter().map(|r| r.text.as_str()).collect()
}

/// Two layer-0 keys (r0c0 and r0c1) with a layer-0 change on r0c1 from B to No key.
fn one_key_change() -> ViewModel {
    let mut view = make_view();
    view.diff = vec![layout_line("r0c1", "KC_B", "KC_NO", "B", "No key")];
    view
}

/// vitest: lib/changes.test.ts "layer changes > groups key changes under the layer name with a chip and a key jump"
#[test]
fn groups_key_changes_under_the_layer_name_with_a_chip_and_a_key_jump() {
    let view = one_key_change();
    let groups = change_groups(&view);
    let group = &groups[0];
    assert_eq!(group.title, "Layer 0 · Base");
    assert_eq!(group.count, "1 key");
    assert_eq!(texts(&group.chips), vec!["B → No key"]);
    assert!(group.chips[0].title.starts_with("r0c1:"));
    assert_eq!(
        group.chips[0].jump,
        Some(ChangeJump::Keys {
            layer: 0,
            key_ids: vec!["r0c1".to_string()]
        })
    );
    assert_eq!(group.jump, Some(ChangeJump::Layer { layer: 0 }));
}

/// vitest: lib/changes.test.ts "layer changes > counts two changed keys"
#[test]
fn counts_two_changed_keys() {
    let mut view = make_view();
    view.keycodes
        .insert("layout[0][0][0]".to_string(), kc(24, "W"));
    view.diff = vec![
        layout_line("r0c1", "KC_B", "KC_NO", "B", "No key"),
        layout_line("r0c0", "KC_A", "KC_W", "A", "W"),
    ];
    let groups = change_groups(&view);
    assert_eq!(groups[0].count, "2 keys");
    assert_eq!(change_count(&change_groups(&view)), 2);
}

/// vitest: lib/changes.test.ts "layer changes > skips a key that is not on the board"
#[test]
fn skips_a_key_that_is_not_on_the_board() {
    let mut view = make_view();
    view.diff = vec![layout_line("r9c9", "KC_B", "KC_NO", "B", "No key")];
    assert!(change_groups(&view).is_empty());
}

/// vitest: lib/changes.test.ts "layer changes > words a knob change as a row"
#[test]
fn words_a_knob_change_as_a_row() {
    let mut view = make_view();
    view.keycodes
        .insert("encoder_layout[0][0][1]".to_string(), kc(0x81, "Vol−"));
    view.baseline
        .keycodes
        .insert("encoder_layout[0][0][1]".to_string(), kc(0x80, "Vol+"));
    view.diff = vec![DiffLineDto {
        layer: Some(0),
        index: Some(0),
        field: Some("cw".to_string()),
        old: "KC_VOLU".to_string(),
        new: "KC_VOLD".to_string(),
        old_description: "Vol+".to_string(),
        new_description: "Vol−".to_string(),
        ..line("encoder")
    }];
    let groups = change_groups(&view);
    let group = &groups[0];
    assert_eq!(group.count, "1 knob");
    assert_eq!(group.rows[0].text, "Knob 1 clockwise");
    assert_eq!(group.rows[0].detail, "Vol+ → Vol−");
}

/// vitest: lib/changes.test.ts "layer changes > reads index 0 as counterclockwise and index 1 as clockwise"
#[test]
fn reads_index_0_as_counterclockwise_and_index_1_as_clockwise() {
    // vial-qmk vial.c 133, 136: vial_get_encoder answers clockwise = 0 first.
    let mut view = make_view();
    view.keycodes
        .insert("encoder_layout[0][0][0]".to_string(), kc(0x81, "Vol−"));
    view.keycodes
        .insert("encoder_layout[0][0][1]".to_string(), kc(0x80, "Vol+"));
    view.diff = vec![
        DiffLineDto {
            layer: Some(0),
            index: Some(0),
            field: Some("ccw".to_string()),
            old: "KC_TRNS".to_string(),
            new: "KC_VOLD".to_string(),
            old_description: "?".to_string(),
            new_description: "?".to_string(),
            ..line("encoder")
        },
        DiffLineDto {
            layer: Some(0),
            index: Some(0),
            field: Some("cw".to_string()),
            old: "KC_TRNS".to_string(),
            new: "KC_VOLU".to_string(),
            old_description: "?".to_string(),
            new_description: "?".to_string(),
            ..line("encoder")
        },
    ];
    let groups = change_groups(&view);
    let got: Vec<String> = groups[0]
        .rows
        .iter()
        .map(|r| format!("{}: {}", r.text, r.detail))
        .collect();
    assert_eq!(
        got,
        vec![
            "Knob 1 counterclockwise: ? → Vol−".to_string(),
            "Knob 1 clockwise: ? → Vol+".to_string(),
        ]
    );
}

/// vitest: lib/changes.test.ts "feature slot changes > compares a changed combo with its baseline text"
#[test]
fn compares_a_changed_combo_with_its_baseline_text() {
    let triggers = ["KC_S", "KC_T", "KC_NO", "KC_NO"];
    let mut view = make_view();
    view.combos = vec![combo(triggers, "KC_ESCAPE", "Esc")];
    view.keycodes
        .insert("combo[0][0]".to_string(), kc(0x10, "S"));
    view.keycodes
        .insert("combo[0][1]".to_string(), kc(0x11, "T"));
    view.baseline
        .keycodes
        .insert("combo[0][0]".to_string(), kc(0x10, "S"));
    view.baseline
        .keycodes
        .insert("combo[0][1]".to_string(), kc(0x12, "H"));
    view.diff = vec![DiffLineDto {
        line: "combo 0".to_string(),
        index: Some(0),
        ..line("combo")
    }];
    view.baseline.combos = vec![combo(
        ["KC_S", "KC_H", "KC_NO", "KC_NO"],
        "KC_ESCAPE",
        "Esc",
    )];
    let groups = change_groups(&view);
    let group = &groups[0];
    assert_eq!(group.title, "Combos");
    assert_eq!(group.rows[0].text, "Combo 0");
    assert_eq!(group.rows[0].detail, "S + T → Esc · was S + H → Esc");
    assert_eq!(
        group.rows[0].jump,
        Some(ChangeJump::Slot {
            panel: Panel::Combos,
            index: 0
        })
    );
}

/// vitest: lib/changes.test.ts "feature slot changes > says New for a combo that was empty and Removed for one that is now empty"
#[test]
fn says_new_for_a_combo_that_was_empty_and_removed_for_one_that_is_now_empty() {
    let triggers = ["KC_S", "KC_T", "KC_NO", "KC_NO"];
    let empty = combo(["KC_NO", "KC_NO", "KC_NO", "KC_NO"], "KC_NO", "");

    let mut added = make_view();
    added.combos = vec![combo(triggers, "KC_ESCAPE", "Esc")];
    added.baseline.keycodes.clear();
    added
        .keycodes
        .insert("combo[0][0]".to_string(), kc(0x10, "S"));
    added
        .keycodes
        .insert("combo[0][1]".to_string(), kc(0x11, "T"));
    added.diff = vec![DiffLineDto {
        line: "combo 0".to_string(),
        index: Some(0),
        ..line("combo")
    }];
    added.baseline.combos = vec![empty.clone()];
    assert_eq!(change_groups(&added)[0].rows[0].detail, "New: S + T → Esc");

    let mut removed = make_view();
    removed
        .baseline
        .keycodes
        .insert("combo[0][0]".to_string(), kc(0x10, "S"));
    removed
        .baseline
        .keycodes
        .insert("combo[0][1]".to_string(), kc(0x11, "T"));
    removed.diff = vec![DiffLineDto {
        line: "combo 0".to_string(),
        index: Some(0),
        ..line("combo")
    }];
    removed.combos = vec![empty];
    removed.baseline.combos = vec![combo(triggers, "KC_ESCAPE", "Esc")];
    assert_eq!(
        change_groups(&removed)[0].rows[0].detail,
        "Removed: S + T → Esc"
    );
}

/// vitest: lib/changes.test.ts "feature slot changes > words override, tap dance and alt repeat fields and joins them"
#[test]
fn words_override_tap_dance_and_alt_repeat_fields_and_joins_them() {
    let mut view = make_view();
    view.diff = vec![
        DiffLineDto {
            index: Some(2),
            field: Some("term".to_string()),
            old: "200".to_string(),
            new: "180".to_string(),
            ..line("tapDance")
        },
        DiffLineDto {
            index: Some(0),
            field: Some("layers".to_string()),
            old: "65535".to_string(),
            new: "65531".to_string(),
            ..line("keyOverride")
        },
        DiffLineDto {
            index: Some(0),
            field: Some("trigger_mods".to_string()),
            old: "0".to_string(),
            new: "1".to_string(),
            ..line("keyOverride")
        },
        DiffLineDto {
            index: Some(0),
            field: Some("options".to_string()),
            old: "7".to_string(),
            new: "135".to_string(),
            ..line("keyOverride")
        },
        DiffLineDto {
            index: Some(3),
            field: Some("allowed_mods".to_string()),
            old: "0".to_string(),
            new: "4".to_string(),
            ..line("altRepeatKey")
        },
    ];
    let groups = change_groups(&view);
    let tap = find_title(&groups, "Tap dances");
    let overrides = find_title(&groups, "Key overrides");
    let alt = find_title(&groups, "Alt repeat");
    assert_eq!(tap.rows[0].detail, "Tapping term: 200 → 180 ms");
    assert_eq!(
        overrides.rows[0].detail,
        "Layers: −L2 · Trigger mods: +L Ctrl · Enabled on"
    );
    assert_eq!(alt.rows[0].detail, "Allowed mods: +L Alt");
    assert_eq!(
        alt.rows[0].jump,
        Some(ChangeJump::Slot {
            panel: Panel::AltRepeat,
            index: 3
        })
    );
}

/// vitest: lib/changes.test.ts "feature slot changes > orders slot rows by index"
#[test]
fn orders_slot_rows_by_index() {
    let mut view = make_view();
    view.diff = vec![
        DiffLineDto {
            index: Some(4),
            field: Some("term".to_string()),
            old: "1".to_string(),
            new: "2".to_string(),
            ..line("tapDance")
        },
        DiffLineDto {
            index: Some(1),
            field: Some("term".to_string()),
            old: "1".to_string(),
            new: "3".to_string(),
            ..line("tapDance")
        },
    ];
    let groups = change_groups(&view);
    let group = &groups[0];
    assert_eq!(texts(&group.rows), vec!["Tap dance 1", "Tap dance 4"]);
    assert_eq!(
        group.jump,
        Some(ChangeJump::Slot {
            panel: Panel::TapDances,
            index: 1
        })
    );
}

/// vitest: lib/changes.test.ts "names, settings and file > words added, removed and renamed names and links layer and slot names"
#[test]
fn words_added_removed_and_renamed_names_and_links_layer_and_slot_names() {
    let mut view = make_view();
    view.diff = vec![
        DiffLineDto {
            index: Some(0),
            field: Some("layer".to_string()),
            old: String::new(),
            new: "Base".to_string(),
            ..line("names")
        },
        DiffLineDto {
            index: Some(2),
            field: Some("layer".to_string()),
            old: "Numbers".to_string(),
            new: String::new(),
            ..line("names")
        },
        DiffLineDto {
            index: Some(1),
            field: Some("combo".to_string()),
            old: "A".to_string(),
            new: "B".to_string(),
            ..line("names")
        },
    ];
    let groups = change_groups(&view);
    let names = find_group(&groups, "names");
    let details: Vec<&str> = names.rows.iter().map(|r| r.detail.as_str()).collect();
    assert_eq!(
        details,
        vec!["Named “Base”", "Name removed (was “Numbers”)", "“A” → “B”"]
    );
    assert_eq!(names.rows[0].jump, Some(ChangeJump::Layer { layer: 0 }));
    assert_eq!(
        names.rows[2].jump,
        Some(ChangeJump::Slot {
            panel: Panel::Combos,
            index: 1
        })
    );
    assert_eq!(names.count, "3 names");
}

/// vitest: lib/changes.test.ts "names, settings and file > takes the names-file retry line from the pending diff once"
#[test]
fn takes_the_names_file_retry_line_from_the_pending_diff_once() {
    let retry = DiffLineDto {
        old: "unsaved".to_string(),
        new: "retry save".to_string(),
        ..line("names")
    };
    let mut view = make_view();
    view.pending_diff = vec![retry.clone()];
    let groups = change_groups(&view);
    let names = find_group(&groups, "names");
    assert_eq!(names.rows.len(), 1);
    assert_eq!(names.rows[0].text, "Names file");
    assert_eq!(names.rows[0].detail, "Not saved yet. Saving retries it.");
    assert_eq!(names.rows[0].jump, None);

    let mut with_line = make_view();
    with_line.pending_diff = vec![retry.clone()];
    with_line.diff = vec![retry];
    let groups = change_groups(&with_line);
    assert_eq!(find_group(&groups, "names").rows.len(), 1);
}

/// vitest: lib/changes.test.ts "names, settings and file > words settings, meta and presence lines"
#[test]
fn words_settings_meta_and_presence_lines() {
    let mut view = make_view();
    view.diff = vec![
        DiffLineDto {
            field: Some("debounce".to_string()),
            old: "(none)".to_string(),
            new: "5".to_string(),
            ..line("settings")
        },
        DiffLineDto {
            field: Some("layout_options".to_string()),
            old: "0".to_string(),
            new: "3".to_string(),
            ..line("meta")
        },
        DiffLineDto {
            old: "present".to_string(),
            new: "(absent)".to_string(),
            ..line("combo")
        },
    ];
    let groups = change_groups(&view);
    let file = find_group(&groups, "file");
    let settings = find_group(&groups, "settings");
    assert_eq!(settings.rows[0].text, "QMK setting debounce");
    assert_eq!(settings.rows[0].detail, "not set → 5");
    assert_eq!(settings.rows[0].jump, None);
    assert_eq!(file.title, "File");
    let got: Vec<(&str, &str)> = file
        .rows
        .iter()
        .map(|r| (r.text.as_str(), r.detail.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![("Layout options", "0 → 3"), ("Combos section", "Removed")]
    );
}

/// vitest: lib/changes.test.ts "names, settings and file > orders groups by rank with layers first, and counts every chip and row"
#[test]
fn orders_groups_by_rank_with_layers_first_and_counts_every_chip_and_row() {
    let mut view = make_view();
    view.diff = vec![
        DiffLineDto {
            field: Some("version".to_string()),
            old: "1".to_string(),
            new: "2".to_string(),
            ..line("meta")
        },
        DiffLineDto {
            index: Some(0),
            field: Some("layer".to_string()),
            old: String::new(),
            new: "Base".to_string(),
            ..line("names")
        },
        DiffLineDto {
            index: Some(0),
            field: Some("term".to_string()),
            old: "1".to_string(),
            new: "2".to_string(),
            ..line("tapDance")
        },
        DiffLineDto {
            layer: Some(0),
            index: Some(0),
            field: Some("cw".to_string()),
            old: "KC_VOLU".to_string(),
            new: "KC_VOLD".to_string(),
            old_description: "Vol+".to_string(),
            new_description: "Vol−".to_string(),
            ..line("encoder")
        },
        layout_line("r0c1", "KC_B", "KC_NO", "B", "No key"),
    ];
    let groups = change_groups(&view);
    let titles: Vec<&str> = groups.iter().map(|g| g.title.as_str()).collect();
    assert_eq!(
        titles,
        vec!["Layer 0 · Base", "Tap dances", "Names", "File"]
    );
    assert_eq!(change_count(&groups), 5);
    let mut empty = make_view();
    empty.diff = Vec::new();
    assert!(change_groups(&empty).is_empty());
}

/// vitest: lib/changes.test.ts "intent rows > words a cleared layer as one row with its key count"
#[test]
fn words_a_cleared_layer_as_one_row_with_its_key_count() {
    let view = with_story(
        make_view(),
        vec![IntentDto::LayerFilled {
            layer: 0,
            value: "KC_NO".to_string(),
            keys: 41,
        }],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let ids: Vec<&str> = groups.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(ids, vec!["layer-0"]);
    let row = &groups[0].rows[0];
    assert_eq!(row.text, "Cleared all keys");
    assert_eq!(row.detail, "41 keys");
    assert_eq!(row.jump, Some(ChangeJump::Layer { layer: 0 }));
    assert_eq!(groups[0].count, "1 change");
    assert_eq!(change_count(&groups), 1);
}

/// vitest: lib/changes.test.ts "intent rows > words a transparent fill as one row"
#[test]
fn words_a_transparent_fill_as_one_row() {
    let view = with_story(
        make_view(),
        vec![IntentDto::LayerFilled {
            layer: 1,
            value: "KC_TRNS".to_string(),
            keys: 26,
        }],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let group = &groups[0];
    assert_eq!(group.id, "layer-1");
    assert_eq!(group.rows[0].text, "Made all keys transparent");
    assert_eq!(group.rows[0].detail, "26 keys");
}

/// vitest: lib/changes.test.ts "intent rows > words a copied layer with its source name and files it under the target layer"
#[test]
fn words_a_copied_layer_with_its_source_name_and_files_it_under_the_target_layer() {
    let mut view = make_view();
    view.names.layers.insert(1, "Symbols".to_string());
    let view = with_story(
        view,
        vec![IntentDto::LayerCopied {
            from: 1,
            to: 3,
            keys: 26,
        }],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let group = &groups[0];
    assert_eq!(group.id, "layer-3");
    let row = &group.rows[0];
    assert_eq!(row.text, "Copied from layer 1 · Symbols");
    assert_eq!(row.detail, "26 keys");
    assert_eq!(row.jump, Some(ChangeJump::Layer { layer: 3 }));
}

/// A view where r0c0 holds `left` and r0c1 holds `right` on layer 0.
fn swapped_layer_0(view: &mut ViewModel, left: &KeycodeView, right: &KeycodeView) {
    view.layers = vec![vec![
        cell("r0c0", "layout[0][0][0]", left),
        cell("r0c1", "layout[0][0][1]", right),
    ]];
    view.keycodes
        .insert("layout[0][0][0]".to_string(), left.clone());
    view.keycodes
        .insert("layout[0][0][1]".to_string(), right.clone());
}

/// vitest: lib/changes.test.ts "intent rows > shows a swap as one chip with the current labels and selects both keys"
#[test]
fn shows_a_swap_as_one_chip_with_the_current_labels_and_selects_both_keys() {
    // After the swap r0c0 holds W and r0c1 holds L.
    let mut view = make_view();
    swapped_layer_0(&mut view, &kc(24, "W"), &kc(4, "A"));
    let view = with_story(
        view,
        vec![IntentDto::KeysSwapped {
            a: at(0, "r0c0"),
            b: at(0, "r0c1"),
        }],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let group = &groups[0];
    let chip = &group.chips[0];
    assert_eq!(chip.text, "W ⇄ A");
    assert_eq!(
        chip.jump,
        Some(ChangeJump::Keys {
            layer: 0,
            key_ids: vec!["r0c0".to_string(), "r0c1".to_string()]
        })
    );
    assert_eq!(group.count, "1 change");
    assert_eq!(change_count(&change_groups(&view)), 1);
}

/// vitest: lib/changes.test.ts "intent rows > names the other layer on a swap across layers and selects only the first key"
#[test]
fn names_the_other_layer_on_a_swap_across_layers_and_selects_only_the_first_key() {
    let mut view = make_view();
    view.layers = vec![
        vec![
            cell("r0c0", "layout[0][0][0]", &kc(24, "W")),
            cell("r0c1", "layout[0][0][1]", &no_key()),
        ],
        Vec::new(),
        vec![
            cell("r0c0", "layout[2][0][0]", &no_key()),
            cell("r0c1", "layout[2][0][1]", &kc(4, "A")),
        ],
    ];
    let view = with_story(
        view,
        vec![IntentDto::KeysSwapped {
            a: at(0, "r0c0"),
            b: at(2, "r0c1"),
        }],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let chip = &groups[0].chips[0];
    assert_eq!(chip.text, "W ⇄ A (layer 2)");
    assert_eq!(
        chip.jump,
        Some(ChangeJump::Keys {
            layer: 0,
            key_ids: vec!["r0c0".to_string()]
        })
    );
}

/// vitest: lib/changes.test.ts "intent rows > words a moved key, names the emptied key and the key it replaced"
#[test]
fn words_a_moved_key_names_the_emptied_key_and_the_key_it_replaced() {
    let mut view = make_view();
    view.layers = vec![vec![
        cell("r0c0", "layout[0][0][0]", &kc(24, "W")),
        cell("r0c1", "layout[0][0][1]", &no_key()),
    ]];
    view.keycodes
        .insert("layout[0][0][0]".to_string(), kc(24, "W"));
    let view = with_story(
        view,
        vec![IntentDto::KeyMoved {
            from: at(0, "r0c1"),
            to: at(0, "r0c0"),
        }],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let chip = &groups[0].chips[0];
    assert_eq!(chip.text, "Moved W");
    assert_eq!(
        chip.title,
        "Moved W from r0c1 to r0c0. r0c1 is now empty. It replaced A."
    );
    assert_eq!(
        chip.jump,
        Some(ChangeJump::Keys {
            layer: 0,
            key_ids: vec!["r0c0".to_string()]
        })
    );
}

/// vitest: lib/changes.test.ts "intent rows > does not mention a replacement when the target was empty"
#[test]
fn does_not_mention_a_replacement_when_the_target_was_empty() {
    let mut view = make_view();
    view.layers = vec![vec![
        cell("r0c0", "layout[0][0][0]", &kc(24, "W")),
        cell("r0c1", "layout[0][0][1]", &no_key()),
    ]];
    view.baseline.keycodes = BTreeMap::from([("layout[0][0][1]".to_string(), kc(5, "B"))]);
    let view = with_story(
        view,
        vec![IntentDto::KeyMoved {
            from: at(0, "r0c1"),
            to: at(0, "r0c0"),
        }],
        Vec::new(),
    );
    let groups = change_groups(&view);
    assert_eq!(
        groups[0].chips[0].title,
        "Moved W from r0c1 to r0c0. r0c1 is now empty."
    );
}

/// vitest: lib/changes.test.ts "intent rows > words a cleared group of keys as a row that selects them all"
#[test]
fn words_a_cleared_group_of_keys_as_a_row_that_selects_them_all() {
    let view = with_story(
        make_view(),
        vec![IntentDto::KeysFilled {
            layer: 0,
            value: "KC_NO".to_string(),
            keys: vec!["r0c0".to_string(), "r0c1".to_string()],
        }],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let row = &groups[0].rows[0];
    assert_eq!(row.text, "Cleared 2 keys");
    assert_eq!(
        row.jump,
        Some(ChangeJump::Keys {
            layer: 0,
            key_ids: vec!["r0c0".to_string(), "r0c1".to_string()]
        })
    );
}

/// vitest: lib/changes.test.ts "intent rows > words swapped and copied slots with the slot word and the first slot as jump"
#[test]
fn words_swapped_and_copied_slots_with_the_slot_word_and_the_first_slot_as_jump() {
    let view = with_story(
        make_view(),
        vec![
            IntentDto::SlotsSwapped {
                feature: "combo".to_string(),
                a: 1,
                b: 4,
                renumbered: false,
            },
            IntentDto::SlotCopied {
                feature: "altRepeat".to_string(),
                from: 0,
                to: 2,
            },
        ],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let ids: Vec<&str> = groups.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(ids, vec!["slot-combo", "slot-altRepeatKey"]);
    assert_eq!(groups[0].rows[0].text, "Swapped combo 1 and combo 4");
    assert_eq!(
        groups[0].rows[0].jump,
        Some(ChangeJump::Slot {
            panel: Panel::Combos,
            index: 1
        })
    );
    assert_eq!(
        groups[1].rows[0].text,
        "Copied alt repeat 0 to alt repeat 2"
    );
    assert_eq!(
        groups[1].rows[0].jump,
        Some(ChangeJump::Slot {
            panel: Panel::AltRepeat,
            index: 2
        })
    );
    assert_eq!(change_count(&groups), 2);
}

/// vitest: lib/changes.test.ts "intent rows > puts intent rows in front of the diff rows of their group and counts them together"
#[test]
fn puts_intent_rows_in_front_of_the_diff_rows_of_their_group_and_counts_them_together() {
    let mut view = make_view();
    swapped_layer_0(&mut view, &kc(24, "W"), &kc(4, "A"));
    let view = with_story(
        view,
        vec![IntentDto::KeysSwapped {
            a: at(0, "r0c0"),
            b: at(0, "r0c1"),
        }],
        vec![DiffLineDto {
            layer: Some(0),
            index: Some(0),
            field: Some("cw".to_string()),
            old: "KC_VOLU".to_string(),
            new: "KC_VOLD".to_string(),
            old_description: "Vol+".to_string(),
            new_description: "Vol−".to_string(),
            ..line("encoder")
        }],
    );
    let groups = change_groups(&view);
    let group = &groups[0];
    assert_eq!(texts(&group.chips), vec!["W ⇄ A"]);
    assert_eq!(texts(&group.rows), vec!["Knob 1 clockwise"]);
    assert_eq!(group.count, "2 changes");
    assert_eq!(change_count(&change_groups(&view)), 2);
}

/// vitest: lib/changes.test.ts "intent rows > keeps the key and knob counts for a layer with no intent"
#[test]
fn keeps_the_key_and_knob_counts_for_a_layer_with_no_intent() {
    let mut view = make_view();
    view.diff = vec![
        layout_line("r0c1", "KC_B", "KC_NO", "B", "No key"),
        DiffLineDto {
            layer: Some(0),
            index: Some(0),
            field: Some("cw".to_string()),
            old: "KC_VOLU".to_string(),
            new: "KC_VOLD".to_string(),
            old_description: "Vol+".to_string(),
            new_description: "Vol−".to_string(),
            ..line("encoder")
        },
    ];
    let groups = change_groups(&view);
    assert_eq!(groups[0].count, "1 key · 1 knob");
}

/// vitest: lib/changes.test.ts "intent rows > reads the story's rest and reference by default, and the view's diff without a story"
#[test]
fn reads_the_storys_rest_and_reference_by_default_and_the_views_diff_without_a_story() {
    let mut base = make_view();
    base.diff = vec![layout_line("r0c1", "KC_B", "KC_NO", "B", "No key")];
    let story = with_story(
        base,
        Vec::new(),
        vec![DiffLineDto {
            field: Some("version".to_string()),
            old: "1".to_string(),
            new: "2".to_string(),
            ..line("meta")
        }],
    );
    let mut without_story = story.clone();
    without_story.story = None;
    assert_eq!(change_groups(&without_story).len(), 1);
    let groups = change_groups(&story);
    let titles: Vec<&str> = groups.iter().map(|g| g.title.as_str()).collect();
    assert_eq!(titles, vec!["File"]);
}

/// Layer-order intent.
fn reorder(order: Vec<usize>, renumbered: bool) -> IntentDto {
    IntentDto::LayersReordered { order, renumbered }
}

/// A view whose saved (baseline) layer names are `layers`.
fn saved_names(layers: &[(usize, &str)]) -> BaselineDto {
    let mut baseline = make_view().baseline;
    baseline.names = Names {
        layers: layers.iter().map(|(n, s)| (*n, (*s).to_string())).collect(),
        ..Names::default()
    };
    baseline
}

/// vitest: lib/changes.test.ts "layer order > words a swap of two layers as one row in a group ahead of the layers"
#[test]
fn words_a_swap_of_two_layers_as_one_row_in_a_group_ahead_of_the_layers() {
    let mut view = make_view();
    view.baseline = saved_names(&[(7, "Symbols"), (8, "Navigation")]);
    swapped_layer_0(&mut view, &kc(24, "W"), &kc(4, "A"));
    let view = with_story(
        view,
        vec![
            reorder(vec![0, 1, 2, 3, 4, 5, 6, 8, 7, 9], true),
            IntentDto::KeysSwapped {
                a: at(0, "r0c0"),
                b: at(0, "r0c1"),
            },
        ],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let ids: Vec<&str> = groups.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(ids, vec!["layer-order", "layer-0"]);
    let order = &groups[0];
    assert_eq!(order.title, "Layer order");
    assert_eq!(order.count, "1 change");
    assert_eq!(order.jump, Some(ChangeJump::Layer { layer: 7 }));
    let row = &order.rows[0];
    assert_eq!(row.text, "Swapped Symbols (7) and Navigation (8)");
    assert_eq!(row.detail, "Layer keys renumbered");
    assert_eq!(
        row.title,
        "Swapped Symbols (7) and Navigation (8). Layer 7 is now layer 8. Layer 8 is now layer 7."
    );
    assert_eq!(change_count(&groups), 2);
}

/// vitest: lib/changes.test.ts "layer order > words a single move as the layer moved and its new position"
#[test]
fn words_a_single_move_as_the_layer_moved_and_its_new_position() {
    let mut view = make_view();
    view.baseline = saved_names(&[(9, "Functions")]);
    let view = with_story(
        view,
        vec![reorder(vec![0, 9, 1, 2, 3, 4, 5, 6, 7, 8], true)],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let row = &groups[0].rows[0];
    assert_eq!(row.text, "Moved Functions (9) to position 1");
    assert_eq!(row.jump, Some(ChangeJump::Layer { layer: 1 }));
    assert!(row.title.contains("Layer 9 is now layer 1."));
    assert!(row.title.contains("Layer 1 is now layer 2."));
}

/// vitest: lib/changes.test.ts "layer order > counts the layers that moved for a general order and names unnamed layers by number"
#[test]
fn counts_the_layers_that_moved_for_a_general_order_and_names_unnamed_layers_by_number() {
    let view = with_story(
        make_view(),
        vec![reorder(vec![0, 6, 2, 3, 4, 5, 1, 8, 7, 9], false)],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let row = &groups[0].rows[0];
    assert_eq!(row.text, "Reordered 4 layers");
    assert_eq!(row.detail, "");
    assert_eq!(row.jump, Some(ChangeJump::Layer { layer: 1 }));

    let swapped = with_story(
        make_view(),
        vec![reorder(vec![0, 1, 2, 3, 4, 5, 6, 8, 7, 9], true)],
        Vec::new(),
    );
    assert_eq!(
        change_groups(&swapped)[0].rows[0].text,
        "Swapped layer 7 and layer 8"
    );
}

/// vitest: lib/changes.test.ts "helpers > shortens labels to one line"
#[test]
fn shortens_labels_to_one_line() {
    assert_eq!(short_label::<KeycodeView>(None), "");
    assert_eq!(short_label(Some(&no_key())), "No key");
    assert_eq!(short_label(Some(&kc(1, ""))), "Transparent");
    assert_eq!(short_label(Some(&kc(5, "Esc\nL8"))), "Esc L8");
    assert_eq!(short_label(Some(&kc(5, "S\n⌘"))), "S ⌘");
}

/// vitest: lib/changes.test.ts "helpers > marks changed combo and macro slots, including their names"
#[test]
fn marks_changed_combo_and_macro_slots_including_their_names() {
    let mut view = make_view();
    view.diff = vec![
        DiffLineDto {
            index: Some(0),
            line: "combo 0".to_string(),
            ..line("combo")
        },
        DiffLineDto {
            index: Some(3),
            field: Some("macro".to_string()),
            old: String::new(),
            new: "Wake".to_string(),
            ..line("names")
        },
        DiffLineDto {
            layer: Some(0),
            key_id: Some("r0c0".to_string()),
            ..line("layout")
        },
    ];
    let sets = changed_slots(Some(&view));
    assert_eq!(
        sets[&SlotSection::Combo]
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        vec![0]
    );
    assert_eq!(
        sets[&SlotSection::Macro]
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        vec![3]
    );
    assert!(sets[&SlotSection::TapDance].is_empty());
}

/// vitest: lib/changes.test.ts "helpers > explains a failed comparison in plain words"
#[test]
fn explains_a_failed_comparison_in_plain_words() {
    let file = "corne.vil";
    assert_eq!(
        compare_error_text(
            "cannot read the git HEAD version: git failed: fatal: not a git repository",
            file
        ),
        "Can't compare with the last commit: corne.vil is not in a Git repository."
    );
    assert_eq!(
        compare_error_text("fatal: invalid object name 'HEAD'.", file),
        "Can't compare with the last commit: corne.vil has no commit yet."
    );
    assert_eq!(
        compare_error_text("exists on disk, but not in 'HEAD'", file),
        "Can't compare with the last commit: corne.vil has no commit yet."
    );
    assert_eq!(
        compare_error_text("git is not installed", file),
        "Can't compare with the last commit: Git is not installed."
    );
    assert_eq!(
        compare_error_text("permission denied", file),
        "Can't compare with the last commit: permission denied"
    );
}

/// vitest: lib/changes.test.ts "slot moves, renumbering, and new or removed slots > words a move to an empty slot and says that references were renumbered"
#[test]
fn words_a_move_to_an_empty_slot_and_says_that_references_were_renumbered() {
    let mut view = make_view();
    view.macros = vec![macro_slot(2, false), macro_slot(5, true)];
    let view = with_story(
        view,
        vec![IntentDto::SlotsSwapped {
            feature: "macro".to_string(),
            a: 2,
            b: 5,
            renumbered: true,
        }],
        Vec::new(),
    );
    let groups = change_groups(&view);
    let row = &groups[0].rows[0];
    assert_eq!(row.text, "Moved macro 2 to macro 5");
    assert_eq!(row.detail, "References renumbered");
    assert_eq!(
        row.jump,
        Some(ChangeJump::Slot {
            panel: Panel::Macros,
            index: 5
        })
    );
    assert_eq!(change_count(&groups), 1);
}

/// vitest: lib/changes.test.ts "slot moves, renumbering, and new or removed slots > keeps a swap of two set slots as a swap with no detail"
#[test]
fn keeps_a_swap_of_two_set_slots_as_a_swap_with_no_detail() {
    let mut view = make_view();
    view.macros = vec![macro_slot(2, true), macro_slot(5, true)];
    let view = with_story(
        view,
        vec![IntentDto::SlotsSwapped {
            feature: "macro".to_string(),
            a: 2,
            b: 5,
            renumbered: false,
        }],
        Vec::new(),
    );
    let groups = change_groups(&view);
    assert_eq!(groups[0].rows[0].text, "Swapped macro 2 and macro 5");
    assert_eq!(groups[0].rows[0].detail, "");
}

/// vitest: lib/changes.test.ts "slot moves, renumbering, and new or removed slots > names a cleared tap dance as removed, with what it held"
#[test]
fn names_a_cleared_tap_dance_as_removed_with_what_it_held() {
    let mut view = make_view();
    view.tap_dances = vec![TapDanceDto {
        index: 1,
        on_tap: "KC_NO".to_string(),
        on_hold: "KC_NO".to_string(),
        on_double_tap: "KC_NO".to_string(),
        on_tap_hold: "KC_NO".to_string(),
        tapping_term: 200,
    }];
    view.baseline
        .keycodes
        .insert("tap_dance[1][0]".to_string(), kc(4, "A"));
    view.baseline.tap_dances = vec![TapDanceDto {
        index: 1,
        on_tap: "KC_A".to_string(),
        on_hold: "KC_NO".to_string(),
        on_double_tap: "KC_NO".to_string(),
        on_tap_hold: "KC_NO".to_string(),
        tapping_term: 200,
    }];
    let view = with_story(
        view,
        Vec::new(),
        vec![DiffLineDto {
            index: Some(1),
            field: Some("onTap".to_string()),
            old: "KC_A".to_string(),
            new: "KC_NO".to_string(),
            old_description: "A".to_string(),
            new_description: String::new(),
            ..line("tapDance")
        }],
    );
    let groups = change_groups(&view);
    let row = groups
        .iter()
        .flat_map(|g| g.rows.iter())
        .find(|r| r.id == "slot-tapDance-1")
        .unwrap();
    assert_eq!(row.detail, "Removed: Tap A");
}

/// vitest: lib/changes.test.ts "slot moves, renumbering, and new or removed slots > names a new key override as new, with its keys"
#[test]
fn names_a_new_key_override_as_new_with_its_keys() {
    let mut view = make_view();
    view.key_overrides = vec![KeyOverrideDto {
        index: 0,
        trigger: "KC_A".to_string(),
        replacement: "KC_B".to_string(),
        layers: 65535,
        trigger_mods: 0,
        negative_mod_mask: 0,
        suppressed_mods: 0,
        options: 135,
    }];
    view.keycodes
        .insert("key_override[0].trigger".to_string(), kc(4, "A"));
    view.keycodes
        .insert("key_override[0].replacement".to_string(), kc(5, "B"));
    view.baseline.key_overrides = Vec::new();
    let view = with_story(
        view,
        Vec::new(),
        vec![DiffLineDto {
            index: Some(0),
            field: Some("trigger".to_string()),
            old: "KC_NO".to_string(),
            new: "KC_A".to_string(),
            old_description: String::new(),
            new_description: "A".to_string(),
            ..line("keyOverride")
        }],
    );
    let groups = change_groups(&view);
    let row = groups
        .iter()
        .flat_map(|g| g.rows.iter())
        .find(|r| r.id == "slot-keyOverride-0")
        .unwrap();
    assert_eq!(row.detail, "New: A → B");
}
