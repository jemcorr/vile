//! Every read and write suite on every keyboard profile in
//! [`vile_fw::BOARDS`], the harness and the simulator side by side. Every
//! position, layer, entry index, encoder, layout option bit and unlock key
//! comes from the profile (its `capacity.json` and its definition), never
//! from the Corne.
//!
//! Per profile:
//!
//! - `reads`: the firmware's definition bytes, every reply of a full
//!   snapshot, the decoded document and the capability report equal the
//!   simulator's, and the report equals `capacity.json`; an erased store
//!   reads as `SimKeyboard::factory`.
//! - `keymap`: a key on the first and on the last layer, written, read
//!   back, persisted across a reboot and restored to a byte-equal EEPROM.
//! - `entries`: the last index of every dynamic entry type the firmware
//!   has, and one QMK setting of each width when it has settings, likewise.
//! - `unlocked`: with the profile's unlock keys held, one plan that writes
//!   `QK_BOOT` on the last layer, every encoder direction, the highest
//!   layout option bit the firmware stores and a macro spanning two
//!   chunks; unlock, write, lock, persist, restore.
//! - `apply`: the same edits through `vile-apply`'s review and approve on
//!   a harness backend and on a simulator backend.
//!
//! Each write cycle runs on the harness and the simulator and asserts
//! that both saw the same packets and replies.
#![cfg_attr(
    vile_fw_unavailable,
    allow(dead_code, unused_imports, unused_variables, clippy::needless_return)
)]
mod support;
use support::*;
use vile_core::geometry::{DefinitionShape, definition_shape};
use vile_plan::{Field, Image, Value};
use vile_sim::{Profile, SimKeyboard};

const KC_NO: u16 = 0x0000;
const KC_A: u16 = 0x0004;
const KC_B: u16 = 0x0005;
const KC_C: u16 = 0x0006;
const KC_F21: u16 = 0x0070;
const KC_F22: u16 = 0x0071;
const KC_F23: u16 = 0x0072;
const KC_F24: u16 = 0x0073;
const QK_BOOT: u16 = 0x7c00;

