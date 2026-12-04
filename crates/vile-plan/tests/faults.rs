//! Every fault at every step boundary: each planned field is classified,
//! the classification agrees with what the keyboard stores, and ambiguity
//! stops the plan.
mod support;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use support::*;
use vile_core::{Document, Keycode, MacroAction, Slot};
use vile_device::{ReadLimits, read_snapshot};
use vile_plan::{
    Field, FieldState, Image, Journal, Outcome, Staged, Stop, Value, execute, load, plan, reconcile,
};
use vile_sim::{SharedKeyboard, SimTransport, shared};

/// Changes in every kind of field, with content that keys newly refer to.
fn staged(base: &Document) -> Document {
    let mut d = base.clone();
    d.macros[1].actions = vec![MacroAction::Text("hi".into())];
    d.tap_dance.as_mut().unwrap()[0].on_tap = Keycode(0x04);
    d.settings.as_mut().unwrap()[0].value = 5;
    d.layout_options = 1;
    d.combo.as_mut().unwrap()[4].output = Keycode(0x7701);
    d.encoder_layout.as_mut().unwrap()[0][0][0] = Slot::Key(Keycode(0x04));
    d.layout[0][0][1] = Slot::Key(Keycode(0x5700));
    d.layout[0][0][2] = Slot::Key(Keycode(0x7701));
    d
}

fn read(kb: &SharedKeyboard) -> vile_device::Snapshot {
    let mut t = SimTransport::new(kb.clone());
    read_snapshot(&mut t, connection(), ReadLimits::default()).unwrap()
}

struct Run {
    steps: Vec<(Field, Value, Value)>,
    outcome: Option<Outcome>,
    applied: usize,
    record: vile_plan::Record,
    reconciliation: vile_plan::Reconciliation,
    keyboard: SharedKeyboard,
}

fn run(fault: Option<(usize, StepFault)>) -> Run {
    let base = fixture();
    let kb = shared(keyboard(&base));
    let snap = read(&kb);
    let p = plan(
        &snap,
        Staged::Document(&staged(&base)),
        &snap,
        &BTreeMap::new(),
    )
    .unwrap();
    let digest = p.digest();
    let approved = p.approve(&digest).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::create(dir.path(), &approved, &snap).unwrap();
    let mut target = FaultTarget::new(kb.clone(), fault);
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        execute(&approved, &mut journal, &mut target).unwrap()
    }))
    .ok();
    drop(journal);
    // After a crash or a stop: reload the journal and read the keyboard.
    let record = load(dir.path()).unwrap();
    let fresh = Image::from_consistent_read(&read(&kb)).unwrap();
    let reconciliation = reconcile(&record, Ok(&fresh));
    Run {
        steps: approved
            .plan()
            .steps
            .iter()
            .map(|s| (s.op.field, s.op.from.clone(), s.op.to.clone()))
            .collect(),
        outcome,
        applied: target.applied,
        record,
        reconciliation,
        keyboard: kb,
    }
}

#[test]
fn the_scenario_covers_every_kind_of_field_in_dependency_order() {
    let r = run(None);
    let fields: Vec<Field> = r.steps.iter().map(|s| s.0).collect();
    assert_eq!(
        fields,
        vec![
            // Macros off, one chunk, macros on (vile_plan::macros).
            Field::Macros,
            Field::Macros,
            Field::Macros,
            Field::TapDance { index: 0 },
            Field::Setting { qsid: 1 },
            Field::LayoutOptions,
            Field::Combo { index: 4 },
            Field::Encoder {
                layer: 0,
                index: 0,
                direction: 0
            },
            Field::Key {
                layer: 0,
                row: 0,
                col: 1
            },
            Field::Key {
                layer: 0,
                row: 0,
                col: 2
            },
        ]
    );
    assert_eq!(r.outcome, Some(Outcome::Finished));
    assert!(r.record.finished());
    assert!(r.reconciliation.synchronized);
    // A fresh read of the keyboard now equals the staged document.
    let snap = read(&r.keyboard);
    assert_eq!(snap.decoded.document, staged(&fixture()));
}

