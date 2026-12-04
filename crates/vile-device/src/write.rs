//! Write codecs, kept apart from the read codecs in [`crate::protocol`]: their
//! own request type, allowlist and transport trait. Layouts follow vial-qmk
//! [`protocol::VIAL_QMK_REVISION`]; docs/vial-protocol-6.md ("Write
//! commands") cites the source lines.
//!
//! One command exists: `id_dynamic_keymap_set_keycode` (`05`) with a
//! `QK_BASIC` keycode. The real HID transport implements [`WriteTransport`]
//! only behind [`crate::DeviceBackend::open_writer`], which only
//! `vile device write-key` calls; the app never opens a writer.
use crate::protocol;
use crate::transport::TransportError;
use serde::Serialize;

/// `id_dynamic_keymap_set_keycode` (via.h 59).
pub const SET_KEYCODE: u8 = 0x05;
/// The highest `QK_BASIC` keycode (keycodes.h 38). `set_keycode` has no
/// `QK_BOOT` firewall, so vile admits nothing above this.
pub const QK_BASIC_MAX: u16 = 0x00ff;
/// `QK_BOOT`, the bootloader key (keycodes.h 700, 1389). The owner's way
/// into BOOTSEL; vile never writes over a key that holds it.
pub const QK_BOOT: u16 = 0x7c00;

/// Every write command vile may send, in the shape of
/// [`protocol::READ_COMMANDS`]. [`is_write_payload`] also checks the
/// arguments.
pub const WRITE_COMMANDS: &[(u8, Option<u8>, Option<u8>)] = &[(SET_KEYCODE, None, None)];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
enum Command {
    SetKeycode {
        layer: u8,
        row: u8,
        col: u8,
        code: u16,
    },
}

/// One allowlisted write. It can only be built by a constructor that checks
/// its arguments, or by [`decode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct WriteRequest(Command);

/// Why a write was not built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum WriteRefusal {
    /// The keycode is outside `QK_BASIC`.
    NotBasic(u16),
}

impl std::fmt::Display for WriteRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotBasic(code) => write!(
                f,
                "keycode 0x{code:04x} is not a basic keycode (0x0000-0x{QK_BASIC_MAX:04x})"
            ),
        }
    }
}

/// A reply that does not confirm receipt of the write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum WriteReplyError {
    /// Byte 0 is `id_unhandled`: the firmware lacks the command.
    Unhandled,
    /// Reply byte `index` differs from the request.
    NotEcho { index: usize },
}

impl std::fmt::Display for WriteReplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unhandled => write!(f, "the keyboard does not handle this write"),
            Self::NotEcho { index } => {
                write!(f, "reply byte {index} differs from the write request")
            }
        }
    }
}

impl WriteRequest {
    /// `id_dynamic_keymap_set_keycode` for one key. The firmware ignores a
    /// position outside its matrix or layer count (nvm_dynamic_keymap.c
    /// 138); callers check positions against the keyboard's shape.
    pub fn set_basic_key(
        layer: u8,
        row: u8,
        col: u8,
        code: u16,
    ) -> Result<WriteRequest, WriteRefusal> {
        if code > QK_BASIC_MAX {
            return Err(WriteRefusal::NotBasic(code));
        }
        Ok(WriteRequest(Command::SetKeycode {
            layer,
            row,
            col,
            code,
        }))
    }

    /// `(layer, row, col, code)` of a set-keycode write.
    pub fn key(self) -> (u8, u8, u8, u16) {
        match self.0 {
            Command::SetKeycode {
                layer,
                row,
                col,
                code,
            } => (layer, row, col, code),
        }
    }

    /// The 32-byte payload, without the HID report ID (via.c 302-305).
    pub fn payload(self) -> [u8; 32] {
        let mut p = [0; 32];
        match self.0 {
            Command::SetKeycode {
                layer,
                row,
                col,
                code,
            } => {
                p[..4].copy_from_slice(&[SET_KEYCODE, layer, row, col]);
                p[4..6].copy_from_slice(&code.to_be_bytes());
            }
        }
        p
    }

    /// The firmware returns the request unchanged (via.c 466). An echo is
    /// not proof of a stored value: a skipped command echoes too (via.c
    /// 215-223). Read the value back.
    pub fn validate_reply(self, reply: &[u8; 32]) -> Result<(), WriteReplyError> {
        if reply[0] == protocol::UNHANDLED {
            return Err(WriteReplyError::Unhandled);
        }
        let request = self.payload();
        match (0..32).find(|&i| reply[i] != request[i]) {
            Some(index) => Err(WriteReplyError::NotEcho { index }),
            None => Ok(()),
        }
    }
}

/// The write a payload encodes, when it is exactly an allowlisted one:
/// command `05`, a basic keycode, every byte after the keycode zero.
pub fn decode(payload: &[u8; 32]) -> Option<WriteRequest> {
    if !protocol::matches_command(payload, WRITE_COMMANDS) || payload[6..].iter().any(|&b| b != 0) {
        return None;
    }
    let code = u16::from_be_bytes([payload[4], payload[5]]);
    let request = WriteRequest::set_basic_key(payload[1], payload[2], payload[3], code).ok()?;
    (request.payload() == *payload).then_some(request)
}

/// True when `payload` is exactly an allowlisted write. The simulator and
/// the harness refuse every other non-read packet.
pub fn is_write_payload(payload: &[u8; 32]) -> bool {
    decode(payload).is_some()
}

/// Sends one write and returns the reply. Implementations must not retry: a
/// retried write can land twice, or hide a fault.
pub trait WriteTransport {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError>;
}

impl<T: WriteTransport + ?Sized> WriteTransport for &mut T {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError> {
        (**self).write(request)
    }
}

impl<T: WriteTransport + ?Sized> WriteTransport for Box<T> {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError> {
        (**self).write(request)
    }
}

/// A transport that reads and writes, as
/// [`crate::DeviceBackend::open_writer`] returns it.
pub trait ReadWrite: crate::ReadTransport + WriteTransport {}
impl<T: crate::ReadTransport + WriteTransport + ?Sized> ReadWrite for T {}
