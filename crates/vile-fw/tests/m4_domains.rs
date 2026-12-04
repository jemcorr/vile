//! M4 encoders, layout options and the macro buffer on the harness and the
//! simulator, side by side:
//!
//! - every packet and reply of a plan that writes all three is equal on
//!   both, and so is what each stores;
//! - a write cut off at every step (not sent, or sent with its
//!   acknowledgement lost) is classified from the journal, and a restore
//!   planned from that journal (`vile_plan::restore`) returns the harness
//!   EEPROM to its baseline byte for byte and the simulator to its state;
//! - the unlock-gated paths: macro buffer writes and firmware keycodes in
//!   encoders are refused or filtered while locked, written while unlocked,
//!   and stopped by a reboot between the unlock and the write.
#![cfg_attr(
    vile_fw_unavailable,
    allow(dead_code, unused_imports, unused_variables, clippy::needless_return)
)]
mod support;
use support::*;
use vile_core::{Document, Keycode, MacroAction, Slot};

const KC_F21: u16 = 0x0070;
const QK_BOOT: u16 = 0x7c00;

/// An encoder keycode, the layout options and two macros, one spanning two
/// 28-byte windows of the buffer.
fn staged(base: &Document) -> Document {
    let mut d = base.clone();
    d.encoder_layout.as_mut().unwrap()[1][2][1] = Slot::Key(Keycode(KC_F21));
    // Encoder (choice 1) at every EX position: 0b01 four times.
    d.layout_options = 0x55;
    d.macros[5].actions = vec![MacroAction::Text("vile".into())];
    d.macros[15].actions = vec![MacroAction::Text("a macro longer than one chunk".into())];
    d
}

#[cfg(not(vile_fw_unavailable))]
mod run {
    use super::*;
    use std::collections::BTreeMap;
    use std::time::Duration;
    use vile_device::protocol::ReadRequest;
    use vile_device::unlock::{self, TIMEOUT};
    use vile_device::write::{WriteRequest, WriteTransport};
    use vile_device::{ReadLimits, ReadTransport, Snapshot, TransportError, read_snapshot};
    use vile_fw::{Firmware, FirmwareTransport};
    use vile_plan::{
        Approved, DeviceWriter, Image, Journal, Outcome, Reconciliation, Staged, execute, load,
        op_needs_unlock, plan, reconcile,
    };
    use vile_sim::{Profile, SharedKeyboard, SimTransport, shared};

    pub type Log = Vec<([u8; 32], Result<[u8; 32], String>)>;

    /// Records every packet and its reply, and can cut off data write
    /// number `cut.0` (from 0; unlock commands do not count): not sent
    /// (a disconnect), or sent with its acknowledgement lost.
    pub struct Io<T> {
        pub inner: T,
        pub log: Log,
        pub cut: Option<(usize, bool)>,
        pub writes: usize,
    }

    impl<T> Io<T> {
        pub fn new(inner: T, cut: Option<(usize, bool)>) -> Io<T> {
            Io {
                inner,
                log: Vec::new(),
                cut,
                writes: 0,
            }
        }
    }

    impl<T: ReadTransport> ReadTransport for Io<T> {
        fn exchange(&mut self, r: ReadRequest) -> Result<[u8; 32], TransportError> {
            let reply = self.inner.exchange(r);
            self.log
                .push((r.payload(), reply.clone().map_err(|e| e.to_string())));
            reply
        }
    }

    impl<T: WriteTransport> WriteTransport for Io<T> {
        fn write(&mut self, w: WriteRequest) -> Result<[u8; 32], TransportError> {
            let mut reply = None;
            if w.unlock().is_none() {
                let n = self.writes;
                self.writes += 1;
                match self.cut {
                    Some((at, false)) if at == n => reply = Some(Err(TransportError::Disconnected)),
                    Some((at, true)) if at == n => {
                        self.inner.write(w)?;
                        reply = Some(Err(TransportError::Timeout));
                    }
                    _ => {}
                }
            }
            let reply = reply.unwrap_or_else(|| self.inner.write(w));
            self.log
                .push((w.payload(), reply.clone().map_err(|e| e.to_string())));
            reply
        }

        fn wait(&mut self, d: Duration) {
            self.inner.wait(d)
        }
    }

