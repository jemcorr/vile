//! Planning against the owner's Corne profile on `SimKeyboard`.
mod support;
use std::collections::BTreeMap;
use support::*;
use vile_core::{Keycode, MacroAction, Slot};
use vile_device::Connection;
use vile_plan::{Field, Image, PlanError, Resolution, Staged, Value, plan};
use vile_sim::{Change, Fault};

const KC_A: u16 = 0x04;
const KC_B: u16 = 0x05;
const KC_Q: u16 = 0x14;
const KC_TRNS: u16 = 0x01;

fn key(layer: u8, row: u8, col: u8) -> Field {
    Field::Key { layer, row, col }
}

fn none() -> BTreeMap<Field, Resolution> {
    BTreeMap::new()
}

#[test]
fn an_unchanged_document_plans_nothing_and_keeps_positions_outside_the_layout() {
    let doc = fixture();
    let snap = snapshot(with_trns(&doc));
    let p = plan(&snap, Staged::Document(&doc), &snap, &none()).unwrap();
    assert!(p.is_noop(), "{}", p.review());
    // 10 positions per layer, 10 layers; no encoder index is undeclared.
    assert_eq!(p.kept_outside_layout, 100);
    assert!(p.review().contains("100 positions outside the layout keep"));
}

#[test]
fn minus_one_outside_the_layout_never_writes_and_keeps_kc_trns() {
    let doc = fixture();
    let snap = snapshot(with_trns(&doc));
    let base = Image::from_snapshot(&snap).unwrap();
    for &(r, c) in &outside(&snap) {
        assert_eq!(
            base.values[&key(4, r as u8, c as u8)],
            Value::Keycode(KC_TRNS)
        );
        assert_eq!(doc.layout[4][r][c], Slot::Absent);
    }
    let mut staged = doc.clone();
    staged.layout[0][0][1] = Slot::Key(Keycode(KC_Q));
    let p = plan(&snap, Staged::Document(&staged), &snap, &none()).unwrap();
    assert_eq!(p.steps.len(), 1);
    assert_eq!(p.steps[0].op.field, key(0, 0, 1));
    assert_eq!(p.steps[0].op.from, Value::Keycode(KC_B));
    assert_eq!(p.steps[0].op.to, Value::Keycode(KC_Q));
    let target = base.with_document(&staged).unwrap();
    for &(r, c) in &outside(&snap) {
        assert_eq!(
            target.values[&key(9, r as u8, c as u8)],
            Value::Keycode(KC_TRNS)
        );
    }
}

#[test]
fn minus_one_inside_the_layout_and_keys_outside_it_are_refused() {
    let doc = fixture();
    let snap = snapshot(keyboard(&doc));
    let (r, c) = outside(&snap)[0];
    let mut staged = doc.clone();
    staged.layout[0][0][1] = Slot::Absent;
    staged.layout[1][r][c] = Slot::Key(Keycode(KC_A));
    let Err(PlanError::Staged(refusals)) = plan(&snap, Staged::Document(&staged), &snap, &none())
    else {
        panic!("planned");
    };
    let text: Vec<String> = refusals.iter().map(ToString::to_string).collect();
    assert_eq!(refusals.len(), 2, "{text:?}");
    assert!(text[0].starts_with("layer 0 r0c1: -1 at a position the layout uses"));
    assert!(text[1].contains("a keycode at a position the layout does not use"));
}

#[test]
fn a_raw_image_restore_writes_kc_trns_where_a_vil_has_minus_one() {
    let doc = fixture();
    let backup = Image::from_snapshot(&snapshot(with_trns(&doc))).unwrap();
    let mut other = doc.clone();
    other.layout[0][0][1] = Slot::Key(Keycode(KC_Q));
    let now = snapshot(keyboard(&other));
    let p = plan(&now, Staged::Image(&backup), &now, &none()).unwrap();
    let outside_writes = p
        .steps
        .iter()
        .filter(|s| s.op.to == Value::Keycode(KC_TRNS) && s.op.from == Value::Keycode(0))
        .count();
    assert_eq!(outside_writes, 100);
    assert!(
        p.steps
            .iter()
            .any(|s| s.op.field == key(0, 0, 1) && s.op.to == Value::Keycode(KC_B))
    );
    assert_eq!(p.steps.len(), 101);
}

