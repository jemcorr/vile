//! `DeviceWriter` on `SimKeyboard`: one allowlisted key write per plan, its
//! refusals before anything is sent, and every write fault classified.
mod support;
use std::collections::BTreeMap;
use support::*;
use vile_core::{Keycode, Slot};
use vile_device::protocol;
use vile_device::write::WriteRequest;
use vile_device::{ReadLimits, Snapshot, read_snapshot};
use vile_plan::{
    Approved, DeviceWriter, Field, FieldState, Image, Journal, Outcome, Plan, Staged, Stop, Value,
    execute, load, plan, reconcile,
};
use vile_sim::{Change, Fault, SharedKeyboard, SimTransport, shared};

const KC_TRNS: u16 = 0x0001;
const KC_A: u16 = 0x0004;
const KC_F24: u16 = 0x0073;

/// Layer 5 r0c1: KC_TRNS on a layer nothing switches to.
fn target() -> Field {
    Field::Key {
        layer: 5,
        row: 0,
        col: 1,
    }
}

fn read(kb: &SharedKeyboard) -> Snapshot {
    let mut t = SimTransport::new(kb.clone());
    read_snapshot(&mut t, connection(), ReadLimits::default()).unwrap()
}

fn approve(p: Plan) -> Approved {
    let digest = p.digest();
    p.approve(&digest).unwrap()
}

/// The keyboard, a baseline read, and an approved plan that writes KC_F24
/// at layer 5 r0c1.
fn f24_plan() -> (SharedKeyboard, Snapshot, Approved) {
    let doc = fixture();
    let kb = shared(with_trns(&doc));
    let base = read(&kb);
    let mut staged = doc.clone();
    staged.layout[5][0][1] = Slot::Key(Keycode(KC_F24));
    let p = plan(&base, Staged::Document(&staged), &base, &BTreeMap::new()).unwrap();
    assert_eq!(p.steps.len(), 1, "{}", p.review());
    assert_eq!(p.steps[0].op.field, target());
    assert_eq!(p.steps[0].op.from, Value::Keycode(KC_TRNS));
    assert_eq!(p.steps[0].op.to, Value::Keycode(KC_F24));
    (kb, base, approve(p))
}

fn writes(kb: &SharedKeyboard) -> usize {
    kb.lock()
        .unwrap()
        .log()
        .iter()
        .filter(|p| !protocol::is_read_payload(p))
        .count()
}

/// Runs `approved` with `fault` on the write packet, then reconciles with a
/// fresh read after the faults are cleared (a reconnect).
fn run_with(
    fault: impl FnOnce(usize) -> Vec<Fault>,
) -> (Outcome, FieldState, SharedKeyboard, Vec<WriteRequest>) {
    let (kb, base, approved) = f24_plan();
    // DeviceWriter sends: unlock status, the write, unlock status, read-back,
    // unlock status.
    let write_at = kb.lock().unwrap().log().len() + 2;
    for f in fault(write_at) {
        kb.lock().unwrap().add_fault(f);
    }
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::create(&dir.path().join("j"), &approved, &base).unwrap();
    let shape = Image::from_snapshot(&base).unwrap().shape;
    let mut w = DeviceWriter::new(SimTransport::new(kb.clone()), &approved, &shape).unwrap();
    let outcome = execute(&approved, &mut journal, &mut w).unwrap();
    {
        // Reconnect after the other client is done.
        let mut k = kb.lock().unwrap();
        k.clear_faults();
        k.state_mut().unlock_in_progress = false;
    }
    let record = load(&dir.path().join("j")).unwrap();
    let fresh = Image::from_consistent_read(&read(&kb)).unwrap();
    let r = reconcile(&record, Ok(&fresh));
    let sent = w.into_io().writes().to_vec();
    (outcome, r.planned[0].1.clone(), kb, sent)
}

#[test]
fn one_key_is_written_once_and_verified() {
    let (outcome, state, kb, sent) = run_with(|_| vec![]);
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(state, FieldState::Verified);
    assert_eq!(sent, vec![WriteRequest::set_key(5, 0, 1, KC_F24).unwrap()]);
    assert_eq!(writes(&kb), 1);
    // Only that key changed.
    let mut expected = with_trns(&fixture());
    expected.set_keycode(5, 0, 1, KC_F24);
    assert_eq!(kb.lock().unwrap().state(), expected.state());
}

