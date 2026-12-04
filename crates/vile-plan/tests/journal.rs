//! The recovery journal: durable before the first step, torn lines, refusals.
mod support;
use std::collections::BTreeMap;
use std::io::Write;
use support::*;
use vile_core::{Keycode, Slot};
use vile_plan::{Event, Journal, Staged, load, plan};

fn approved_change() -> (vile_plan::Approved, vile_device::Snapshot) {
    let doc = fixture();
    let snap = snapshot(keyboard(&doc));
    let mut staged = doc.clone();
    staged.layout[0][0][1] = Slot::Key(Keycode(0x14));
    let p = plan(&snap, Staged::Document(&staged), &snap, &BTreeMap::new()).unwrap();
    let digest = p.digest();
    (p.approve(&digest).unwrap(), snap)
}

#[test]
fn creating_a_journal_writes_the_backup_and_the_plan_before_any_event() {
    let (approved, snap) = approved_change();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("apply-1");
    let journal = Journal::create(&path, &approved, &snap).unwrap();
    assert_eq!(journal.written(), 0);
    assert_eq!(
        std::fs::read(path.join("backup.vil")).unwrap(),
        snap.export().unwrap()
    );
    assert_eq!(std::fs::read(path.join("events.jsonl")).unwrap(), b"");
    let record = load(&path).unwrap();
    assert_eq!(&record.header, journal.header());
    assert_eq!(record.header.plan_digest, approved.digest());
    assert_eq!(record.header.before.digest(), approved.plan().fresh_digest);
    let step = &approved.plan().steps[0];
    assert_eq!(record.header.intended.values[&step.op.field], step.op.to);
    assert!(record.events.is_empty() && record.torn.is_none());

    let again = Journal::create(&path, &approved, &snap).unwrap_err();
    assert_eq!(again.kind(), std::io::ErrorKind::AlreadyExists);
}

#[test]
fn a_journal_needs_the_read_the_plan_was_made_from() {
    let (approved, _) = approved_change();
    let mut other = fixture();
    other.layout[0][0][2] = Slot::Key(Keycode(0x04));
    let snap = snapshot(keyboard(&other));
    let dir = tempfile::tempdir().unwrap();
    let error = Journal::create(dir.path(), &approved, &snap).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("not the one the plan was made from")
    );
    assert!(!dir.path().join("plan.json").exists());
}

#[test]
fn events_are_appended_in_order_and_a_torn_line_is_reported_not_trusted() {
    let (approved, snap) = approved_change();
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::create(dir.path(), &approved, &snap).unwrap();
    journal.append(&Event::Intent { step: 0 }).unwrap();
    journal.append(&Event::Verified { step: 0 }).unwrap();
    journal.append(&Event::Intent { step: 1 }).unwrap();
    drop(journal);
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(dir.path().join("events.jsonl"))
        .unwrap();
    file.write_all(br#"{"event":"verif"#).unwrap();
    let record = load(dir.path()).unwrap();
    assert_eq!(
        record.events,
        vec![
            Event::Intent { step: 0 },
            Event::Verified { step: 0 },
            Event::Intent { step: 1 }
        ]
    );
    assert_eq!(record.torn, Some(15));
    assert_eq!(record.in_flight(), vec![1]);
    assert!(!record.finished());

    file.write_all(b"\n").unwrap();
    let error = load(dir.path()).unwrap_err();
    assert!(error.to_string().contains("journal line 4"), "{error}");
}

#[test]
fn a_tampered_plan_is_refused() {
    let (approved, snap) = approved_change();
    let dir = tempfile::tempdir().unwrap();
    Journal::create(dir.path(), &approved, &snap).unwrap();
    let path = dir.path().join("plan.json");
    let text =
        std::fs::read_to_string(&path)
            .unwrap()
            .replacen("\"value\": 20", "\"value\": 21", 1);
    std::fs::write(&path, text).unwrap();
    let error = load(dir.path()).unwrap_err();
    assert!(
        error.to_string().contains("does not match its digest"),
        "{error}"
    );
}

#[test]
fn a_backup_that_is_not_the_plans_read_is_refused() {
    let (approved, snap) = approved_change();
    let dir = tempfile::tempdir().unwrap();
    Journal::create(dir.path(), &approved, &snap).unwrap();
    let path = dir.path().join("plan.json");
    let mut header: vile_plan::Header =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let field = vile_plan::Field::Key {
        layer: 9,
        row: 0,
        col: 1,
    };
    header
        .before
        .values
        .insert(field, vile_plan::Value::Keycode(0x5aa5));
    std::fs::write(&path, serde_json::to_vec(&header).unwrap()).unwrap();
    let error = load(dir.path()).unwrap_err();
    assert!(
        error.to_string().contains("backup does not match its plan"),
        "{error}"
    );
}

#[test]
fn a_field_only_the_fresh_read_holds_is_an_unplanned_change() {
    let (approved, snap) = approved_change();
    let dir = tempfile::tempdir().unwrap();
    Journal::create(dir.path(), &approved, &snap).unwrap();
    let mut record = load(dir.path()).unwrap();
    let field = vile_plan::Field::Key {
        layer: 9,
        row: 0,
        col: 1,
    };
    record.header.before.values.remove(&field);
    let fresh = vile_plan::Image::from_snapshot(&snap).unwrap();
    let rec = vile_plan::reconcile(&record, Ok(&fresh));
    assert_eq!(rec.unplanned_changes, vec![field]);
}

/// A replug gives the keyboard a new HID path; the journal's reconcile and
/// restore still take it for the same keyboard, and another serial is not.
#[test]
fn a_journal_is_bound_to_the_keyboard_not_its_hid_path() {
    let (approved, snap) = approved_change();
    let dir = tempfile::tempdir().unwrap();
    Journal::create(dir.path(), &approved, &snap).unwrap();
    let record = load(dir.path()).unwrap();
    let mut staged = fixture();
    staged.layout[0][0][1] = Slot::Key(Keycode(0x14));
    let read_as = |connection: vile_device::Connection| {
        let mut t = vile_sim::SimTransport::new(vile_sim::shared(keyboard(&staged)));
        vile_device::read_snapshot(&mut t, connection, Default::default()).unwrap()
    };
    let replugged = read_as(vile_device::Connection {
        path: Some("DevSrvsID:4295054902".into()),
        ..connection()
    });
    let image = vile_plan::Image::from_snapshot(&replugged).unwrap();
    let rec = vile_plan::reconcile(&record, Ok(&image));
    assert!(rec.synchronized, "{rec:?}");
    let restore = vile_plan::restore(&record, &replugged).unwrap();
    assert_eq!(restore.steps.len(), 1);

    let other = read_as(vile_device::Connection {
        serial: Some("vial:00000000".into()),
        ..connection()
    });
    let image = vile_plan::Image::from_snapshot(&other).unwrap();
    assert!(!vile_plan::reconcile(&record, Ok(&image)).synchronized);
    assert!(matches!(
        vile_plan::restore(&record, &other),
        Err(vile_plan::PlanError::DeviceChanged(why)) if why.starts_with("connection")
    ));
}