/// Little-endian words, as entries store them.
fn words(w: &[u16]) -> Vec<u8> {
    w.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn shape(profile: &Profile) -> DefinitionShape {
    definition_shape(&serde_json::from_slice(&profile.definition).unwrap()).unwrap()
}

/// `name`'s firmware defaults with a distinct keycode at every matrix
/// position and encoder direction, a layout options value when the
/// definition has options, two macros, and entry 0 of every type set.
fn keyboard(name: &str) -> SimKeyboard {
    let profile = Profile::named(name);
    let shape = shape(&profile);
    let mut kb = SimKeyboard::factory(profile);
    let s = kb.state_mut();
    for (i, pair) in s.keymap.chunks_mut(2).enumerate() {
        pair.copy_from_slice(&(KC_A + (i % 26) as u16).to_be_bytes());
    }
    for (i, pair) in s.encoders.iter_mut().enumerate() {
        *pair = [KC_A + (i % 26) as u16, 0x0100 + (i % 26) as u16];
    }
    if shape.layout_labels {
        s.layout_options = 1;
    }
    let text = b"hello\0world\0";
    s.macros[..text.len()].copy_from_slice(text);
    if let Some(e) = s.tap_dance.first_mut() {
        e.copy_from_slice(&words(&[KC_A, KC_B, KC_NO, KC_NO, 150]));
    }
    if let Some(e) = s.combo.first_mut() {
        e.copy_from_slice(&words(&[KC_A, KC_B, KC_NO, KC_NO, KC_C]));
    }
    if let Some(e) = s.key_override.first_mut() {
        let mut ko = words(&[KC_A, KC_B, 0x0001]);
        ko.extend([0x02, 0x00, 0x00, 0x07]);
        e.copy_from_slice(&ko);
    }
    if let Some(e) = s.alt_repeat_key.first_mut() {
        let mut ar = words(&[KC_A, KC_B]);
        ar.extend([0x00, 0x08]);
        e.copy_from_slice(&ar);
    }
    kb
}

/// A key on layer 0 and a key on the last layer: the first and the last
/// matrix position of the definition's keys.
fn keymap_edits(kb: &SimKeyboard) -> Vec<(Field, Value)> {
    let shape = shape(kb.profile());
    let first = *shape.keys.first().unwrap();
    let last = *shape.keys.last().unwrap();
    let top = kb.profile().capacity.layers - 1;
    let key = |layer: u8, (row, col): (usize, usize)| Field::Key {
        layer,
        row: row as u8,
        col: col as u8,
    };
    vec![
        (key(0, first), Value::Keycode(KC_F24)),
        (key(top, last), Value::Keycode(KC_F23)),
    ]
}

/// The last index of every entry type the firmware has, and one setting of
/// each width (tapping term, tapping toggle, permissive hold, magic
/// flags) when it has QMK settings.
fn entry_edits(kb: &SimKeyboard, base: &Image) -> Vec<(Field, Value)> {
    let cap = &kb.profile().capacity;
    let mut edits = Vec::new();
    if cap.tap_dance > 0 {
        edits.push((
            Field::TapDance {
                index: cap.tap_dance - 1,
            },
            Value::Bytes(words(&[KC_F21, KC_F22, KC_F23, KC_F24, 180])),
        ));
    }
    if cap.combo > 0 {
        edits.push((
            Field::Combo {
                index: cap.combo - 1,
            },
            Value::Bytes(words(&[KC_F21, KC_F22, KC_NO, KC_NO, KC_F23])),
        ));
    }
    if cap.key_override > 0 {
        let mut ko = words(&[KC_A, KC_F24, 0x0003]);
        ko.extend([0x02, 0x00, 0x00, 0x07]);
        edits.push((
            Field::KeyOverride {
                index: cap.key_override - 1,
            },
            Value::Bytes(ko),
        ));
    }
    if cap.alt_repeat_key > 0 {
        let mut ar = words(&[KC_F21, KC_F22]);
        ar.extend([0x00, 0x08]);
        edits.push((
            Field::AltRepeatKey {
                index: cap.alt_repeat_key - 1,
            },
            Value::Bytes(ar),
        ));
    }
    if let Some(qsids) = &cap.settings {
        for qsid in [7, 20, 22, 21] {
            assert!(qsids.contains(&qsid), "{} lacks QSID {qsid}", cap.name);
            let field = Field::Setting { qsid };
            let Some(Value::Bytes(b)) = base.values.get(&field) else {
                panic!("setting {qsid} is not stored");
            };
            let mut b = b.clone();
            b[0] ^= 1;
            edits.push((field, Value::Bytes(b)));
        }
    }
    edits
}

/// `QK_BOOT` on the last layer, both directions of the highest encoder,
/// the highest layout option bit the firmware stores and the definition
/// uses, and a third macro long enough to span two 28-byte windows.
fn unlocked_edits(kb: &SimKeyboard, base: &Image) -> Vec<(Field, Value)> {
    let cap = &kb.profile().capacity;
    let shape = shape(kb.profile());
    let top = cap.layers - 1;
    let (row, col) = *shape.keys.first().unwrap();
    let mut edits = vec![(
        Field::Key {
            layer: top,
            row: row as u8,
            col: col as u8,
        },
        Value::Keycode(QK_BOOT),
    )];
    if let Some(&index) = shape.encoder_indices.last() {
        for (direction, code) in [(0, KC_F21), (1, KC_F22)] {
            edits.push((
                Field::Encoder {
                    layer: top,
                    index: index as u8,
                    direction,
                },
                Value::Keycode(code),
            ));
        }
    }
    if shape.layout_labels {
        let bits = shape
            .layout_option_bits
            .min(8 * u32::from(cap.layout_options_size));
        let Some(Value::Options(v)) = base.values.get(&Field::LayoutOptions) else {
            panic!("layout options are not stored");
        };
        edits.push((Field::LayoutOptions, Value::Options(v ^ (1 << (bits - 1)))));
    }
    let Some(Value::Bytes(buffer)) = base.values.get(&Field::Macros) else {
        panic!("the macro buffer is not stored");
    };
    let mut buffer = buffer.clone();
    let text = b"a macro longer than one chunk of the buffer";
    buffer[12..12 + text.len()].copy_from_slice(text);
    edits.push((Field::Macros, Value::Bytes(buffer)));
    edits
}

/// SimKeyboard is not Clone: a keyboard with the same profile and state.
fn copy(kb: &SimKeyboard) -> SimKeyboard {
    let mut k = SimKeyboard::factory(kb.profile().clone());
    *k.state_mut() = kb.state().clone();
    k
}

fn with(base: &Image, edits: &[(Field, Value)]) -> Image {
    let mut want = base.clone();
    for (field, value) in edits {
        assert_ne!(
            base.values.get(field),
            Some(value),
            "{} is no change",
            field.name()
        );
        want.values.insert(*field, value.clone());
    }
    want
}

#[cfg(not(vile_fw_unavailable))]
mod run {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;
    use std::time::Duration;
    use support::harness::{image, read};
    use vile_device::protocol::ReadRequest;
    use vile_device::unlock::{self, TIMEOUT};
    use vile_device::write::{ReadWrite, WriteRequest, WriteTransport};
    use vile_device::{
        Connection, DeviceBackend, DeviceDescriptor, ReadLimits, ReadTransport, Snapshot,
        TransportError, read_snapshot,
    };
    use vile_fw::{Firmware, FirmwareTransport};
    use vile_plan::{
        DeviceWriter, FieldState, Journal, Outcome, Staged, execute, load, op_needs_unlock, plan,
        reconcile,
    };
    use vile_sim::{SharedKeyboard, SimBackend, SimTransport, shared};

    pub type Log = Vec<([u8; 32], Result<[u8; 32], String>)>;

    /// Records every packet and its reply.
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

    /// The firmware seeded with `kb`'s state; with `hold`, the profile's
    /// unlock keys held for the whole run.
    pub fn firmware(kb: &SimKeyboard, hold: bool) -> FirmwareTransport {
        let mut fw = Firmware::seeded(kb.profile(), kb.state()).unwrap();
        if hold {
            let mut rows: BTreeMap<u8, u32> = BTreeMap::new();
            for [r, c] in &kb.profile().capacity.unlock_keys {
                *rows.entry(*r).or_default() |= 1 << c;
            }
            for (r, bits) in rows {
                fw.set_matrix_row(r, bits);
            }
        }
        FirmwareTransport::new(fw)
    }

    pub fn simulator(kb: &SimKeyboard, hold: bool) -> SharedKeyboard {
        let mut kb = copy(kb);
        kb.hold_unlock_keys(hold);
        shared(kb)
    }

    pub fn snapshot(t: &mut dyn ReadTransport) -> Snapshot {
        read_snapshot(t, Connection::default(), ReadLimits::default()).unwrap()
    }

    /// The compressed definition the firmware embeds.
    pub fn definition(fw: &mut FirmwareTransport) -> Vec<u8> {
        let size = fw.exchange(ReadRequest::DefinitionSize).unwrap();
        let size = u32::from_le_bytes(size[..4].try_into().unwrap()) as usize;
        let mut def = Vec::new();
        for page in 0..size.div_ceil(32) {
            def.extend(
                fw.exchange(ReadRequest::DefinitionChunk(page as u32))
                    .unwrap(),
            );
        }
        def.truncate(size);
        def
    }

    /// Plans `want` against a fresh read, journals and executes it, with an
    /// unlock and a lock around the writes when a step needs it; returns
    /// the outcome, the planned field states and the reconciliation's
    /// verdict.
    pub fn run_plan<T: ReadTransport + WriteTransport + ?Sized>(
        t: &mut T,
        baseline: &Snapshot,
        want: &Image,
        dir: &std::path::Path,
    ) -> (Outcome, Vec<FieldState>, bool) {
        let fresh = read(&mut &mut *t);
        let p = approve(plan(baseline, Staged::Image(want), &fresh, &BTreeMap::new()).unwrap());
        let needs_unlock = p.plan().steps.iter().any(|s| op_needs_unlock(&s.op));
        let shape = image(&fresh).shape;
        let mut journal = Journal::create(dir, &p, &fresh).unwrap();
        let outcome = if needs_unlock {
            let proof = unlock::unlock(t, TIMEOUT, &mut |_| {}).unwrap();
            let mut w = DeviceWriter::unlocked(&mut *t, &p, &shape, proof).unwrap();
            let outcome = execute(&p, &mut journal, &mut w).unwrap();
            drop(w);
            unlock::lock(t).unwrap();
            outcome
        } else {
            let mut w = DeviceWriter::new(&mut *t, &p, &shape).unwrap();
            execute(&p, &mut journal, &mut w).unwrap()
        };
        let after = Image::from_consistent_read(&read(&mut &mut *t)).unwrap();
        let r = reconcile(&load(dir).unwrap(), Ok(&after));
        let states = r.planned.into_iter().map(|(_, s)| s).collect();
        (outcome, states, r.synchronized)
    }

    /// Writes `edits` and restores the baseline on the harness and the
    /// simulator: each run finishes verified and synchronized, persists
    /// across a reboot, and its restore leaves a byte-equal EEPROM (the
    /// simulator: an equal state). Both see the same packets and replies.
    pub fn cycle(
        kb: &SimKeyboard,
        hold: bool,
        edits: fn(&SimKeyboard, &Image) -> Vec<(Field, Value)>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut h = Rec {
            inner: firmware(kb, hold),
            log: Vec::new(),
        };
        let sim = simulator(kb, hold);
        let mut s = Rec {
            inner: SimTransport::new(sim.clone()),
            log: Vec::new(),
        };
        let sim_before = sim.lock().unwrap().state().clone();
        let eeprom_before = h.inner.firmware.eeprom();

        let mut fields = 0;
        for (name, t) in [
            ("harness", &mut h as &mut dyn ReadWrite),
            ("simulator", &mut s as &mut dyn ReadWrite),
        ] {
            let backup = read(t);
            let base = image(&backup);
            let edits = edits(kb, &base);
            assert!(!edits.is_empty());
            fields = edits.len();
            let want = with(&base, &edits);
            let (outcome, states, synchronized) =
                run_plan(t, &backup, &want, &dir.path().join(format!("{name}-w")));
            assert_eq!(outcome, Outcome::Finished, "{name}");
            assert_eq!(states, vec![FieldState::Verified; edits.len()], "{name}");
            assert!(synchronized, "{name}");
            let after = read(t);
            assert_eq!(image(&after).values, want.values, "{name}");
            let (outcome, states, synchronized) =
                run_plan(t, &after, &base, &dir.path().join(format!("{name}-r")));
            assert_eq!(outcome, Outcome::Finished, "{name} restore");
            assert_eq!(
                states,
                vec![FieldState::Verified; edits.len()],
                "{name} restore"
            );
            assert!(synchronized, "{name} restore");
            assert_eq!(image(&read(t)), base, "{name} restore");
        }
        assert!(fields > 0);
        assert_eq!(h.log.len(), s.log.len(), "packet counts");
        for (i, (a, b)) in h.log.iter().zip(&s.log).enumerate() {
            assert_eq!(a, b, "exchange {i}");
        }

        // Persistence of the restore, and nothing else touched.
        h.inner.firmware.reboot();
        assert_eq!(h.inner.firmware.eeprom(), eeprom_before);
        assert_eq!(h.inner.firmware.side_effects(), (0, 0));
        assert_eq!(h.inner.firmware.lock_state(), (false, false));
        let mut sim_after = sim.lock().unwrap().state().clone();
        sim_after.unlocked = sim_before.unlocked;
        assert_eq!(sim_after, sim_before);
    }

    /// A write that persists: written, rebooted, read back.
    pub fn persists(
        kb: &SimKeyboard,
        hold: bool,
        edits: fn(&SimKeyboard, &Image) -> Vec<(Field, Value)>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut t = firmware(kb, hold);
        let backup = read(&mut t);
        let base = image(&backup);
        let want = with(&base, &edits(kb, &base));
        let (outcome, _, synchronized) = run_plan(&mut t, &backup, &want, dir.path());
        assert_eq!(outcome, Outcome::Finished);
        assert!(synchronized);
        t.firmware.reboot();
        assert_eq!(image(&read(&mut t)).values, want.values);
    }

    /// A [`DeviceBackend`] over one running firmware, path `harness:0`.
    pub struct FirmwareBackend(pub Rc<RefCell<FirmwareTransport>>);

    struct Handle(Rc<RefCell<FirmwareTransport>>);

    impl ReadTransport for Handle {
        fn exchange(&mut self, r: ReadRequest) -> Result<[u8; 32], TransportError> {
            self.0.borrow_mut().exchange(r)
        }
    }

    impl WriteTransport for Handle {
        fn write(&mut self, w: WriteRequest) -> Result<[u8; 32], TransportError> {
            self.0.borrow_mut().write(w)
        }

        fn wait(&mut self, d: Duration) {
            self.0.borrow_mut().wait(d)
        }
    }

    impl DeviceBackend for FirmwareBackend {
        fn name(&self) -> &'static str {
            "harness"
        }

        fn list(&mut self) -> Result<Vec<DeviceDescriptor>, String> {
            let mut d = DeviceDescriptor {
                path: "harness:0".into(),
                vendor_id: 0,
                product_id: 0,
                product: Some(self.0.borrow().firmware.profile().into()),
                serial: Some(vile_device::backend::SERIAL_MARKER.into()),
                uid: None,
                vial_protocol: None,
                error: None,
                requests: 0,
            };
            vile_device::backend::identify_into(&mut Handle(self.0.clone()), &mut d);
            Ok(vec![d])
        }

        fn open(&mut self, path: &str) -> Result<Box<dyn ReadTransport>, String> {
            assert_eq!(path, "harness:0");
            Ok(Box::new(Handle(self.0.clone())))
        }

        fn open_writer(&mut self, path: &str) -> Result<Box<dyn ReadWrite>, String> {
            assert_eq!(path, "harness:0");
            Ok(Box::new(Handle(self.0.clone())))
        }
    }

    /// Reviews and approves the open layout with every edit through
    /// `vile-apply` on `backend`; returns the review's summary lines and
    /// the verdict's.
    pub fn apply_doc(
        backend: &mut dyn DeviceBackend,
        doc: vile_core::Document,
        journal: &std::path::Path,
    ) -> (Vec<String>, vile_apply::Verdict) {
        use vile_apply::{Request, Section, Target, UnlockMode, review};
        let req = Request {
            path: None,
            target: Target::Document {
                sections: Section::present_in(&doc),
                doc: Box::new(doc),
                label: "the open layout".into(),
            },
            unlock: UnlockMode::Auto,
        };
        let reviewed = review(backend, &req, &mut |_| {}).unwrap();
        let r = reviewed.review();
        assert!(r.blocked.is_none(), "{:?}", r.blocked);
        assert!(!r.noop);
        assert!(r.unlock.is_some(), "QK_BOOT needs an unlock");
        let lines = r.changes.iter().map(ToString::to_string).collect();
        let digest = r.digest.clone();
        let verdict = reviewed.approve(&digest, journal, &mut |_| {}).unwrap();
        (lines, verdict)
    }

    /// `snapshot`'s document with every edit of the keymap, entry and
    /// unlocked suites, as the app's open layout would hold them: the
    /// edits stored into a scratch simulator, read back and exported.
    pub fn edited_document(kb: &SimKeyboard, snapshot: &Snapshot) -> vile_core::Document {
        let base = image(snapshot);
        let mut edits = keymap_edits(kb);
        edits.extend(entry_edits(kb, &base));
        edits.extend(unlocked_edits(kb, &base));
        let mut scratch = copy(kb);
        let (rows, cols) = (kb.profile().rows, kb.profile().cols);
        let encoders = usize::from(kb.profile().capacity.encoders);
        let s = scratch.state_mut();
        for (field, value) in edits {
            match (field, value) {
                (Field::Key { layer, row, col }, Value::Keycode(k)) => {
                    let i = 2
                        * ((usize::from(layer) * rows + usize::from(row)) * cols
                            + usize::from(col));
                    s.keymap[i..i + 2].copy_from_slice(&k.to_be_bytes());
                }
                (
                    Field::Encoder {
                        layer,
                        index,
                        direction,
                    },
                    Value::Keycode(k),
                ) => {
                    s.encoders[usize::from(layer) * encoders + usize::from(index)]
                        [usize::from(direction)] = k;
                }
                (Field::LayoutOptions, Value::Options(v)) => s.layout_options = v,
                (Field::Macros, Value::Bytes(b)) => s.macros = b,
                (Field::TapDance { index }, Value::Bytes(b)) => {
                    s.tap_dance[usize::from(index)].copy_from_slice(&b)
                }
                (Field::Combo { index }, Value::Bytes(b)) => {
                    s.combo[usize::from(index)].copy_from_slice(&b)
                }
                (Field::KeyOverride { index }, Value::Bytes(b)) => {
                    s.key_override[usize::from(index)].copy_from_slice(&b)
                }
                (Field::AltRepeatKey { index }, Value::Bytes(b)) => {
                    s.alt_repeat_key[usize::from(index)].copy_from_slice(&b)
                }
                (Field::Setting { qsid }, Value::Bytes(b)) => {
                    s.settings.insert(qsid, b);
                }
                other => panic!("{other:?}"),
            }
        }
        let exported = snapshot_of(scratch).export().unwrap();
        vile_core::Document::from_vil_bytes(&exported).unwrap().0
    }

    pub fn snapshot_of(kb: SimKeyboard) -> Snapshot {
        snapshot(&mut SimTransport::new(shared(kb)))
    }

    pub fn sim_backend(kb: &SharedKeyboard) -> SimBackend {
        let mut b = SimBackend::new();
        b.add(kb.clone());
        b
    }
}

