//! Export and compare against the simulated keyboard.
use vile_core::{Document, Keycode, Slot};
use vile_device::protocol::ReadRequest;
use vile_device::{
    Comparison, Connection, Domain, DomainComparison, ReadLimits, Snapshot, compare, read_snapshot,
};
use vile_sim::{Change, Fault, Profile, SimKeyboard, SimTransport, shared};

fn fixture_bytes(name: &str) -> Vec<u8> {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(path).unwrap()
}

fn fixture(name: &str) -> Document {
    Document::from_vil_bytes(&fixture_bytes(name)).unwrap().0
}

fn snapshot(keyboard: SimKeyboard) -> Snapshot {
    let mut t = SimTransport::new(shared(keyboard));
    let connection = Connection {
        backend: "sim".into(),
        ..Connection::default()
    };
    read_snapshot(&mut t, connection, ReadLimits::default()).unwrap()
}

fn owner(doc: &Document) -> SimKeyboard {
    SimKeyboard::from_document(Profile::named("corne-owner"), doc).unwrap()
}

fn status(comparison: &Comparison, domain: Domain) -> &DomainComparison {
    &comparison.domains[&domain]
}

#[test]
fn sim_round_trip_exports_the_seed_file_byte_for_byte() {
    for name in ["corne.vil", "corne_v32.vil"] {
        let snapshot = snapshot(owner(&fixture(name)));
        assert_eq!(snapshot.export().unwrap(), fixture_bytes(name), "{name}");
        let comparison = compare(&snapshot, &fixture(name));
        assert!(comparison.equal(), "{name}: {comparison:?}");
        assert!(comparison.intents.is_empty());
    }
}

#[test]
fn a_changed_key_is_one_difference_and_one_intent() {
    let file = fixture("corne.vil");
    let mut kb = owner(&file);
    // Swap two keys on layer 0: KC_B (0,1) and KC_L (0,2).
    kb.set_keycode(0, 0, 1, 0x000f);
    kb.set_keycode(0, 0, 2, 0x0005);
    let comparison = compare(&snapshot(kb), &file);
    let DomainComparison::Different { changes } = status(&comparison, Domain::Keymap) else {
        panic!("{comparison:?}");
    };
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert!(
        changes.iter().any(|c| c.contains("KC_B -> KC_L")),
        "{changes:?}"
    );
    assert_eq!(comparison.intents.len(), 1, "{:?}", comparison.intents);
    assert!(comparison.intents[0].contains("swapped"));
    for domain in Domain::ALL.into_iter().filter(|d| *d != Domain::Keymap) {
        assert_eq!(
            *status(&comparison, domain),
            DomainComparison::Equal,
            "{domain:?}"
        );
    }
    assert!(!comparison.equal());
}

#[test]
fn capacity_mismatches_are_listed() {
    let file = fixture("corne.vil");
    let mut smaller = file.clone();
    smaller.combo.as_mut().unwrap().truncate(16);
    let comparison = compare(&snapshot(owner(&file)), &smaller);
    assert_eq!(comparison.capacity.len(), 1, "{:?}", comparison.capacity);
    let mismatch = &comparison.capacity[0];
    assert_eq!(
        (mismatch.what.as_str(), mismatch.file, mismatch.device),
        ("combos", 16, 32)
    );
}

#[test]
fn a_section_missing_from_the_file_is_reported() {
    let file = fixture("corne.vil");
    let mut old = file.clone();
    old.alt_repeat_key = None;
    old.key_order
        .retain(|k| *k != vile_core::TopKey::AltRepeatKey);
    let comparison = compare(&snapshot(owner(&file)), &old);
    assert_eq!(
        *status(&comparison, Domain::AltRepeatKey),
        DomainComparison::AbsentInFile
    );
}

#[test]
fn unsupported_features_count_the_file_entries() {
    // A full crkbd-vial keyboard exports 8 tap dances; the reduced firmware
    // of the same board has none.
    let full = snapshot(SimKeyboard::blank(Profile::named("crkbd-vial")));
    let file = Document::from_vil_bytes(&full.export().unwrap()).unwrap().0;
    let reduced = snapshot(SimKeyboard::blank(Profile::named("crkbd-vial-reduced")));
    let comparison = compare(&reduced, &file);
    assert_eq!(
        *status(&comparison, Domain::TapDance),
        DomainComparison::UnsupportedByDevice { file_entries: 8 }
    );
    assert_eq!(
        *status(&comparison, Domain::Combo),
        DomainComparison::UnsupportedByDevice { file_entries: 0 }
    );
    assert_eq!(
        *status(&comparison, Domain::Keymap),
        DomainComparison::Equal
    );
}

#[test]
fn an_inconsistent_snapshot_is_neither_exported_nor_compared_where_it_changed() {
    let file = fixture("corne.vil");
    let mut t = SimTransport::new(shared(owner(&file)));
    read_snapshot(&mut t, Connection::default(), ReadLimits::default()).unwrap();
    let at = 1
        + t.requests()
            .iter()
            .enumerate()
            .filter(|(_, r)| **r == ReadRequest::Identify)
            .nth(2)
            .unwrap()
            .0
        + 1;
    let change = Change::MacroByte {
        offset: 2,
        value: 0x35,
    };
    let snapshot = snapshot(owner(&file).with_fault(Fault::ConcurrentWrite { at, change }));
    assert!(!snapshot.consistent);
    assert!(snapshot.export().unwrap_err().contains("Macros"));
    let comparison = compare(&snapshot, &file);
    assert!(matches!(
        status(&comparison, Domain::Macros),
        DomainComparison::Unreadable { .. }
    ));
    assert_eq!(
        *status(&comparison, Domain::Keymap),
        DomainComparison::Equal
    );
    assert!(comparison.intents.is_empty());
}

#[test]
fn an_undecodable_macro_blocks_export_and_marks_the_domain_unreadable() {
    let file = fixture("corne.vil");
    let mut kb = owner(&file);
    kb.state_mut().macros[1] = 0x09;
    let snapshot = snapshot(kb);
    assert!(snapshot.consistent && !snapshot.is_baseline());
    assert!(snapshot.export().unwrap_err().contains("Macros"));
    let comparison = compare(&snapshot, &file);
    assert!(matches!(
        status(&comparison, Domain::Macros),
        DomainComparison::Unreadable { .. }
    ));
}

#[test]
fn unknown_keycodes_survive_export() {
    let file = fixture("corne.vil");
    let mut kb = owner(&file);
    kb.set_keycode(1, 0, 1, 0x7f7f);
    let exported = snapshot(kb).export().unwrap();
    let reloaded = Document::from_vil_bytes(&exported).unwrap().0;
    assert_eq!(reloaded.layout[1][0][1], Slot::Key(Keycode(0x7f7f)));
}

#[test]
fn comparison_serializes_with_snake_case_statuses() {
    let file = fixture("corne.vil");
    let json = serde_json::to_value(compare(&snapshot(owner(&file)), &file)).unwrap();
    assert_eq!(json["domains"]["keymap"]["status"], "equal");
    assert_eq!(json["domains"]["alt_repeat_key"]["status"], "equal");
}
