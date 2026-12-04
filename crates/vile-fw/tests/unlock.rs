//! The unlock flow on the harness and the simulator, side by side: every
//! scenario runs on both with the same held keys and reboots at the same
//! points of the virtual clock, and the two must send the same packets and
//! get the same replies.
//!
//! Scenarios: unlock with the combo held, timeout without it, keys released
//! partway through, a reboot partway through, and firmware keycodes
//! written only while unlocked, with a lock at the end of every session.
#![cfg_attr(
    vile_fw_unavailable,
    allow(dead_code, unused_imports, unused_variables, clippy::needless_return)
)]
mod support;
use support::*;
use vile_device::unlock::{self, COUNTER_MAX, POLL_INTERVAL, TIMEOUT, UnlockError};

/// What happens to the keyboard once the flow has waited `at` ms.
#[derive(Debug, Clone, Copy)]
enum Act {
    Hold,
    Release,
    Reboot,
}

type Script = Vec<(u32, Act)>;

const QK_BOOT: u16 = 0x7c00;
const QK_REBOOT: u16 = 0x7c01;
const KC_F21: u16 = 0x0070;
const KC_F22: u16 = 0x0071;
const KC_NO: u16 = 0x0000;

fn words(w: &[u16]) -> Vec<u8> {
    w.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Polls the flow sends before it gives up.
fn max_polls() -> usize {
    (TIMEOUT.as_millis() / POLL_INTERVAL.as_millis()) as usize
}

#[cfg(not(vile_fw_unavailable))]
mod both {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use vile_device::protocol::ReadRequest;
    use vile_device::write::{WriteRequest, WriteTransport};
    use vile_device::{ReadTransport, TransportError};
    use vile_fw::{Firmware, FirmwareTransport};
    use vile_sim::{SimKeyboard, SimTransport, shared};

    pub type Log = Vec<([u8; 32], Result<[u8; 32], String>)>;

    /// Records every packet and its reply, failed ones included.
    pub struct Rec<T> {
        pub inner: T,
        pub log: Log,
    }

    impl<T: ReadTransport> ReadTransport for Rec<T> {
        fn exchange(&mut self, r: ReadRequest) -> Result<[u8; 32], TransportError> {
            let reply = self.inner.exchange(r);
            self.log
                .push((r.payload(), reply.clone().map_err(|e| e.to_string())));
            reply
        }
    }

    impl<T: WriteTransport> WriteTransport for Rec<T> {
        fn write(&mut self, w: WriteRequest) -> Result<[u8; 32], TransportError> {
            let reply = self.inner.write(w);
            self.log
                .push((w.payload(), reply.clone().map_err(|e| e.to_string())));
            reply
        }

        fn wait(&mut self, d: Duration) {
            self.inner.wait(d)
        }
    }

    /// The corne-owner unlock combo as matrix row bits: (0,0) and (0,1)
    /// (harness/corne-owner/config.h 48-49).
    fn combo_rows() -> Vec<(u8, u32)> {
        let kb = owner_keyboard();
        let mut rows: Vec<(u8, u32)> = Vec::new();
        for [r, c] in &kb.profile().capacity.unlock_keys {
            match rows.iter_mut().find(|(row, _)| row == r) {
                Some((_, bits)) => *bits |= 1 << c,
                None => rows.push((*r, 1 << c)),
            }
        }
        assert_eq!(rows, vec![(0, 0b11)]);
        rows
    }

    fn act_fw(fw: &mut Firmware, act: Act) {
        match act {
            Act::Hold => combo_rows()
                .into_iter()
                .for_each(|(r, bits)| fw.set_matrix_row(r, bits)),
            Act::Release => combo_rows()
                .into_iter()
                .for_each(|(r, _)| fw.set_matrix_row(r, 0)),
            Act::Reboot => fw.reboot(),
        }
    }

    fn act_sim(kb: &mut SimKeyboard, act: Act) {
        match act {
            Act::Hold => kb.hold_unlock_keys(true),
            Act::Release => kb.hold_unlock_keys(false),
            Act::Reboot => kb.reboot(),
        }
    }

    /// Splits `script` into the acts before any wait and the rest.
    fn split(script: &Script) -> (Vec<Act>, Script) {
        let now = script
            .iter()
            .filter(|(at, _)| *at == 0)
            .map(|(_, a)| *a)
            .collect();
        let later = script.iter().filter(|(at, _)| *at > 0).copied().collect();
        (now, later)
    }

    pub fn harness(state: &vile_sim::SimState, script: &Script) -> Rec<FirmwareTransport> {
        let mut fw = Firmware::seeded(&vile_sim::Profile::named("corne-owner"), state).unwrap();
        let (now, mut later) = split(script);
        now.into_iter().for_each(|a| act_fw(&mut fw, a));
        let t = FirmwareTransport::new(fw).on_wait(Box::new(move |fw, waited| {
            while later.first().is_some_and(|(at, _)| *at <= waited) {
                act_fw(fw, later.remove(0).1);
            }
        }));
        Rec {
            inner: t,
            log: Vec::new(),
        }
    }

    pub fn simulator(
        kb: SimKeyboard,
        script: &Script,
    ) -> (Rec<SimTransport>, Arc<Mutex<SimKeyboard>>) {
        let kb = shared(kb);
        let (now, later) = split(script);
        {
            let mut k = kb.lock().unwrap();
            now.into_iter().for_each(|a| act_sim(&mut k, a));
        }
        let later = Mutex::new(later);
        let t = SimTransport::new(kb.clone()).on_wait(Box::new(move |kb, waited| {
            let mut later = later.lock().unwrap();
            while later.first().is_some_and(|(at, _)| *at <= waited) {
                act_sim(kb, later.remove(0).1);
            }
        }));
        (
            Rec {
                inner: t,
                log: Vec::new(),
            },
            kb,
        )
    }

    /// What one unlock session gave.
    #[derive(Debug, PartialEq)]
    pub struct Session {
        pub unlock: Result<(), UnlockError>,
        pub counters: Vec<u8>,
        pub held: Vec<Vec<(u8, u8)>>,
        pub lock: Result<(), UnlockError>,
    }

    /// Unlocks, then locks, whatever the outcome.
    pub fn session<T: ReadTransport + WriteTransport>(t: &mut T) -> Session {
        let mut counters = Vec::new();
        let mut held = Vec::new();
        let unlocked = unlock::unlock(t, TIMEOUT, &mut |e| match e {
            unlock::Event::Hold(keys) => held.push(keys),
            unlock::Event::Poll(p) => counters.push(p.counter),
        });
        let lock = unlock::lock(t);
        Session {
            unlock: unlocked.map(|_| ()),
            counters,
            held,
            lock,
        }
    }

    /// Runs `script` on the harness and the simulator, both seeded with the
    /// owner fixture; asserts equal packets and replies; returns the
    /// session, the harness's lock state and the simulator's.
    pub fn run(script: Script) -> (Session, (bool, bool), (bool, bool)) {
        let mut h = harness(&owner_state(), &script);
        let (mut s, kb) = simulator(owner_keyboard(), &script);
        let on_harness = session(&mut h);
        let on_sim = session(&mut s);
        assert_eq!(on_harness, on_sim);
        assert_eq!(h.log.len(), s.log.len(), "packet counts");
        for (i, (a, b)) in h.log.iter().zip(&s.log).enumerate() {
            assert_eq!(a, b, "exchange {i}");
        }
        let kb = kb.lock().unwrap();
        let sim = (kb.state().unlocked, kb.state().unlock_in_progress);
        (on_harness, h.inner.firmware.lock_state(), sim)
    }
}

#[test]
fn unlock_with_the_combo_held_then_lock() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        let (s, fw, sim) = both::run(vec![(0, Act::Hold)]);
        assert_eq!(s.unlock, Ok(()));
        assert_eq!(s.held, vec![vec![(0, 0), (0, 1)]]);
        // vial.c 165-185: 50 polls more than 100 ms apart, 49 down to 0.
        assert_eq!(s.counters.len(), usize::from(COUNTER_MAX));
        assert_eq!(s.counters.first(), Some(&(COUNTER_MAX - 1)));
        assert_eq!(s.counters.last(), Some(&0));
        assert_eq!(s.lock, Ok(()));
        assert_eq!(fw, (false, false));
        assert_eq!(sim, (false, false));
    }
}