    pub fn harness() -> FirmwareTransport {
        let mut fw = Firmware::seeded(&Profile::named("corne-owner"), &owner_state()).unwrap();
        // The unlock combo (0,0) and (0,1) is held for the whole test.
        fw.set_matrix_row(0, 0b11);
        FirmwareTransport::new(fw)
    }

    pub fn simulator() -> (SimTransport, SharedKeyboard) {
        let mut kb = owner_keyboard();
        kb.hold_unlock_keys(true);
        let kb = shared(kb);
        (SimTransport::new(kb.clone()), kb)
    }

    pub fn read<T: ReadTransport>(t: &mut T) -> Snapshot {
        read_snapshot(t, connection(), ReadLimits::default()).unwrap()
    }

    /// Journals and executes `approved` against the read it was planned
    /// from, unlocking first when a step needs it and locking after
    /// whatever happens; then reconciles a full read with the journal.
    pub fn execute_approved<T: ReadTransport + WriteTransport>(
        io: &mut T,
        approved: &Approved,
        fresh: &Snapshot,
        dir: &std::path::Path,
    ) -> (Outcome, Reconciliation) {
        let mut journal = Journal::create(dir, approved, fresh).unwrap();
        let shape = Image::from_consistent_read(fresh).unwrap().shape;
        let gated = approved.plan().steps.iter().any(|s| op_needs_unlock(&s.op));
        let outcome = if gated {
            let proof = unlock::unlock(&mut *io, TIMEOUT, &mut |_| {}).unwrap();
            let mut w = DeviceWriter::unlocked(&mut *io, approved, &shape, proof).unwrap();
            let outcome = execute(approved, &mut journal, &mut w).unwrap();
            drop(w);
            unlock::lock(&mut *io).unwrap();
            outcome
        } else {
            let mut w = DeviceWriter::new(&mut *io, approved, &shape).unwrap();
            execute(approved, &mut journal, &mut w).unwrap()
        };
        let after = Image::from_consistent_read(&read(io)).unwrap();
        (outcome, reconcile(&load(dir).unwrap(), Ok(&after)))
    }

    /// Plans `staged` against a fresh read and runs it.
    pub fn apply<T: ReadTransport + WriteTransport>(
        io: &mut T,
        staged: &Document,
        dir: &std::path::Path,
    ) -> (Outcome, Reconciliation, usize) {
        let fresh = read(io);
        let p = plan(&fresh, Staged::Document(staged), &fresh, &BTreeMap::new()).unwrap();
        let steps = p.steps.len();
        let approved = approve(p);
        let (outcome, rec) = execute_approved(io, &approved, &fresh, dir);
        (outcome, rec, steps)
    }

    /// Plans the restore of `journal`'s fields against a fresh read, which
    /// need not decode, and runs it.
    pub fn restore<T: ReadTransport + WriteTransport>(
        io: &mut T,
        journal: &std::path::Path,
        dir: &std::path::Path,
    ) -> (Outcome, Reconciliation) {
        let fresh = read(io);
        let p = vile_plan::restore(&load(journal).unwrap(), &fresh).unwrap();
        let approved = approve(p);
        execute_approved(io, &approved, &fresh, dir)
    }
}

#[test]
fn every_packet_and_stored_value_is_equal_on_the_harness_and_the_simulator() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use run::*;
        use vile_plan::{Field, FieldState, MacroBuffer, Outcome};
        let doc = staged(&fixture());
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let mut h = Io::new(harness(), None);
        let (sim, kb) = simulator();
        let mut s = Io::new(sim, None);
        let (oh, rh, steps) = apply(&mut h, &doc, dirs[0].path());
        let (os, rs, _) = apply(&mut s, &doc, dirs[1].path());
        assert_eq!(oh, Outcome::Finished);
        assert_eq!(os, oh);
        assert!(rh.synchronized && rs.synchronized);
        assert_eq!(rh.macro_buffer, Some(MacroBuffer::Intended));
        // Encoder, layout options, macros off, three windows, macros on.
        assert_eq!(steps, 7);
        assert_eq!(
            rh.planned.iter().map(|(f, _)| *f).collect::<Vec<_>>(),
            vec![
                Field::Macros,
                Field::LayoutOptions,
                Field::Encoder {
                    layer: 1,
                    index: 2,
                    direction: 1
                }
            ]
        );
        assert!(rh.planned.iter().all(|(_, s)| *s == FieldState::Verified));
        assert_eq!(h.log.len(), s.log.len(), "packet counts");
        for (i, (a, b)) in h.log.iter().zip(&s.log).enumerate() {
            assert_eq!(a, b, "exchange {i}");
        }
        // The keyboard holds the document, decoded, on both.
        let after_h = read(&mut h);
        assert_eq!(after_h.decoded.document.macros, doc.macros);
        assert_eq!(after_h.decoded.document.layout_options, 0x55);
        assert_eq!(after_h.decoded.document.encoder_layout, doc.encoder_layout);
        let after_s = read(&mut s);
        assert_eq!(after_s.decoded.document, after_h.decoded.document);
        assert!(!kb.lock().unwrap().state().unlocked);
        assert_eq!(h.inner.firmware.lock_state(), (false, false));
    }
}

