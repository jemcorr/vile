//! [`KeyWriter`]: the [`StepTarget`] that sends allowlisted key writes over a
//! transport and reads each key back. It runs on `SimKeyboard`, the
//! firmware harness and, through `vile device write-key`, a real keyboard.
//!
//! Every operation is mapped to a `vile_device::write::WriteRequest` when the
//! writer is built, before a journal holds an intent or a packet is sent.
use crate::execute::StepTarget;
use crate::image::{Field, Refusal, Shape, Value};
use crate::plan::{Approved, Operation};
use vile_device::ReadTransport;
use vile_device::protocol::{self, ReadRequest};
use vile_device::write::{QK_BOOT, WriteRequest, WriteTransport};

/// The most steps a plan may have in this phase: single-key writes come
/// first on the Corne (roadmap, M3 row). Batches are a later M3 step.
pub const MAX_STEPS: usize = 1;

/// A transport that reads and writes.
pub trait DeviceIo: ReadTransport + WriteTransport {}
impl<T: ReadTransport + WriteTransport + ?Sized> DeviceIo for T {}

/// Writes one key per step and reads it back with a keymap buffer read.
pub struct KeyWriter<T> {
    io: T,
    shape: Shape,
}

/// The allowlisted write for `op`, or why it has none.
pub fn write_request(op: &Operation, shape: &Shape) -> Result<WriteRequest, Refusal> {
    let at = op.field.name();
    let Field::Key { layer, row, col } = op.field else {
        return Err(Refusal::new(at, "only single keys can be written"));
    };
    let (l, r, c) = (usize::from(layer), usize::from(row), usize::from(col));
    if l >= shape.layers || r >= shape.rows || c >= shape.cols || !shape.keys.contains(&(r, c)) {
        return Err(Refusal::new(at, "the key is outside the keyboard's layout"));
    }
    if op.from == Value::Keycode(QK_BOOT) {
        return Err(Refusal::new(
            at,
            "the key holds QK_BOOT, the way into the bootloader; vile never writes over it",
        ));
    }
    let Value::Keycode(code) = op.to else {
        return Err(Refusal::new(at, "the new value is not a keycode"));
    };
    WriteRequest::set_basic_key(layer, row, col, code).map_err(|e| Refusal::new(at, e.to_string()))
}

impl<T: DeviceIo> KeyWriter<T> {
    /// A writer for `approved`, whose every step has an allowlisted write
    /// on a keyboard of `shape` (the plan's fresh read). Refuses the whole
    /// plan otherwise; nothing is sent.
    pub fn new(io: T, approved: &Approved, shape: &Shape) -> Result<KeyWriter<T>, Vec<Refusal>> {
        let steps = &approved.plan().steps;
        let mut refusals: Vec<Refusal> = steps
            .iter()
            .filter_map(|s| write_request(&s.op, shape).err())
            .collect();
        if steps.len() > MAX_STEPS {
            refusals.push(Refusal::new(
                "plan",
                format!(
                    "{} steps; at most {MAX_STEPS} can be written in this phase",
                    steps.len()
                ),
            ));
        }
        if refusals.is_empty() {
            Ok(KeyWriter {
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
    /// would show the request's zero bytes.
    fn check_not_unlocking(&mut self) -> Result<(), String> {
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
        Ok(())
    }
}

impl<T: DeviceIo> StepTarget for KeyWriter<T> {
    fn apply(&mut self, op: &Operation) -> Result<(), String> {
        let request = write_request(op, &self.shape).map_err(|r| r.to_string())?;
        self.check_not_unlocking()
            .map_err(|e| format!("not sent: {e}"))?;
        let reply = self.io.write(request).map_err(|e| e.to_string())?;
        request.validate_reply(&reply).map_err(|e| e.to_string())
    }

    fn read(&mut self, field: Field) -> Result<Value, String> {
        let Field::Key { layer, row, col } = field else {
            return Err(format!("{} cannot be read back here", field.name()));
        };
        self.check_not_unlocking()?;
        let (rows, cols) = (self.shape.rows, self.shape.cols);
        let offset = ((usize::from(layer) * rows + usize::from(row)) * cols + usize::from(col)) * 2;
        let offset = u16::try_from(offset).map_err(|_| "key offset above 65535".to_string())?;
        let request = ReadRequest::KeymapBuffer { offset, size: 2 };
        let reply = self.io.exchange(request).map_err(|e| e.to_string())?;
        request
            .validate_reply(&reply)
            .map_err(|e| format!("{e:?}"))?;
        // An unlock that started after the first check makes the firmware
        // echo the read with zero bytes, which would verify a KC_NO write.
        self.check_not_unlocking()?;
        Ok(Value::Keycode(u16::from_be_bytes([reply[4], reply[5]])))
    }
}
