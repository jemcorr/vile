//! Ports of `lib/slots.test.ts` and `lib/combos.test.ts`.

use std::collections::BTreeMap;

use vile_app_core::modes::{ChangeJump, Panel};
use vile_app_core::slots::{
    SlotKind, SlotRef, alt_repeat_set, alt_repeat_text, baseline_labels, combo_overlays, combo_set,
    combo_text, current_labels, enabled_of, first_use_jump, fit_caption, flat, key_override_text,
    macro_parts, macro_set, macro_text, slot_detail, slot_of_code, tap_dance_text, uses_of,
    uses_phrase,
};
use vile_core::KeyParts;
use vile_core::metadata::Names;
use vile_session::dto::{
    AltRepeatDto, BaselineDto, BoardKeyDto, ComboDto, KeyCellDto, KeyOverrideDto, KeycodeView,
    MacroActionDto, MacroDto, PlaceDto, SlotUseDto, TapDanceDto, ViewModel,
};

const LABELS: &[(&str, &str)] = &[
    ("combo[0][0]", "A"),
    ("combo[0][1]", "S"),
    ("macro[3][0][1]", "Shift"),
    ("macro[3][1][1]", "A"),
    ("tap_dance[2][0]", "A"),
    ("tap_dance[2][2]", "B"),
    ("key_override[1].trigger", "."),
    ("key_override[1].replacement", "Del"),
    ("alt_repeat_key[4].keycode", ","),
    ("alt_repeat_key[4].alt_keycode", "."),
];

fn label(path: &str) -> Option<String> {
    LABELS
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, l)| (*l).to_string())
}

fn keycode_view(text: &str) -> KeycodeView {
    KeycodeView {
        code: 0,
        wire: String::new(),
        label: text.to_string(),
        description: String::new(),
        tooltip: String::new(),
        category: String::new(),
        parts: KeyParts::Raw { code: 0 },
    }
}

