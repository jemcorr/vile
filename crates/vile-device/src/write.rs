//! Write codecs, kept apart from the read codecs in [`crate::protocol`]: their
//! own request type, allowlist and transport trait. Layouts follow vial-qmk
//! [`protocol::VIAL_QMK_REVISION`]; docs/vial-protocol-6.md ("Write
//! commands") cites the source lines.
//!
//! Three commands exist:
//!
//! - `id_dynamic_keymap_set_keycode` (`05`), one key;
//! - `vial_dynamic_entry_op` set (`FE 0D 02/04/06/08`), one tap dance,
//!   combo, key override or alt repeat key entry;
//! - `vial_qmk_settings_set` (`FE 0B`), one QMK setting whose type vile
//!   knows from the firmware source.
//!
//! No command may carry a firmware or reset keycode, which needs an
//! unlocked keyboard. The real HID transport implements [`WriteTransport`]
//! only behind [`crate::DeviceBackend::open_writer`], which only the CLI's
//! writing commands call; the app never opens a writer.
use crate::protocol::{self, ReadRequest, VIAL_PREFIX};
use crate::transport::TransportError;
use serde::Serialize;

/// `id_dynamic_keymap_set_keycode` (via.h 59).
pub const SET_KEYCODE: u8 = 0x05;
/// `vial_qmk_settings_set` (vial.h 48).
pub const SETTINGS_SET: u8 = 0x0b;
/// `vial_dynamic_entry_op` (vial.h 50).
pub const DYNAMIC_ENTRY_OP: u8 = 0x0d;
/// `QK_BOOT`, the bootloader key (keycodes.h 700, 1389).
pub const QK_BOOT: u16 = 0x7c00;
/// The firmware and reset keycodes: `QK_BOOTLOADER`, `QK_REBOOT`,
/// `QK_DEBUG_TOGGLE`, `QK_CLEAR_EEPROM` (keycodes.h 700-703). Vial writes
/// `QK_BOOT` only to an unlocked keyboard (vial.c 80-84,
/// nvm_dynamic_keymap.c 193-227), but `set_keycode` has no such guard, so
/// vile enforces it, for the whole group and every write, and has no
/// unlock yet (M4).
pub const FIRMWARE_KEYCODES: std::ops::RangeInclusive<u16> = 0x7c00..=0x7c03;

/// True when writing `code`, or overwriting a field that holds it, needs an
/// unlocked keyboard.
pub fn needs_unlock(code: u16) -> bool {
    FIRMWARE_KEYCODES.contains(&code)
}

/// Every write command vile may send, in the shape of
/// [`protocol::READ_COMMANDS`]. [`is_write_payload`] also checks the
/// arguments.
pub const WRITE_COMMANDS: &[(u8, Option<u8>, Option<u8>)] = &[
    (SET_KEYCODE, None, None),
    (VIAL_PREFIX, Some(SETTINGS_SET), None),
    (VIAL_PREFIX, Some(DYNAMIC_ENTRY_OP), Some(0x02)),
    (VIAL_PREFIX, Some(DYNAMIC_ENTRY_OP), Some(0x04)),
    (VIAL_PREFIX, Some(DYNAMIC_ENTRY_OP), Some(0x06)),
    (VIAL_PREFIX, Some(DYNAMIC_ENTRY_OP), Some(0x08)),
];

/// A dynamic entry type (vial.h 53-62, 93-210).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum EntryKind {
    TapDance,
    Combo,
    KeyOverride,
    AltRepeatKey,
}

impl EntryKind {
    pub const ALL: [EntryKind; 4] = [
        EntryKind::TapDance,
        EntryKind::Combo,
        EntryKind::KeyOverride,
        EntryKind::AltRepeatKey,
    ];

    /// The `dynamic_vial_*_set` sub-command (vial.h 56-62).
    pub fn set_op(self) -> u8 {
        match self {
            EntryKind::TapDance => 0x02,
            EntryKind::Combo => 0x04,
            EntryKind::KeyOverride => 0x06,
            EntryKind::AltRepeatKey => 0x08,
        }
    }

