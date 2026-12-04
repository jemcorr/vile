//! The single-key cycle the first Corne write follows, on the harness, with
//! the write going through vial-qmk's own `raw_hid_receive` handler:
//! backup, plan, approve, journal, write, read back, reconnect, reboot,
//! restore, and an untouched baseline. The key is layer 5 r0c1, KC_TRNS to
//! KC_F24, as in the first runbook. Then the batch cycle of the batch
//! runbook ([`BATCH`]), with an interruption at every step boundary.
#![cfg_attr(
    vile_fw_unavailable,
    allow(
        dead_code,
        unused_imports,
        unused_mut,
        unused_variables,
        clippy::needless_return
    )
)]
use std::collections::BTreeMap;
use vile_core::{Document, Keycode, Slot};
use vile_device::{Connection, ReadLimits, Snapshot, read_snapshot};
use vile_plan::{Approved, Image, Plan, Staged};
use vile_sim::{Profile, SimKeyboard, SimState};

const KC_F24: u16 = 0x0073;

fn harness_missing() -> bool {
    match vile_fw::unavailable() {
        None => false,
        Some(reason) => {
            assert!(
                std::env::var_os("VILE_FW_REQUIRED").is_none(),
                "VILE_FW_REQUIRED is set but the harness is unavailable: {reason}"
            );
            eprintln!("skipped: vile-fw harness unavailable: {reason}");
            true
        }
    }
}

fn fixture() -> Document {
    let path = format!(
        "{}/../../tests/fixtures/corne.vil",
        env!("CARGO_MANIFEST_DIR")
    );
    Document::from_vil_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .0
}

fn connection() -> Connection {
    Connection {
        backend: "harness".into(),
        path: Some("corne-owner".into()),
        ..Connection::default()
    }
}

/// The fixture as the owner's Corne stores it: KC_TRNS at every matrix
/// position outside the layout.
fn owner_state() -> SimState {
    owner_keyboard().state().clone()
}

fn owner_keyboard() -> SimKeyboard {
    let doc = fixture();
    let profile = Profile::named("corne-owner");
    let shape = vile_core::geometry::definition_shape(
        &serde_json::from_slice(&profile.definition).unwrap(),
    )
    .unwrap();
    let mut kb = SimKeyboard::from_document(profile, &doc).unwrap();
    for layer in 0..doc.layer_count() {
        for r in 0..shape.rows {
            for c in 0..shape.cols {
                if !shape.keys.contains(&(r, c)) {
                    kb.set_keycode(layer, r, c, 0x0001);
                }
            }
        }
    }
    kb
}

fn approve(p: Plan) -> Approved {
    let digest = p.digest();
    p.approve(&digest).unwrap()
}

#[cfg(not(vile_fw_unavailable))]
mod harness {
    use super::*;
    use vile_device::protocol::ReadRequest;
    use vile_device::write::{WriteRequest, WriteTransport};
    use vile_device::{ReadTransport, TransportError};
    use vile_fw::{Firmware, FirmwareTransport};
    use vile_plan::{
        DeviceWriter, FieldState, Journal, Outcome, Stop, execute, load, plan, reconcile,
    };

    pub fn read(t: &mut dyn ReadTransport) -> Snapshot {
        read_snapshot(t, connection(), ReadLimits::default()).unwrap()
    }

    pub fn image(s: &Snapshot) -> Image {
        Image::from_snapshot(s).unwrap()
    }

    /// Plans, journals and executes `staged` against a fresh read through
    /// a `DeviceWriter`; returns the outcome, the reconciliation's planned
    /// states and the transport.
    pub fn apply<T: ReadTransport + WriteTransport>(
        mut t: T,
        baseline: &Snapshot,
        staged: Staged<'_>,
        journal_dir: &std::path::Path,
    ) -> (Outcome, Vec<FieldState>, bool, T) {
        let fresh = read(&mut t);
        let approved = approve(plan(baseline, staged, &fresh, &BTreeMap::new()).unwrap());
        let mut journal = Journal::create(journal_dir, &approved, &fresh).unwrap();
        let mut w = DeviceWriter::new(t, &approved, &image(&fresh).shape).unwrap();
        let outcome = execute(&approved, &mut journal, &mut w).unwrap();
        let mut t = w.into_io();
        let after = Image::from_consistent_read(&read(&mut t)).unwrap();
        let r = reconcile(&load(journal_dir).unwrap(), Ok(&after));
        let states = r.planned.into_iter().map(|(_, s)| s).collect();
        (outcome, states, r.synchronized, t)
    }