fn empty_view() -> ViewModel {
    ViewModel {
        revision: 0,
        names: Names::default(),
        keycodes: BTreeMap::new(),
        pending_diff: Vec::new(),
        macro_bytes: 0,
        macro_capacity: None,
        geometry_source: String::new(),
        path: None,
        uid: String::new(),
        dirty: false,
        can_undo: false,
        can_redo: false,
        layer_count: 0,
        board: None,
        layers: Vec::new(),
        diff: Vec::new(),
        diff_base: String::new(),
        baseline: BaselineDto {
            keycodes: BTreeMap::new(),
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

fn combo(index: usize, keys: [&str; 4], output: &str, output_label: &str) -> ComboDto {
    ComboDto {
        index,
        keys: keys.iter().map(|k| (*k).to_string()).collect(),
        output: output.to_string(),
        output_label: output_label.to_string(),
    }
}

fn action(kind: &str, keys: &[&str], text: &str, delay: u32) -> MacroActionDto {
    MacroActionDto {
        kind: kind.to_string(),
        keys: keys.iter().map(|k| (*k).to_string()).collect(),
        text: text.to_string(),
        delay,
    }
}

fn tap_dance(
    index: usize,
    on_tap: &str,
    on_hold: &str,
    on_double_tap: &str,
    on_tap_hold: &str,
) -> TapDanceDto {
    TapDanceDto {
        index,
        on_tap: on_tap.to_string(),
        on_hold: on_hold.to_string(),
        on_double_tap: on_double_tap.to_string(),
        on_tap_hold: on_tap_hold.to_string(),
        tapping_term: 200,
    }
}

fn key_override(
    index: usize,
    trigger: &str,
    replacement: &str,
    trigger_mods: u8,
    options: u8,
) -> KeyOverrideDto {
    KeyOverrideDto {
        index,
        trigger: trigger.to_string(),
        replacement: replacement.to_string(),
        layers: 65535,
        trigger_mods,
        negative_mod_mask: 0,
        suppressed_mods: 0,
        options,
    }
}

fn alt_repeat(
    index: usize,
    keycode: &str,
    alt_keycode: &str,
    allowed_mods: u8,
    options: u8,
) -> AltRepeatDto {
    AltRepeatDto {
        index,
        keycode: keycode.to_string(),
        alt_keycode: alt_keycode.to_string(),
        allowed_mods,
        options,
    }
}

fn key_use(feature: &str, index: usize, layer: usize, key_id: &str) -> SlotUseDto {
    SlotUseDto {
        feature: feature.to_string(),
        index,
        path: String::new(),
        place: PlaceDto::Key {
            layer,
            key_id: key_id.to_string(),
        },
    }
}

fn slot_place_use(
    feature: &str,
    index: usize,
    place_feature: &str,
    place_index: usize,
) -> SlotUseDto {
    SlotUseDto {
        feature: feature.to_string(),
        index,
        path: String::new(),
        place: PlaceDto::Slot {
            feature: place_feature.to_string(),
            index: place_index,
            field: "output".to_string(),
        },
    }
}

fn macro_dto(index: usize, actions: Vec<MacroActionDto>) -> MacroDto {
    MacroDto { index, actions }
}

fn named_macro_actions() -> Vec<MacroActionDto> {
    vec![
        action("down", &["KC_LSFT"], "", 0),
        action("tap", &["KC_A", "KC_NO"], "", 0),
        action("text", &[], "hi", 0),
        action("delay", &[], "", 50),
        action("up", &["KC_LSFT"], "", 0),
    ]
}

/// A view with labelled keycodes and the macro and tap dance slots of the TS fixture.
fn slot_view(names_macros: &[(usize, &str)], with_names: bool) -> ViewModel {
    let mut view = empty_view();
    for (path, text) in LABELS {
        view.keycodes
            .insert((*path).to_string(), keycode_view(text));
    }
    view.macros = vec![
        macro_dto(0, Vec::new()),
        macro_dto(3, named_macro_actions()),
    ];
    view.tap_dances = vec![tap_dance(2, "KC_A", "KC_NO", "KC_B", "KC_NO")];
    if with_names {
        view.names.macros = names_macros
            .iter()
            .map(|(i, n)| (*i, (*n).to_string()))
            .collect();
    }
    view
}

fn key_cell(id: &str, wire: &str) -> KeyCellDto {
    KeyCellDto {
        id: id.to_string(),
        wire: wire.to_string(),
        label: wire.to_string(),
        kind: "basic".to_string(),
        changed: false,
        path: id.to_string(),
        code: 0,
        description: wire.to_string(),
        tooltip: wire.to_string(),
        previous: wire.to_string(),
    }
}

fn board_key(id: &str, x: f64, y: f64, w: f64, h: f64) -> BoardKeyDto {
    BoardKeyDto {
        id: id.to_string(),
        row: 0,
        col: 0,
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

/// vitest: lib/slots.test.ts "combos > joins trigger labels and the output label"
#[test]
fn combos_joins_trigger_labels_and_the_output_label() {
    let c = combo(0, ["KC_A", "KC_S", "KC_NO", "KC_NO"], "KC_ESCAPE", "Esc");
    assert!(combo_set(&c));
    assert_eq!(combo_text(&c, &label, None), "A + S → Esc");
}

/// vitest: lib/slots.test.ts "combos > falls back to wire names when a label is missing"
#[test]
fn combos_falls_back_to_wire_names_when_a_label_is_missing() {
    let c = combo(7, ["KC_X", "KC_NO", "KC_NO", "KC_NO"], "KC_ESCAPE", "");
    assert_eq!(combo_text(&c, &label, None), "KC_X → KC_ESCAPE");
}

/// vitest: lib/slots.test.ts "combos > uses placeholders for a missing trigger or output"
#[test]
fn combos_uses_placeholders_for_a_missing_trigger_or_output() {
    let output_only = combo(0, ["KC_NO", "KC_NO", "KC_NO", "KC_NO"], "KC_ESCAPE", "Esc");
    assert_eq!(combo_text(&output_only, &label, None), "… → Esc");
    let triggers_only = combo(0, ["KC_A", "KC_S", "KC_NO", "KC_NO"], "KC_NO", "");
    assert_eq!(combo_text(&triggers_only, &label, None), "A + S → …");
}

/// vitest: lib/slots.test.ts "combos > shows the name when set and nothing for an empty slot"
#[test]
fn combos_shows_the_name_when_set_and_nothing_for_an_empty_slot() {
    let c = combo(0, ["KC_A", "KC_S", "KC_NO", "KC_NO"], "KC_ESCAPE", "Esc");
    assert_eq!(combo_text(&c, &label, Some("Undo")), "Undo");
    let empty = combo(5, ["KC_NO", "KC_NO", "KC_NO", "KC_NO"], "KC_NO", "");
    assert!(!combo_set(&empty));
    assert_eq!(combo_text(&empty, &label, Some("Unused")), "");
}

/// vitest: lib/slots.test.ts "macros > prefixes down and up actions and keeps text and delays"
#[test]
fn macros_prefixes_down_and_up_actions_and_keeps_text_and_delays() {
    let mac = macro_dto(3, named_macro_actions());
    assert!(macro_set(&mac));
    let first_three = macro_dto(3, named_macro_actions()[..3].to_vec());
    assert_eq!(
        macro_parts(&first_three, &label, 4),
        vec!["↓Shift", "A", "\"hi\""]
    );
    let delay_only = macro_dto(3, named_macro_actions()[3..4].to_vec());
    assert_eq!(macro_parts(&delay_only, &label, 4), vec!["50 ms"]);
}

/// vitest: lib/slots.test.ts "macros > reads the first four actions only"
#[test]
fn macros_reads_the_first_four_actions_only() {
    let mac = macro_dto(3, named_macro_actions());
    assert_eq!(
        macro_parts(&mac, &label, 4),
        vec!["↓Shift", "A", "\"hi\"", "50 ms"]
    );
    assert_eq!(macro_text(&mac, &label, None), "↓Shift A \"hi\" 50 ms");
}

/// vitest: lib/slots.test.ts "macros > reads every action when the limit allows"
#[test]
fn macros_reads_every_action_when_the_limit_allows() {
    let mac = macro_dto(3, named_macro_actions());
    assert_eq!(
        macro_parts(&mac, &label, 5),
        vec!["↓Shift", "A", "\"hi\"", "50 ms", "↑KC_LSFT"]
    );
}

/// vitest: lib/slots.test.ts "macros > prefers the macro name and hides an empty macro"
#[test]
fn macros_prefers_the_macro_name_and_hides_an_empty_macro() {
    let mac = macro_dto(3, named_macro_actions());
    assert_eq!(macro_text(&mac, &label, Some("Wake")), "Wake");
    let empty = macro_dto(1, Vec::new());
    assert!(!macro_set(&empty));
    assert_eq!(macro_text(&empty, &label, Some("Wake")), "");
}

/// vitest: lib/slots.test.ts "tap dances > names the set actions and joins them with a middle dot"
#[test]
fn tap_dances_names_the_set_actions_and_joins_them_with_a_middle_dot() {
    let td = tap_dance(2, "KC_A", "KC_NO", "KC_B", "KC_NO");
    assert_eq!(tap_dance_text(&td, &label, false), "Tap A · Double tap B");
}

/// vitest: lib/slots.test.ts "tap dances > drops the action names in the bare form"
#[test]
fn tap_dances_drops_the_action_names_in_the_bare_form() {
    let td = tap_dance(2, "KC_A", "KC_NO", "KC_B", "KC_NO");
    assert_eq!(tap_dance_text(&td, &label, true), "A · B");
}

/// vitest: lib/slots.test.ts "key overrides > shows trigger mods, trigger and replacement"
#[test]
fn key_overrides_shows_trigger_mods_trigger_and_replacement() {
    let base = key_override(1, "KC_DOT", "KC_DEL", 1, 7);
    assert_eq!(key_override_text(&base, &label), "LCTL+. → Del");
}

/// vitest: lib/slots.test.ts "key overrides > uses placeholders and hides an override with no keys"
#[test]
fn key_overrides_uses_placeholders_and_hides_an_override_with_no_keys() {
    let no_trigger = key_override(1, "KC_NO", "KC_DEL", 0, 7);
    assert_eq!(key_override_text(&no_trigger, &label), "… → Del");
    let nothing = key_override(1, "KC_NO", "KC_NO", 1, 7);
    assert_eq!(key_override_text(&nothing, &label), "");
}

/// vitest: lib/slots.test.ts "alt repeat keys > shows key and alternate"
#[test]
fn alt_repeat_keys_shows_key_and_alternate() {
    let entry = alt_repeat(4, "KC_COMMA", "KC_DOT", 0, 0);
    assert!(alt_repeat_set(&entry));
    assert_eq!(alt_repeat_text(&entry, &label), ", → .");
}

/// vitest: lib/slots.test.ts "alt repeat keys > counts a mask as set and hides an empty entry"
#[test]
fn alt_repeat_keys_counts_a_mask_as_set_and_hides_an_empty_entry() {
    let entry = alt_repeat(4, "KC_COMMA", "KC_DOT", 0, 0);
    let no_alt = AltRepeatDto {
        alt_keycode: "KC_NO".to_string(),
        ..entry
    };
    assert_eq!(alt_repeat_text(&no_alt, &label), ", → …");
    assert!(alt_repeat_set(&alt_repeat(0, "KC_NO", "KC_NO", 0, 1)));
    assert_eq!(
        alt_repeat_text(&alt_repeat(0, "KC_NO", "KC_NO", 0, 0), &label),
        ""
    );
}

/// vitest: lib/slots.test.ts "label sources > reads current labels and prefers the baseline label at the comparison point"
#[test]
fn label_sources_reads_current_labels_and_prefers_the_baseline_label_at_the_comparison_point() {
    let mut view = empty_view();
    view.keycodes
        .insert("layout[0][0][1]".to_string(), keycode_view("W"));
    view.baseline
        .keycodes
        .insert("layout[0][0][1]".to_string(), keycode_view("B"));
    assert_eq!(
        current_labels(Some(&view))("layout[0][0][1]"),
        Some("W".to_string())
    );
    assert_eq!(
        baseline_labels(Some(&view))("layout[0][0][1]"),
        Some("B".to_string())
    );
    assert_eq!(baseline_labels(None)("layout[0][0][1]"), None);
}

/// vitest: lib/slots.test.ts "label sources > flattens keycap line breaks"
#[test]
fn label_sources_flattens_keycap_line_breaks() {
    assert_eq!(flat("Esc\nL8"), "Esc L8");
}

/// vitest: lib/slots.test.ts "slot uses, jumps and switches > counts uses for one slot and phrases them"
#[test]
fn slot_uses_counts_uses_for_one_slot_and_phrases_them() {
    let mut view = empty_view();
    view.slot_uses = vec![
        key_use("macro", 2, 7, "r4c0"),
        key_use("macro", 3, 7, "r5c0"),
    ];
    let uses = uses_of(Some(&view), SlotKind::Macro, 2);
    assert_eq!(uses.len(), 1);
    assert_eq!(uses_phrase(&uses), "1 key");

    let a = key_use("macro", 2, 7, "r4c0");
    let b = key_use("macro", 2, 7, "r5c0");
    assert_eq!(uses_phrase(&[&a, &b]), "2 keys");

    let slot = slot_place_use("combo", 0, "combo", 5);
    assert_eq!(uses_phrase(&[&slot, &slot, &slot]), "3 places");
}

/// vitest: lib/slots.test.ts "slot uses, jumps and switches > jumps to the keys on the first use's layer, or to the slot that holds the reference"
#[test]
fn slot_uses_jumps_to_the_keys_on_the_first_uses_layer_or_to_the_slot_that_holds_the_reference() {
    let a = key_use("macro", 2, 7, "r4c0");
    let b = key_use("macro", 2, 7, "r5c0");
    let c = key_use("macro", 2, 0, "r6c1");
    assert_eq!(
        first_use_jump(&[&a, &b, &c]),
        Some(ChangeJump::Keys {
            layer: 7,
            key_ids: vec!["r4c0".to_string(), "r5c0".to_string()],
        })
    );
    let slot = slot_place_use("tapDance", 0, "combo", 5);
    assert_eq!(
        first_use_jump(&[&slot]),
        Some(ChangeJump::Slot {
            panel: Panel::Combos,
            index: 5,
        })
    );
}

/// vitest: lib/slots.test.ts "slot uses, jumps and switches > reads the Enabled switch from the option bits"
#[test]
fn slot_uses_reads_the_enabled_switch_from_the_option_bits() {
    assert_eq!(enabled_of(SlotKind::KeyOverride, 7 | 0x80), Some(true));
    assert_eq!(enabled_of(SlotKind::KeyOverride, 7), Some(false));
    assert_eq!(enabled_of(SlotKind::AltRepeat, 8), Some(true));
    assert_eq!(enabled_of(SlotKind::Combo, 8), None);
}

/// vitest: lib/slots.test.ts "slot details for board keys > maps macro and tap dance keycodes to their slots"
#[test]
fn slot_details_for_board_keys_maps_macro_and_tap_dance_keycodes_to_their_slots() {
    assert_eq!(
        slot_of_code(0x7700),
        Some(SlotRef {
            feature: SlotKind::Macro,
            index: 0,
        })
    );
    assert_eq!(slot_of_code(0x77ff).map(|s| s.index), Some(255));
    assert_eq!(
        slot_of_code(0x5702),
        Some(SlotRef {
            feature: SlotKind::TapDance,
            index: 2,
        })
    );
    assert_eq!(slot_of_code(0x76ff), None);
    assert_eq!(slot_of_code(0x5800), None);
    assert_eq!(slot_of_code(4), None);
}

/// vitest: lib/slots.test.ts "slot details for board keys > gives a named macro its name, every action, and both on hover"
#[test]
fn slot_details_for_board_keys_gives_a_named_macro_its_name_every_action_and_both_on_hover() {
    let view = slot_view(&[(3, "Wake")], true);
    let detail = slot_detail(Some(&view), 0x7703).expect("detail");
    assert_eq!(detail.feature, SlotKind::Macro);
    assert_eq!(detail.index, 3);
    assert_eq!(detail.short, "Wake");
    assert_eq!(detail.full, "↓Shift A \"hi\" 50 ms ↑KC_LSFT");
    assert_eq!(detail.hover, "Wake: ↓Shift A \"hi\" 50 ms ↑KC_LSFT");
}

/// vitest: lib/slots.test.ts "slot details for board keys > summarizes an unnamed macro from its first actions"
#[test]
fn slot_details_for_board_keys_summarizes_an_unnamed_macro_from_its_first_actions() {
    let view = slot_view(&[], false);
    let detail = slot_detail(Some(&view), 0x7703).expect("detail");
    assert_eq!(detail.short, "↓Shift A \"hi\" 50 ms");
    assert_eq!(detail.full, "↓Shift A \"hi\" 50 ms ↑KC_LSFT");
    assert_eq!(detail.hover, "↓Shift A \"hi\" 50 ms ↑KC_LSFT");
}

/// vitest: lib/slots.test.ts "slot details for board keys > gives an empty slot empty texts, even when named"
#[test]
fn slot_details_for_board_keys_gives_an_empty_slot_empty_texts_even_when_named() {
    let view = slot_view(&[(0, "Idle")], true);
    let detail = slot_detail(Some(&view), 0x7700).expect("detail");
    assert_eq!(detail.feature, SlotKind::Macro);
    assert_eq!(detail.index, 0);
    assert_eq!(detail.short, "");
    assert_eq!(detail.full, "");
    assert_eq!(detail.hover, "");
}

/// vitest: lib/slots.test.ts "slot details for board keys > gives a tap dance its bare labels and its named actions"
#[test]
fn slot_details_for_board_keys_gives_a_tap_dance_its_bare_labels_and_its_named_actions() {
    let view = slot_view(&[(3, "Wake")], true);
    let detail = slot_detail(Some(&view), 0x5702).expect("detail");
    assert_eq!(detail.feature, SlotKind::TapDance);
    assert_eq!(detail.index, 2);
    assert_eq!(detail.short, "A · B");
    assert_eq!(detail.full, "Tap A · Double tap B");
    assert_eq!(detail.hover, "Tap A · Double tap B");
}

/// vitest: lib/slots.test.ts "slot details for board keys > puts two-line keycap labels on one line"
#[test]
fn slot_details_for_board_keys_puts_two_line_keycap_labels_on_one_line() {
    let mut view = slot_view(&[(3, "Wake")], true);
    view.keycodes
        .insert("tap_dance[2][0]".to_string(), keycode_view("Speed\n0"));
    let detail = slot_detail(Some(&view), 0x5702).expect("detail");
    assert_eq!(detail.short, "Speed 0 · B");
}

/// vitest: lib/slots.test.ts "slot details for board keys > has no detail for other keycodes, missing slots or no view"
#[test]
fn slot_details_for_board_keys_has_no_detail_for_other_keycodes_missing_slots_or_no_view() {
    let view = slot_view(&[(3, "Wake")], true);
    assert_eq!(slot_detail(Some(&view), 4), None);
    assert_eq!(slot_detail(Some(&view), 0x7705), None);
    assert_eq!(slot_detail(Some(&view), 0x5700), None);
    assert_eq!(slot_detail(None, 0x7700), None);
}

/// vitest: lib/slots.test.ts "slot details for board keys > cuts a caption to the limit with an ellipsis"
#[test]
fn slot_details_for_board_keys_cuts_a_caption_to_the_limit_with_an_ellipsis() {
    assert_eq!(fit_caption("Wake", 9), "Wake");
    assert_eq!(fit_caption("abcdefghi", 9), "abcdefghi");
    assert_eq!(fit_caption("abcdefghij", 9), "abcdefgh…");
    assert_eq!(fit_caption("↓Shift A \"hi\" 50 ms", 9), "↓Shift A…");
    assert_eq!(fit_caption("A · Ctrl · B", 9), "A · Ctrl…");
}

/// vitest: lib/combos.test.ts "comboOverlays > includes every position carrying a trigger keycode"
#[test]
fn combo_overlays_includes_every_position_carrying_a_trigger_keycode() {
    let keys = [
        board_key("a", 0.0, 0.0, 1.0, 1.0),
        board_key("b", 1.0, 0.0, 1.0, 1.0),
        board_key("c", 2.0, 0.0, 1.0, 1.0),
    ];
    let duplicate = [
        key_cell("a", "KC_J"),
        key_cell("b", "KC_K"),
        key_cell("c", "KC_J"),
    ];
    let out = combo_overlays(
        &[combo(
            0,
            ["KC_J", "KC_K", "KC_NO", "KC_NO"],
            "KC_ESCAPE",
            "ESCAPE",
        )],
        &duplicate,
        &keys,
    );
    assert_eq!(out[0].key_ids, vec!["a", "c", "b"]);
}

/// vitest: lib/combos.test.ts "comboOverlays > places a combo between its keys"
#[test]
fn combo_overlays_places_a_combo_between_its_keys() {
    let keys = [
        board_key("a", 0.0, 0.0, 1.0, 1.0),
        board_key("b", 1.0, 0.0, 1.0, 1.0),
        board_key("c", 2.0, 0.0, 1.0, 1.0),
    ];
    let cells = [
        key_cell("a", "KC_J"),
        key_cell("b", "KC_K"),
        key_cell("c", "KC_L"),
    ];
    let out = combo_overlays(
        &[combo(
            0,
            ["KC_J", "KC_K", "KC_NO", "KC_NO"],
            "KC_ESCAPE",
            "ESCAPE",
        )],
        &cells,
        &keys,
    );
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].index, 0);
    assert_eq!(out[0].key_ids, vec!["a", "b"]);
    assert_eq!(out[0].label, "ESCAPE");
    assert_eq!(out[0].cx, 1.0);
    assert_eq!(out[0].cy, 0.5);
}

/// vitest: lib/combos.test.ts "comboOverlays > skips empty combos and combos whose keys are not on the layer"
#[test]
fn combo_overlays_skips_empty_combos_and_combos_whose_keys_are_not_on_the_layer() {
    let keys = [
        board_key("a", 0.0, 0.0, 1.0, 1.0),
        board_key("b", 1.0, 0.0, 1.0, 1.0),
        board_key("c", 2.0, 0.0, 1.0, 1.0),
    ];
    let cells = [
        key_cell("a", "KC_J"),
        key_cell("b", "KC_K"),
        key_cell("c", "KC_L"),
    ];
    let out = combo_overlays(
        &[
            combo(0, ["KC_NO", "KC_NO", "KC_NO", "KC_NO"], "KC_NO", "NO"),
            combo(1, ["KC_J", "KC_Z", "KC_NO", "KC_NO"], "KC_A", "A"),
            combo(2, ["KC_J", "KC_NO", "KC_NO", "KC_NO"], "KC_A", "A"),
        ],
        &cells,
        &keys,
    );
    assert!(out.is_empty());
}

/// vitest: lib/combos.test.ts "comboOverlays > handles three-key combos"
#[test]
fn combo_overlays_handles_three_key_combos() {
    let keys = [
        board_key("a", 0.0, 0.0, 1.0, 1.0),
        board_key("b", 1.0, 0.0, 1.0, 1.0),
        board_key("c", 2.0, 0.0, 1.0, 1.0),
    ];
    let cells = [
        key_cell("a", "KC_J"),
        key_cell("b", "KC_K"),
        key_cell("c", "KC_L"),
    ];
    let out = combo_overlays(
        &[combo(5, ["KC_L", "KC_J", "KC_K", "KC_NO"], "KC_B", "B")],
        &cells,
        &keys,
    );
    assert_eq!(out[0].key_ids, vec!["c", "a", "b"]);
    assert!((out[0].cx - 1.5).abs() < 1e-9);
}

/// vitest: lib/interactions.test.ts "macro action reorder > preserves action contents and rejects invalid moves"
#[test]
fn move_action_preserves_contents_and_rejects_invalid_moves() {
    let action = |kind: &str, text: &str, keys: &[&str]| vile_session::dto::MacroActionDto {
        kind: kind.to_string(),
        text: text.to_string(),
        keys: keys.iter().map(|k| k.to_string()).collect(),
        delay: 0,
    };
    let actions = vec![
        action("text", "hello", &[]),
        action("tap", "", &["LGUI_T(KC_S)"]),
    ];
    let moved = vile_app_core::slots::move_action(&actions, 0, 1);
    assert_eq!(moved, vec![actions[1].clone(), actions[0].clone()]);
    assert_eq!(actions[0].text, "hello");
    assert_eq!(vile_app_core::slots::move_action(&actions, -1, 0), actions);
}
