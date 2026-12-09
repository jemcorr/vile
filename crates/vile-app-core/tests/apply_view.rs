//! Apply sheet texts, keyboard lookup and the progress fold.

use std::path::PathBuf;

use vile_app_core::apply_view::{
    Run, as_apply_error, can_review_again, changes_by_section, counts_text, find_keyboard,
    recovery_step, refusal_title, section_name, unlock_fraction, verdict_outcome,
};
use vile_apply::{
    ApplyError, Change, Counts, ErrorKind, FieldResult, Progress, Section, UnlockKey, Verdict,
};
use vile_plan::Outcome;
use vile_session::DeviceDto;

fn device(path: &str, uid: Option<&str>) -> DeviceDto {
    DeviceDto {
        path: path.to_string(),
        vendor_id: 0x4653,
        product_id: 0x0004,
        product: Some("Corne v4".to_string()),
        serial: Some("vial:f64c2b3c".to_string()),
        uid: uid.map(str::to_string),
        vial_protocol: Some(6),
        error: None,
    }
}

fn poll(counter: u8, max: u8) -> Progress {
    Progress::Poll { counter, max }
}

fn change(field: &str, section: Option<Section>) -> Change {
    Change {
        field: field.to_string(),
        section,
        from: "a".to_string(),
        to: "b".to_string(),
        keycode: true,
        unlock: false,
    }
}

/// vitest: lib/apply.test.ts "apply progress > counts the unlock polls down and notices released keys"
#[test]
fn counts_the_unlock_polls_down_and_notices_released_keys() {
    let mut run = Run::new(2);
    run.fold(poll(50, 50));
    assert!(!run.released);
    assert_eq!(unlock_fraction(&run), 0.0);
    run.fold(poll(40, 50));
    assert!((unlock_fraction(&run) - 0.2).abs() < 1e-9);
    run.fold(poll(50, 50));
    assert!(run.released);
    run.fold(poll(49, 50));
    assert!(!run.released);
    run.fold(Progress::Unlocked);
    assert_eq!(unlock_fraction(&run), 1.0);
    run.fold(Progress::Verified {
        index: 0,
        total: 2,
        field: "layer 0 r0c1".to_string(),
    });
    assert_eq!(run.verified, vec!["layer 0 r0c1".to_string()]);
}

/// vitest: lib/apply.test.ts "apply progress > keeps a typed rejection and wraps anything else as a device error"
#[test]
fn keeps_a_typed_rejection_and_wraps_anything_else_as_a_device_error() {
    let e = ApplyError {
        kind: ErrorKind::Unlocked,
        message: "m".to_string(),
        counts: None,
        journal: None,
    };
    assert_eq!(as_apply_error(Ok(e.clone())), e);
    assert_eq!(
        as_apply_error(Err("The device thread stopped".to_string())),
        ApplyError {
            kind: ErrorKind::Device,
            message: "The device thread stopped".to_string(),
            counts: None,
            journal: None,
        }
    );
}

/// vitest: lib/apply.test.ts "findKeyboard > keeps the keyboard at its path"
#[test]
fn keeps_the_keyboard_at_its_path() {
    let devices = [device("hid:1", Some("1")), device("hid:2", Some("1"))];
    assert_eq!(
        find_keyboard(&devices, "hid:2", Some("1")),
        Some(&devices[1])
    );
}

/// vitest: lib/apply.test.ts "findKeyboard > finds the one keyboard with the UID at a new path"
#[test]
fn finds_the_one_keyboard_with_the_uid_at_a_new_path() {
    let devices = [device("hid:3", Some("2")), device("hid:7", Some("1"))];
    assert_eq!(
        find_keyboard(&devices, "hid:2", Some("1")),
        Some(&devices[1])
    );
}

/// vitest: lib/apply.test.ts "findKeyboard > finds nothing when two keyboards share the UID"
#[test]
fn finds_nothing_when_two_keyboards_share_the_uid() {
    let devices = [device("hid:1", Some("1")), device("hid:7", Some("1"))];
    assert_eq!(find_keyboard(&devices, "hid:2", Some("1")), None);
}

/// vitest: lib/apply.test.ts "findKeyboard > finds nothing without a UID"
#[test]
fn finds_nothing_without_a_uid() {
    let devices = [device("hid:7", None)];
    assert_eq!(find_keyboard(&devices, "hid:2", None), None);
}

/// Not in vitest: the new fold starts from the planned total and keeps it until a Verified event.
#[test]
fn a_new_run_keeps_the_planned_total_until_a_verified_event() {
    let mut run = Run::new(5);
    assert_eq!(run.total, 5);
    run.fold(Progress::Reading);
    assert_eq!(run.total, 5);
    assert!(run.reading);
    run.fold(Progress::Verified {
        index: 0,
        total: 4,
        field: "combo 0".to_string(),
    });
    assert_eq!(run.total, 4);
}