// --- the suites, one function per domain -------------------------------

fn reads(name: &str) {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use run::*;
        use vile_device::capability::Capability;
        use vile_sim::SimTransport;
        let mut kb = keyboard(name);
        let cap = kb.profile().capacity.clone();
        let mut fw = firmware(&kb, false);
        assert_eq!(
            definition(&mut fw),
            kb.profile().compressed,
            "definition bytes"
        );
        let skip = fw.firmware.log().len();
        let a = snapshot(&mut fw);
        for &(payload, reply) in &fw.firmware.log()[skip..] {
            assert_eq!(reply, kb.handle(payload), "reply to {payload:02x?}");
        }
        let b = snapshot(&mut SimTransport::new(vile_sim::shared(copy(&kb))));
        assert!(a.consistent && a.is_baseline());
        assert_eq!(a.domains, b.domains);
        assert_eq!(a.decoded.document, b.decoded.document);
        assert_eq!(a.capabilities, b.capabilities);
        assert_eq!(a.export().unwrap(), b.export().unwrap());
        assert_eq!(a.request_count, b.request_count);

        // The report equals capacity.json; a count of 0 reads as Absent.
        let c = &a.capabilities;
        let count = |n: u8| {
            if n == 0 {
                Capability::Absent
            } else {
                Capability::Present(n)
            }
        };
        assert_eq!(c.uid, cap.uid);
        assert_eq!(c.vial_protocol, cap.vial_protocol);
        assert_eq!(c.via_protocol, Capability::Present(cap.via_protocol));
        assert_eq!(c.vialrgb, cap.vialrgb);
        assert_eq!(
            (c.matrix_rows, c.matrix_cols),
            (kb.profile().rows, kb.profile().cols)
        );
        assert_eq!(
            c.encoders,
            if cap.encoders == 0 {
                Capability::Absent
            } else {
                Capability::Present(usize::from(cap.encoders))
            }
        );
        assert_eq!(c.layers, Capability::Present(cap.layers));
        assert_eq!(c.macro_count, Capability::Present(cap.macro_count));
        assert_eq!(
            c.macro_buffer_size,
            Capability::Present(cap.macro_buffer_size)
        );
        assert_eq!(c.tap_dance, count(cap.tap_dance));
        assert_eq!(c.combo, count(cap.combo));
        assert_eq!(c.key_override, count(cap.key_override));
        assert_eq!(c.alt_repeat_key, count(cap.alt_repeat_key));
        match &c.features {
            Capability::Present(f) => assert_eq!(f.bits, cap.feature_bits),
            Capability::Absent => assert_eq!(cap.feature_bits, 0),
            other => panic!("features: {other:?}"),
        }
        match (&c.settings, &cap.settings) {
            (Capability::Present(got), Some(want)) => assert_eq!(got, want),
            (Capability::Absent, None) => {}
            other => panic!("settings: {other:?}"),
        }

        // An erased store boots into the firmware's defaults, which
        // SimKeyboard::factory models.
        // One firmware instance per profile at a time.
        drop(fw);
        let factory = snapshot(&mut SimTransport::new(vile_sim::shared(
            SimKeyboard::factory(Profile::named(name)),
        )));
        for fill in [0x00, 0xff] {
            let mut t = vile_fw::FirmwareTransport::new(vile_fw::Firmware::erased(name, fill));
            let got = snapshot(&mut t);
            assert_eq!(got.domains, factory.domains, "erased to {fill:#04x}");
            assert_eq!(got.decoded.document, factory.decoded.document);
        }
    }
}