#[test]
fn three_way_merge_keeps_remote_writes_local_and_blocks_conflicts() {
    let doc = fixture();
    let base_snap = snapshot(keyboard(&doc));
    let mut device = keyboard(&doc);
    device.set_keycode(0, 0, 2, KC_A); // remote only
    device.set_keycode(0, 0, 3, KC_Q); // both, equal
    device.set_keycode(0, 0, 4, KC_A); // both, different
    let fresh = snapshot(device);
    let mut staged = doc.clone();
    staged.layout[0][0][1] = Slot::Key(Keycode(KC_Q)); // local only
    staged.layout[0][0][3] = Slot::Key(Keycode(KC_Q));
    staged.layout[0][0][4] = Slot::Key(Keycode(KC_B));
    let p = plan(&base_snap, Staged::Document(&staged), &fresh, &none()).unwrap();
    assert_eq!(p.kept_device, vec![key(0, 0, 2)]);
    assert_eq!(p.satisfied, vec![key(0, 0, 3)]);
    assert_eq!(p.steps.len(), 1);
    assert_eq!(p.steps[0].op.field, key(0, 0, 1));
    assert_eq!(p.conflicts.len(), 1);
    let c = &p.conflicts[0];
    assert_eq!(c.field, key(0, 0, 4));
    assert_eq!(c.device, Value::Keycode(KC_A));
    assert_eq!(c.staged, Value::Keycode(KC_B));
    let digest = p.digest();
    assert!(
        p.clone()
            .approve(&digest)
            .unwrap_err()
            .contains("conflicting")
    );

    let keep = BTreeMap::from([(key(0, 0, 4), Resolution::KeepDevice)]);
    let p = plan(&base_snap, Staged::Document(&staged), &fresh, &keep).unwrap();
    assert!(p.conflicts.is_empty());
    assert_eq!(p.resolved_keep, vec![key(0, 0, 4)]);
    assert_eq!(p.steps.len(), 1);

    let take = BTreeMap::from([(key(0, 0, 4), Resolution::UseStaged)]);
    let p = plan(&base_snap, Staged::Document(&staged), &fresh, &take).unwrap();
    let step = p.steps.iter().find(|s| s.op.field == key(0, 0, 4)).unwrap();
    assert_eq!(step.op.from, Value::Keycode(KC_A));
    assert_eq!(step.op.to, Value::Keycode(KC_B));
}

#[test]
fn conflicts_are_found_in_entries_settings_and_macros() {
    let doc = fixture();
    let base = snapshot(keyboard(&doc));
    let mut remote = doc.clone();
    remote.combo.as_mut().unwrap()[5].output = Keycode(KC_A);
    remote.settings.as_mut().unwrap()[0].value = 9;
    remote.macros[5].actions = vec![MacroAction::Text("x".into())];
    let fresh = snapshot(keyboard(&remote));
    let mut staged = doc.clone();
    staged.combo.as_mut().unwrap()[5].output = Keycode(KC_B);
    staged.settings.as_mut().unwrap()[0].value = 7;
    staged.macros[6].actions = vec![MacroAction::Text("y".into())];
    let p = plan(&base, Staged::Document(&staged), &fresh, &none()).unwrap();
    let fields: Vec<Field> = p.conflicts.iter().map(|c| c.field).collect();
    assert_eq!(
        fields,
        vec![
            Field::Macros,
            Field::Setting { qsid: 1 },
            Field::Combo { index: 5 }
        ]
    );
}

#[test]
fn a_setting_the_document_leaves_out_is_kept() {
    let doc = fixture();
    let snap = snapshot(keyboard(&doc));
    let mut staged = doc.clone();
    staged.settings.as_mut().unwrap().retain(|s| s.qsid != "2");
    assert!(
        plan(&snap, Staged::Document(&staged), &snap, &none())
            .unwrap()
            .is_noop()
    );
}

#[test]
fn staged_values_that_do_not_fit_are_refused_not_truncated() {
    let doc = fixture();
    let snap = snapshot(keyboard(&doc));
    let mut staged = doc.clone();
    staged.macros[1].actions = vec![MacroAction::Text("x".repeat(2000))];
    staged.settings.as_mut().unwrap()[0].value = 300; // a 1-byte setting
    staged.settings.as_mut().unwrap().push(vile_core::Setting {
        qsid: "200".into(),
        value: 1,
    });
    staged.combo.as_mut().unwrap().pop();
    let Err(PlanError::Staged(refusals)) = plan(&snap, Staged::Document(&staged), &snap, &none())
    else {
        panic!("planned");
    };
    let text = refusals
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("macro: the macros need"), "{text}");
    assert!(
        text.contains("combo: 31 entries, the keyboard has 32"),
        "{text}"
    );
    assert!(
        text.contains("setting 1: 300 does not fit 1 bytes"),
        "{text}"
    );
    assert!(
        text.contains("setting 200: the keyboard does not report"),
        "{text}"
    );
}