#[test]
fn echo_without_write_stops_and_reads_unchanged() {
    let (outcome, state, kb, _) = run_with(|at| vec![Fault::EchoWithoutEffect { at }]);
    assert_eq!(
        outcome,
        Outcome::Stopped {
            step: 0,
            stop: Stop::EchoWithoutWrite
        }
    );
    assert_eq!(state, FieldState::Unchanged);
    assert_eq!(writes(&kb), 1);
}

#[test]
fn an_unlock_that_spans_only_the_write_is_echo_without_write() {
    // Another client starts an unlock just before the write and it ends
    // before the read-back: the firmware skips the write and echoes it
    // (via.c 215-223), and the read-back shows the old value.
    let (outcome, state, _, _) = run_with(|at| {
        vec![
            Fault::ConcurrentWrite {
                at,
                change: Change::UnlockInProgress(true),
            },
            Fault::ConcurrentWrite {
                at: at + 1,
                change: Change::UnlockInProgress(false),
            },
        ]
    });
    assert_eq!(
        outcome,
        Outcome::Stopped {
            step: 0,
            stop: Stop::EchoWithoutWrite
        }
    );
    assert_eq!(state, FieldState::Unchanged);
}

#[test]
fn an_unlock_in_progress_sends_no_write() {
    let (outcome, state, kb, sent) = run_with(|at| {
        vec![Fault::ConcurrentWrite {
            at: at - 1,
            change: Change::UnlockInProgress(true),
        }]
    });
    let Outcome::Stopped {
        stop: Stop::SendFailed(reason),
        ..
    } = outcome
    else {
        panic!("{outcome:?}");
    };
    assert!(reason.contains("not sent"), "{reason}");
    assert!(sent.is_empty());
    assert_eq!(writes(&kb), 0);
    assert_eq!(state, FieldState::Unchanged);
}

#[test]
fn an_unlocked_keyboard_gets_no_write() {
    // Vial leaves a keyboard unlocked; the writer refuses it on its own,
    // not only through the CLI's check.
    let (kb, base, approved) = f24_plan();
    kb.lock().unwrap().state_mut().unlocked = true;
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::create(&dir.path().join("j"), &approved, &base).unwrap();
    let shape = Image::from_snapshot(&base).unwrap().shape;
    let mut w = DeviceWriter::new(SimTransport::new(kb.clone()), &approved, &shape).unwrap();
    let outcome = execute(&approved, &mut journal, &mut w).unwrap();
    let Outcome::Stopped {
        stop: Stop::SendFailed(reason),
        ..
    } = outcome
    else {
        panic!("{outcome:?}");
    };
    assert!(reason.contains("unlocked"), "{reason}");
    assert_eq!(writes(&kb), 0);
}

#[test]
fn a_lost_acknowledgement_reconciles_as_verified() {
    let (outcome, state, _, _) = run_with(|at| vec![Fault::DropReply { at }]);
    assert!(matches!(
        outcome,
        Outcome::Stopped {
            stop: Stop::SendFailed(_),
            ..
        }
    ));
    assert_eq!(state, FieldState::Verified);
}

#[test]
fn a_disconnect_before_the_write_reconciles_as_unchanged() {
    let (outcome, state, _, _) = run_with(|at| vec![Fault::DisconnectAt { at }]);
    assert!(matches!(
        outcome,
        Outcome::Stopped {
            stop: Stop::SendFailed(_),
            ..
        }
    ));
    assert_eq!(state, FieldState::Unchanged);
}

#[test]
fn another_writer_on_the_same_key_is_divergent() {
    let (outcome, state, _, _) = run_with(|at| {
        vec![Fault::ConcurrentWrite {
            at: at + 1,
            change: Change::Keycode {
                layer: 5,
                row: 0,
                col: 1,
                code: KC_A,
            },
        }]
    });
    assert_eq!(
        outcome,
        Outcome::Stopped {
            step: 0,
            stop: Stop::Divergent(Value::Keycode(KC_A))
        }
    );
    assert_eq!(state, FieldState::Divergent(Value::Keycode(KC_A)));
}

#[test]
fn a_failed_read_back_is_unknown_and_reconciles_as_verified() {
    let (outcome, state, _, _) = run_with(|at| vec![Fault::DropReply { at: at + 2 }]);
    assert!(matches!(
        outcome,
        Outcome::Stopped {
            stop: Stop::ReadFailed(_),
            ..
        }
    ));
    assert_eq!(state, FieldState::Verified);
}

