//! M4 writes on the harness, through vial-qmk's own handlers: dynamic
//! entries (combos first, then tap dance, key overrides and alt repeat
//! keys) and typed QMK settings. Each batch is planned, journaled,
//! written, read back, persisted across a reboot, interrupted at every
//! step boundary, and restored to a byte-equal EEPROM.
#![cfg_attr(
    vile_fw_unavailable,
    allow(dead_code, unused_imports, unused_variables, clippy::needless_return)
)]
mod support;
use support::*;
use vile_plan::{Field, Image, Value};
use vile_sim::{Profile, SimState};

/// Little-endian words, as entries store them.
fn words(w: &[u16]) -> Vec<u8> {
    w.iter().flat_map(|v| v.to_le_bytes()).collect()
}

const KC_NO: u16 = 0x0000;
const KC_A: u16 = 0x0004;
const KC_F21: u16 = 0x0070;
const KC_F22: u16 = 0x0071;
const KC_F23: u16 = 0x0072;
const KC_F24: u16 = 0x0073;

/// The combo runbook's entry: combo 4 (empty in corne.vil and in
/// Eduardo's config.vil v34), KC_F21 + KC_F22 -> KC_F23. No key of the
/// keymap holds F21 or F22, so the combo cannot fire.
fn combo_4() -> (Field, Value) {
    (
        Field::Combo { index: 4 },
        Value::Bytes(words(&[KC_F21, KC_F22, KC_NO, KC_NO, KC_F23])),
    )
}

/// The settings runbook's change: QSID 19 (`tap_hold_caps_delay`, a
/// `uint16_t`, qmk_settings.c 64) one millisecond above its stored value.
/// It times only Caps Lock taps sent by a tap-hold key.
fn setting_19(base: &Image) -> (Field, Value) {
    let field = Field::Setting { qsid: 19 };
    let Some(Value::Bytes(b)) = base.values.get(&field) else {
        panic!("setting 19 is not stored");
    };
    let v = u16::from_le_bytes([b[0], b[1]]) + 1;
    (field, Value::Bytes(v.to_le_bytes().to_vec()))
}

/// Every entry type: a new combo, a changed set combo, and the first tap
/// dance, key override and alt repeat key.
fn entry_batch(base: &Image) -> Vec<(Field, Value)> {
    let Some(Value::Bytes(combo_0)) = base.values.get(&Field::Combo { index: 0 }) else {
        panic!("combo 0 is not stored");
    };
    let mut combo_0 = combo_0.clone();
    combo_0[8..10].copy_from_slice(&KC_F24.to_le_bytes());
    let mut ko = words(&[KC_A, KC_F24, 0x0003]);
    ko.extend([0x02, 0x00, 0x00, 0x07]);
    let mut ar = words(&[KC_F21, KC_F22]);
    ar.extend([0x00, 0x08]);
    vec![
        combo_4(),
        (Field::Combo { index: 0 }, Value::Bytes(combo_0)),
        (
            Field::TapDance { index: 0 },
            Value::Bytes(words(&[KC_F21, KC_F22, KC_F23, KC_F24, 180])),
        ),
        (Field::KeyOverride { index: 0 }, Value::Bytes(ko)),
        (Field::AltRepeatKey { index: 0 }, Value::Bytes(ar)),
    ]
}

/// One setting of each type, each away from its stored value: a word
/// (tapping term), a byte (tapping toggle), a flag (permissive hold) and
/// the magic flags (swap Control and Caps Lock).
fn settings_batch(base: &Image) -> Vec<(Field, Value)> {
    let stored = |qsid| match base.values.get(&Field::Setting { qsid }) {
        Some(Value::Bytes(b)) => b.clone(),
        other => panic!("setting {qsid}: {other:?}"),
    };
    let mut tapping_term = stored(7);
    tapping_term[0] ^= 1;
    let mut toggle = stored(20);
    toggle[0] ^= 1;
    let permissive = vec![stored(22)[0] ^ 1];
    let mut magic = stored(21);
    magic[0] ^= 1;
    vec![
        (Field::Setting { qsid: 7 }, Value::Bytes(tapping_term)),
        (Field::Setting { qsid: 20 }, Value::Bytes(toggle)),
        (Field::Setting { qsid: 22 }, Value::Bytes(permissive)),
        (Field::Setting { qsid: 21 }, Value::Bytes(magic)),
    ]
}

fn with(base: &Image, edits: &[(Field, Value)]) -> Image {
    let mut want = base.clone();
    for (field, value) in edits {
        want.values.insert(*field, value.clone());
    }
    want
}

/// Most EEPROM bytes `edits` may change: an entry's size, a setting's
/// width.
fn byte_budget(edits: &[(Field, Value)]) -> usize {
    edits
        .iter()
        .map(|(_, v)| match v {
            Value::Bytes(b) => b.len(),
            _ => 2,
        })
        .sum()
}