#[test]
fn another_keyboard_or_an_inconsistent_read_yields_no_plan() {
    let doc = fixture();
    let base = snapshot(keyboard(&doc));

    let read_as = |connection: Connection| {
        let mut t = vile_sim::SimTransport::new(vile_sim::shared(keyboard(&doc)));
        vile_device::read_snapshot(&mut t, connection, Default::default()).unwrap()
    };
    // Another serial is another keyboard.
    let other = read_as(Connection {
        serial: Some("vial:00000000".into()),
        ..connection()
    });
    assert!(matches!(
        plan(&base, Staged::Document(&doc), &other, &none()),
        Err(PlanError::DeviceChanged(why)) if why.starts_with("connection")
    ));

    // A writer changes a key between the two passes of the fresh read.
    let kb = keyboard(&doc).with_fault(Fault::ConcurrentWrite {
        at: 100,
        change: Change::Keycode {
            layer: 0,
            row: 0,
            col: 1,
            code: KC_A,
        },
    });
    let inconsistent = snapshot(kb);
    assert!(!inconsistent.consistent);
    assert!(matches!(
        plan(&base, Staged::Document(&doc), &inconsistent, &none()),
        Err(PlanError::Snapshot(_))
    ));

    let mut wrong = doc.clone();
    wrong.uid ^= 1;
    assert!(matches!(
        plan(&base, Staged::Document(&wrong), &base, &none()),
        Err(PlanError::Staged(r)) if r[0].at == "uid"
    ));
}

#[test]
fn new_content_is_written_before_the_keys_that_play_it() {
    let doc = fixture();
    let snap = snapshot(keyboard(&doc));
    let mut staged = doc.clone();
    staged.tap_dance.as_mut().unwrap()[0].on_tap = Keycode(KC_A);
    staged.layout[0][0][1] = Slot::Key(Keycode(0x5700)); // TD(0)
    staged.macros[1].actions = vec![MacroAction::Text("hi".into())];
    staged.layout[0][0][2] = Slot::Key(Keycode(0x7701)); // M1
    staged.combo.as_mut().unwrap()[4].output = Keycode(0x7701);
    let p = plan(&snap, Staged::Document(&staged), &snap, &none()).unwrap();
    let pos = |f: Field| p.steps.iter().position(|s| s.op.field == f).unwrap();
    let (macros, td) = (pos(Field::Macros), pos(Field::TapDance { index: 0 }));
    assert!(macros < pos(key(0, 0, 2)) && macros < pos(Field::Combo { index: 4 }));
    assert!(td < pos(key(0, 0, 1)));
    assert_eq!(p.steps[pos(key(0, 0, 1))].after, vec![td]);
    // A key that plays M1 waits for the step that turns macros back on.
    let macros_on = p
        .steps
        .iter()
        .rposition(|s| s.op.field == Field::Macros)
        .unwrap();
    assert_eq!(
        p.steps[pos(Field::Combo { index: 4 })].after,
        vec![macros_on]
    );
    assert_eq!(p.steps[pos(key(0, 0, 2))].after, vec![macros_on]);
    assert!(p.mixed_states.is_empty());
}

#[test]
fn keys_leaving_changed_content_go_first_and_cycles_are_reported() {
    let doc = fixture();
    let mut before = doc.clone();
    before.layout[0][0][1] = Slot::Key(Keycode(0x5700)); // TD(0)
    let snap = snapshot(keyboard(&before));

    // The key moves off TD(0) and TD(0) changes: the key goes first.
    let mut staged = before.clone();
    staged.layout[0][0][1] = Slot::Key(Keycode(KC_B));
    staged.tap_dance.as_mut().unwrap()[0].on_tap = Keycode(KC_A);
    let p = plan(&snap, Staged::Document(&staged), &snap, &none()).unwrap();
    assert_eq!(p.steps[0].op.field, key(0, 0, 1));
    assert_eq!(p.steps[1].op.field, Field::TapDance { index: 0 });
    assert!(p.mixed_states.is_empty());

    // Two keys swap between TD(0) and TD(1) and both change: a cycle.
    let mut before = doc.clone();
    before.layout[0][0][1] = Slot::Key(Keycode(0x5700));
    before.layout[0][0][2] = Slot::Key(Keycode(0x5701));
    let snap = snapshot(keyboard(&before));
    let mut staged = before.clone();
    staged.layout[0][0][1] = Slot::Key(Keycode(0x5701));
    staged.layout[0][0][2] = Slot::Key(Keycode(0x5700));
    staged.tap_dance.as_mut().unwrap()[0].on_tap = Keycode(KC_A);
    staged.tap_dance.as_mut().unwrap()[1].on_tap = Keycode(KC_B);
    let p = plan(&snap, Staged::Document(&staged), &snap, &none()).unwrap();
    for step in &p.steps {
        assert!(step.after.iter().all(|a| *a < step.id));
    }
    let pos = |f: Field| p.steps.iter().position(|s| s.op.field == f).unwrap();
    assert!(pos(Field::TapDance { index: 1 }) < pos(key(0, 0, 1)));
    assert!(pos(Field::TapDance { index: 0 }) < pos(key(0, 0, 2)));
    assert!(!p.mixed_states.is_empty());
    assert!(
        p.review().contains("Mixed state: layer 0 r0c"),
        "{}",
        p.review()
    );
}