#[test]
fn a_no_op_plan_sends_no_write() {
    let doc = fixture();
    let kb = shared(with_trns(&doc));
    let base = read(&kb);
    let approved = approve(plan(&base, Staged::Document(&doc), &base, &BTreeMap::new()).unwrap());
    assert!(approved.plan().is_noop());
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::create(&dir.path().join("j"), &approved, &base).unwrap();
    let shape = Image::from_snapshot(&base).unwrap().shape;
    let before = kb.lock().unwrap().log().len();
    let mut w = DeviceWriter::new(SimTransport::new(kb.clone()), &approved, &shape).unwrap();
    assert_eq!(
        execute(&approved, &mut journal, &mut w).unwrap(),
        Outcome::Finished
    );
    assert_eq!(kb.lock().unwrap().log().len(), before, "nothing was sent");
    assert_eq!(writes(&kb), 0);
}

/// Plans a raw image with `edit` applied, and returns the writer's refusals.
fn refusals(edit: impl FnOnce(&mut Image)) -> Vec<String> {
    let kb = shared(with_trns(&fixture()));
    let base = read(&kb);
    let mut want = Image::from_snapshot(&base).unwrap();
    edit(&mut want);
    let approved = approve(plan(&base, Staged::Image(&want), &base, &BTreeMap::new()).unwrap());
    let before = kb.lock().unwrap().log().len();
    let refused = DeviceWriter::new(
        SimTransport::new(kb.clone()),
        &approved,
        &Image::from_snapshot(&base).unwrap().shape,
    )
    .err()
    .expect("refused");
    assert_eq!(kb.lock().unwrap().log().len(), before, "nothing was sent");
    refused.iter().map(ToString::to_string).collect()
}

#[test]
fn writes_outside_the_allowlist_are_refused_before_anything_is_sent() {
    let key = |layer, row, col| Field::Key { layer, row, col };
    // The firmware and reset group: set_keycode has no firewall for it.
    for code in 0x7c00..=0x7c03 {
        let r = refusals(|i| {
            i.values.insert(target(), Value::Keycode(code));
        });
        assert!(r[0].contains("needs unlock"), "{r:?}");
    }
    // A matrix position outside the layout.
    let snap = read(&shared(with_trns(&fixture())));
    let (r0, c0) = outside(&snap)[0];
    let r = refusals(|i| {
        i.values
            .insert(key(5, r0 as u8, c0 as u8), Value::Keycode(KC_F24));
    });
    assert!(r[0].contains("outside the keyboard's layout"), "{r:?}");
    // A firmware keycode in an encoder, as in a key.
    let r = refusals(|i| {
        i.values.insert(
            Field::Encoder {
                layer: 0,
                index: 0,
                direction: 0,
            },
            Value::Keycode(0x7c00),
        );
    });
    assert!(r[0].contains("needs unlock"), "{r:?}");
    // The macro buffer: the firmware stores it only while unlocked.
    let r = refusals(|i| {
        i.values.insert(Field::Macros, Value::Bytes(vec![0; 1583]));
    });
    assert!(r[0].contains("macro buffer: needs unlock"), "{r:?}");
    // Layout options past the bits the definition's labels use (8 on the
    // Corne: four lists of three choices).
    let r = refusals(|i| {
        i.values.insert(Field::LayoutOptions, Value::Options(0x100));
    });
    assert!(r[0].contains("bits above the 8"), "{r:?}");
    // A firmware keycode in any keycode of an entry.
    let mut combo = vec![0; 10];
    combo[8..10].copy_from_slice(&0x7c00u16.to_le_bytes());
    let r = refusals(|i| {
        i.values
            .insert(Field::Combo { index: 9 }, Value::Bytes(combo));
    });
    assert!(r[0].contains("needs unlock"), "{r:?}");
    // One refused step refuses the whole plan.
    let r = refusals(|i| {
        i.values.insert(target(), Value::Keycode(KC_F24));
        i.values.insert(key(5, 0, 2), Value::Keycode(0x7c03));
    });
    assert_eq!(r.len(), 1, "{r:?}");
    assert!(r[0].contains("layer 5 r0c2"), "{r:?}");
}