/// Write, verify, reboot, compare every field, restore to a byte-equal
/// EEPROM.
#[cfg(not(vile_fw_unavailable))]
fn cycle(state: &SimState, batch: fn(&Image) -> Vec<(Field, Value)>) {
    use harness::*;
    use vile_fw::{Firmware, FirmwareTransport};
    use vile_plan::{FieldState, Outcome, Staged};
    let dir = tempfile::tempdir().unwrap();
    let mut t =
        FirmwareTransport::new(Firmware::seeded(&Profile::named("corne-owner"), state).unwrap());
    let backup = read(&mut t);
    let base = image(&backup);
    let edits = batch(&base);
    let want = with(&base, &edits);
    let eeprom_before = t.firmware.eeprom();

    let (outcome, states, synchronized, t) =
        apply(t, &backup, Staged::Image(&want), &dir.path().join("w"));
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(states, vec![FieldState::Verified; edits.len()]);
    assert!(synchronized);
    assert_eq!(t.writes().len(), edits.len(), "one packet per field");

    // Persisted across a reboot; every other field equals the baseline.
    let mut t = FirmwareTransport::new(t.into_firmware());
    t.firmware.reboot();
    let after = read(&mut t);
    assert_eq!(image(&after).values, want.values);
    let eeprom_after = t.firmware.eeprom();
    let changed = (0..eeprom_before.len())
        .filter(|&i| eeprom_before[i] != eeprom_after[i])
        .count();
    assert!(
        changed > 0 && changed <= byte_budget(&edits),
        "{changed} bytes"
    );

    // Restore: exactly the changed fields go back.
    let (outcome, states, synchronized, mut t) =
        apply(t, &after, Staged::Image(&base), &dir.path().join("r"));
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(states, vec![FieldState::Verified; edits.len()]);
    assert!(synchronized);
    assert_eq!(t.writes().len(), edits.len());
    assert_eq!(image(&read(&mut t)), base);
    assert_eq!(t.firmware.eeprom(), eeprom_before);
    assert_eq!(t.firmware.side_effects(), (0, 0));
}

/// For every step k: a disconnect before write k leaves the steps before
/// it verified and the rest unchanged; a lost acknowledgement at k
/// reconciles k as verified. A restore from the backup writes exactly the
/// fields that changed and returns the EEPROM to the baseline.
#[cfg(not(vile_fw_unavailable))]
fn interrupted(state: &SimState, batch: fn(&Image) -> Vec<(Field, Value)>) {
    use harness::*;
    use vile_fw::{Firmware, FirmwareTransport};
    use vile_plan::{FieldState, Outcome, Staged, Stop};
    let n = {
        let mut t = FirmwareTransport::new(
            Firmware::seeded(&Profile::named("corne-owner"), state).unwrap(),
        );
        batch(&image(&read(&mut t))).len()
    };
    for k in 0..n {
        for lost_ack in [false, true] {
            let what = format!("k={k} lost_ack={lost_ack}");
            let dir = tempfile::tempdir().unwrap();
            let mut t = FirmwareTransport::new(
                Firmware::seeded(&Profile::named("corne-owner"), state).unwrap(),
            );
            let backup = read(&mut t);
            let base = image(&backup);
            let eeprom_before = t.firmware.eeprom();
            let w = FailWrite {
                inner: t,
                at: k,
                lost_ack,
                count: 0,
            };
            let (outcome, states, synchronized, w) = apply(
                w,
                &backup,
                Staged::Image(&with(&base, &batch(&base))),
                &dir.path().join("w"),
            );
            assert!(
                matches!(&outcome, Outcome::Stopped { step, stop: Stop::SendFailed(_) } if *step == k),
                "{what}: {outcome:?}"
            );
            let landed = if lost_ack { k + 1 } else { k };
            assert_eq!(synchronized, landed == n, "{what}");
            let expected: Vec<FieldState> = (0..n)
                .map(|i| {
                    if i < landed {
                        FieldState::Verified
                    } else {
                        FieldState::Unchanged
                    }
                })
                .collect();
            assert_eq!(states, expected, "{what}");

            let mut t = FirmwareTransport::new(w.inner.into_firmware());
            let now = read(&mut t);
            let (outcome, _, synchronized, t) =
                apply(t, &now, Staged::Image(&base), &dir.path().join("r"));
            assert_eq!(outcome, Outcome::Finished, "{what}");
            assert!(synchronized, "{what}");
            assert_eq!(t.writes().len(), landed, "{what}: restore writes");
            assert_eq!(t.firmware.eeprom(), eeprom_before, "{what}");
        }
    }
}

#[test]
fn the_combo_runbook_entry_writes_verifies_persists_and_restores() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    cycle(&owner_state(), |_| vec![combo_4()]);
}

