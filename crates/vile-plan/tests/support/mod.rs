//! Shared test helpers: the owner's Corne profile on `SimKeyboard`.
#![allow(dead_code)]
use vile_core::Document;
use vile_device::{Connection, ReadLimits, Snapshot, read_snapshot};
use vile_sim::{Profile, SimKeyboard, SimTransport, shared};

pub fn fixture() -> Document {
    let path = format!(
        "{}/../../tests/fixtures/corne.vil",
        env!("CARGO_MANIFEST_DIR")
    );
    Document::from_vil_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .0
}

pub fn keyboard(doc: &Document) -> SimKeyboard {
    SimKeyboard::from_document(Profile::named("corne-owner"), doc).unwrap()
}

pub fn connection() -> Connection {
    Connection {
        backend: "sim".into(),
        path: Some("sim:0".into()),
        product: Some("Corne v4".into()),
        serial: Some("vial:f64c2b3c".into()),
        ..Connection::default()
    }
}

pub fn snapshot(keyboard: SimKeyboard) -> Snapshot {
    let mut t = SimTransport::new(shared(keyboard));
    read_snapshot(&mut t, connection(), ReadLimits::default()).unwrap()
}

/// Matrix positions the Corne layout does not use.
pub fn outside(snapshot: &Snapshot) -> Vec<(usize, usize)> {
    let s = &snapshot.shape;
    (0..s.rows)
        .flat_map(|r| (0..s.cols).map(move |c| (r, c)))
        .filter(|p| !s.keys.contains(p))
        .collect()
}

/// The fixture's keyboard with KC_TRNS at every position outside the
/// layout, as the owner's Corne stores it on layers 4 to 9.
pub fn with_trns(doc: &Document) -> SimKeyboard {
    let mut kb = keyboard(doc);
    let probe = snapshot(keyboard(doc));
    for layer in 0..doc.layer_count() {
        for &(r, c) in &outside(&probe) {
            kb.set_keycode(layer, r, c, 0x0001);
        }
    }
    kb
}

use vile_plan::{Field, Operation, StepTarget, Value};
use vile_sim::SharedKeyboard;

/// A fault injected at one step (0-based, counted by `apply` calls).
#[derive(Clone, Debug, PartialEq)]
pub enum StepFault {
    /// No effect; the send times out.
    Drop,
    /// The write lands; the acknowledgement is lost.
    LostAck,
    /// Acknowledged, nothing stored.
    EchoWithoutWrite,
    /// Gone before the write; every later call fails.
    Disconnect,
    /// Gone after the write lands.
    DisconnectAfterWrite,
    /// Another writer changes layer 9 r0c1 before the write; both land.
    ConcurrentElsewhere,
    /// Another writer stores 0x0004 in the same field right after the write.
    Overwritten,
    /// The write lands; the read-back fails.
    ReadFails,
    /// The process dies before the write.
    CrashBefore,
    /// The process dies after the write lands.
    CrashAfter,
}

impl StepFault {
    pub const ALL: [StepFault; 10] = [
        StepFault::Drop,
        StepFault::LostAck,
        StepFault::EchoWithoutWrite,
        StepFault::Disconnect,
        StepFault::DisconnectAfterWrite,
        StepFault::ConcurrentElsewhere,
        StepFault::Overwritten,
        StepFault::ReadFails,
        StepFault::CrashBefore,
        StepFault::CrashAfter,
    ];

    /// The step's write reached the store.
    pub fn lands(&self) -> bool {
        !matches!(
            self,
            StepFault::Drop
                | StepFault::EchoWithoutWrite
                | StepFault::Disconnect
                | StepFault::CrashBefore
        )
    }
}

/// A `StepTarget` over a `SimKeyboard`'s stored state. Test-only: it
/// assigns stored values directly and builds no request bytes.
pub struct FaultTarget {
    pub keyboard: SharedKeyboard,
    pub fault: Option<(usize, StepFault)>,
    pub applied: usize,
    gone: bool,
    last: Option<Field>,
}

impl FaultTarget {
    pub fn new(keyboard: SharedKeyboard, fault: Option<(usize, StepFault)>) -> FaultTarget {
        FaultTarget {
            keyboard,
            fault,
            applied: 0,
            gone: false,
            last: None,
        }
    }
}

