//! The shared apply flow on simulated keyboards: review, approve, unlock,
//! refusals and recovery verdicts.
use std::path::PathBuf;

use vile_apply::{
    ErrorKind, Progress, Request, Section, Target, UnlockMode, approve_on_worker, review,
    review_on_worker,
};
use vile_core::{Document, Keycode, Slot};
use vile_device::write::QK_BOOT;
use vile_sim::{Fault, Profile, SharedKeyboard, SimBackend, SimKeyboard, shared};

fn fixture() -> Document {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    Document::load(&path).unwrap().0
}

fn keyboard(doc: &Document) -> SharedKeyboard {
    shared(SimKeyboard::from_document(Profile::named("corne-owner"), doc).unwrap())
}

fn backend(keyboard: &SharedKeyboard) -> SimBackend {
    let mut backend = SimBackend::new();
    backend.add(keyboard.clone());
    backend
}

fn writes(keyboard: &SharedKeyboard) -> usize {
    keyboard
        .lock()
        .unwrap()
        .log()
        .iter()
        .filter(|p| vile_device::write::is_write_payload(p))
        .count()
}

/// The fixture with L0 r0c1 KC_L, combo 4 F21 + F22 -> F23 and QMK
/// setting 19 at 81.
fn edited() -> Document {
    let mut doc = fixture();
    doc.layout[0][0][1] = Slot::Key(Keycode(0x000f));
    let combos = doc.combo.as_mut().unwrap();
    combos[4].keys = [Keycode(0x0070), Keycode(0x0071), Keycode(0), Keycode(0)];
    combos[4].output = Keycode(0x0072);
    let settings = doc.settings.as_mut().unwrap();
    settings.iter_mut().find(|s| s.qsid == "19").unwrap().value = 81;
    doc
}

fn request(doc: Document, sections: &[Section]) -> Request {
    Request {
        path: None,
        target: Target::Document {
            doc: Box::new(doc),
            label: "the open layout".into(),
            sections: sections.to_vec(),
        },
        unlock: UnlockMode::Auto,
    }
}

#[test]
fn a_review_lists_each_change_by_section_and_sends_no_write() {
    let kb = keyboard(&fixture());
    let doc = edited();
    let mut events = Vec::new();
    let reviewed = review(
        &mut backend(&kb),
        &request(doc.clone(), &Section::present_in(&doc)),
        &mut |e| events.push(e),
    )
    .unwrap();
    let r = reviewed.review();
    assert!(!r.noop && r.blocked.is_none() && r.unlock.is_none());
    assert_eq!(r.conflicts, 0);
    let lines: Vec<String> = r.changes.iter().map(ToString::to_string).collect();
    assert!(
        lines.contains(&"Change: layer 0 r0c1: KC_B -> KC_L".to_string()),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("[KC_F21 + KC_F22] -> KC_F23")),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.ends_with(": 80  =>  81")),
        "{lines:?}"
    );
    let sections: Vec<(Section, usize)> =
        r.sections.iter().map(|s| (s.section, s.changes)).collect();
    assert_eq!(
        sections,
        [
            (Section::Keymap, 1),
            (Section::Combos, 1),
            (Section::Settings, 1)
        ]
    );
    assert_eq!(r.digest.len(), 64);
    assert!(matches!(events[0], Progress::Scope { .. }));
    assert_eq!(r.counts.writes, 0);
    assert_eq!(writes(&kb), 0);
}

#[test]
fn unticked_sections_are_not_planned() {
    let kb = keyboard(&fixture());
    let reviewed = review(
        &mut backend(&kb),
        &request(edited(), &[Section::Combos]),
        &mut |_| {},
    )
    .unwrap();
    let r = reviewed.review();
    assert_eq!(r.changes.len(), 1);
    assert_eq!(r.changes[0].section, Some(Section::Combos));
}

#[test]
fn an_approval_writes_reads_back_and_synchronizes() {
    let kb = keyboard(&fixture());
    let mut backend = backend(&kb);
    let req = request(edited(), &Section::ALL);
    let digest = review(&mut backend, &req, &mut |_| {})
        .unwrap()
        .into_review()
        .digest;
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("journal");
    let mut events = Vec::new();
    let verdict = review(&mut backend, &req, &mut |e| events.push(e))
        .unwrap()
        .approve(&digest, &journal, &mut |e| events.push(e))
        .unwrap();
    assert!(verdict.synchronized, "{verdict:?}");
    assert_eq!(
        verdict.result().unwrap(),
        "Synchronized: the keyboard holds the intended value."
    );
    assert_eq!(verdict.counts.writes, 3);
    assert_eq!(writes(&kb), 3);
    assert!(!verdict.relocked);
    assert!(verdict.fields.iter().all(|f| f.state == "verified"));
    let verified: Vec<usize> = events
        .iter()
        .filter_map(|e| match e {
            Progress::Verified { index, total, .. } => {
                assert_eq!(*total, 3);
                Some(*index)
            }
            _ => None,
        })
        .collect();
    assert_eq!(verified, [0, 1, 2]);
    assert!(events.contains(&Progress::Journal {
        dir: journal.clone()
    }));
    assert!(events.contains(&Progress::Reading));
    assert!(journal.join("plan.json").exists());
    // The keyboard now holds the layout: a second review plans nothing.
    let again = review(&mut backend, &req, &mut |_| {}).unwrap();
    assert!(again.review().noop);
    let error = again.approve("x", &dir.path().join("j2"), &mut |_| {});
    assert_eq!(error.unwrap_err().kind, ErrorKind::Noop);
}