    /// Starts an unlock (as another client would) just before each write
    /// and ends it right after, so vial-qmk skips the write and echoes it.
    pub struct UnlockAroundWrite(pub FirmwareTransport);

    impl ReadTransport for UnlockAroundWrite {
        fn exchange(&mut self, r: ReadRequest) -> Result<[u8; 32], TransportError> {
            self.0.exchange(r)
        }
    }

    impl WriteTransport for UnlockAroundWrite {
        fn write(&mut self, w: WriteRequest) -> Result<[u8; 32], TransportError> {
            self.0.firmware.set_unlock_in_progress(true);
            let reply = self.0.write(w);
            self.0.firmware.set_unlock_in_progress(false);
            reply
        }
    }

    pub fn stopped_with_echo(outcome: &Outcome) -> bool {
        *outcome
            == Outcome::Stopped {
                step: 0,
                stop: Stop::EchoWithoutWrite,
            }
    }

    /// Fails write number `at` (from 0): without sending it (a disconnect),
    /// or after the firmware handled it (a lost acknowledgement).
    pub struct FailWrite {
        pub inner: FirmwareTransport,
        pub at: usize,
        pub lost_ack: bool,
        pub count: usize,
    }

    impl ReadTransport for FailWrite {
        fn exchange(&mut self, r: ReadRequest) -> Result<[u8; 32], TransportError> {
            self.inner.exchange(r)
        }
    }

    impl WriteTransport for FailWrite {
        fn write(&mut self, w: WriteRequest) -> Result<[u8; 32], TransportError> {
            let n = self.count;
            self.count += 1;
            if n != self.at {
                return self.inner.write(w);
            }
            if self.lost_ack {
                self.inner.write(w)?;
                Err(TransportError::Timeout)
            } else {
                Err(TransportError::Disconnected)
            }
        }
    }

    pub fn seeded() -> FirmwareTransport {
        FirmwareTransport::new(
            Firmware::seeded(&Profile::named("corne-owner"), &owner_state()).unwrap(),
        )
    }
}

/// Layer keycodes that would switch to layer 5, as Vial writes them.
const TO_LAYER_5: &[&str] = &[
    "MO(5)", "TG(5)", "TO(5)", "TT(5)", "OSL(5)", "DF(5)", "PDF(5)", "LT5(", "LM(5,",
];

/// Every string in a `.vil` JSON value.
fn strings(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(a) => a.iter().for_each(|v| strings(v, out)),
        serde_json::Value::Object(o) => o.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}

/// The runbook's preconditions on a backup export: layer 5 r0c1 holds
/// KC_TRNS and no keycode, dynamic entry or macro names layer 5.
fn check_runbook_key(exported: &[u8]) {
    let doc = Document::from_vil_bytes(exported).unwrap().0;
    assert_eq!(
        doc.layout[5][0][1],
        Slot::Key(Keycode(0x0001)),
        "layer 5 r0c1 no longer holds KC_TRNS; pick another key for the runbook"
    );
    let mut all = Vec::new();
    strings(&serde_json::from_slice(exported).unwrap(), &mut all);
    let refs: Vec<&String> = all
        .iter()
        .filter(|s| TO_LAYER_5.iter().any(|p| s.contains(p)))
        .collect();
    assert!(refs.is_empty(), "layer 5 is reachable: {refs:?}");
}

