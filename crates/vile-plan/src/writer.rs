//! [`DeviceWriter`]: the [`StepTarget`] that sends allowlisted writes over a
//! transport and reads each field back: keys, dynamic entries (tap dance,
//! combos, key overrides, alt repeat keys) and typed QMK settings. It runs
//! on `SimKeyboard`, the firmware harness and, through the CLI's writing
//! commands, a real keyboard.
//!
//! Every operation is mapped to a `vile_device::write::WriteRequest` when the
//! writer is built, before a journal holds an intent or a packet is sent.
use crate::execute::StepTarget;
use crate::image::{Field, Refusal, Shape, Value};
use crate::plan::{Approved, Operation};
use vile_device::ReadTransport;
use vile_device::protocol::{self, ReadRequest};
use vile_device::write::{EntryKind, WriteRequest, WriteTransport, needs_unlock, setting_type};

/// A transport that reads and writes.
pub trait DeviceIo: ReadTransport + WriteTransport {}
impl<T: ReadTransport + WriteTransport + ?Sized> DeviceIo for T {}

/// Writes one field per step and reads it back: a key with a keymap buffer
/// read, an entry with its get, a setting with `vial_qmk_settings_get`.
pub struct DeviceWriter<T> {
    io: T,
    shape: Shape,
}

/// The dynamic entry kind and index of `field`, if it is one.
fn entry_of(field: Field) -> Option<(EntryKind, u8)> {
    match field {
        Field::TapDance { index } => Some((EntryKind::TapDance, index)),
        Field::Combo { index } => Some((EntryKind::Combo, index)),
        Field::KeyOverride { index } => Some((EntryKind::KeyOverride, index)),
        Field::AltRepeatKey { index } => Some((EntryKind::AltRepeatKey, index)),
        _ => None,
    }
}

fn entry_count(kind: EntryKind, shape: &Shape) -> usize {
    match kind {
        EntryKind::TapDance => shape.tap_dance,
        EntryKind::Combo => shape.combo,
        EntryKind::KeyOverride => shape.key_override,
        EntryKind::AltRepeatKey => shape.alt_repeat_key,
    }
}

fn holds_firmware_keycode(at: &str, held: &[u16]) -> Result<(), Refusal> {
    match held.iter().find(|c| needs_unlock(**c)) {
        Some(code) => Err(Refusal::new(
            at,
            format!(
                "needs unlock (M4): it holds firmware or reset keycode 0x{code:04x}, which is overwritten only on an unlocked keyboard"
            ),
        )),
        None => Ok(()),
    }
}

/// The allowlisted write for `op`, or why it has none.
pub fn write_request(op: &Operation, shape: &Shape) -> Result<WriteRequest, Refusal> {
    let at = op.field.name();
    let built = |r: Result<WriteRequest, _>| {
        r.map_err(|e: vile_device::write::WriteRefusal| Refusal::new(&at, e.to_string()))
    };
    if let Some((kind, index)) = entry_of(op.field) {
        let count = entry_count(kind, shape);
        if usize::from(index) >= count {
            return Err(Refusal::new(
                &at,
                format!("the keyboard has {count} such entries"),
            ));
        }
        let (Value::Bytes(from), Value::Bytes(to)) = (&op.from, &op.to) else {
            return Err(Refusal::new(&at, "an entry is written as stored bytes"));
        };
        holds_firmware_keycode(&at, &kind.keycodes(from))?;
        return built(WriteRequest::set_entry(kind, index, to));
    }
    match op.field {
        Field::Key { layer, row, col } => {
            let (l, r, c) = (usize::from(layer), usize::from(row), usize::from(col));
            if l >= shape.layers
                || r >= shape.rows
                || c >= shape.cols
                || !shape.keys.contains(&(r, c))
            {
                return Err(Refusal::new(at, "the key is outside the keyboard's layout"));
            }
            if let Value::Keycode(held) = op.from {
                holds_firmware_keycode(&at, &[held])?;
            }
            let Value::Keycode(code) = op.to else {
                return Err(Refusal::new(at, "the new value is not a keycode"));
            };
            built(WriteRequest::set_key(layer, row, col, code))
        }
        Field::Setting { qsid } => {
            let (Value::Bytes(from), Value::Bytes(to)) = (&op.from, &op.to) else {
                return Err(Refusal::new(at, "a setting is written as stored bytes"));
            };
            let Some(ty) = setting_type(qsid) else {
                return built(WriteRequest::set_setting(qsid, 0));
            };
            if from.len() != ty.width() || to.len() != ty.width() {
                return Err(Refusal::new(
                    at,
                    format!(
                        "the keyboard stores {} bytes, vile's type for it {}",
                        from.len(),
                        ty.width()
                    ),
                ));
            }
            let mut value = [0; 4];
            value[..to.len()].copy_from_slice(to);
            built(WriteRequest::set_setting(qsid, u32::from_le_bytes(value)))
        }
        Field::Macros => Err(Refusal::new(
            at,
            "needs unlock (M4): the macro buffer is written only on an unlocked keyboard",
        )),
        Field::Encoder { .. } | Field::LayoutOptions => Err(Refusal::new(
            at,
            "vile does not write encoders or layout options yet",
        )),
        Field::TapDance { .. }
        | Field::Combo { .. }
        | Field::KeyOverride { .. }
        | Field::AltRepeatKey { .. } => unreachable!("entries are handled above"),
    }
}

