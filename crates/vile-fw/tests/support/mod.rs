//! Helpers shared by the harness write tests: the owner fixture as the
//! Corne stores it, and plan-journal-execute-reconcile over a transport.
#![allow(dead_code)]
use std::collections::BTreeMap;
use vile_core::Document;
use vile_device::{Connection, ReadLimits, Snapshot, read_snapshot};
use vile_plan::{Approved, Image, Plan, Staged};
use vile_sim::{Profile, SimKeyboard, SimState};

pub fn harness_missing() -> bool {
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

pub fn fixture() -> Document {
    let path = format!(
        "{}/../../tests/fixtures/corne.vil",
        env!("CARGO_MANIFEST_DIR")
    );
    Document::from_vil_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .0
}

pub fn connection() -> Connection {
    Connection {
        backend: "harness".into(),
        path: Some("corne-owner".into()),
        ..Connection::default()
    }
}

/// The fixture as the owner's Corne stores it: KC_TRNS at every matrix
/// position outside the layout.
pub fn owner_state() -> SimState {
    owner_keyboard().state().clone()
}

pub fn owner_keyboard() -> SimKeyboard {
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

pub fn approve(p: Plan) -> Approved {
    let digest = p.digest();
    p.approve(&digest).unwrap()
}

#[cfg(not(vile_fw_unavailable))]
pub mod harness {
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

        fn wait(&mut self, d: std::time::Duration) {
            self.0.wait(d)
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

        fn wait(&mut self, d: std::time::Duration) {
            self.inner.wait(d)
        }
    }

    pub fn seeded() -> FirmwareTransport {
        FirmwareTransport::new(
            Firmware::seeded(&Profile::named("corne-owner"), &owner_state()).unwrap(),
        )
    }
}

pub fn owner_read_state(dir: &std::path::Path) -> SimState {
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