fn keymap(name: &str) {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    run::cycle(&keyboard(name), false, |kb, _| keymap_edits(kb));
}

fn entries(name: &str) {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        let kb = keyboard(name);
        let cap = &kb.profile().capacity;
        let has_any = cap.tap_dance + cap.combo + cap.key_override + cap.alt_repeat_key > 0
            || cap.settings.is_some();
        if !has_any {
            // Nothing to write: every entry type and settings are off.
            return;
        }
        run::cycle(&kb, false, entry_edits);
        run::persists(&kb, false, entry_edits);
    }
}

fn unlocked(name: &str) {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        let kb = keyboard(name);
        run::cycle(&kb, true, unlocked_edits);
        run::persists(&kb, true, unlocked_edits);
    }
}

fn apply(name: &str) {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use run::*;
        use std::cell::RefCell;
        use std::rc::Rc;
        use support::harness::{image, read};
        let kb = keyboard(name);
        let dir = tempfile::tempdir().unwrap();

        let fw = Rc::new(RefCell::new(firmware(&kb, true)));
        let eeprom_before = fw.borrow().firmware.eeprom();
        let doc = edited_document(&kb, &snapshot(&mut *fw.borrow_mut()));
        let (lines, verdict) = apply_doc(
            &mut FirmwareBackend(fw.clone()),
            doc.clone(),
            &dir.path().join("h"),
        );
        assert!(verdict.synchronized, "{verdict:?}");
        assert!(verdict.relocked);
        verdict.result().unwrap();
        assert_ne!(fw.borrow().firmware.eeprom(), eeprom_before);
        assert_eq!(fw.borrow().firmware.lock_state(), (false, false));

        let sim = simulator(&kb, true);
        let (sim_lines, sim_verdict) =
            apply_doc(&mut sim_backend(&sim), doc, &dir.path().join("s"));
        assert_eq!(sim_lines, lines);
        assert_eq!(sim_verdict.fields, verdict.fields);
        assert!(sim_verdict.synchronized);
        assert_eq!(sim_verdict.counts, verdict.counts);
        // Both keyboards end up holding the same values.
        let mut fw = Rc::try_unwrap(fw).ok().unwrap().into_inner();
        let mut st = vile_sim::SimTransport::new(sim);
        assert_eq!(image(&read(&mut fw)).values, image(&read(&mut st)).values);
    }
}