#[test]
fn another_digest_writes_nothing() {
    let kb = keyboard(&fixture());
    let dir = tempfile::tempdir().unwrap();
    let error = review(
        &mut backend(&kb),
        &request(edited(), &Section::ALL),
        &mut |_| {},
    )
    .unwrap()
    .approve(&"0".repeat(64), &dir.path().join("j"), &mut |_| {})
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Changed);
    assert!(
        error.message.contains("changed since the review"),
        "{error}"
    );
    assert_eq!(writes(&kb), 0);
    assert!(!dir.path().join("j").exists());
}

#[test]
fn an_unlocked_keyboard_and_another_keyboards_layout_are_refused() {
    let kb = keyboard(&fixture());
    kb.lock().unwrap().state_mut().unlocked = true;
    let Err(error) = review(
        &mut backend(&kb),
        &request(edited(), &Section::ALL),
        &mut |_| {},
    ) else {
        panic!("an unlocked keyboard was reviewed");
    };
    assert_eq!(error.kind, ErrorKind::Unlocked);
    assert!(error.message.contains("replug it to relock it"));

    let kb = keyboard(&fixture());
    let mut other = edited();
    other.uid += 1;
    let Err(error) = review(
        &mut backend(&kb),
        &request(other, &Section::ALL),
        &mut |_| {},
    ) else {
        panic!("another keyboard's layout was reviewed");
    };
    assert_eq!(error.kind, ErrorKind::OtherKeyboard);
    assert!(error.message.contains("not this keyboard"), "{error}");
    assert_eq!(writes(&kb), 0);
}

fn with_boot_key() -> Document {
    let mut doc = fixture();
    doc.layout[6][0][0] = Slot::Key(Keycode(QK_BOOT));
    doc
}

#[test]
fn a_firmware_keycode_unlocks_writes_and_locks_again() {
    let kb = keyboard(&fixture());
    kb.lock().unwrap().hold_unlock_keys(true);
    let mut backend = backend(&kb);
    let req = request(with_boot_key(), &[Section::Keymap]);
    let r = review(&mut backend, &req, &mut |_| {})
        .unwrap()
        .into_review();
    let note = r.unlock.expect("an unlock note");
    assert_eq!(note.steps, ["layer 6 r0c0"]);
    let keys: Vec<(u8, u8)> = note.keys.iter().map(|k| (k.row, k.col)).collect();
    assert_eq!(keys, [(0, 0), (0, 1)]);
    assert!(note.keys_text.contains(" and "), "{}", note.keys_text);
    assert!(r.changes[0].unlock);
    let dir = tempfile::tempdir().unwrap();
    let mut events = Vec::new();
    let verdict = review(&mut backend, &req, &mut |_| {})
        .unwrap()
        .approve(&r.digest, &dir.path().join("j"), &mut |e| events.push(e))
        .unwrap();
    assert!(verdict.synchronized && verdict.relocked && verdict.lock_error.is_none());
    assert!(matches!(events[1], Progress::Hold { timeout_s: 30, .. }));
    assert!(events.iter().any(|e| matches!(
        e,
        Progress::Poll {
            counter: 0,
            max: 50
        }
    )));
    let order: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            Progress::Unlocked => Some("unlocked"),
            Progress::Verified { .. } => Some("verified"),
            Progress::Locked { error: None } => Some("locked"),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["unlocked", "verified", "locked"]);
    assert!(!kb.lock().unwrap().state().unlocked);
}

#[test]
fn an_unlock_without_the_keys_times_out_and_writes_nothing() {
    let kb = keyboard(&fixture());
    let mut backend = backend(&kb);
    let req = request(with_boot_key(), &[Section::Keymap]);
    let digest = review(&mut backend, &req, &mut |_| {})
        .unwrap()
        .into_review()
        .digest;
    let dir = tempfile::tempdir().unwrap();
    let error = review(&mut backend, &req, &mut |_| {})
        .unwrap()
        .approve(&digest, &dir.path().join("j"), &mut |_| {})
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::UnlockTimedOut);
    assert!(error.message.contains("replug it"), "{error}");
    assert!(error.counts.unwrap().unlocks > 0);
    assert_eq!(error.counts.unwrap().writes, 0);
    assert_eq!(error.journal, Some(dir.path().join("j")));
    // Nothing but unlock commands was sent: the plan is still to do.
    kb.lock().unwrap().reboot();
    let again = review(&mut backend, &req, &mut |_| {}).unwrap();
    assert_eq!(again.review().digest, digest);
}