impl<T: DeviceIo> DeviceWriter<T> {
    /// A writer for `approved`, whose every step has an allowlisted write
    /// on a keyboard of `shape` (the plan's fresh read). Refuses the whole
    /// plan otherwise; nothing is sent.
    pub fn new(io: T, approved: &Approved, shape: &Shape) -> Result<DeviceWriter<T>, Vec<Refusal>> {
        let refusals: Vec<Refusal> = approved
            .plan()
            .steps
            .iter()
            .filter_map(|s| write_request(&s.op, shape).err())
            .collect();
        if refusals.is_empty() {
            Ok(DeviceWriter {
                io,
                shape: shape.clone(),
            })
        } else {
            Err(refusals)
        }
    }

    pub fn io(&self) -> &T {
        &self.io
    }

    pub fn into_io(self) -> T {
        self.io
    }

    /// While an unlock is in progress the firmware skips writes and
    /// configuration reads and echoes them (via.c 215-223), so a read-back
    /// would show the request's zero bytes. An unlocked keyboard is refused
    /// too: vile writes only to a locked one until it has an unlock flow
    /// (M4).
    fn check_locked(&mut self) -> Result<(), String> {
        let reply = self
            .io
            .exchange(ReadRequest::UnlockStatus)
            .map_err(|e| e.to_string())?;
        ReadRequest::UnlockStatus
            .validate_reply(&reply)
            .map_err(|e| format!("{e:?}"))?;
        let status = protocol::decode_unlock_status(&reply).map_err(|e| format!("{e:?}"))?;
        if status.in_progress {
            return Err("an unlock is in progress on the keyboard".into());
        }
        if status.unlocked {
            return Err("the keyboard is unlocked; replug it to relock it".into());
        }
        Ok(())
    }
}

impl<T: DeviceIo> StepTarget for DeviceWriter<T> {
    fn apply(&mut self, op: &Operation) -> Result<(), String> {
        let request = write_request(op, &self.shape).map_err(|r| r.to_string())?;
        self.check_locked().map_err(|e| format!("not sent: {e}"))?;
        let reply = self.io.write(request).map_err(|e| e.to_string())?;
        request.validate_reply(&reply).map_err(|e| e.to_string())
    }

    fn read(&mut self, field: Field) -> Result<Value, String> {
        self.check_locked()?;
        let value = match field {
            Field::Key { layer, row, col } => {
                let (rows, cols) = (self.shape.rows, self.shape.cols);
                let offset =
                    ((usize::from(layer) * rows + usize::from(row)) * cols + usize::from(col)) * 2;
                let offset =
                    u16::try_from(offset).map_err(|_| "key offset above 65535".to_string())?;
                let request = ReadRequest::KeymapBuffer { offset, size: 2 };
                let reply = self.checked(request)?;
                Value::Keycode(u16::from_be_bytes([reply[4], reply[5]]))
            }
            Field::Setting { qsid } => {
                let width = setting_type(qsid)
                    .ok_or_else(|| format!("{} has no known type", field.name()))?
                    .width();
                let reply = self.checked(ReadRequest::SettingValue { qsid })?;
                let raw = protocol::decode_setting(&reply).map_err(|e| format!("{e:?}"))?;
                Value::Bytes(raw[..width].to_vec())
            }
            _ => {
                let (kind, index) = entry_of(field)
                    .ok_or_else(|| format!("{} cannot be read back here", field.name()))?;
                let reply = self.checked(kind.read_request(index))?;
                if reply[0] != 0 {
                    return Err(format!(
                        "{}: the keyboard returned status 0x{:02x}",
                        field.name(),
                        reply[0]
                    ));
                }
                Value::Bytes(reply[1..1 + kind.width()].to_vec())
            }
        };
        // An unlock that started after the first check makes the firmware
        // echo the read with zero bytes, which would verify a KC_NO write.
        self.check_locked()?;
        Ok(value)
    }
}

impl<T: DeviceIo> DeviceWriter<T> {
    fn checked(&mut self, request: ReadRequest) -> Result<[u8; 32], String> {
        let reply = self.io.exchange(request).map_err(|e| e.to_string())?;
        request
            .validate_reply(&reply)
            .map_err(|e| format!("{e:?}"))?;
        Ok(reply)
    }
}
