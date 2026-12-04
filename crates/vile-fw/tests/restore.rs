//! Plans executed against the firmware's own store, then read back through
//! `raw_hid_receive`. No HID write request exists in vile: the harness
//! target stores each value with the firmware's storage functions (the
//! seeding path), so this proves the plan, the `-1` mapping and the restore
//! against real firmware storage and reads, not the write commands.
#![cfg_attr(
    vile_fw_unavailable,
    allow(dead_code, unused_imports, clippy::needless_return)
)]
use std::collections::BTreeMap;
use vile_core::Document;
use vile_device::protocol::{self, ReadRequest};
use vile_device::{Connection, Domain, ReadLimits, ReadTransport, Snapshot, read_snapshot};
use vile_plan::{
    Field, FieldState, Image, Journal, Operation, Outcome, Staged, StepTarget, Value, execute,
    load, plan, reconcile,
};
use vile_sim::{Profile, SimKeyboard, SimState};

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

fn profile() -> Profile {
    Profile::named("corne-owner")
}

/// The fixture as the owner's Corne stores it: KC_TRNS at every matrix
/// position outside the layout, which `corne.vil` holds as -1.
fn owner_state() -> SimState {
    let doc = fixture();
    let mut kb = SimKeyboard::from_document(profile(), &doc).unwrap();
    let shape = vile_core::geometry::definition_shape(
        &serde_json::from_slice(&profile().definition).unwrap(),
    )
    .unwrap();
    for layer in 0..doc.layer_count() {
        for r in 0..shape.rows {
            for c in 0..shape.cols {
                if !shape.keys.contains(&(r, c)) {
                    kb.set_keycode(layer, r, c, 0x0001);
                }
            }
        }
    }
    kb.state().clone()
}

#[cfg(not(vile_fw_unavailable))]
mod harness {
    use super::*;
    use vile_fw::{Firmware, FirmwareTransport, Stored};

    pub fn read(t: &mut FirmwareTransport) -> Snapshot {
        read_snapshot(t, connection(), ReadLimits::default()).unwrap()
    }

    pub fn seeded(state: &SimState) -> FirmwareTransport {
        FirmwareTransport::new(Firmware::seeded(&profile(), state).unwrap())
    }

    /// A `StepTarget` that stores through the firmware's storage functions
    /// and reads back through `raw_hid_receive` with read requests only.
    pub struct Target {
        pub t: FirmwareTransport,
        pub cols: usize,
        pub rows: usize,
        pub macro_size: usize,
    }

    fn ask(t: &mut FirmwareTransport, r: ReadRequest) -> Result<[u8; 32], String> {
        let reply = t.exchange(r).map_err(|e| e.to_string())?;
        r.validate_reply(&reply).map_err(|e| e.to_string())?;
        Ok(reply)
    }

    fn entry(t: &mut FirmwareTransport, r: ReadRequest) -> Result<Value, String> {
        let reply = ask(t, r)?;
        if reply[0] != 0 {
            return Err(format!("status 0x{:02x}", reply[0]));
        }
        Ok(Value::Bytes(protocol::entry_bytes(r, &reply).to_vec()))
    }