#[test]
fn the_review_names_the_keyboard_and_every_change_and_approval_is_bound() {
    let doc = fixture();
    let snap = snapshot(keyboard(&doc));
    let mut staged = doc.clone();
    staged.layout[0][0][1] = Slot::Key(Keycode(KC_Q));
    staged.macros[1].actions = vec![MacroAction::Text("secret".into())];
    let p = plan(&snap, Staged::Document(&staged), &snap, &none()).unwrap();
    let review = p.review();
    assert!(review.contains("Keyboard: Corne v4 (sim) path sim:0 serial vial:f64c2b3c"));
    assert!(review.contains(&format!("UID {}", doc.uid)));
    assert!(review.contains(&snap.definition_digest));
    assert!(review.contains("layer 0 r0c1: 0x0005 -> 0x0014"));
    // Macro steps name bytes and the validity byte, never content.
    assert!(review.contains(
        "macro buffer: validity byte 0x00 -> 0xff: no macro plays until the validity byte is 0 again"
    ));
    assert!(review.contains("macro buffer: validity byte 0xff -> 0x00: macros play again"));
    assert!(
        review.contains("Macro buffer: steps 1-3 rewrite it"),
        "{review}"
    );
    assert!(!review.contains("secret"));
    let digest = p.digest();
    assert!(review.contains(&digest));
    assert!(p.clone().approve("0000").is_err());
    let approved = p.approve(&digest).unwrap();
    assert_eq!(approved.digest(), digest);
}

/// macOS gives the keyboard a new HID path on every replug: the plan, its
/// digest and the approval do not depend on it.
#[test]
fn a_new_hid_path_after_a_replug_is_the_same_keyboard() {
    let doc = fixture();
    let base = snapshot(keyboard(&doc));
    let mut t = vile_sim::SimTransport::new(vile_sim::shared(keyboard(&doc)));
    let replugged = vile_device::read_snapshot(
        &mut t,
        Connection {
            path: Some("DevSrvsID:4295054902".into()),
            ..connection()
        },
        Default::default(),
    )
    .unwrap();
    let mut staged = doc.clone();
    staged.layout[0][0][1] = vile_core::Slot::Key(vile_core::Keycode(KC_A));
    let before = plan(&base, Staged::Document(&staged), &base, &none()).unwrap();
    let after = plan(&base, Staged::Document(&staged), &replugged, &none()).unwrap();
    assert_eq!(after.target.path.as_deref(), Some("DevSrvsID:4295054902"));
    assert_eq!(after.digest(), before.digest());
    assert!(after.approve(&before.digest()).is_ok());
}

#[test]
fn a_set_validity_byte_under_equal_macros_plans_clearing_it() {
    let doc = fixture();
    let mut kb = keyboard(&doc);
    let flag = kb.state().macros.len() - 1;
    kb.state_mut().macros[flag] = 0xFF;
    let snap = snapshot(kb);
    let p = plan(&snap, Staged::Document(&doc), &snap, &none()).unwrap();
    let steps: Vec<_> = p
        .steps
        .iter()
        .filter(|s| s.op.field == Field::Macros)
        .collect();
    assert_eq!(steps.len(), 1, "{}", p.review());
    let (Value::Bytes(from), Value::Bytes(to)) = (&steps[0].op.from, &steps[0].op.to) else {
        panic!("not a buffer step");
    };
    assert_eq!(from[flag], 0xFF);
    assert_eq!(to[flag], 0);
    assert_eq!(from[..flag], to[..flag]);
}