#[test]
fn every_fault_at_every_step_is_classified_and_stops_the_plan() {
    let steps = run(None).steps.len();
    let mut cases = 0;
    for k in 0..steps {
        for fault in StepFault::ALL {
            let r = run(Some((k, fault.clone())));
            let label = format!("{fault:?} at step {k}");
            cases += 1;

            // The outcome stops at k, except a writer elsewhere, which the
            // steps cannot see and the reconciliation reports.
            let continues = fault == StepFault::ConcurrentElsewhere;
            match (&fault, &r.outcome) {
                (StepFault::CrashBefore | StepFault::CrashAfter, None) => {}
                (StepFault::ConcurrentElsewhere, Some(Outcome::Finished)) => {}
                (_, Some(Outcome::Stopped { step, stop })) => {
                    assert_eq!(*step, k, "{label}");
                    let expected = match fault {
                        StepFault::EchoWithoutWrite => matches!(stop, Stop::EchoWithoutWrite),
                        StepFault::Overwritten => matches!(stop, Stop::Divergent(_)),
                        StepFault::ReadFails => matches!(stop, Stop::ReadFailed(_)),
                        _ => matches!(stop, Stop::SendFailed(_)),
                    };
                    assert!(expected, "{label}: {stop:?}");
                }
                (_, other) => panic!("{label}: {other:?}"),
            }
            assert_eq!(r.applied, if continues { steps } else { k + 1 }, "{label}");

            // Every planned field is classified once, as the store says,
            // from its first step's old value to its last step's new one.
            let rec = &r.reconciliation;
            let mut spans: Vec<(Field, Value, Value, usize, usize)> = Vec::new();
            for (i, (field, from, to)) in r.steps.iter().enumerate() {
                match spans.iter_mut().find(|s| s.0 == *field) {
                    Some(span) => {
                        span.2 = to.clone();
                        span.4 = i;
                    }
                    None => spans.push((*field, from.clone(), to.clone(), i, i)),
                }
            }
            assert_eq!(rec.planned.len(), spans.len(), "{label}");
            // The last step whose write landed.
            let landed = if fault.lands() {
                k as isize
            } else {
                k as isize - 1
            };
            let kb = r.keyboard.lock().unwrap();
            for (i, ((field, from, to, first, last), (classified, state))) in
                spans.iter().zip(&rec.planned).enumerate()
            {
                let (first, last) = (*first as isize, *last as isize);
                assert_eq!(field, classified);
                let now = stored(&kb, *field);
                let truth = if now == *to {
                    FieldState::Verified
                } else if now == *from {
                    FieldState::Unchanged
                } else {
                    FieldState::Divergent(now.clone())
                };
                assert_eq!(*state, truth, "{label}: step {i}");
                let k = k as isize;
                let expected = if last < k || continues {
                    FieldState::Verified
                } else if first > k {
                    FieldState::Unchanged
                } else if fault == StepFault::Overwritten {
                    FieldState::Divergent(now.clone())
                } else if landed >= last {
                    FieldState::Verified
                } else if landed < first {
                    FieldState::Unchanged
                } else {
                    // Partway through the macro buffer's steps.
                    FieldState::Divergent(now.clone())
                };
                assert_eq!(*state, expected, "{label}: step {i}");
            }
            let crashed = matches!(fault, StepFault::CrashBefore | StepFault::CrashAfter);
            assert_eq!(
                rec.in_flight,
                if crashed { vec![k] } else { vec![] },
                "{label}"
            );
            assert_eq!(
                rec.unplanned_changes,
                if continues {
                    vec![Field::Key {
                        layer: 9,
                        row: 0,
                        col: 1,
                    }]
                } else {
                    vec![]
                },
                "{label}"
            );
            // A write that landed on the last step leaves the keyboard as
            // intended even though the step itself was ambiguous.
            let last_landed =
                k == steps - 1 && fault.lands() && fault != StepFault::Overwritten && !continues;
            assert_eq!(rec.synchronized, last_landed, "{label}");
            assert!(!rec.torn, "{label}");
        }
    }
    assert_eq!(cases, steps * StepFault::ALL.len());
}

#[test]
fn an_unreadable_or_different_keyboard_leaves_every_field_unknown() {
    let r = run(Some((3, StepFault::Disconnect)));
    let rec = reconcile(&r.record, Err("the keyboard disconnected".into()));
    assert!(
        rec.planned
            .iter()
            .all(|(_, s)| matches!(s, FieldState::Unknown(_)))
    );
    assert!(!rec.synchronized);

    let mut t = SimTransport::new(r.keyboard.clone());
    let elsewhere = read_snapshot(
        &mut t,
        vile_device::Connection {
            serial: Some("vial:00000000".into()),
            ..connection()
        },
        ReadLimits::default(),
    )
    .unwrap();
    let rec = reconcile(&r.record, Ok(&Image::from_snapshot(&elsewhere).unwrap()));
    assert!(matches!(&rec.planned[0].1, FieldState::Unknown(why) if why.contains("another")));
}

#[test]
fn a_journal_is_never_run_twice_and_a_no_op_plan_sends_nothing() {
    let doc = fixture();
    let kb = shared(keyboard(&doc));
    let snap = read(&kb);
    let p = plan(&snap, Staged::Document(&doc), &snap, &BTreeMap::new()).unwrap();
    assert!(p.is_noop());
    let digest = p.digest();
    let approved = p.approve(&digest).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::create(dir.path(), &approved, &snap).unwrap();
    let mut target = FaultTarget::new(kb.clone(), None);
    assert_eq!(
        execute(&approved, &mut journal, &mut target).unwrap(),
        Outcome::Finished
    );
    assert_eq!(target.applied, 0);
    let again = execute(&approved, &mut journal, &mut target).unwrap_err();
    assert!(again.to_string().contains("already ran"));

    // A journal for another plan is refused.
    let mut staged = doc.clone();
    staged.layout[0][0][1] = Slot::Key(Keycode(0x14));
    let other = plan(&snap, Staged::Document(&staged), &snap, &BTreeMap::new()).unwrap();
    let other_digest = other.digest();
    let other = other.approve(&other_digest).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::create(dir.path(), &approved, &snap).unwrap();
    let error = execute(&other, &mut journal, &mut target).unwrap_err();
    assert!(error.to_string().contains("another plan"));
    assert_eq!(target.applied, 0);
}