#[test]
fn a_write_cut_off_at_any_step_is_restored_from_its_journal_byte_for_byte() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use run::*;
        use vile_plan::{FieldState, MacroBuffer, Outcome, Stop};
        let doc = staged(&fixture());
        let steps = {
            let dir = tempfile::tempdir().unwrap();
            apply(&mut Io::new(harness(), None), &doc, dir.path()).2
        };
        let baseline_eeprom = harness().firmware.eeprom();
        let baseline_state = owner_keyboard().state().clone();
        let mut interrupted = 0;
        for k in 0..steps {
            for lost_ack in [false, true] {
                let label = format!("step {k}, lost ack {lost_ack}");
                let run_dir = tempfile::tempdir().unwrap();
                let back_dir = tempfile::tempdir().unwrap();
                let run_dir_s = tempfile::tempdir().unwrap();
                let back_dir_s = tempfile::tempdir().unwrap();
                let mut h = Io::new(harness(), Some((k, lost_ack)));
                let (sim, kb) = simulator();
                let mut s = Io::new(sim, Some((k, lost_ack)));

                let (outcome, rec, _) = apply(&mut h, &doc, run_dir.path());
                let (outcome_s, rec_s, _) = apply(&mut s, &doc, run_dir_s.path());
                assert!(
                    matches!(outcome, Outcome::Stopped { step, stop: Stop::SendFailed(_) } if step == k),
                    "{label}: {outcome:?}"
                );
                assert_eq!(outcome_s, outcome, "{label}");
                assert_eq!(rec_s.planned, rec.planned, "{label}");
                assert_eq!(rec_s.macro_buffer, rec.macro_buffer, "{label}");
                // Only the last step, applied but unacknowledged, leaves the
                // keyboard holding every intended value.
                assert_eq!(rec.synchronized, lost_ack && k + 1 == steps, "{label}");
                // A cut inside the macro buffer's steps leaves it off and
                // says how far it got.
                if let Some(MacroBuffer::Interrupted { validity, .. }) = &rec.macro_buffer {
                    assert_eq!(*validity, 0xff, "{label}: {:?}", rec.macro_buffer);
                    interrupted += 1;
                    assert!(
                        rec.planned
                            .iter()
                            .any(|(_, s)| matches!(s, FieldState::Divergent(_))),
                        "{label}"
                    );
                }

                let (o, r) = restore(&mut h, run_dir.path(), back_dir.path());
                let (os, rs) = restore(&mut s, run_dir_s.path(), back_dir_s.path());
                assert_eq!(o, Outcome::Finished, "{label}");
                assert_eq!(os, o, "{label}");
                assert!(r.synchronized && rs.synchronized, "{label}");
                assert_eq!(h.log.len(), s.log.len(), "{label}: packet counts");
                for (i, (a, b)) in h.log.iter().zip(&s.log).enumerate() {
                    assert_eq!(a, b, "{label}: exchange {i}");
                }
                assert_eq!(h.inner.firmware.eeprom(), baseline_eeprom, "{label}");
                assert_eq!(*kb.lock().unwrap().state(), baseline_state, "{label}");
            }
        }
        // Steps 3-5 are the three windows: a cut there or at the last step
        // (sent but unacknowledged, or not sent) leaves a partial buffer.
        assert!(interrupted >= 6, "{interrupted} interrupted macro writes");
    }
}