/// Not in vitest: the desktop fields (journal, hold, lock result) fold as the sheet shows them.
#[test]
fn fold_records_journal_hold_and_lock_result() {
    let mut run = Run::new(1);
    run.fold(Progress::Journal {
        dir: PathBuf::from("/tmp/apply-1"),
    });
    assert_eq!(run.journal, Some(PathBuf::from("/tmp/apply-1")));
    run.fold(Progress::Hold {
        keys: vec![UnlockKey {
            row: 0,
            col: 0,
            label: "r0c0 (KC_TAB on layer 0)".to_string(),
        }],
        text: "Hold now".to_string(),
        timeout_s: 30,
    });
    let hold = run.hold.clone().expect("hold is set");
    assert_eq!(hold.keys.len(), 1);
    assert_eq!(hold.text, "Hold now");
    assert_eq!(hold.timeout_s, 30);
    assert!(run.hold_started.is_some());
    run.fold(Progress::Locked {
        error: Some("no reply".to_string()),
    });
    assert_eq!(run.locked, Some(Some("no reply".to_string())));
    run.fold(Progress::Locked { error: None });
    assert_eq!(run.locked, Some(None));
}

/// Not in vitest: a poll after an unseen start with max 0 does not count as a release (TS `run.max > 0`).
#[test]
fn a_first_poll_at_max_is_not_a_release() {
    let mut run = Run::new(0);
    run.fold(poll(0, 0));
    run.fold(poll(5, 5));
    assert!(!run.released);
}

/// Not in vitest: the fraction is 0 with no polls and never goes below 0 when the counter exceeds max, as `apply.ts` computes it.
#[test]
fn unlock_fraction_is_zero_before_any_poll() {
    assert_eq!(unlock_fraction(&Run::new(0)), 0.0);
}

/// Not in vitest: changes group by section in first-seen order, with `None` as its own group.
#[test]
fn changes_group_by_section_in_first_seen_order() {
    let changes = [
        change("a", Some(Section::Combos)),
        change("b", None),
        change("c", Some(Section::Keymap)),
        change("d", Some(Section::Combos)),
    ];
    let groups = changes_by_section(&changes);
    let sections: Vec<Option<Section>> = groups.iter().map(|g| g.section).collect();
    assert_eq!(
        sections,
        vec![Some(Section::Combos), None, Some(Section::Keymap)]
    );
    assert_eq!(groups[0].changes.len(), 2);
    assert_eq!(groups[0].changes[1].field, "d");
}

/// Not in vitest: the sheet's texts for each kind, and which kinds offer a review again.
#[test]
fn refusal_texts_and_review_again_follow_the_kind() {
    assert_eq!(refusal_title(ErrorKind::Noop), "Nothing to write");
    assert_eq!(recovery_step(ErrorKind::Noop), "");
    assert_eq!(
        recovery_step(ErrorKind::Changed),
        "Review again: vile plans against what the keyboard holds now."
    );
    assert!(can_review_again(ErrorKind::Read));
    assert!(!can_review_again(ErrorKind::LockFailed));
    assert_eq!(section_name(Section::Settings), "QMK settings");
}

/// Not in vitest: the count line, with the unlock part only when there are unlocks.
#[test]
fn counts_text_names_unlocks_only_when_there_are_some() {
    let plain = Counts {
        reads: 2,
        writes: 3,
        unlocks: 0,
    };
    assert_eq!(counts_text(plain), "2 reads, 3 writes");
    let unlocking = Counts {
        reads: 2,
        writes: 3,
        unlocks: 201,
    };
    assert_eq!(
        counts_text(unlocking),
        "2 reads, 3 writes, 201 unlock commands"
    );
}

/// Not in vitest: a verdict that is synchronized and locked again has no outcome; a lock error or a
/// non-synchronized verdict has one, with the journal kept.
#[test]
fn verdict_outcome_reports_lock_and_sync_failures() {
    let mut verdict = Verdict {
        fields: Vec::<FieldResult>::new(),
        unplanned: Vec::new(),
        outcome: Outcome::Finished,
        write: Vec::new(),
        relocked: true,
        lock_error: None,
        synchronized: true,
        journal: PathBuf::from("/j/apply-1"),
        counts: Counts {
            reads: 1,
            writes: 1,
            unlocks: 0,
        },
    };
    assert_eq!(verdict_outcome(&verdict), None);
    verdict.synchronized = false;
    let outcome = verdict_outcome(&verdict).expect("not synchronized");
    assert_eq!(outcome.kind, ErrorKind::NotSynchronized);
    assert_eq!(
        outcome.message,
        "not synchronized; do not retry. Keep /j/apply-1: it holds what the keyboard held before this write"
    );
    verdict.lock_error = Some("timeout".to_string());
    let outcome = verdict_outcome(&verdict).expect("lock failed");
    assert_eq!(outcome.kind, ErrorKind::LockFailed);
    assert_eq!(
        outcome.message,
        "the keyboard did not lock again (timeout); replug it before anything else. Keep /j/apply-1: it holds what the keyboard held before this write"
    );
}