#[test]
fn a_firmware_keycode_without_unlock_is_blocked_at_review() {
    let kb = keyboard(&fixture());
    let mut req = request(with_boot_key(), &[Section::Keymap]);
    req.unlock = UnlockMode::Never;
    let reviewed = review(&mut backend(&kb), &req, &mut |_| {}).unwrap();
    let blocked = reviewed.review().blocked.clone().expect("blocked");
    assert_eq!(blocked.kind, ErrorKind::Refused);
    assert!(blocked.message.contains("needs unlock"), "{blocked}");
    let dir = tempfile::tempdir().unwrap();
    let digest = reviewed.review().digest.clone();
    let error = reviewed
        .approve(&digest, &dir.path().join("j"), &mut |_| {})
        .unwrap_err();
    assert_eq!(error, blocked);
    assert_eq!(writes(&kb), 0);
}

#[test]
fn a_stopped_write_is_not_synchronized_and_keeps_the_journal() {
    let req = request(edited(), &Section::ALL);
    // Find the first write of a clean run, then fault it on a new keyboard.
    let clean = keyboard(&fixture());
    let mut backend_clean = backend(&clean);
    let digest = review(&mut backend_clean, &req, &mut |_| {})
        .unwrap()
        .into_review()
        .digest;
    let before = clean.lock().unwrap().log().len();
    let dir = tempfile::tempdir().unwrap();
    review(&mut backend_clean, &req, &mut |_| {})
        .unwrap()
        .approve(&digest, &dir.path().join("clean"), &mut |_| {})
        .unwrap();
    let at = clean.lock().unwrap().log()[before..]
        .iter()
        .position(vile_device::write::is_write_payload)
        .unwrap()
        + 1;

    let kb = keyboard(&fixture());
    let mut backend = backend(&kb);
    let digest = review(&mut backend, &req, &mut |_| {})
        .unwrap()
        .into_review()
        .digest;
    let offset = kb.lock().unwrap().log().len();
    kb.lock()
        .unwrap()
        .add_fault(Fault::EchoWithoutEffect { at: offset + at });
    let journal = dir.path().join("faulted");
    let verdict = review(&mut backend, &req, &mut |_| {})
        .unwrap()
        .approve(&digest, &journal, &mut |_| {})
        .unwrap();
    assert!(!verdict.synchronized);
    assert!(
        verdict.write[0].starts_with("Write: stopped at step 1: "),
        "{:?}",
        verdict.write
    );
    let error = verdict.result().unwrap_err();
    assert_eq!(error.kind, ErrorKind::NotSynchronized);
    assert!(error.message.contains("do not retry"));
    assert!(
        error
            .message
            .contains("it holds what the keyboard held before this write"),
        "{}",
        error.message
    );
    assert_eq!(error.journal, Some(journal.clone()));
    assert!(journal.join("events.jsonl").exists());
}

#[test]
fn present_sections_follow_the_document() {
    let mut doc = fixture();
    assert_eq!(Section::present_in(&doc), Section::ALL);
    doc.combo = None;
    doc.settings = None;
    assert_eq!(
        Section::present_in(&doc),
        [
            Section::Keymap,
            Section::TapDance,
            Section::KeyOverrides,
            Section::AltRepeatKeys,
            Section::Encoders,
            Section::LayoutOptions,
            Section::Macros
        ]
    );
}