#[test]
fn polls_closer_than_100_ms_do_not_count() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use vile_device::write::{WriteRequest, WriteTransport, decode_poll};
        // vial.c 175-185: a poll 100 ms or less after the last count starts
        // the count over, even with the keys held.
        let mut h = both::harness(&owner_state(), &vec![(0, Act::Hold)]);
        let (mut s, _) = both::simulator(owner_keyboard(), &vec![(0, Act::Hold)]);
        let counters = |t: &mut dyn WriteTransport| {
            t.write(WriteRequest::unlock_start()).unwrap();
            let mut out = Vec::new();
            for ms in [150, 150, 100, 150, 101] {
                t.wait(std::time::Duration::from_millis(ms));
                let reply = t.write(WriteRequest::unlock_poll()).unwrap();
                out.push(decode_poll(&reply).unwrap().counter);
            }
            out
        };
        let on_harness = counters(&mut h);
        assert_eq!(on_harness, vec![49, 48, 50, 49, 48]);
        assert_eq!(counters(&mut s), on_harness);
        assert_eq!(h.log, s.log);
    }
}

#[test]
fn timeout_without_the_combo_leaves_the_unlock_in_progress() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        let (s, fw, sim) = both::run(vec![]);
        assert_eq!(s.unlock, Err(UnlockError::TimedOut { waited: TIMEOUT }));
        assert_eq!(s.counters.len(), max_polls());
        assert!(s.counters.iter().all(|c| *c == COUNTER_MAX));
        // via.c 215-223: vial_lock is skipped during an unlock, so vile
        // does not send it and says so. The keyboard stays locked.
        assert_eq!(s.lock, Err(UnlockError::LockSkipped));
        assert_eq!(fw, (false, true));
        assert_eq!(sim, (false, true));
    }
}