/// One test per profile and suite, so the coverage table reads off the
/// test names.
macro_rules! per_board {
    ($($suite:ident),* $(,)?) => {
        $(mod $suite {
            #[test] fn corne_owner() { super::$suite("corne-owner") }
            #[test] fn crkbd_vial_reduced() { super::$suite("crkbd-vial-reduced") }
            #[test] fn bdn9_rev2() { super::$suite("bdn9-rev2") }
            #[test] fn southpaw_fullsize() { super::$suite("southpaw-fullsize") }
            #[test] fn elora() { super::$suite("elora") }
            #[test] fn bigbae() { super::$suite("bigbae") }
            #[test] fn winry315() { super::$suite("winry315") }
        })*
    };
}

per_board!(reads, keymap, entries, unlocked, apply);

#[test]
fn every_board_profile_has_its_suites() {
    assert_eq!(
        vile_fw::BOARDS,
        &[
            "corne-owner",
            "crkbd-vial-reduced",
            "bdn9-rev2",
            "southpaw-fullsize",
            "elora",
            "bigbae",
            "winry315",
        ],
        "add the new profile to per_board! in this file"
    );
    for name in vile_fw::BOARDS {
        assert!(
            Profile::names().contains(name),
            "no simulator profile {name}"
        );
    }
}