#[test]
fn the_device_thread_runs_review_and_approve() {
    let kb = keyboard(&fixture());
    let installed = kb.clone();
    vile_device::worker::install(Box::new(move || {
        let mut backend = SimBackend::new();
        backend.add(installed.clone());
        Ok(Box::new(backend))
    }))
    .unwrap();
    let req = request(edited(), &[Section::Keymap]);
    let r = review_on_worker(req.clone()).unwrap();
    assert_eq!(r.changes.len(), 1);
    let dir = tempfile::tempdir().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let verdict = approve_on_worker(
        req,
        r.digest,
        dir.path().join("j"),
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    assert!(verdict.synchronized);
    assert!(
        rx.try_iter()
            .any(|e| matches!(e, Progress::Verified { .. }))
    );
    assert_eq!(writes(&kb), 1);
    // The thread has started: another backend is refused.
    assert!(vile_device::worker::install(Box::new(|| Err("late".into()))).is_err());
}

#[test]
fn the_app_receives_camel_case_json() {
    let hold = serde_json::to_value(Progress::Hold {
        keys: vec![vile_apply::UnlockKey {
            row: 0,
            col: 1,
            label: "r0c1".into(),
        }],
        text: "r0c1".into(),
        timeout_s: 30,
    })
    .unwrap();
    assert_eq!(
        hold,
        serde_json::json!({"event": "hold", "keys": [{"row": 0, "col": 1, "label": "r0c1"}], "text": "r0c1", "timeoutS": 30})
    );
    let kb = keyboard(&fixture());
    let review = review(
        &mut backend(&kb),
        &request(edited(), &Section::ALL),
        &mut |_| {},
    )
    .unwrap()
    .into_review();
    let json = serde_json::to_value(&review).unwrap();
    assert_eq!(
        json["sections"][0],
        serde_json::json!({"section": "keymap", "changes": 1})
    );
    assert_eq!(json["changes"][0]["keycode"], false);
    assert_eq!(json["device"]["path"], "sim:0");
    assert!(json["blocked"].is_null() && json["unlock"].is_null());
    let error =
        serde_json::to_value(vile_apply::ApplyError::new(ErrorKind::UnlockTimedOut, "m")).unwrap();
    assert_eq!(error["kind"], "unlock_timed_out");
}

/// The simulator listed under a HID path that changes on every replug, as
/// macOS does; the serial stays.
struct Replugged {
    inner: SimBackend,
    path: String,
}

impl vile_device::DeviceBackend for Replugged {
    fn name(&self) -> &'static str {
        "sim"
    }
    fn list(&mut self) -> Result<Vec<vile_device::DeviceDescriptor>, String> {
        let mut list = self.inner.list()?;
        list[0].path = self.path.clone();
        Ok(list)
    }
    fn open(&mut self, path: &str) -> Result<Box<dyn vile_device::ReadTransport>, String> {
        assert_eq!(path, self.path);
        self.inner.open("sim:0")
    }
    fn open_writer(
        &mut self,
        path: &str,
    ) -> Result<Box<dyn vile_device::write::ReadWrite>, String> {
        assert_eq!(path, self.path);
        self.inner.open_writer("sim:0")
    }
}

fn replugged(kb: &SharedKeyboard, n: u32) -> Replugged {
    Replugged {
        inner: backend(kb),
        path: format!("DevSrvsID:{n}"),
    }
}

#[test]
fn a_replug_between_review_approve_and_restore_is_the_same_keyboard() {
    let kb = keyboard(&fixture());
    let req = request(edited(), &[Section::Keymap]);
    let digest = review(&mut replugged(&kb, 1), &req, &mut |_| {})
        .unwrap()
        .review()
        .digest
        .clone();
    // Approved after a replug: same plan, same digest.
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("j");
    let verdict = review(&mut replugged(&kb, 2), &req, &mut |_| {})
        .unwrap()
        .approve(&digest, &journal, &mut |_| {})
        .unwrap();
    assert!(verdict.synchronized);
    // Restored after another replug.
    let restore = Request {
        path: None,
        target: Target::Journal {
            dir: journal.clone(),
        },
        unlock: UnlockMode::Auto,
    };
    let reviewed = review(&mut replugged(&kb, 3), &restore, &mut |_| {}).unwrap();
    assert_eq!(reviewed.review().changes.len(), 1);
    let digest = reviewed.review().digest.clone();
    let verdict = reviewed
        .approve(&digest, &dir.path().join("r"), &mut |_| {})
        .unwrap();
    assert!(verdict.synchronized);
    assert_eq!(
        kb.lock().unwrap().state(),
        keyboard(&fixture()).lock().unwrap().state()
    );
}

#[test]
fn a_restore_on_another_keyboard_is_refused() {
    let kb = keyboard(&fixture());
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("j");
    let reviewed = review(
        &mut backend(&kb),
        &request(edited(), &[Section::Keymap]),
        &mut |_| {},
    )
    .unwrap();
    let digest = reviewed.review().digest.clone();
    reviewed.approve(&digest, &journal, &mut |_| {}).unwrap();
    // A second simulator. The simulator gives each keyboard its own serial;
    // real Vial boards all report `vial:f64c2b3c`, so two boards with one
    // firmware are not told apart (see `vile device restore --help`).
    let other = keyboard(&fixture());
    let mut two = SimBackend::new();
    two.add(keyboard(&fixture()));
    two.add(other);
    let error = review(
        &mut two,
        &Request {
            path: Some("sim:1".into()),
            target: Target::Journal { dir: journal },
            unlock: UnlockMode::Auto,
        },
        &mut |_| {},
    )
    .err()
    .expect("refused");
    assert!(
        error.message.contains("connection was"),
        "{}",
        error.message
    );
}