#[test]
fn keys_released_partway_start_the_count_over() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        // Held for 19 polls, released before the 20th, held again before the
        // 30th: the count starts over at the release and needs 50 more
        // polls.
        let (s, fw, _) = both::run(vec![
            (0, Act::Hold),
            (20 * 150, Act::Release),
            (30 * 150, Act::Hold),
        ]);
        assert_eq!(s.unlock, Ok(()));
        assert_eq!(s.counters[18], COUNTER_MAX - 19);
        assert!(s.counters[19..29].iter().all(|c| *c == COUNTER_MAX));
        assert_eq!(s.counters.len(), 29 + usize::from(COUNTER_MAX));
        assert_eq!(s.lock, Ok(()));
        assert_eq!(fw, (false, false));

        // Released for good: the flow times out.
        let (s, fw, _) = both::run(vec![(0, Act::Hold), (20 * 150, Act::Release)]);
        assert_eq!(s.unlock, Err(UnlockError::TimedOut { waited: TIMEOUT }));
        assert_eq!(s.lock, Err(UnlockError::LockSkipped));
        assert_eq!(fw, (false, true));
    }
}

#[test]
fn a_reboot_partway_ends_the_unlock_locked() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        // vile_fw_boot clears the unlock and the held keys, as a replug.
        let (s, fw, sim) = both::run(vec![(0, Act::Hold), (20 * 150, Act::Reboot)]);
        assert_eq!(s.unlock, Err(UnlockError::Ended));
        assert_eq!(s.counters.len(), 20);
        assert_eq!(s.lock, Ok(()));
        assert_eq!(fw, (false, false));
        assert_eq!(sim, (false, false));
    }
}