fn store(kb: &mut vile_sim::SimKeyboard, field: Field, value: &Value) {
    let encoders = usize::from(kb.profile().capacity.encoders);
    if let (Field::Key { layer, row, col }, Value::Keycode(code)) = (field, value) {
        return kb.set_keycode(layer.into(), row.into(), col.into(), *code);
    }
    let state = kb.state_mut();
    match (field, value) {
        (
            Field::Encoder {
                layer,
                index,
                direction,
            },
            Value::Keycode(code),
        ) => {
            state.encoders[usize::from(layer) * encoders + usize::from(index)]
                [usize::from(direction)] = *code
        }
        (Field::LayoutOptions, Value::Options(v)) => state.layout_options = *v,
        (Field::Macros, Value::Bytes(b)) => state.macros = b.clone(),
        (Field::TapDance { index }, Value::Bytes(b)) => {
            state.tap_dance[usize::from(index)] = b.as_slice().try_into().unwrap()
        }
        (Field::Combo { index }, Value::Bytes(b)) => {
            state.combo[usize::from(index)] = b.as_slice().try_into().unwrap()
        }
        (Field::KeyOverride { index }, Value::Bytes(b)) => {
            state.key_override[usize::from(index)] = b.as_slice().try_into().unwrap()
        }
        (Field::AltRepeatKey { index }, Value::Bytes(b)) => {
            state.alt_repeat_key[usize::from(index)] = b.as_slice().try_into().unwrap()
        }
        (Field::Setting { qsid }, Value::Bytes(b)) => {
            state.settings.insert(qsid, b.clone());
        }
        other => panic!("value does not fit its field: {other:?}"),
    }
}

/// The stored value of `field`.
pub fn stored(kb: &vile_sim::SimKeyboard, field: Field) -> Value {
    let p = kb.profile();
    let (cols, rows, encoders) = (p.cols, p.rows, usize::from(p.capacity.encoders));
    let state = kb.state();
    match field {
        Field::Key { layer, row, col } => {
            let at = ((usize::from(layer) * rows + usize::from(row)) * cols + usize::from(col)) * 2;
            Value::Keycode(u16::from_be_bytes([state.keymap[at], state.keymap[at + 1]]))
        }
        Field::Encoder {
            layer,
            index,
            direction,
        } => Value::Keycode(
            state.encoders[usize::from(layer) * encoders + usize::from(index)]
                [usize::from(direction)],
        ),
        Field::LayoutOptions => Value::Options(state.layout_options),
        Field::Macros => Value::Bytes(state.macros.clone()),
        Field::TapDance { index } => Value::Bytes(state.tap_dance[usize::from(index)].to_vec()),
        Field::Combo { index } => Value::Bytes(state.combo[usize::from(index)].to_vec()),
        Field::KeyOverride { index } => {
            Value::Bytes(state.key_override[usize::from(index)].to_vec())
        }
        Field::AltRepeatKey { index } => {
            Value::Bytes(state.alt_repeat_key[usize::from(index)].to_vec())
        }
        Field::Setting { qsid } => Value::Bytes(state.settings[&qsid].clone()),
    }
}

/// A different value for `field`, as another writer would store.
fn other_value(value: &Value) -> Value {
    match value {
        Value::Keycode(code) => Value::Keycode(code.wrapping_add(1)),
        Value::Options(v) => Value::Options(v ^ 2),
        Value::Bytes(b) => {
            let mut b = b.clone();
            b[0] ^= 0x55;
            Value::Bytes(b)
        }
    }
}

impl StepTarget for FaultTarget {
    fn apply(&mut self, op: &Operation) -> Result<(), String> {
        if self.gone {
            return Err("the keyboard disconnected".into());
        }
        let n = self.applied;
        self.applied += 1;
        self.last = Some(op.field);
        let fault = match &self.fault {
            Some((at, fault)) if *at == n => Some(fault.clone()),
            _ => None,
        };
        let mut kb = self.keyboard.lock().unwrap();
        match fault {
            None => store(&mut kb, op.field, &op.to),
            Some(StepFault::Drop) => return Err("the keyboard did not reply in time".into()),
            Some(StepFault::LostAck) => {
                store(&mut kb, op.field, &op.to);
                return Err("the keyboard did not reply in time".into());
            }
            Some(StepFault::EchoWithoutWrite) => {}
            Some(StepFault::Disconnect) => {
                self.gone = true;
                return Err("the keyboard disconnected".into());
            }
            Some(StepFault::DisconnectAfterWrite) => {
                store(&mut kb, op.field, &op.to);
                self.gone = true;
                return Err("the keyboard disconnected".into());
            }
            Some(StepFault::ConcurrentElsewhere) => {
                kb.set_keycode(9, 0, 1, 0x0004);
                store(&mut kb, op.field, &op.to);
            }
            Some(StepFault::Overwritten) => {
                store(&mut kb, op.field, &other_value(&op.to));
            }
            Some(StepFault::ReadFails) => {
                store(&mut kb, op.field, &op.to);
                self.gone = true;
            }
            Some(StepFault::CrashBefore) => {
                drop(kb);
                panic!("simulated crash before step {n}");
            }
            Some(StepFault::CrashAfter) => {
                store(&mut kb, op.field, &op.to);
                drop(kb);
                panic!("simulated crash after step {n}");
            }
        }
        Ok(())
    }

    fn read(&mut self, field: Field) -> Result<Value, String> {
        if self.gone {
            return Err("the keyboard disconnected".into());
        }
        Ok(stored(&self.keyboard.lock().unwrap(), field))
    }
}
