//! [`DeviceWriter`]: the [`StepTarget`] that sends allowlisted writes over a
//! transport and reads each field back: keys, encoders, layout options,
//! dynamic entries (tap dance, combos, key overrides, alt repeat keys),
//! typed QMK settings and the macro buffer, one chunk per step (see
//! [`crate::macros`]). It runs
//! on `SimKeyboard`, the firmware harness and, through the CLI's writing
//! commands, a real keyboard.
//!
//! Every operation is mapped to a `vile_device::write::WriteRequest` when the
//! writer is built, before a journal holds an intent or a packet is sent.
//!
//! A writer built with [`DeviceWriter::new`] writes only to a locked
//! keyboard and refuses firmware and reset keycodes. One built with
//! [`DeviceWriter::unlocked`] takes the [`Unlocked`] proof of
//! `vile_device::unlock::unlock`, writes only while the keyboard reports
//! itself unlocked with no unlock in progress, and admits those keycodes.
use crate::execute::StepTarget;
use crate::image::{Field, Refusal, Shape, Value};
use crate::macros::{self, MacroStep};
use crate::plan::{Approved, Operation};
use vile_device::ReadTransport;
use vile_device::protocol::{self, ReadRequest};
use vile_device::write::{
    EntryKind, Unlocked, WriteRequest, WriteTransport, needs_unlock, setting_type,
};

/// A transport that reads and writes.
pub trait DeviceIo: ReadTransport + WriteTransport {}
impl<T: ReadTransport + WriteTransport + ?Sized> DeviceIo for T {}

/// Writes one field per step and reads it back: a key with a keymap buffer
/// read, an entry with its get, a setting with `vial_qmk_settings_get`.
pub struct DeviceWriter<T> {
    io: T,
    shape: Shape,
    unlocked: Option<Unlocked>,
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
                "needs unlock: it holds firmware or reset keycode 0x{code:04x}, which vile overwrites only on a keyboard it unlocked (--unlock)"
            ),
        )),
        None => Ok(()),
    }
}

/// True when writing `op` needs an unlocked keyboard: it writes a firmware
/// or reset keycode into a key, an encoder or an entry, or overwrites one,
/// or it writes the macro buffer, which the firmware stores only while
/// unlocked (via.c 402-404).
pub fn op_needs_unlock(op: &Operation) -> bool {
    if op.field == Field::Macros {
        return true;
    }
    let codes = |field: Field, v: &Value| match (entry_of(field), v) {
        (Some((kind, _)), Value::Bytes(b)) if b.len() == kind.width() => kind.keycodes(b),
        (None, Value::Keycode(c)) => vec![*c],
        _ => Vec::new(),
    };
    codes(op.field, &op.from)
        .into_iter()
        .chain(codes(op.field, &op.to))
        .any(needs_unlock)
}

/// The allowlisted write for `op` on a locked keyboard, or why it has none.
pub fn write_request(op: &Operation, shape: &Shape) -> Result<WriteRequest, Refusal> {
    write_request_with(op, shape, None)
}

/// The allowlisted write for `op`, or why it has none. With an [`Unlocked`]
/// proof, firmware and reset keycodes are admitted.
pub fn write_request_with(
    op: &Operation,
    shape: &Shape,
    unlocked: Option<&Unlocked>,
) -> Result<WriteRequest, Refusal> {
    let gate = match unlocked {
        Some(proof) => Gate::Unlocked(proof),
        None => Gate::Locked,
    };
    Ok(build(op, shape, gate)?.expect("built under a lock gate"))
}

/// Why the writer of an unlocked keyboard would refuse `op`, if it would:
/// every check but the unlock, before the keyboard is unlocked.
pub fn check_unlocked(op: &Operation, shape: &Shape) -> Result<(), Refusal> {
    build(op, shape, Gate::Check).map(|_| ())
}

enum Gate<'a> {
    Locked,
    Unlocked(&'a Unlocked),
    /// Every check but the unlock; builds nothing for a step that needs one.
    Check,
}