#[test]
fn an_unlock_vile_did_not_make_is_refused() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use vile_fw::{Firmware, FirmwareTransport};
        let mut state = owner_state();
        // Left unlocked by Vial: refused, nothing but the status is sent.
        state.unlocked = true;
        let mut kb = owner_keyboard();
        kb.state_mut().unlocked = true;
        let (mut s, _) = both::simulator(kb, &vec![]);
        assert_eq!(
            unlock::unlock(&mut s, TIMEOUT, &mut |_| {}).err(),
            Some(UnlockError::AlreadyUnlocked)
        );
        assert_eq!(s.log.len(), 1);
        // Another client's unlock in progress, on the harness.
        let mut t = FirmwareTransport::new(
            Firmware::seeded(&vile_sim::Profile::named("corne-owner"), &owner_state()).unwrap(),
        );
        t.firmware.set_unlock_in_progress(true);
        assert_eq!(
            unlock::unlock(&mut t, TIMEOUT, &mut |_| {}).err(),
            Some(UnlockError::InProgress)
        );
        assert!(t.writes().is_empty());
    }
}

/// Firmware and reset keycodes: refused while locked, written and read
/// back while unlocked, on the harness and the simulator alike, and the
/// keyboard locked at the end.
#[test]
fn firmware_keycodes_are_written_only_while_unlocked() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use std::collections::BTreeMap;
        use support::harness::{image, read};
        use vile_device::{ReadTransport, write::WriteTransport};
        use vile_plan::{
            DeviceWriter, Field, Journal, Outcome, Staged, Value, execute, load, plan, reconcile,
        };

        // QK_BOOT at L6 r0c0 (the runbook's key), a QK_BOOT combo output
        // and a QK_REBOOT tap dance.
        let edits = || {
            vec![
                (
                    Field::Key {
                        layer: 6,
                        row: 0,
                        col: 0,
                    },
                    Value::Keycode(QK_BOOT),
                ),
                (
                    Field::Combo { index: 5 },
                    Value::Bytes(words(&[KC_F21, KC_F22, KC_NO, KC_NO, QK_BOOT])),
                ),
                (
                    Field::TapDance { index: 1 },
                    Value::Bytes(words(&[QK_REBOOT, KC_NO, KC_NO, KC_NO, 200])),
                ),
            ]
        };

        // One run: read, plan, refuse while locked, unlock, write, lock,
        // read and reconcile. `reboot` runs between the unlock and the first
        // write.
        fn cycle<T: ReadTransport + WriteTransport>(
            t: &mut T,
            edits: &[(Field, Value)],
            reboot: &mut dyn FnMut(&mut T),
        ) -> (Outcome, bool, Result<(), UnlockError>, vile_plan::Image) {
            let dir = tempfile::tempdir().unwrap();
            let backup = read(t);
            let base = image(&backup);
            let mut want = base.clone();
            for (f, v) in edits {
                want.values.insert(*f, v.clone());
            }
            let p =
                approve(plan(&backup, Staged::Image(&want), &backup, &BTreeMap::new()).unwrap());
            assert_eq!(p.plan().steps.len(), 3);
            assert!(
                p.plan()
                    .steps
                    .iter()
                    .all(|s| vile_plan::op_needs_unlock(&s.op))
            );
            // Locked: every step refused, nothing sent.
            let refused = DeviceWriter::new(&mut *t, &p, &base.shape).err().unwrap();
            assert_eq!(refused.len(), 3);
            assert!(
                refused
                    .iter()
                    .all(|r| r.to_string().contains("needs unlock"))
            );

            let proof = unlock::unlock(t, TIMEOUT, &mut |_| {}).unwrap();
            reboot(t);
            let mut journal = Journal::create(&dir.path().join("j"), &p, &backup).unwrap();
            let mut w = DeviceWriter::unlocked(&mut *t, &p, &base.shape, proof).unwrap();
            let outcome = execute(&p, &mut journal, &mut w).unwrap();
            drop(w);
            let locked = unlock::lock(t);
            let after = image(&read(t));
            let r = reconcile(&load(&dir.path().join("j")).unwrap(), Ok(&after));
            (outcome, r.synchronized, locked, after)
        }

        let mut h = both::harness(&owner_state(), &vec![(0, Act::Hold)]);
        let (mut s, _) = both::simulator(owner_keyboard(), &vec![(0, Act::Hold)]);
        let (outcome, synced, locked, after) = cycle(&mut h, &edits(), &mut |_| {});
        assert_eq!(outcome, Outcome::Finished);
        assert!(synced);
        assert_eq!(locked, Ok(()));
        assert_eq!(h.inner.firmware.lock_state(), (false, false));
        let on_sim = cycle(&mut s, &edits(), &mut |_| {});
        assert_eq!(on_sim, (outcome, synced, locked, after.clone()));
        assert_eq!(h.log, s.log, "harness and simulator exchanges");
        // Persisted across a reboot, locked.
        h.inner.firmware.reboot();
        assert_eq!(image(&read(&mut h)).values, after.values);
        drop(h);
        // Every field but the three equals the fixture.
        let mut fresh = both::harness(&owner_state(), &vec![]);
        let base = image(&read(&mut fresh));
        drop(fresh);
        for (f, v) in &base.values {
            match edits().iter().find(|(e, _)| e == f) {
                Some((_, want)) => assert_eq!(&after.values[f], want, "{}", f.name()),
                None => assert_eq!(&after.values[f], v, "{}", f.name()),
            }
        }

        // A reboot between the unlock and the first write relocks the
        // keyboard: the writer refuses to send, nothing is written.
        let mut h = both::harness(&owner_state(), &vec![(0, Act::Hold)]);
        let before = h.inner.firmware.eeprom();
        let (outcome, synced, locked, _) =
            cycle(&mut h, &edits(), &mut |t| t.inner.firmware.reboot());
        match outcome {
            Outcome::Stopped {
                step: 0,
                stop: vile_plan::Stop::SendFailed(reason),
            } => assert!(reason.contains("locked again"), "{reason}"),
            other => panic!("{other:?}"),
        }
        assert!(!synced);
        assert_eq!(locked, Ok(()));
        assert_eq!(h.inner.firmware.eeprom(), before);
    }
}