/// A definition can use more layout option bits than its firmware stores
/// (southpaw-fullsize: 11 bits, `VIA_EEPROM_LAYOUT_OPTIONS_SIZE` 1). An
/// option above the stored bytes stops the apply after one write, leaves
/// the store as it was, and the verdict says why, on the harness and the
/// simulator alike. The protocol does not report the size, so the test
/// takes it from `capacity.json`.
#[test]
fn a_layout_option_the_firmware_cannot_store_is_explained() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use run::*;
        use std::cell::RefCell;
        use std::rc::Rc;
        let mut checked = 0;
        for name in vile_fw::BOARDS {
            let kb = keyboard(name);
            let shape = shape(kb.profile());
            let stored = 8 * u32::from(kb.profile().capacity.layout_options_size);
            if !shape.layout_labels || shape.layout_option_bits <= stored {
                continue;
            }
            checked += 1;
            let dir = tempfile::tempdir().unwrap();
            let fw = Rc::new(RefCell::new(firmware(&kb, false)));
            let snap = snapshot(&mut *fw.borrow_mut());
            let mut doc = vile_core::Document::from_vil_bytes(&snap.export().unwrap())
                .unwrap()
                .0;
            doc.layout_options ^= 1 << stored;
            let eeprom = fw.borrow().firmware.eeprom();
            let sim = simulator(&kb, false);
            for (who, backend) in [
                (
                    "harness",
                    &mut FirmwareBackend(fw.clone()) as &mut dyn vile_device::DeviceBackend,
                ),
                ("simulator", &mut sim_backend(&sim)),
            ] {
                use vile_apply::{Request, Section, Target, UnlockMode, review};
                let req = Request {
                    path: None,
                    target: Target::Document {
                        doc: Box::new(doc.clone()),
                        label: "the open layout".into(),
                        sections: vec![Section::LayoutOptions],
                    },
                    unlock: UnlockMode::Never,
                };
                let reviewed = review(backend, &req, &mut |_| {}).unwrap();
                let digest = reviewed.review().digest.clone();
                let verdict = reviewed
                    .approve(&digest, &dir.path().join(who), &mut |_| {})
                    .unwrap();
                assert!(!verdict.synchronized, "{name} {who}");
                assert_eq!(verdict.counts.writes, 1, "{name} {who}");
                let why = format!(
                    "stored only the low {} byte(s) of the layout options",
                    stored / 8
                );
                assert!(
                    verdict.write.iter().any(|l| l.contains(&why)),
                    "{name} {who}: {:?}",
                    verdict.write
                );
            }
            assert_eq!(fw.borrow().firmware.eeprom(), eeprom, "{name}");
        }
        assert!(
            checked > 0,
            "no profile stores fewer layout option bits than it uses"
        );
    }
}
