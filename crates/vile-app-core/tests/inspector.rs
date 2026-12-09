//! Ports of the logic assertions of `components/Inspector.test.ts`.
//!
//! Skipped (focus or DOM only):
//! - "Inspector hold modifier radiogroup > ArrowRight on the focused first Hold radio ..." (focus move
//!   by the roving helper, ported in `focus.rs`).
//! - "Modifiers > exactly one modifier toggle takes the tab stop" (the tabindex of DOM buttons; only
//!   the toggle count is ported).
//! - The `activeElement` and "not.toHaveBeenCalled" checks of the radiogroup cases.

use std::collections::BTreeMap;

use vile_app_core::inspector::*;
use vile_app_core::modes::{ChangeJump, Panel};
use vile_app_core::picker::{MOD_TOGGLES, ModifiersView};
use vile_core::metadata::Names;
use vile_core::{HoldBehavior, KeyParts, KeyPartsPatch};
use vile_session::dto::{
    BaselineDto, KeycodeView, MacroActionDto, MacroDto, TapDanceDto, ViewModel,
};

fn basic_key() -> KeycodeView {
    KeycodeView {
        code: 4,
        wire: "KC_A".to_string(),
        label: "A".to_string(),
        description: "A".to_string(),
        tooltip: "Letter A".to_string(),
        category: "Basic".to_string(),
        parts: KeyParts::Tap {
            base: 4,
            wrap_mods: 0,
            hold: HoldBehavior::None,
        },
    }
}

fn modified_key() -> KeycodeView {
    KeycodeView {
        parts: KeyParts::Tap {
            base: 4,
            wrap_mods: 2,
            hold: HoldBehavior::None,
        },
        ..basic_key()
    }
}

fn tap_controls(keys: &[KeycodeView]) -> TapControls {
    match inspect(keys, 4, false, None).body {
        InspectorBody::Taps(t) => t,
        other => panic!("not taps: {other:?}"),
    }
}

/// vitest: components/Inspector.test.ts "Inspector hold modifier radiogroup > Space or Enter on the focused radio applies it once through the button click"
#[test]
fn space_or_enter_on_the_focused_radio_applies_it_once_through_the_button_click() {
    let controls = tap_controls(&[basic_key()]);
    assert!(!controls.hold_options[1].disabled);
    assert_eq!(controls.hold_options[1].kind, "mod");
    let patch = hold_patch("mod");
    assert_eq!(
        patch,
        KeyPartsPatch {
            hold: Some(HoldBehavior::Mod { mods: 8 }),
            ..KeyPartsPatch::default()
        }
    );
}

/// vitest: components/Inspector.test.ts "Inspector hold modifier radiogroup > a disabled Hold option is skipped by ArrowRight"
#[test]
fn a_disabled_hold_option_is_skipped_by_arrow_right() {
    let controls = tap_controls(&[modified_key()]);
    let disabled: Vec<bool> = controls.hold_options.iter().map(|o| o.disabled).collect();
    assert_eq!(disabled, [false, true, true]);
    assert_eq!(
        controls.hold_options[1].title,
        "Needs a basic base without a tap modifier"
    );
    assert_eq!(controls.hold_options[0].title, "Only the tap action");
}

/// vitest: components/Inspector.test.ts "Modifiers > exactly one modifier toggle takes the tab stop"
#[test]
fn there_are_four_modifier_toggles() {
    assert_eq!(MOD_TOGGLES.len(), 4);
}

/// vitest: components/Inspector.test.ts "Modifiers > a disabled modifier group is reachable and is labelled with its reason"
#[test]
fn a_disabled_modifier_group_is_reachable_and_is_labelled_with_its_reason() {
    let reason = "Remove the hold modifier before adding a tap modifier";
    let view = ModifiersView {
        value: Some(0),
        disabled: true,
        reason: reason.to_string(),
    };
    assert!(view.group_focusable());
    assert_eq!(view.group_label(), reason);
    assert_eq!(view.reason_line(), Some(reason));
    // The inspector produces that reason for a key with a hold modifier.
    let held = KeycodeView {
        parts: KeyParts::Tap {
            base: 4,
            wrap_mods: 0,
            hold: HoldBehavior::Mod { mods: 8 },
        },
        ..basic_key()
    };
    assert_eq!(tap_controls(&[held]).wrap.reason, reason);
    assert_eq!(tap_controls(&[modified_key()]).wrap.reason, "");
}