#[test]
fn the_macro_buffer_and_firmware_keycodes_need_the_unlock() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use run::*;
        use std::collections::BTreeMap;
        use vile_device::write;
        use vile_plan::{DeviceWriter, Image, Staged, plan};

        // vile refuses a macro write on a locked keyboard before sending.
        let mut h = Io::new(harness(), None);
        let fresh = read(&mut h);
        let mut doc = fixture();
        doc.macros[5].actions = vec![MacroAction::Text("x".into())];
        let shape = Image::from_snapshot(&fresh).unwrap().shape;
        let approved =
            approve(plan(&fresh, Staged::Document(&doc), &fresh, &BTreeMap::new()).unwrap());
        let refusals = DeviceWriter::new(&mut h, &approved, &shape)
            .err()
            .expect("refused");
        assert!(refusals.iter().all(|r| r.reason.contains("needs unlock")));
        // An encoder holding QK_BOOT likewise.
        let mut doc = fixture();
        doc.encoder_layout.as_mut().unwrap()[1][0][0] = Slot::Key(Keycode(QK_BOOT));
        let approved =
            approve(plan(&fresh, Staged::Document(&doc), &fresh, &BTreeMap::new()).unwrap());
        let refusals = DeviceWriter::new(&mut h, &approved, &shape)
            .err()
            .expect("refused");
        assert!(refusals[0].reason.contains("needs unlock"), "{refusals:?}");
        let written = h
            .log
            .iter()
            .filter(|(p, _)| !vile_device::protocol::is_read_payload(p));
        assert_eq!(written.count(), 0);

        // The firmware's own gates, packet for packet on both: a locked
        // keyboard skips the macro write (via.c 402-404) and stores 0 for
        // QK_BOOT in an encoder (vial.c 80-84, 141-143).
        let macro_chunk = {
            let mut p = [0u8; 32];
            p[..6].copy_from_slice(&[0x0f, 0x00, 0x00, 0x02, b'z', b'z']);
            p
        };
        let boot_encoder = {
            let mut p = [0u8; 32];
            p[..7].copy_from_slice(&[0xfe, 0x04, 0x01, 0x00, 0x00, 0x7c, 0x00]);
            p
        };
        // One firmware instance at a time: the harness holds a global lock.
        drop(h);
        let mut fw = harness().firmware;
        let (_, kb) = simulator();
        for payload in [macro_chunk, boot_encoder] {
            assert!(write::is_write_payload(&payload));
            let a = fw.exchange_write(payload).unwrap();
            let b = kb.lock().unwrap().exchange(payload).unwrap();
            assert_eq!(a, payload, "echoed");
            assert_eq!(b, a);
        }
        let mut t = vile_fw::FirmwareTransport::new(fw);
        let (mut st, _) = (vile_sim::SimTransport::new(kb.clone()), ());
        let locked_h = read(&mut t);
        let locked_s = read(&mut st);
        assert_eq!(
            locked_h.decoded.document.macros,
            fixture().macros,
            "the locked macro write stored nothing"
        );
        let encoders = locked_h.decoded.document.encoder_layout.clone().unwrap();
        assert_eq!(
            encoders[1][0][0],
            Slot::Key(Keycode(0)),
            "QK_BOOT became KC_NO"
        );
        assert_eq!(locked_s.decoded.document, locked_h.decoded.document);

        // Unlocked, vile writes both and reads them back.
        drop(t);
        let mut h = Io::new(harness(), None);
        let mut doc = fixture();
        doc.encoder_layout.as_mut().unwrap()[1][0][0] = Slot::Key(Keycode(QK_BOOT));
        doc.macros[5].actions = vec![MacroAction::Text("x".into())];
        let dir = tempfile::tempdir().unwrap();
        let (outcome, rec, _) = apply(&mut h, &doc, dir.path());
        assert_eq!(outcome, vile_plan::Outcome::Finished);
        assert!(rec.synchronized);
        let after = read(&mut h);
        assert_eq!(after.decoded.document.encoder_layout, doc.encoder_layout);
        assert_eq!(after.decoded.document.macros, doc.macros);
        assert_eq!(h.inner.firmware.lock_state(), (false, false));
    }
}