#[cfg(not(vile_fw_unavailable))]
fn cycle(state: &SimState) {
    use harness::*;
    use vile_fw::{Firmware, FirmwareTransport};
    use vile_plan::{FieldState, Outcome};
    let dir = tempfile::tempdir().unwrap();
    let mut t =
        FirmwareTransport::new(Firmware::seeded(&Profile::named("corne-owner"), state).unwrap());

    // Backup: two reads with equal stored values and equal .vil exports
    // (the snapshot JSON also records read timing, so it differs).
    let backup = read(&mut t);
    let second = read(&mut t);
    assert!(backup.is_baseline());
    assert_eq!(image(&backup), image(&second));
    let exported = backup.export().unwrap();
    assert_eq!(exported, second.export().unwrap());
    check_runbook_key(&exported);
    let base = image(&backup);
    let eeprom_before = t.firmware.eeprom();

    // Plan, approve, journal, write one key, read it back.
    let mut staged = Document::from_vil_bytes(&exported).unwrap().0;
    staged.layout[5][0][1] = Slot::Key(Keycode(KC_F24));
    let intended = base.with_document(&staged).unwrap();
    let (outcome, states, synchronized, t) = apply(
        t,
        &backup,
        Staged::Document(&staged),
        &dir.path().join("write"),
    );
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(states, vec![FieldState::Verified]);
    assert!(synchronized);
    assert_eq!(t.writes().len(), 1, "exactly one write packet");
    let journal = std::fs::read_to_string(dir.path().join("write/events.jsonl")).unwrap();
    assert!(
        journal.contains("intent") && journal.contains("verified"),
        "{journal}"
    );

    // Simulated reconnect: a new transport on the running firmware.
    let mut t = FirmwareTransport::new(t.into_firmware());
    assert_eq!(image(&read(&mut t)).values, intended.values);

    // Persistence: the firmware's start-up sequence reloads the store.
    t.firmware.reboot();
    let rebooted = read(&mut t);
    assert_eq!(image(&rebooted).values, intended.values);

    // Restore the original value from the backup image.
    let (outcome, states, synchronized, mut t) = apply(
        t,
        &rebooted,
        Staged::Image(&base),
        &dir.path().join("restore"),
    );
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(states, vec![FieldState::Verified]);
    assert!(synchronized);
    assert_eq!(t.writes().len(), 1, "the restore is one write packet");

    // Untouched: every field and every EEPROM byte equal the baseline,
    // also after another reboot.
    assert_eq!(image(&read(&mut t)), base);
    assert_eq!(t.firmware.eeprom(), eeprom_before);
    t.firmware.reboot();
    assert_eq!(image(&read(&mut t)), base);
    assert_eq!(t.firmware.eeprom(), eeprom_before);
    assert_eq!(t.firmware.side_effects(), (0, 0));
}

#[test]
fn the_single_key_cycle_writes_verifies_persists_and_restores() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    cycle(&owner_state());
}

/// The owner's Corne since 2026-12-04 holds `QK_BOOT` at layer 6 r0c0,
/// reached through `TO(6)` on layer 0. The cycle on layer 5 leaves it as it
/// is: the final EEPROM equals the baseline byte for byte.
#[test]
fn the_single_key_cycle_keeps_the_bootloader_key() {
    if harness_missing() {
        return;
    }
    let mut kb = owner_keyboard();
    kb.set_keycode(6, 0, 0, vile_device::write::QK_BOOT);
    #[cfg(not(vile_fw_unavailable))]
    cycle(kb.state());
}

/// The same cycle on a harness seeded from a read of the owner's Corne
/// (`VILE_FW_OWNER_READ=DIR`, a `vile device read` directory): its
/// `layout.vil`, with the keymap replaced by the read's raw bytes. Skips
/// without the variable; the read is the owner's data.
#[test]
fn the_single_key_cycle_runs_on_the_owner_read() {
    if harness_missing() {
        return;
    }
    let Some(dir) = std::env::var_os("VILE_FW_OWNER_READ") else {
        eprintln!("skipped: set VILE_FW_OWNER_READ to a `vile device read` directory");
        return;
    };
    #[cfg(not(vile_fw_unavailable))]
    cycle(&owner_read_state(std::path::Path::new(&dir)));
}

/// A `vile device read` directory as harness state: its `layout.vil`, with
/// the keymap replaced by the read's raw bytes.
fn owner_read_state(dir: &std::path::Path) -> SimState {
    let doc = Document::from_vil_bytes(&std::fs::read(dir.join("layout.vil")).unwrap())
        .unwrap()
        .0;
    let mut kb = SimKeyboard::from_document(Profile::named("corne-owner"), &doc).unwrap();
    let snapshot: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("snapshot.json")).unwrap()).unwrap();
    let raw = snapshot["domains"]["keymap"]["raw"].as_str().unwrap();
    let raw: Vec<u8> = (0..raw.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&raw[i..i + 2], 16).unwrap())
        .collect();
    assert_eq!(raw.len(), kb.state().keymap.len(), "keymap size");
    kb.state_mut().keymap = raw;
    kb.state().clone()
}