    impl StepTarget for Target {
        fn apply(&mut self, op: &Operation) -> Result<(), String> {
            let fw = &mut self.t.firmware;
            let bytes = |v: &Value| match v {
                Value::Bytes(b) => Ok(b.clone()),
                other => Err(format!("{other:?} is not bytes")),
            };
            match (op.field, &op.to) {
                (Field::Key { layer, row, col }, Value::Keycode(code)) => {
                    fw.store(Stored::Keycode {
                        layer,
                        row,
                        col,
                        code: *code,
                    })
                }
                (
                    Field::Encoder {
                        layer,
                        index,
                        direction,
                    },
                    Value::Keycode(code),
                ) => fw.store(Stored::Encoder {
                    layer,
                    index,
                    direction,
                    code: *code,
                }),
                (Field::LayoutOptions, Value::Options(v)) => fw.store(Stored::LayoutOptions(*v)),
                (Field::Macros, v) => fw.store(Stored::MacroBuffer(&bytes(v)?)),
                (Field::TapDance { index }, v) => {
                    fw.store(Stored::TapDance(index, &bytes(v)?.try_into().unwrap()))
                }
                (Field::Combo { index }, v) => {
                    fw.store(Stored::Combo(index, &bytes(v)?.try_into().unwrap()))
                }
                (Field::KeyOverride { index }, v) => {
                    fw.store(Stored::KeyOverride(index, &bytes(v)?.try_into().unwrap()))
                }
                (Field::AltRepeatKey { index }, v) => {
                    fw.store(Stored::AltRepeatKey(index, &bytes(v)?.try_into().unwrap()))
                }
                (Field::Setting { qsid }, v) => fw.store(Stored::Setting(qsid, &bytes(v)?)),
                other => Err(format!("{other:?} does not fit")),
            }
        }

        fn read(&mut self, field: Field) -> Result<Value, String> {
            let t = &mut self.t;
            match field {
                Field::Key { layer, row, col } => {
                    let at = ((usize::from(layer) * self.rows + usize::from(row)) * self.cols
                        + usize::from(col))
                        * 2;
                    let r = ReadRequest::KeymapBuffer {
                        offset: at as u16,
                        size: 2,
                    };
                    let reply = ask(t, r)?;
                    Ok(Value::Keycode(u16::from_be_bytes([reply[4], reply[5]])))
                }
                Field::Encoder {
                    layer,
                    index,
                    direction,
                } => {
                    let reply = ask(t, ReadRequest::Encoder { layer, index })?;
                    Ok(Value::Keycode(
                        protocol::decode_encoder(&reply)[usize::from(direction)],
                    ))
                }
                Field::LayoutOptions => Ok(Value::Options(protocol::decode_layout_options(&ask(
                    t,
                    ReadRequest::LayoutOptions,
                )?))),
                Field::Macros => {
                    let mut out = Vec::new();
                    while out.len() < self.macro_size {
                        let size = (self.macro_size - out.len()).min(28) as u8;
                        let r = ReadRequest::MacroBuffer {
                            offset: out.len() as u16,
                            size,
                        };
                        out.extend_from_slice(protocol::buffer_data(r, &ask(t, r)?));
                    }
                    Ok(Value::Bytes(out))
                }
                Field::TapDance { index } => entry(t, ReadRequest::TapDance(index)),
                Field::Combo { index } => entry(t, ReadRequest::Combo(index)),
                Field::KeyOverride { index } => entry(t, ReadRequest::KeyOverride(index)),
                Field::AltRepeatKey { index } => entry(t, ReadRequest::AltRepeatKey(index)),
                Field::Setting { qsid } => {
                    let reply = ask(t, ReadRequest::SettingValue { qsid })?;
                    let raw = protocol::decode_setting(&reply).map_err(|e| e.to_string())?;
                    let width = protocol::setting_width(qsid).unwrap_or(31);
                    Ok(Value::Bytes(raw[..width].to_vec()))
                }
            }
        }
    }
}

/// Plans `staged` against the harness seeded with `start`, runs it through
/// a journal and returns the reads before and after, and the outcome.
#[cfg(not(vile_fw_unavailable))]
fn apply(start: &SimState, staged: Staged<'_>) -> (Snapshot, Snapshot, Outcome, vile_plan::Record) {
    let mut t = harness::seeded(start);
    let before = harness::read(&mut t);
    let p = plan(&before, staged, &before, &BTreeMap::new()).unwrap();
    let digest = p.digest();
    let approved = p.approve(&digest).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::create(dir.path(), &approved, &before).unwrap();
    let mut target = harness::Target {
        t,
        rows: before.shape.rows,
        cols: before.shape.cols,
        macro_size: usize::from(*before.capabilities.macro_buffer_size.present().unwrap()),
    };
    let outcome = execute(&approved, &mut journal, &mut target).unwrap();
    let after = harness::read(&mut target.t);
    let record = load(dir.path()).unwrap();
    // No write request reached the firmware: only the read allowlist.
    assert!(
        target
            .t
            .firmware
            .log()
            .iter()
            .all(|(payload, _)| protocol::is_read_payload(payload))
    );
    (before, after, outcome, record)
}