#[test]
fn a_reboot_between_the_unlock_and_the_macro_write_stops_it_unchanged() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use run::*;
        use std::collections::BTreeMap;
        use vile_device::unlock::{self, TIMEOUT};
        use vile_plan::{DeviceWriter, Image, Journal, Outcome, Staged, Stop, execute, plan};
        let mut h = Io::new(harness(), None);
        let baseline = h.inner.firmware.eeprom();
        let fresh = read(&mut h);
        let mut doc = fixture();
        doc.macros[5].actions = vec![MacroAction::Text("x".into())];
        let shape = Image::from_snapshot(&fresh).unwrap().shape;
        let approved =
            approve(plan(&fresh, Staged::Document(&doc), &fresh, &BTreeMap::new()).unwrap());
        let dir = tempfile::tempdir().unwrap();
        let mut journal = Journal::create(dir.path(), &approved, &fresh).unwrap();
        let proof = unlock::unlock(&mut h, TIMEOUT, &mut |_| {}).unwrap();
        h.inner.firmware.reboot();
        let mut w = DeviceWriter::unlocked(&mut h, &approved, &shape, proof).unwrap();
        let outcome = execute(&approved, &mut journal, &mut w).unwrap();
        assert!(
            matches!(&outcome, Outcome::Stopped { step: 0, stop: Stop::SendFailed(why) } if why.contains("locked again")),
            "{outcome:?}"
        );
        drop(w);
        assert_eq!(h.inner.firmware.eeprom(), baseline);
    }
}

#[test]
fn layout_options_store_the_bytes_the_firmware_keeps() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use run::*;
        // VIA_EEPROM_LAYOUT_OPTIONS_SIZE is 1 on the Corne (via.h 24-26):
        // a value above 0xff keeps its low byte on both.
        let mut fw = harness().firmware;
        let (_, kb) = simulator();
        let mut p = [0u8; 32];
        p[..6].copy_from_slice(&[0x03, 0x02, 0x00, 0x00, 0x01, 0xaa]);
        let mut get = [0u8; 32];
        get[..2].copy_from_slice(&[0x02, 0x02]);
        assert_eq!(fw.exchange_write(p).unwrap(), p);
        assert_eq!(kb.lock().unwrap().exchange(p).unwrap(), p);
        let a = fw.exchange_payload(get).unwrap();
        let b = kb.lock().unwrap().exchange(get).unwrap();
        assert_eq!(a, b);
        assert_eq!(&a[2..6], &[0, 0, 0, 0xaa]);
    }
}

/// The firmware's own direction pins the labels: `vial_set_encoder` with
/// clockwise = 0 lands in `.vil` index 0, which every vile surface calls
/// counter-clockwise (vial.c 133, 136, 141-143).
#[test]
fn encoder_index_0_is_the_firmwares_counter_clockwise() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use run::*;
        let mut t = harness();
        let base = read(&mut t).decoded.document;
        // Layer 1, encoder 2: clockwise = 0 gets KC_F21, clockwise = 1 KC_NO.
        for (clockwise, code) in [(0u8, KC_F21), (1, 0x0000)] {
            let mut p = [0u8; 32];
            p[..7].copy_from_slice(&[
                0xfe,
                0x04,
                0x01,
                0x02,
                clockwise,
                (code >> 8) as u8,
                code as u8,
            ]);
            assert_eq!(t.firmware.exchange_write(p).unwrap(), p);
        }
        let now = read(&mut t).decoded.document;
        let cell = now.encoder_layout.as_ref().unwrap()[1][2];
        assert_eq!(cell, [Slot::Key(Keycode(KC_F21)), Slot::Key(Keycode(0))]);
        // The diff and the plan name index 0 ccw and index 1 cw.
        let text = vile_core::diff::format_diff(&vile_core::diff::diff(&base, &now, None));
        assert!(
            text.contains("L1 encoder 2 ccw: KC_TRNS -> KC_F21"),
            "{text}"
        );
        assert!(text.contains("L1 encoder 2 cw: KC_TRNS -> KC_NO"), "{text}");
        let field = |direction| vile_plan::Field::Encoder {
            layer: 1,
            index: 2,
            direction,
        };
        assert_eq!(field(0).name(), "layer 1 encoder 2 ccw");
        assert_eq!(field(1).name(), "layer 1 encoder 2 cw");
        // And the place of `encoder_layout[1][2][0]` is not clockwise.
        assert!(matches!(
            vile_core::slots::place_of("encoder_layout[1][2][0]"),
            Some(vile_core::slots::Place::Knob {
                clockwise: false,
                ..
            })
        ));
    }
}