#[test]
fn a_no_op_apply_sends_no_write() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use harness::*;
        use vile_plan::Outcome;
        let dir = tempfile::tempdir().unwrap();
        let mut t = seeded();
        let backup = read(&mut t);
        let eeprom = t.firmware.eeprom();
        let (outcome, states, synchronized, t) = apply(
            t,
            &backup,
            Staged::Document(&fixture()),
            &dir.path().join("j"),
        );
        assert_eq!(outcome, Outcome::Finished);
        assert!(states.is_empty());
        assert!(synchronized);
        assert!(t.writes().is_empty());
        assert!(
            t.firmware
                .log()
                .iter()
                .all(|(p, _)| vile_device::protocol::is_read_payload(p)),
            "only reads reached the firmware"
        );
        assert_eq!(t.firmware.eeprom(), eeprom);
    }
}

#[test]
fn a_write_skipped_by_the_firmware_is_echo_without_write() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use harness::*;
        use vile_plan::FieldState;
        let dir = tempfile::tempdir().unwrap();
        let mut t = seeded();
        let backup = read(&mut t);
        let eeprom = t.firmware.eeprom();
        let mut staged = fixture();
        staged.layout[5][0][1] = Slot::Key(Keycode(KC_F24));
        let (outcome, states, synchronized, t) = apply(
            UnlockAroundWrite(t),
            &backup,
            Staged::Document(&staged),
            &dir.path().join("j"),
        );
        assert!(stopped_with_echo(&outcome), "{outcome:?}");
        assert_eq!(states, vec![FieldState::Unchanged]);
        assert!(!synchronized);
        assert_eq!(t.0.writes().len(), 1, "the write was sent and echoed");
        assert_eq!(t.0.firmware.eeprom(), eeprom);
    }
}

/// The batch runbook's keys: one per test layer, in the planner's order
/// (layer, row, column), with keycodes past `QK_BASIC`.
pub const BATCH: &[(u8, u8, u8, u16, &str)] = &[
    (2, 0, 1, 0x0070, "KC_F21"),
    (3, 0, 1, 0x0071, "KC_F22"),
    (4, 0, 1, 0x0272, "LSFT(KC_F23)"),
    (5, 0, 1, 0x2173, "LCTL_T(KC_F24)"),
];

/// The batch runbook's preconditions on a backup export: every batch key
/// holds KC_TRNS and nothing can switch to layers 2-5.
fn check_batch_keys(exported: &[u8]) {
    let doc = Document::from_vil_bytes(exported).unwrap().0;
    for &(layer, row, col, _, _) in BATCH {
        assert_eq!(
            doc.layout[usize::from(layer)][usize::from(row)][usize::from(col)],
            Slot::Key(Keycode(0x0001)),
            "layer {layer} r{row}c{col} no longer holds KC_TRNS"
        );
    }
    let mut all = Vec::new();
    strings(&serde_json::from_slice(exported).unwrap(), &mut all);
    for layer in 2..=5 {
        let names = [
            format!("MO({layer})"),
            format!("TG({layer})"),
            format!("TO({layer})"),
            format!("TT({layer})"),
            format!("OSL({layer})"),
            format!("DF({layer})"),
            format!("PDF({layer})"),
            format!("LT{layer}("),
            format!("LM({layer},"),
        ];
        let refs: Vec<&String> = all
            .iter()
            .filter(|s| names.iter().any(|p| s.contains(p.as_str())))
            .collect();
        assert!(refs.is_empty(), "layer {layer} is reachable: {refs:?}");
    }
}

fn batch_image(base: &Image) -> Image {
    let mut want = base.clone();
    for &(layer, row, col, code, _) in BATCH {
        want.values.insert(
            vile_plan::Field::Key { layer, row, col },
            vile_plan::Value::Keycode(code),
        );
    }
    want
}