#[test]
fn the_settings_runbook_change_writes_verifies_persists_and_restores() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    cycle(&owner_state(), |base| vec![setting_19(base)]);
}

#[test]
fn an_entry_batch_writes_verifies_persists_and_restores() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    cycle(&owner_state(), entry_batch);
}

#[test]
fn an_entry_batch_interrupted_at_every_boundary_reconciles_and_restores() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    interrupted(&owner_state(), entry_batch);
}

#[test]
fn a_settings_batch_writes_verifies_persists_and_restores() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    cycle(&owner_state(), settings_batch);
}

#[test]
fn a_settings_batch_interrupted_at_every_boundary_reconciles_and_restores() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    interrupted(&owner_state(), settings_batch);
}

/// Keys, entries and settings in one plan.
#[test]
fn a_mixed_plan_writes_and_restores() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    cycle(&owner_state(), |base| {
        let mut edits = entry_batch(base);
        edits.extend(settings_batch(base));
        edits.push((
            Field::Key {
                layer: 5,
                row: 0,
                col: 1,
            },
            Value::Keycode(KC_F24),
        ));
        edits
    });
}

/// The runbook's combo and setting, then both batches, on Eduardo's own
/// read, when one is given.
#[test]
fn the_entry_and_settings_batches_run_on_the_owner_read() {
    let Some(dir) = std::env::var_os("VILE_FW_OWNER_READ") else {
        eprintln!("skipped: set VILE_FW_OWNER_READ to a vile device read directory");
        return;
    };
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        let state = owner_read_state(std::path::Path::new(&dir));
        cycle(&state, |_| vec![combo_4()]);
        cycle(&state, |base| vec![setting_19(base)]);
        cycle(&state, entry_batch);
        cycle(&state, settings_batch);
    }
}

/// A plan that writes over an entry holding a firmware or reset keycode,
/// or writes one, is refused before any packet: the harness log holds only
/// reads.
#[test]
fn entries_with_a_firmware_keycode_are_refused_before_any_write() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use harness::*;
        use std::collections::BTreeMap;
        use vile_fw::{Firmware, FirmwareTransport};
        use vile_plan::{DeviceWriter, Staged, plan};
        let mut kb = owner_keyboard();
        // Combo 5 outputs QK_BOOT, as an unlocked Vial would store it.
        kb.state_mut().combo[5] = words(&[KC_F21, KC_F22, KC_NO, KC_NO, 0x7c00])
            .try_into()
            .unwrap();
        let mut t = FirmwareTransport::new(
            Firmware::seeded(&Profile::named("corne-owner"), kb.state()).unwrap(),
        );
        let backup = read(&mut t);
        let base = image(&backup);
        assert_eq!(
            base.values[&Field::Combo { index: 5 }],
            Value::Bytes(words(&[KC_F21, KC_F22, KC_NO, KC_NO, 0x7c00]))
        );
        for (field, value) in [
            // Over the QK_BOOT combo.
            (
                Field::Combo { index: 5 },
                Value::Bytes(words(&[KC_F21, KC_F22, KC_NO, KC_NO, KC_F23])),
            ),
            // A new QK_REBOOT tap dance.
            (
                Field::TapDance { index: 1 },
                Value::Bytes(words(&[0x7c01, KC_NO, KC_NO, KC_NO, 200])),
            ),
        ] {
            let want = with(&base, &[(field, value)]);
            let p =
                approve(plan(&backup, Staged::Image(&want), &backup, &BTreeMap::new()).unwrap());
            let refused = DeviceWriter::new(&mut t, &p, &base.shape).err().unwrap();
            assert!(
                refused[0].to_string().contains("needs unlock (M4)"),
                "{refused:?}"
            );
        }
        assert!(t.writes().is_empty());
        assert!(
            t.firmware
                .log()
                .iter()
                .all(|(p, _)| vile_device::protocol::is_read_payload(p))
        );
    }
}

/// A document that restates the stored combos and settings plans nothing
/// and sends nothing.
#[test]
fn restating_entries_and_settings_sends_no_write() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use harness::*;
        use vile_plan::{Outcome, Staged};
        let dir = tempfile::tempdir().unwrap();
        let mut t = seeded();
        let backup = read(&mut t);
        let doc = fixture();
        assert!(doc.combo.as_ref().is_some_and(|c| c.len() == 32));
        assert_eq!(doc.settings.as_ref().map(Vec::len), Some(26));
        let eeprom = t.firmware.eeprom();
        let (outcome, states, synchronized, t) =
            apply(t, &backup, Staged::Document(&doc), &dir.path().join("j"));
        assert_eq!(outcome, Outcome::Finished);
        assert!(states.is_empty());
        assert!(synchronized);
        assert!(t.writes().is_empty());
        assert_eq!(t.firmware.eeprom(), eeprom);
    }
}