#[test]
fn an_unlock_during_the_read_back_cannot_verify_a_kc_no_write() {
    // The write is skipped (echo without effect) and an unlock starts just
    // before the read-back, so the firmware echoes the read with zero bytes:
    // without the second unlock check that reads as KC_NO, the target.
    let doc = fixture();
    let kb = shared(with_trns(&doc));
    let base = read(&kb);
    let mut staged = doc.clone();
    staged.layout[5][0][1] = Slot::Key(Keycode(0x0000));
    let approved =
        approve(plan(&base, Staged::Document(&staged), &base, &BTreeMap::new()).unwrap());
    let write_at = kb.lock().unwrap().log().len() + 2;
    {
        let mut k = kb.lock().unwrap();
        k.add_fault(Fault::EchoWithoutEffect { at: write_at });
        k.add_fault(Fault::ConcurrentWrite {
            at: write_at + 2,
            change: Change::UnlockInProgress(true),
        });
    }
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::create(&dir.path().join("j"), &approved, &base).unwrap();
    let shape = Image::from_snapshot(&base).unwrap().shape;
    let mut w = DeviceWriter::new(SimTransport::new(kb.clone()), &approved, &shape).unwrap();
    let outcome = execute(&approved, &mut journal, &mut w).unwrap();
    assert!(
        matches!(
            outcome,
            Outcome::Stopped {
                stop: Stop::ReadFailed(_),
                ..
            }
        ),
        "{outcome:?}"
    );
    let mut k = kb.lock().unwrap();
    k.clear_faults();
    k.state_mut().unlock_in_progress = false;
    drop(k);
    let fresh = Image::from_consistent_read(&read(&kb)).unwrap();
    let r = reconcile(&load(&dir.path().join("j")).unwrap(), Ok(&fresh));
    assert_eq!(r.planned[0].1, FieldState::Unchanged);
}

#[test]
fn a_key_holding_qk_boot_is_never_written_over() {
    // The owner's bootloader key: overwriting it would remove the way into
    // BOOTSEL, even with a basic keycode.
    let mut sim = with_trns(&fixture());
    sim.set_keycode(5, 0, 1, 0x7c00);
    let kb = shared(sim);
    let base = read(&kb);
    let mut want = Image::from_snapshot(&base).unwrap();
    want.values.insert(target(), Value::Keycode(KC_TRNS));
    let approved = approve(plan(&base, Staged::Image(&want), &base, &BTreeMap::new()).unwrap());
    assert_eq!(approved.plan().steps[0].op.from, Value::Keycode(0x7c00));
    let before = kb.lock().unwrap().log().len();
    let refused = DeviceWriter::new(
        SimTransport::new(kb.clone()),
        &approved,
        &Image::from_snapshot(&base).unwrap().shape,
    )
    .err()
    .expect("refused");
    assert!(
        refused[0].to_string().contains("needs unlock"),
        "{refused:?}"
    );
    assert_eq!(kb.lock().unwrap().log().len(), before, "nothing was sent");
}

/// Keys on layer 5 and the keycodes written there: basic, layer-tap,
/// modified, QK_MAKE (just past the firmware group) and a number vile has
/// no name for.
const BATCH: &[(u8, u8, u16)] = &[
    (0, 1, KC_F24),
    (0, 2, 0x4104),
    (0, 3, 0x0270),
    (0, 4, 0x7c04),
    (1, 1, 0x7e40),
];

#[test]
fn a_batch_of_any_keycodes_is_written_key_by_key_and_verified() {
    let kb = shared(with_trns(&fixture()));
    let base = read(&kb);
    let mut want = Image::from_snapshot(&base).unwrap();
    for &(row, col, code) in BATCH {
        want.values
            .insert(Field::Key { layer: 5, row, col }, Value::Keycode(code));
    }
    let approved = approve(plan(&base, Staged::Image(&want), &base, &BTreeMap::new()).unwrap());
    assert_eq!(approved.plan().steps.len(), BATCH.len());
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::create(&dir.path().join("j"), &approved, &base).unwrap();
    let shape = Image::from_snapshot(&base).unwrap().shape;
    let mut w = DeviceWriter::new(SimTransport::new(kb.clone()), &approved, &shape).unwrap();
    assert_eq!(
        execute(&approved, &mut journal, &mut w).unwrap(),
        Outcome::Finished
    );
    assert_eq!(writes(&kb), BATCH.len(), "one packet per key");
    let fresh = Image::from_consistent_read(&read(&kb)).unwrap();
    let r = reconcile(&load(&dir.path().join("j")).unwrap(), Ok(&fresh));
    assert!(r.synchronized);
    assert!(r.planned.iter().all(|(_, s)| *s == FieldState::Verified));
    let mut expected = with_trns(&fixture());
    for &(row, col, code) in BATCH {
        expected.set_keycode(5, usize::from(row), usize::from(col), code);
    }
    assert_eq!(kb.lock().unwrap().state(), expected.state());
}