fn slot_key(code: u16) -> KeycodeView {
    KeycodeView {
        code,
        wire: format!("0x{code:x}"),
        label: "slot".to_string(),
        description: "Slot key".to_string(),
        tooltip: "Plays a slot.".to_string(),
        category: "Macros".to_string(),
        parts: KeyParts::Tap {
            base: code,
            wrap_mods: 0,
            hold: HoldBehavior::None,
        },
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

fn label(text: &str) -> KeycodeView {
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

fn slot_view() -> ViewModel {
    let mut keycodes = BTreeMap::new();
    for (path, text) in [
        ("macro[0][0][1]", "Shift"),
        ("macro[0][1][1]", "A"),
        ("macro[0][4][1]", "Shift"),
        ("tap_dance[1][0]", "A"),
        ("tap_dance[1][1]", "Ctrl"),
    ] {
        keycodes.insert(path.to_string(), label(text));
    }
    ViewModel {
        revision: 0,
        names: Names::default(),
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
        macros: vec![
            MacroDto {
                index: 0,
                actions: vec![
                    action("down", &["KC_LSFT"], "", 0),
                    action("tap", &["KC_A"], "", 0),
                    action("text", &[], "hello", 0),
                    action("delay", &[], "", 50),
                    action("up", &["KC_LSFT"], "", 0),
                ],
            },
            MacroDto {
                index: 1,
                actions: Vec::new(),
            },
        ],
        tap_dances: vec![TapDanceDto {
            index: 1,
            on_tap: "KC_A".to_string(),
            on_hold: "KC_LCTL".to_string(),
            on_double_tap: "KC_NO".to_string(),
            on_tap_hold: "KC_NO".to_string(),
            tapping_term: 200,
        }],
        key_overrides: Vec::new(),
        alt_repeat_keys: Vec::new(),
        slot_uses: Vec::new(),
        clipboard: None,
        keyboard: None,
    }
}

/// vitest: components/Inspector.test.ts "Inspector slot contents > shows every macro action and opens the macro in its editor"
#[test]
fn shows_every_macro_action_and_opens_the_macro_in_its_editor() {
    let view = slot_view();
    let model = inspect(&[slot_key(0x7700)], 4, false, Some(&view));
    let slot = model.slot.expect("slot");
    assert_eq!(slot.text, "↓Shift A \"hello\" 50 ms ↑Shift");
    assert_eq!(slot.edit_label, "Edit macro 0");
    assert_eq!(slot.edit_title, "Open Macro 0 in its editor");
    assert_eq!(
        slot.jump,
        ChangeJump::Slot {
            panel: Panel::Macros,
            index: 0
        }
    );
}

/// vitest: components/Inspector.test.ts "Inspector slot contents > shows every set tap dance action and opens the tap dance in its editor"
#[test]
fn shows_every_set_tap_dance_action_and_opens_the_tap_dance_in_its_editor() {
    let view = slot_view();
    let slot = inspect(&[slot_key(0x5701)], 4, false, Some(&view))
        .slot
        .expect("slot");
    assert_eq!(slot.text, "Tap A · Hold Ctrl");
    assert_eq!(slot.edit_label, "Edit tap dance 1");
    assert_eq!(slot.edit_title, "Open Tap dance 1 in its editor");
    assert_eq!(
        slot.jump,
        ChangeJump::Slot {
            panel: Panel::TapDances,
            index: 1
        }
    );
}

/// vitest: components/Inspector.test.ts "Inspector slot contents > marks an empty slot and still offers to edit it"
#[test]
fn marks_an_empty_slot_and_still_offers_to_edit_it() {
    let view = slot_view();
    let slot = inspect(&[slot_key(0x7701)], 4, false, Some(&view))
        .slot
        .expect("slot");
    assert_eq!(slot.text, "Empty");
    assert!(slot.empty);
    assert_eq!(slot.edit_label, "Edit macro 1");
}

/// vitest: components/Inspector.test.ts "Inspector slot contents > shows no slot section for other keys, several keys or a missing slot"
#[test]
fn shows_no_slot_section_for_other_keys_several_keys_or_a_missing_slot() {
    let view = slot_view();
    assert!(
        inspect(&[basic_key()], 4, false, Some(&view))
            .slot
            .is_none()
    );
    assert!(
        inspect(&[slot_key(0x7700), slot_key(0x7701)], 4, false, Some(&view))
            .slot
            .is_none()
    );
    assert!(
        inspect(&[slot_key(0x7705)], 4, false, Some(&view))
            .slot
            .is_none()
    );
}

#[test]
fn headings_mixed_values_and_notes() {
    let one = inspect(&[basic_key()], 4, false, None);
    assert_eq!(one.heading, "A");
    assert_eq!(one.heading_title.as_deref(), Some("Letter A\nKC_A"));
    assert_eq!(
        one.details,
        Some(("KC_A".to_string(), "Letter A".to_string()))
    );

    let other = KeycodeView {
        code: 5,
        parts: KeyParts::Tap {
            base: 5,
            wrap_mods: 0,
            hold: HoldBehavior::Mod { mods: 8 },
        },
        ..basic_key()
    };
    let two = inspect(&[basic_key(), other], 4, true, None);
    assert_eq!(two.heading, "2 keys selected");
    assert!(two.heading_title.is_none());
    let InspectorBody::Taps(t) = two.body else {
        panic!()
    };
    assert_eq!((t.base, t.hold, t.choosing), (None, None, true));
    assert!(t.hold_options.iter().all(|o| !o.checked));
    assert_eq!(base_button_text(None, t.base), "Mixed bases");
    assert_eq!(base_button_text(None, Some(4)), "Choose base");
    assert_eq!(base_caption(None), "Each base is preserved");
    assert_eq!(base_lookup_wire(Some(0x2a)).as_deref(), Some("0x2a"));

    let raw = KeycodeView {
        parts: KeyParts::Raw { code: 9 },
        ..basic_key()
    };
    assert_eq!(
        inspect(std::slice::from_ref(&raw), 4, false, None).body,
        InspectorBody::Raw
    );
    let shot = KeycodeView {
        parts: KeyParts::OneShot { mods: 2 },
        ..basic_key()
    };
    assert_eq!(
        inspect(&[shot.clone(), raw.clone()], 4, false, None).body,
        InspectorBody::Raw
    );
    let layer = KeycodeView {
        parts: KeyParts::Layer {
            op: vile_core::keycode::LayerOp::Mo,
            layer: 1,
        },
        ..basic_key()
    };
    assert_eq!(
        inspect(&[layer.clone(), shot.clone()], 4, false, None).body,
        InspectorBody::MixedKinds
    );
    let model = inspect(&[layer], 40, false, None);
    let buttons = model.layers.expect("layers");
    assert_eq!(buttons.len(), 32);
    assert!(buttons[1].pressed && !buttons[0].pressed);
    assert_eq!(buttons[1].label, "L1");
}

#[test]
fn patches_mirror_the_controls() {
    assert_eq!(hold_mods_patch(0).hold, Some(HoldBehavior::None));
    assert_eq!(hold_mods_patch(16).hold, Some(HoldBehavior::None));
    assert_eq!(hold_mods_patch(9).hold, Some(HoldBehavior::Mod { mods: 9 }));
    assert_eq!(
        hold_patch("layer").hold,
        Some(HoldBehavior::Layer { layer: 0 })
    );
    assert_eq!(hold_patch("none").hold, Some(HoldBehavior::None));
    assert_eq!(drop_patch(None), None);
    assert_eq!(drop_patch(Some(7)).unwrap().base, Some(7));
    assert_eq!(wrap_patch(2).wrap_mods, Some(2));
    assert_eq!(layer_patch(3).layer, Some(3));
    assert_eq!(mods_patch(4).mods, Some(4));
    assert_eq!(
        base_button_title(None),
        "Choose a base from the picker, or drop a tile here"
    );
    assert_eq!(
        base_button_title(Some(&basic_key())),
        "Letter A\nKC_A\nChoose a base from the picker, or drop a tile here"
    );
}

#[test]
fn tap_modifier_reasons() {
    let wide = KeycodeView {
        parts: KeyParts::Tap {
            base: 0x7000,
            wrap_mods: 0,
            hold: HoldBehavior::None,
        },
        ..basic_key()
    };
    let c = tap_controls(&[wide]);
    assert_eq!(c.wrap.reason, "Modifiers need a basic base key");
    assert!(c.wrap.disabled);
    assert!(c.hold_options[1].disabled);
}