#[cfg(not(vile_fw_unavailable))]
fn batch_cycle(state: &SimState) {
    use harness::*;
    use vile_fw::{Firmware, FirmwareTransport};
    use vile_plan::{FieldState, Outcome};
    let dir = tempfile::tempdir().unwrap();
    let mut t =
        FirmwareTransport::new(Firmware::seeded(&Profile::named("corne-owner"), state).unwrap());
    let backup = read(&mut t);
    assert!(backup.is_baseline());
    assert_eq!(image(&backup), image(&read(&mut t)));
    check_batch_keys(&backup.export().unwrap());
    let base = image(&backup);
    let want = batch_image(&base);
    let eeprom_before = t.firmware.eeprom();

    let (outcome, states, synchronized, t) =
        apply(t, &backup, Staged::Image(&want), &dir.path().join("w"));
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(states, vec![FieldState::Verified; BATCH.len()]);
    assert!(synchronized);
    assert_eq!(t.writes().len(), BATCH.len(), "one packet per key");

    // Persisted across a reboot, and untouched elsewhere: every field but
    // the batch keys equals the baseline, and at most two EEPROM bytes per
    // key changed.
    let mut t = FirmwareTransport::new(t.into_firmware());
    t.firmware.reboot();
    let after = read(&mut t);
    assert_eq!(image(&after).values, want.values);
    let eeprom_after = t.firmware.eeprom();
    let changed = (0..eeprom_before.len())
        .filter(|&i| eeprom_before[i] != eeprom_after[i])
        .count();
    assert!(changed > 0 && changed <= 2 * BATCH.len(), "{changed} bytes");

    // Restore: exactly the batch keys go back.
    let (outcome, states, synchronized, mut t) =
        apply(t, &after, Staged::Image(&base), &dir.path().join("r"));
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(states, vec![FieldState::Verified; BATCH.len()]);
    assert!(synchronized);
    assert_eq!(t.writes().len(), BATCH.len());
    assert_eq!(image(&read(&mut t)), base);
    assert_eq!(t.firmware.eeprom(), eeprom_before);
    assert_eq!(t.firmware.side_effects(), (0, 0));
}

#[test]
fn the_batch_cycle_writes_verifies_persists_and_restores() {
    if harness_missing() {
        return;
    }
    let mut kb = owner_keyboard();
    kb.set_keycode(6, 0, 0, vile_device::write::QK_BOOT);
    #[cfg(not(vile_fw_unavailable))]
    batch_cycle(kb.state());
}

/// For every step k of the batch: a disconnect before write k leaves the
/// keys before it verified and the rest unchanged; a lost acknowledgement
/// at k reconciles k as verified. A restore from the backup then writes
/// exactly the keys that changed, and the EEPROM equals the baseline.
#[test]
fn a_batch_interrupted_at_every_boundary_reconciles_and_restores() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use harness::*;
        use vile_fw::{Firmware, FirmwareTransport};
        use vile_plan::{FieldState, Outcome, Stop};
        let state = owner_state();
        for k in 0..BATCH.len() {
            for lost_ack in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let mut t = FirmwareTransport::new(
                    Firmware::seeded(&Profile::named("corne-owner"), &state).unwrap(),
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
                    Staged::Image(&batch_image(&base)),
                    &dir.path().join("w"),
                );
                let what = format!("k={k} lost_ack={lost_ack}");
                assert!(
                    matches!(&outcome, Outcome::Stopped { step, stop: Stop::SendFailed(_) } if *step == k),
                    "{what}: {outcome:?}"
                );
                let landed = if lost_ack { k + 1 } else { k };
                // A lost acknowledgement of the last write still leaves the
                // keyboard holding every planned value.
                assert_eq!(synchronized, landed == BATCH.len(), "{what}");
                let expected: Vec<FieldState> = (0..BATCH.len())
                    .map(|i| {
                        if i < landed {
                            FieldState::Verified
                        } else {
                            FieldState::Unchanged
                        }
                    })
                    .collect();
                assert_eq!(states, expected, "{what}");

                // Reconnect, read, restore the backup.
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
}

#[test]
fn the_batch_cycle_runs_on_the_owner_read() {
    let Some(dir) = std::env::var_os("VILE_FW_OWNER_READ") else {
        eprintln!("skipped: set VILE_FW_OWNER_READ to a vile device read directory");
        return;
    };
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    batch_cycle(&owner_read_state(std::path::Path::new(&dir)));
}