    /// Stored size of one entry (the `_Static_assert`s in vial.h 100, 127,
    /// 170, 210).
    pub fn width(self) -> usize {
        match self {
            EntryKind::AltRepeatKey => 6,
            _ => 10,
        }
    }

    /// The matching get, which reads an entry back.
    pub fn read_request(self, index: u8) -> ReadRequest {
        match self {
            EntryKind::TapDance => ReadRequest::TapDance(index),
            EntryKind::Combo => ReadRequest::Combo(index),
            EntryKind::KeyOverride => ReadRequest::KeyOverride(index),
            EntryKind::AltRepeatKey => ReadRequest::AltRepeatKey(index),
        }
    }

    /// The keycodes an entry holds, as little-endian words at its start:
    /// tap dance `on_tap`..`on_tap_hold` (not the tapping term), combo
    /// `input[4]` and `output`, key override `trigger` and `replacement`
    /// (not `layers`), alt repeat key `keycode` and `alt_keycode`.
    pub fn keycodes(self, bytes: &[u8]) -> Vec<u16> {
        let n = match self {
            EntryKind::TapDance => 4,
            EntryKind::Combo => 5,
            EntryKind::KeyOverride | EntryKind::AltRepeatKey => 2,
        };
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .take(n)
            .map(|p| u16::from_le_bytes(*p))
            .collect()
    }
}

/// How the firmware stores a QMK setting, from `protos[]` and
/// `qmk_settings_t` (qmk_settings.c 46-73, qmk_settings.h 104-128). The
/// type decides which values read back unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum SettingType {
    /// A `uint8_t` field: 0-255.
    Byte,
    /// A `uint16_t` field: 0-65535.
    Word,
    /// One bit of `tapping_v2`: 0 or 1 (`eeprom_settings_setbit` keeps bit
    /// 0 of the byte sent).
    Flag,
    /// The magic keymap flags: bits 0-9 (`magic_settings_set`).
    Magic,
}

impl SettingType {
    /// Bytes stored and sent.
    pub fn width(self) -> usize {
        match self {
            SettingType::Byte | SettingType::Flag => 1,
            SettingType::Word => 2,
            SettingType::Magic => 4,
        }
    }

    /// The largest value that reads back as written.
    pub fn max(self) -> u32 {
        match self {
            SettingType::Byte => 0xff,
            SettingType::Word => 0xffff,
            SettingType::Flag => 1,
            SettingType::Magic => 0x3ff,
        }
    }
}

/// The type of a setting vial-qmk `dd43959` declares, or None. QSIDs 9-17
/// exist only with mouse keys; the keyboard's query says which it has.
pub fn setting_type(qsid: u16) -> Option<SettingType> {
    match qsid {
        1 | 3 | 5 | 20 => Some(SettingType::Byte),
        2 | 4 | 6 | 7 | 9..=19 | 25 | 27 => Some(SettingType::Word),
        22..=24 | 26 => Some(SettingType::Flag),
        21 => Some(SettingType::Magic),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
enum Command {
    Key {
        layer: u8,
        row: u8,
        col: u8,
        code: u16,
    },
    Entry {
        kind: EntryKind,
        index: u8,
        bytes: [u8; 10],
    },
    Setting {
        qsid: u16,
        value: u32,
    },
}

/// One allowlisted write. It can only be built by a constructor that checks
/// its arguments, or by [`decode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct WriteRequest(Command);

/// Why a write was not built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum WriteRefusal {
    /// A firmware or reset keycode: writing it needs an unlocked keyboard.
    NeedsUnlock(u16),
    /// An entry of the wrong size.
    EntryWidth { kind: EntryKind, got: usize },
    /// A setting vile has no type for.
    UnknownSetting(u16),
    /// A value its setting cannot hold.
    SettingRange { qsid: u16, value: u32, max: u32 },
}

impl std::fmt::Display for WriteRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NeedsUnlock(code) => write!(
                f,
                "needs unlock (M4): keycode 0x{code:04x} is a firmware or reset keycode (0x7c00-0x7c03), which is written only to an unlocked keyboard"
            ),
            Self::EntryWidth { kind, got } => {
                write!(f, "a {kind:?} entry is {} bytes, not {got}", kind.width())
            }
            Self::UnknownSetting(qsid) => write!(
                f,
                "setting {qsid} has no known type in vial-qmk {}, so vile does not write it",
                &protocol::VIAL_QMK_REVISION[..7]
            ),
            Self::SettingRange { qsid, value, max } => {
                write!(f, "setting {qsid} holds 0-{max}, not {value}")
            }
        }
    }
}