fn build(op: &Operation, shape: &Shape, gate: Gate<'_>) -> Result<Option<WriteRequest>, Refusal> {
    let at = op.field.name();
    let built = |r: Result<WriteRequest, _>| {
        r.map(Some)
            .map_err(|e: vile_device::write::WriteRefusal| Refusal::new(&at, e.to_string()))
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
        return match gate {
            Gate::Unlocked(proof) => {
                built(WriteRequest::set_entry_unlocked(proof, kind, index, to))
            }
            Gate::Check if op_needs_unlock(op) => {
                if to.len() == kind.width() {
                    Ok(None)
                } else {
                    built(WriteRequest::set_entry(kind, index, to))
                }
            }
            _ => {
                holds_firmware_keycode(&at, &kind.keycodes(from))?;
                built(WriteRequest::set_entry(kind, index, to))
            }
        };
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
            let Value::Keycode(code) = op.to else {
                return Err(Refusal::new(at, "the new value is not a keycode"));
            };
            match gate {
                Gate::Unlocked(proof) => {
                    return Ok(Some(WriteRequest::set_key_unlocked(
                        proof, layer, row, col, code,
                    )));
                }
                Gate::Check if op_needs_unlock(op) => return Ok(None),
                _ => {}
            }
            if let Value::Keycode(held) = op.from {
                holds_firmware_keycode(&at, &[held])?;
            }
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
        Field::Encoder {
            layer,
            index,
            direction,
        } => {
            if usize::from(layer) >= shape.layers
                || !shape.encoder_indices.contains(&usize::from(index))
            {
                return Err(Refusal::new(
                    at,
                    "the encoder is not one the definition declares",
                ));
            }
            let Value::Keycode(code) = op.to else {
                return Err(Refusal::new(at, "the new value is not a keycode"));
            };
            match gate {
                Gate::Unlocked(proof) => {
                    return built(WriteRequest::set_encoder_unlocked(
                        proof, layer, index, direction, code,
                    ));
                }
                Gate::Check if op_needs_unlock(op) => return Ok(None),
                _ => {}
            }
            if let Value::Keycode(held) = op.from {
                holds_firmware_keycode(&at, &[held])?;
            }
            built(WriteRequest::set_encoder(layer, index, direction, code))
        }
        Field::LayoutOptions => {
            let Value::Options(value) = op.to else {
                return Err(Refusal::new(
                    at,
                    "the new value is not a layout options value",
                ));
            };
            let bits = shape.layout_option_bits;
            if bits < 32 && value >> bits != 0 {
                return Err(Refusal::new(
                    at,
                    format!(
                        "0x{value:08x} sets bits above the {bits} the definition's layout options use"
                    ),
                ));
            }
            Ok(Some(WriteRequest::set_layout_options(value)))
        }
        Field::Macros => {
            let (Value::Bytes(from), Value::Bytes(to)) = (&op.from, &op.to) else {
                return Err(Refusal::new(
                    at,
                    "the macro buffer is written as stored bytes",
                ));
            };
            let step = macros::step(from, to, shape.macro_buffer_size)
                .map_err(|e| Refusal::new(&at, e))?;
            let (offset, bytes) = match step {
                MacroStep::Validity { to, .. } => (shape.macro_buffer_size - 1, vec![to]),
                MacroStep::Bytes { offset, bytes } => (offset, bytes),
            };
            let offset = u16::try_from(offset)
                .map_err(|_| Refusal::new(&at, "the macro buffer is above 65535 bytes"))?;
            match gate {
                Gate::Unlocked(proof) => {
                    built(WriteRequest::set_macro_chunk(proof, offset, &bytes))
                }
                Gate::Check => Ok(None),
                Gate::Locked => Err(Refusal::new(
                    at,
                    "needs unlock: the firmware stores the macro buffer only while unlocked (via.c 402-404), so vile writes it only to a keyboard it unlocked (--unlock)",
                )),
            }
        }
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
        Self::build(io, approved, shape, None)
    }

    /// A writer for a keyboard `vile_device::unlock::unlock` unlocked: it
    /// admits firmware and reset keycodes and writes only while the
    /// keyboard reports itself unlocked. Lock the keyboard again after it,
    /// with `vile_device::unlock::lock`, whatever the outcome.
    pub fn unlocked(
        io: T,
        approved: &Approved,
        shape: &Shape,
        proof: Unlocked,
    ) -> Result<DeviceWriter<T>, Vec<Refusal>> {
        Self::build(io, approved, shape, Some(proof))
    }

    fn build(
        io: T,
        approved: &Approved,
        shape: &Shape,
        unlocked: Option<Unlocked>,
    ) -> Result<DeviceWriter<T>, Vec<Refusal>> {
        let refusals: Vec<Refusal> = approved
            .plan()
            .steps
            .iter()
            .filter_map(|s| write_request_with(&s.op, shape, unlocked.as_ref()).err())
            .collect();
        if refusals.is_empty() {
            Ok(DeviceWriter {
                io,
                shape: shape.clone(),
                unlocked,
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
    /// would show the request's zero bytes. A locked writer refuses an
    /// unlocked keyboard (an unlock vile did not make, such as Vial's); an
    /// unlocked writer refuses a keyboard that locked again (a replug or a
    /// reboot), since its firmware keycodes would then be filtered or
    /// written unguarded.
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
        match (status.unlocked, self.unlocked.is_some()) {
            (true, false) => Err("the keyboard is unlocked; replug it to relock it".into()),
            (false, true) => Err(
                "the keyboard is locked again (a replug or reboot relocks it); unlock it again"
                    .into(),
            ),
            _ => Ok(()),
        }
    }
}

impl<T: DeviceIo> StepTarget for DeviceWriter<T> {
    fn apply(&mut self, op: &Operation) -> Result<(), String> {
        let request = write_request_with(op, &self.shape, self.unlocked.as_ref())
            .map_err(|r| r.to_string())?;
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
            Field::Encoder {
                layer,
                index,
                direction,
            } => {
                // vial.c 130-139: clockwise 0 in bytes 0-1, clockwise 1 in 2-3.
                let reply = self.checked(ReadRequest::Encoder { layer, index })?;
                let at = usize::from(direction) * 2;
                Value::Keycode(u16::from_be_bytes([reply[at], reply[at + 1]]))
            }
            Field::LayoutOptions => {
                let reply = self.checked(ReadRequest::LayoutOptions)?;
                Value::Options(u32::from_be_bytes([reply[2], reply[3], reply[4], reply[5]]))
            }
            Field::Macros => {
                let size = self.shape.macro_buffer_size;
                let mut buffer = Vec::with_capacity(size);
                while buffer.len() < size {
                    let offset = u16::try_from(buffer.len())
                        .map_err(|_| "the macro buffer is above 65535 bytes".to_string())?;
                    let chunk = (size - buffer.len()).min(usize::from(protocol::MAX_CHUNK));
                    let reply = self.checked(ReadRequest::MacroBuffer {
                        offset,
                        size: chunk as u8,
                    })?;
                    buffer.extend_from_slice(&reply[4..4 + chunk]);
                }
                Value::Bytes(buffer)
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