#[test]
fn a_snapshot_image_restores_byte_for_byte_into_a_differently_seeded_harness() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        // The backup: the owner's state, KC_TRNS outside the layout.
        let backup = {
            let mut t = harness::seeded(&owner_state());
            harness::read(&mut t)
        };
        let image = Image::from_snapshot(&backup).unwrap();
        // A harness holding the firmware's factory state instead.
        let factory = SimKeyboard::factory(profile()).state().clone();
        let (before, after, outcome, record) = apply(&factory, Staged::Image(&image));
        assert_ne!(before.domains, backup.domains);
        assert_eq!(outcome, Outcome::Finished);
        assert_eq!(after.domains, backup.domains);
        let fresh = Image::from_snapshot(&after).unwrap();
        let rec = reconcile(&record, Ok(&fresh));
        assert!(rec.synchronized);
        assert!(rec.planned.iter().all(|(_, s)| *s == FieldState::Verified));
        // 100 positions outside the layout went from KC_NO to KC_TRNS.
        let trns = record
            .header
            .plan
            .steps
            .iter()
            .filter(|s| {
                matches!(s.op.field, Field::Key { row, col, .. }
                    if !before.shape.keys.contains(&(usize::from(row), usize::from(col))))
            })
            .inspect(|s| assert_eq!(s.op.to, Value::Keycode(0x0001)))
            .count();
        assert_eq!(trns, 100);

        // The store survives the firmware's start-up sequence.
        let mut t = harness::seeded(&factory);
        let p = plan(
            &harness::read(&mut t),
            Staged::Image(&image),
            &harness::read(&mut t),
            &BTreeMap::new(),
        )
        .unwrap();
        let mut target = harness::Target {
            t,
            rows: before.shape.rows,
            cols: before.shape.cols,
            macro_size: 1583,
        };
        for step in &p.steps {
            target.apply(&step.op).unwrap();
        }
        target.t.firmware.reboot();
        assert_eq!(harness::read(&mut target.t).domains, backup.domains);
    }
}

#[test]
fn a_vil_document_keeps_what_the_harness_stores_outside_the_layout() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        let doc = fixture();
        let factory = SimKeyboard::factory(profile()).state().clone();
        let (before, after, outcome, _) = apply(&factory, Staged::Document(&doc));
        assert_eq!(outcome, Outcome::Finished);
        // The file's configuration is on the keyboard...
        assert_eq!(after.decoded.document, doc);
        // ...and the -1 positions kept their stored KC_NO: no KC_TRNS was
        // invented, no byte outside the layout moved.
        let (
            Some(vile_device::DomainRead::Read { raw: a }),
            Some(vile_device::DomainRead::Read { raw: b }),
        ) = (
            before.domains.get(&Domain::Keymap),
            after.domains.get(&Domain::Keymap),
        )
        else {
            panic!("keymap not read");
        };
        let s = &before.shape;
        for layer in 0..doc.layer_count() {
            for r in 0..s.rows {
                for c in 0..s.cols {
                    if !s.keys.contains(&(r, c)) {
                        let at = ((layer * s.rows + r) * s.cols + c) * 2;
                        assert_eq!(&a[at..at + 2], &b[at..at + 2]);
                        assert_eq!(&b[at..at + 2], &[0, 0]);
                    }
                }
            }
        }
    }
}