/// vial-qmk's firewall, on both: while locked, a set_keycode stores
/// QK_BOOT (no guard), a combo's output is zeroed but not its inputs.
#[test]
fn the_firmware_firewall_matches_the_simulator() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use vile_fw::{Firmware, FirmwareTransport};
        let mut key = [0u8; 32];
        key[..6].copy_from_slice(&[0x05, 0x06, 0x00, 0x00, 0x7c, 0x00]);
        let mut combo = [0u8; 32];
        combo[..4].copy_from_slice(&[0xfe, 0x0d, 0x04, 0x05]);
        combo[4..14].copy_from_slice(&words(&[QK_BOOT, KC_F22, KC_NO, KC_NO, QK_BOOT]));
        let mut get = [0u8; 32];
        get[..4].copy_from_slice(&[0xfe, 0x0d, 0x03, 0x05]);
        let mut fw =
            Firmware::seeded(&vile_sim::Profile::named("corne-owner"), &owner_state()).unwrap();
        let mut kb = owner_keyboard();
        for p in [key, combo] {
            assert_eq!(fw.exchange_write(p).unwrap(), kb.exchange(p).unwrap());
        }
        let stored = fw.exchange_payload(get).unwrap();
        assert_eq!(stored, kb.exchange(get).unwrap());
        assert_eq!(
            &stored[1..11],
            &words(&[QK_BOOT, KC_F22, KC_NO, KC_NO, KC_NO])[..]
        );
        let mut t = FirmwareTransport::new(fw);
        let keymap = support::harness::image(&support::harness::read(&mut t));
        assert_eq!(
            keymap.values[&vile_plan::Field::Key {
                layer: 6,
                row: 0,
                col: 0
            }],
            vile_plan::Value::Keycode(QK_BOOT)
        );
    }
}