/// A reply that does not confirm receipt of the write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum WriteReplyError {
    /// Byte 0 is `id_unhandled`: the firmware lacks the command.
    Unhandled,
    /// Byte 0 of a Vial write is not the success status 0: `FF` is a
    /// refusal (index or setting out of range), `FE` an unchanged echo (an
    /// unlock in progress, or a feature the firmware is built without).
    Status(u8),
    /// Reply byte `index` differs from the request.
    NotEcho { index: usize },
}

impl std::fmt::Display for WriteReplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unhandled => write!(f, "the keyboard does not handle this write"),
            Self::Status(0xfe) => write!(
                f,
                "the keyboard skipped the write (an unlock in progress, or a feature it lacks)"
            ),
            Self::Status(s) => write!(f, "the keyboard refused the write (status 0x{s:02x})"),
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
    pub fn set_key(layer: u8, row: u8, col: u8, code: u16) -> Result<WriteRequest, WriteRefusal> {
        if needs_unlock(code) {
            return Err(WriteRefusal::NeedsUnlock(code));
        }
        Ok(WriteRequest(Command::Key {
            layer,
            row,
            col,
            code,
        }))
    }

    /// `dynamic_vial_*_set` for one entry, `bytes` as stored (vial.c
    /// 255-321). The firmware refuses an index at or above its entry count
    /// with status `FF` (nvm_dynamic_keymap.c 313-321); callers check it.
    pub fn set_entry(
        kind: EntryKind,
        index: u8,
        bytes: &[u8],
    ) -> Result<WriteRequest, WriteRefusal> {
        if bytes.len() != kind.width() {
            return Err(WriteRefusal::EntryWidth {
                kind,
                got: bytes.len(),
            });
        }
        if let Some(code) = kind.keycodes(bytes).into_iter().find(|c| needs_unlock(*c)) {
            return Err(WriteRefusal::NeedsUnlock(code));
        }
        let mut stored = [0; 10];
        stored[..bytes.len()].copy_from_slice(bytes);
        Ok(WriteRequest(Command::Entry {
            kind,
            index,
            bytes: stored,
        }))
    }

    /// `vial_qmk_settings_set` for one setting of a known type (vial.c
    /// 216-221). The firmware refuses a QSID it lacks with status `FF`.
    pub fn set_setting(qsid: u16, value: u32) -> Result<WriteRequest, WriteRefusal> {
        let ty = setting_type(qsid).ok_or(WriteRefusal::UnknownSetting(qsid))?;
        if value > ty.max() {
            return Err(WriteRefusal::SettingRange {
                qsid,
                value,
                max: ty.max(),
            });
        }
        Ok(WriteRequest(Command::Setting { qsid, value }))
    }

    /// `(layer, row, col, code)` of a set-keycode write.
    pub fn key(self) -> Option<(u8, u8, u8, u16)> {
        match self.0 {
            Command::Key {
                layer,
                row,
                col,
                code,
            } => Some((layer, row, col, code)),
            _ => None,
        }
    }

    /// `(kind, index, stored bytes)` of an entry write.
    pub fn entry(self) -> Option<(EntryKind, u8, Vec<u8>)> {
        match self.0 {
            Command::Entry { kind, index, bytes } => {
                Some((kind, index, bytes[..kind.width()].to_vec()))
            }
            _ => None,
        }
    }

    /// `(qsid, value)` of a setting write.
    pub fn setting(self) -> Option<(u16, u32)> {
        match self.0 {
            Command::Setting { qsid, value } => Some((qsid, value)),
            _ => None,
        }
    }

    /// The 32-byte payload, without the HID report ID.
    pub fn payload(self) -> [u8; 32] {
        let mut p = [0; 32];
        match self.0 {
            // via.c 302-305.
            Command::Key {
                layer,
                row,
                col,
                code,
            } => {
                p[..4].copy_from_slice(&[SET_KEYCODE, layer, row, col]);
                p[4..6].copy_from_slice(&code.to_be_bytes());
            }
            // vial.c 255-258 and peers: the entry is copied from msg[4].
            Command::Entry { kind, index, bytes } => {
                p[..4].copy_from_slice(&[VIAL_PREFIX, DYNAMIC_ENTRY_OP, kind.set_op(), index]);
                p[4..4 + kind.width()].copy_from_slice(&bytes[..kind.width()]);
            }
            // vial.c 216-218: qsid little-endian at msg[2], the value at
            // msg[4], little-endian at the field's width.
            Command::Setting { qsid, value } => {
                let width = setting_type(qsid).expect("checked by set_setting").width();
                p[..2].copy_from_slice(&[VIAL_PREFIX, SETTINGS_SET]);
                p[2..4].copy_from_slice(&qsid.to_le_bytes());
                p[4..4 + width].copy_from_slice(&value.to_le_bytes()[..width]);
            }
        }
        p
    }

    /// `05` returns the request unchanged (via.c 466); a Vial write sets
    /// byte 0 to its status and leaves the rest (vial.c 218, 263, 281, 299,
    /// 318). An echo is not proof of a stored value: a skipped command
    /// echoes too (via.c 215-223). Read the value back.
    pub fn validate_reply(self, reply: &[u8; 32]) -> Result<(), WriteReplyError> {
        let request = self.payload();
        let from = match self.0 {
            Command::Key { .. } => {
                if reply[0] == protocol::UNHANDLED {
                    return Err(WriteReplyError::Unhandled);
                }
                0
            }
            _ => {
                if reply[0] != 0 {
                    return Err(WriteReplyError::Status(reply[0]));
                }
                1
            }
        };
        match (from..32).find(|&i| reply[i] != request[i]) {
            Some(index) => Err(WriteReplyError::NotEcho { index }),
            None => Ok(()),
        }
    }
}

/// The write a payload encodes, when it is exactly an allowlisted one: a
/// command of [`WRITE_COMMANDS`] with arguments its constructor accepts and
/// every byte after them zero.
pub fn decode(payload: &[u8; 32]) -> Option<WriteRequest> {
    if !protocol::matches_command(payload, WRITE_COMMANDS) {
        return None;
    }
    let request = if payload[0] == SET_KEYCODE {
        let code = u16::from_be_bytes([payload[4], payload[5]]);
        WriteRequest::set_key(payload[1], payload[2], payload[3], code).ok()?
    } else if payload[1] == SETTINGS_SET {
        let qsid = u16::from_le_bytes([payload[2], payload[3]]);
        let width = setting_type(qsid)?.width();
        let mut value = [0; 4];
        value[..width].copy_from_slice(&payload[4..4 + width]);
        WriteRequest::set_setting(qsid, u32::from_le_bytes(value)).ok()?
    } else {
        let kind = EntryKind::ALL
            .into_iter()
            .find(|k| k.set_op() == payload[2])?;
        WriteRequest::set_entry(kind, payload[3], &payload[4..4 + kind.width()]).ok()?
    };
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
