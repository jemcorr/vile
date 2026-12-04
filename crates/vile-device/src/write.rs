//! Write codecs, kept apart from the read codecs in [`crate::protocol`]: their
//! own request type, allowlist and transport trait. Layouts follow vial-qmk
//! [`protocol::VIAL_QMK_REVISION`]; docs/vial-protocol-6.md ("Write
//! commands") cites the source lines.
//!
//! Nine commands exist:
//!
//! - `id_dynamic_keymap_set_keycode` (`05`), one key;
//! - `vial_set_encoder` (`FE 04`), one encoder direction on one layer;
//! - `id_set_keyboard_value` with `id_layout_options` (`03 02`), the layout
//!   options value;
//! - `id_dynamic_keymap_macro_set_buffer` (`0F`), up to 28 bytes of the
//!   macro buffer, which the firmware stores only while unlocked;
//! - `vial_dynamic_entry_op` set (`FE 0D 02/04/06/08`), one tap dance,
//!   combo, key override or alt repeat key entry;
//! - `vial_qmk_settings_set` (`FE 0B`), one QMK setting whose type vile
//!   knows from the firmware source;
//! - `vial_unlock_start`, `vial_unlock_poll` and `vial_lock` (`FE 06`,
//!   `FE 07`, `FE 08`), which only [`crate::unlock`] sends.
//!
//! A key, encoder or entry write carries a firmware or reset keycode, and a
//! macro buffer write is built at all, only with an [`Unlocked`] proof,
//! which only [`crate::unlock::unlock`] returns. The real HID transport implements [`WriteTransport`] only
//! behind [`crate::DeviceBackend::open_writer`], which only the CLI's
//! writing commands call; the app never opens a writer.
use crate::protocol::{self, ReadRequest, VIAL_PREFIX};
use crate::transport::TransportError;
pub use crate::unlock::Unlocked;
use serde::Serialize;
use std::time::Duration;

/// `id_dynamic_keymap_set_keycode` (via.h 59).
pub const SET_KEYCODE: u8 = 0x05;
/// `id_set_keyboard_value` (via.h 57).
pub const SET_KEYBOARD_VALUE: u8 = 0x03;
/// `id_layout_options`, the keyboard value (via.h 83).
pub const LAYOUT_OPTIONS: u8 = 0x02;
/// `id_dynamic_keymap_macro_set_buffer` (via.h 72).
pub const MACRO_SET_BUFFER: u8 = 0x0f;
/// `vial_set_encoder` (vial.h 41).
pub const SET_ENCODER: u8 = 0x04;
/// Bytes one macro buffer write carries at most (via.c 407-409).
pub const MACRO_CHUNK: usize = 28;
/// `vial_qmk_settings_set` (vial.h 48).
pub const SETTINGS_SET: u8 = 0x0b;
/// `vial_dynamic_entry_op` (vial.h 50).
pub const DYNAMIC_ENTRY_OP: u8 = 0x0d;
/// `vial_unlock_start` (vial.h 43).
pub const UNLOCK_START: u8 = 0x06;
/// `vial_unlock_poll` (vial.h 44).
pub const UNLOCK_POLL: u8 = 0x07;
/// `vial_lock` (vial.h 45).
pub const LOCK: u8 = 0x08;
/// `QK_BOOT`, the bootloader key (keycodes.h 700, 1389).
pub const QK_BOOT: u16 = 0x7c00;
/// The firmware and reset keycodes: `QK_BOOTLOADER`, `QK_REBOOT`,
/// `QK_DEBUG_TOGGLE`, `QK_CLEAR_EEPROM` (keycodes.h 700-703). Vial writes
/// `QK_BOOT` only to an unlocked keyboard (vial.c 80-84,
/// nvm_dynamic_keymap.c 193-227), but `set_keycode` has no such guard, so
/// vile enforces it, for the whole group and every write: such a write is
/// built only with an [`Unlocked`] proof.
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
    (SET_KEYBOARD_VALUE, Some(LAYOUT_OPTIONS), None),
    (MACRO_SET_BUFFER, None, None),
    (VIAL_PREFIX, Some(SET_ENCODER), None),
    (VIAL_PREFIX, Some(SETTINGS_SET), None),
    (VIAL_PREFIX, Some(DYNAMIC_ENTRY_OP), Some(0x02)),
    (VIAL_PREFIX, Some(DYNAMIC_ENTRY_OP), Some(0x04)),
    (VIAL_PREFIX, Some(DYNAMIC_ENTRY_OP), Some(0x06)),
    (VIAL_PREFIX, Some(DYNAMIC_ENTRY_OP), Some(0x08)),
    (VIAL_PREFIX, Some(UNLOCK_START), None),
    (VIAL_PREFIX, Some(UNLOCK_POLL), None),
    (VIAL_PREFIX, Some(LOCK), None),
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
    /// Direction 0 is counter-clockwise, as in the read reply and `.vil`.
    Encoder {
        layer: u8,
        index: u8,
        direction: u8,
        code: u16,
    },
    LayoutOptions(u32),
    MacroChunk {
        offset: u16,
        len: u8,
        bytes: [u8; MACRO_CHUNK],
    },
    Setting {
        qsid: u16,
        value: u32,
    },
    UnlockStart,
    UnlockPoll,
    Lock,
}

/// One allowlisted write. It can only be built by a constructor that checks
/// its arguments, or by [`decode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct WriteRequest(Command);

/// A packet the firmware would receive as an allowlisted write, firmware
/// and reset keycodes included: what the simulator and the harness accept.
/// It cannot be sent; only a [`WriteRequest`] can.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Received(Command);

/// Which unlock command a packet is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum UnlockCommand {
    Start,
    Poll,
    Lock,
}

/// A `vial_unlock_poll` reply (vial.c 192-194).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PollReply {
    pub unlocked: bool,
    pub in_progress: bool,
    /// Polls left with the keys held; 50 at the start (vial.c 27, 165).
    pub counter: u8,
}

/// Why a write was not built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum WriteRefusal {
    /// A firmware or reset keycode: writing it needs an unlocked keyboard.
    NeedsUnlock(u16),
    /// An entry of the wrong size.
    EntryWidth { kind: EntryKind, got: usize },
    /// A setting vile has no type for.
    UnknownSetting(u16),
    /// An encoder direction other than 0 (counter-clockwise) or 1.
    EncoderDirection(u8),
    /// A macro buffer write of 0 or more than 28 bytes, or past offset
    /// 65535.
    MacroChunk { offset: usize, len: usize },
    /// A value its setting cannot hold.
    SettingRange { qsid: u16, value: u32, max: u32 },
}

impl std::fmt::Display for WriteRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NeedsUnlock(code) => write!(
                f,
                "needs unlock: keycode 0x{code:04x} is a firmware or reset keycode (0x7c00-0x7c03), which vile writes only to a keyboard it unlocked (--unlock)"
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
            Self::EncoderDirection(d) => write!(f, "encoder direction {d} is not 0 or 1"),
            Self::MacroChunk { offset, len } => write!(
                f,
                "a macro buffer write carries 1-{MACRO_CHUNK} bytes below offset 65536, not {len} at {offset}"
            ),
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

impl Command {
    /// `(layer, row, col, code)` of a set-keycode write.
    fn key(self) -> Option<(u8, u8, u8, u16)> {
        match self {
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
    fn entry(self) -> Option<(EntryKind, u8, Vec<u8>)> {
        match self {
            Command::Entry { kind, index, bytes } => {
                Some((kind, index, bytes[..kind.width()].to_vec()))
            }
            _ => None,
        }
    }

    /// `(layer, index, direction, code)` of an encoder write.
    fn encoder(self) -> Option<(u8, u8, u8, u16)> {
        match self {
            Command::Encoder {
                layer,
                index,
                direction,
                code,
            } => Some((layer, index, direction, code)),
            _ => None,
        }
    }

    fn layout_options(self) -> Option<u32> {
        match self {
            Command::LayoutOptions(value) => Some(value),
            _ => None,
        }
    }

    /// `(offset, bytes)` of a macro buffer write.
    fn macro_chunk(self) -> Option<(u16, Vec<u8>)> {
        match self {
            Command::MacroChunk { offset, len, bytes } => {
                Some((offset, bytes[..usize::from(len)].to_vec()))
            }
            _ => None,
        }
    }

    /// `(qsid, value)` of a setting write.
    fn setting(self) -> Option<(u16, u32)> {
        match self {
            Command::Setting { qsid, value } => Some((qsid, value)),
            _ => None,
        }
    }

    fn unlock(self) -> Option<UnlockCommand> {
        match self {
            Command::UnlockStart => Some(UnlockCommand::Start),
            Command::UnlockPoll => Some(UnlockCommand::Poll),
            Command::Lock => Some(UnlockCommand::Lock),
            _ => None,
        }
    }

    /// True when the write carries a firmware or reset keycode, or writes
    /// the macro buffer, which the firmware stores only while unlocked.
    fn needs_unlock(self) -> bool {
        match self {
            Command::Key { code, .. } | Command::Encoder { code, .. } => needs_unlock(code),
            Command::MacroChunk { .. } => true,
            Command::Entry { kind, bytes, .. } => kind
                .keycodes(&bytes[..kind.width()])
                .into_iter()
                .any(needs_unlock),
            _ => false,
        }
    }
}

macro_rules! accessors {
    ($t:ty) => {
        impl $t {
            /// `(layer, row, col, code)` of a set-keycode write.
            pub fn key(self) -> Option<(u8, u8, u8, u16)> {
                self.0.key()
            }

            /// `(kind, index, stored bytes)` of an entry write.
            pub fn entry(self) -> Option<(EntryKind, u8, Vec<u8>)> {
                self.0.entry()
            }

            /// `(qsid, value)` of a setting write.
            pub fn setting(self) -> Option<(u16, u32)> {
                self.0.setting()
            }

            /// `(layer, index, direction, code)` of an encoder write;
            /// direction 0 is counter-clockwise.
            pub fn encoder(self) -> Option<(u8, u8, u8, u16)> {
                self.0.encoder()
            }

            /// The value of a layout options write.
            pub fn layout_options(self) -> Option<u32> {
                self.0.layout_options()
            }

            /// `(offset, bytes)` of a macro buffer write.
            pub fn macro_chunk(self) -> Option<(u16, Vec<u8>)> {
                self.0.macro_chunk()
            }

            /// The unlock command, for `FE 06`, `FE 07` and `FE 08`.
            pub fn unlock(self) -> Option<UnlockCommand> {
                self.0.unlock()
            }

            /// True when the write carries a firmware or reset keycode.
            pub fn needs_unlock(self) -> bool {
                self.0.needs_unlock()
            }
        }
    };
}
accessors!(WriteRequest);
accessors!(Received);

impl WriteRequest {
    /// `id_dynamic_keymap_set_keycode` for one key. The firmware ignores a
    /// position outside its matrix or layer count (nvm_dynamic_keymap.c
    /// 138); callers check positions against the keyboard's shape. A
    /// firmware or reset keycode is refused; see
    /// [`WriteRequest::set_key_unlocked`].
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

    /// [`WriteRequest::set_key`] that also admits a firmware or reset
    /// keycode, for a keyboard vile unlocked itself.
    pub fn set_key_unlocked(
        _proof: &Unlocked,
        layer: u8,
        row: u8,
        col: u8,
        code: u16,
    ) -> WriteRequest {
        WriteRequest(Command::Key {
            layer,
            row,
            col,
            code,
        })
    }

    /// `dynamic_vial_*_set` for one entry, `bytes` as stored (vial.c
    /// 255-321). The firmware refuses an index at or above its entry count
    /// with status `FF` (nvm_dynamic_keymap.c 313-321); callers check it.
    /// An entry that holds a firmware or reset keycode is refused; see
    /// [`WriteRequest::set_entry_unlocked`].
    pub fn set_entry(
        kind: EntryKind,
        index: u8,
        bytes: &[u8],
    ) -> Result<WriteRequest, WriteRefusal> {
        let request = Self::entry_any(kind, index, bytes)?;
        if let Some(code) = kind.keycodes(bytes).into_iter().find(|c| needs_unlock(*c)) {
            return Err(WriteRefusal::NeedsUnlock(code));
        }
        Ok(request)
    }

    /// [`WriteRequest::set_entry`] that also admits firmware or reset
    /// keycodes, for a keyboard vile unlocked itself.
    pub fn set_entry_unlocked(
        _proof: &Unlocked,
        kind: EntryKind,
        index: u8,
        bytes: &[u8],
    ) -> Result<WriteRequest, WriteRefusal> {
        Self::entry_any(kind, index, bytes)
    }

    fn entry_any(kind: EntryKind, index: u8, bytes: &[u8]) -> Result<WriteRequest, WriteRefusal> {
        if bytes.len() != kind.width() {
            return Err(WriteRefusal::EntryWidth {
                kind,
                got: bytes.len(),
            });
        }
        let mut stored = [0; 10];
        stored[..bytes.len()].copy_from_slice(bytes);
        Ok(WriteRequest(Command::Entry {
            kind,
            index,
            bytes: stored,
        }))
    }

    /// `vial_set_encoder` for one direction of one encoder on one layer
    /// (vial.c 141-143). Direction 0 is counter-clockwise. The firmware
    /// ignores a layer or index out of range (nvm_dynamic_keymap.c 160);
    /// callers check them. A firmware or reset keycode is refused; see
    /// [`WriteRequest::set_encoder_unlocked`].
    pub fn set_encoder(
        layer: u8,
        index: u8,
        direction: u8,
        code: u16,
    ) -> Result<WriteRequest, WriteRefusal> {
        if needs_unlock(code) {
            return Err(WriteRefusal::NeedsUnlock(code));
        }
        Self::encoder_any(layer, index, direction, code)
    }

    /// [`WriteRequest::set_encoder`] that also admits a firmware or reset
    /// keycode, for a keyboard vile unlocked itself.
    pub fn set_encoder_unlocked(
        _proof: &Unlocked,
        layer: u8,
        index: u8,
        direction: u8,
        code: u16,
    ) -> Result<WriteRequest, WriteRefusal> {
        Self::encoder_any(layer, index, direction, code)
    }

    fn encoder_any(
        layer: u8,
        index: u8,
        direction: u8,
        code: u16,
    ) -> Result<WriteRequest, WriteRefusal> {
        if direction > 1 {
            return Err(WriteRefusal::EncoderDirection(direction));
        }
        Ok(WriteRequest(Command::Encoder {
            layer,
            index,
            direction,
            code,
        }))
    }

    /// `id_set_keyboard_value` with `id_layout_options` (via.c 284-288).
    /// The firmware stores the low `VIA_EEPROM_LAYOUT_OPTIONS_SIZE` bytes
    /// (1 unless the keyboard sets it, via.h 24-26), one byte at a time
    /// from the least significant (via.c 171-180): not atomic. Read it back.
    pub fn set_layout_options(value: u32) -> WriteRequest {
        WriteRequest(Command::LayoutOptions(value))
    }

    /// `id_dynamic_keymap_macro_set_buffer`: `bytes` (1-28) at `offset` of
    /// the macro buffer (via.c 400-411). The firmware skips it while locked
    /// (via.c 402-404), so it is built only with an [`Unlocked`] proof.
    /// Bytes past the buffer's end are dropped (nvm_dynamic_keymap.c
    /// 259-268); callers check the range.
    pub fn set_macro_chunk(
        _proof: &Unlocked,
        offset: u16,
        bytes: &[u8],
    ) -> Result<WriteRequest, WriteRefusal> {
        Self::macro_any(offset, bytes)
    }

    fn macro_any(offset: u16, bytes: &[u8]) -> Result<WriteRequest, WriteRefusal> {
        if bytes.is_empty() || bytes.len() > MACRO_CHUNK {
            return Err(WriteRefusal::MacroChunk {
                offset: usize::from(offset),
                len: bytes.len(),
            });
        }
        let mut stored = [0; MACRO_CHUNK];
        stored[..bytes.len()].copy_from_slice(bytes);
        Ok(WriteRequest(Command::MacroChunk {
            offset,
            len: bytes.len() as u8,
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

    /// `vial_unlock_start` (vial.c 162-167): marks an unlock in progress and
    /// sets the counter to 50. vile sends it only from [`crate::unlock`].
    pub fn unlock_start() -> WriteRequest {
        WriteRequest(Command::UnlockStart)
    }

    /// `vial_unlock_poll` (vial.c 168-195).
    pub fn unlock_poll() -> WriteRequest {
        WriteRequest(Command::UnlockPoll)
    }

    /// `vial_lock` (vial.c 196-201): clears `vial_unlocked`, unless an
    /// unlock is in progress, which skips it (via.c 215-223).
    pub fn lock() -> WriteRequest {
        WriteRequest(Command::Lock)
    }

    /// The 32-byte payload, without the HID report ID.
    pub fn payload(self) -> [u8; 32] {
        payload(self.0)
    }

    /// `05` returns the request unchanged (via.c 466); a Vial write sets
    /// byte 0 to its status and leaves the rest (vial.c 218, 263, 281, 299,
    /// 318). An echo is not proof of a stored value: a skipped command
    /// echoes too (via.c 215-223). Read the value back.
    ///
    /// `vial_unlock_start` and `vial_lock` return the request unchanged
    /// (vial.c 162-167, 196-201), whether or not they ran: read the unlock
    /// status. A poll reply is checked by [`decode_poll`].
    ///
    /// `vial_set_encoder`, the layout options set and the macro buffer set
    /// return the request unchanged too (vial.c 141-143, via.c 284-288,
    /// 400-411), whether or not they stored anything: a locked keyboard
    /// skips the macro write, an unlock in progress skips all three, and a
    /// firmware without `ENCODER_MAP_ENABLE` echoes the encoder write.
    pub fn validate_reply(self, reply: &[u8; 32]) -> Result<(), WriteReplyError> {
        let request = self.payload();
        let from = match self.0 {
            Command::Key { .. } | Command::LayoutOptions(_) | Command::MacroChunk { .. } => {
                if reply[0] == protocol::UNHANDLED {
                    return Err(WriteReplyError::Unhandled);
                }
                0
            }
            Command::UnlockStart | Command::Lock | Command::Encoder { .. } => 0,
            Command::UnlockPoll => return decode_poll(reply).map(|_| ()),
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

/// A `vial_unlock_poll` reply: `vial_unlocked`, `vial_unlock_in_progress`
/// and the counter in bytes 0-2, the request's zero bytes after them
/// (vial.c 192-194).
pub fn decode_poll(reply: &[u8; 32]) -> Result<PollReply, WriteReplyError> {
    let flag = |index: usize| match reply[index] {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(WriteReplyError::NotEcho { index }),
    };
    let poll = PollReply {
        unlocked: flag(0)?,
        in_progress: flag(1)?,
        counter: reply[2],
    };
    match (3..32).find(|&i| reply[i] != 0) {
        Some(index) => Err(WriteReplyError::NotEcho { index }),
        None => Ok(poll),
    }
}

fn payload(command: Command) -> [u8; 32] {
    let mut p = [0; 32];
    match command {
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
        // vial.c 141-143: layer, index, clockwise, keycode big-endian.
        Command::Encoder {
            layer,
            index,
            direction,
            code,
        } => {
            p[..5].copy_from_slice(&[VIAL_PREFIX, SET_ENCODER, layer, index, direction]);
            p[5..7].copy_from_slice(&code.to_be_bytes());
        }
        // via.c 284-286: the value big-endian after the value ID.
        Command::LayoutOptions(value) => {
            p[..2].copy_from_slice(&[SET_KEYBOARD_VALUE, LAYOUT_OPTIONS]);
            p[2..6].copy_from_slice(&value.to_be_bytes());
        }
        // via.c 406-409: offset big-endian, size, then the bytes.
        Command::MacroChunk { offset, len, bytes } => {
            let len = usize::from(len);
            p[0] = MACRO_SET_BUFFER;
            p[1..3].copy_from_slice(&offset.to_be_bytes());
            p[3] = len as u8;
            p[4..4 + len].copy_from_slice(&bytes[..len]);
        }
        // vial.c 216-218: qsid little-endian at msg[2], the value at
        // msg[4], little-endian at the field's width.
        Command::Setting { qsid, value } => {
            let width = setting_type(qsid).expect("checked by set_setting").width();
            p[..2].copy_from_slice(&[VIAL_PREFIX, SETTINGS_SET]);
            p[2..4].copy_from_slice(&qsid.to_le_bytes());
            p[4..4 + width].copy_from_slice(&value.to_le_bytes()[..width]);
        }
        // vial.c 162-201: no argument.
        Command::UnlockStart => p[..2].copy_from_slice(&[VIAL_PREFIX, UNLOCK_START]),
        Command::UnlockPoll => p[..2].copy_from_slice(&[VIAL_PREFIX, UNLOCK_POLL]),
        Command::Lock => p[..2].copy_from_slice(&[VIAL_PREFIX, LOCK]),
    }
    p
}

impl Received {
    /// The 32-byte payload.
    pub fn payload(self) -> [u8; 32] {
        payload(self.0)
    }
}

/// The command a payload encodes, when it is exactly an allowlisted one,
/// firmware and reset keycodes admitted.
fn parse(bytes: &[u8; 32]) -> Option<Command> {
    if !protocol::matches_command(bytes, WRITE_COMMANDS) {
        return None;
    }
    let command = if bytes[0] == SET_KEYCODE {
        Command::Key {
            layer: bytes[1],
            row: bytes[2],
            col: bytes[3],
            code: u16::from_be_bytes([bytes[4], bytes[5]]),
        }
    } else if bytes[0] == SET_KEYBOARD_VALUE {
        Command::LayoutOptions(u32::from_be_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]))
    } else if bytes[0] == MACRO_SET_BUFFER {
        let len = usize::from(bytes[3]);
        let data = bytes.get(4..4 + len)?;
        WriteRequest::macro_any(u16::from_be_bytes([bytes[1], bytes[2]]), data)
            .ok()?
            .0
    } else {
        match bytes[1] {
            SET_ENCODER => {
                WriteRequest::encoder_any(
                    bytes[2],
                    bytes[3],
                    bytes[4],
                    u16::from_be_bytes([bytes[5], bytes[6]]),
                )
                .ok()?
                .0
            }
            SETTINGS_SET => {
                let qsid = u16::from_le_bytes([bytes[2], bytes[3]]);
                let width = setting_type(qsid)?.width();
                let mut value = [0; 4];
                value[..width].copy_from_slice(&bytes[4..4 + width]);
                WriteRequest::set_setting(qsid, u32::from_le_bytes(value))
                    .ok()?
                    .0
            }
            UNLOCK_START => Command::UnlockStart,
            UNLOCK_POLL => Command::UnlockPoll,
            LOCK => Command::Lock,
            _ => {
                let kind = EntryKind::ALL
                    .into_iter()
                    .find(|k| k.set_op() == bytes[2])?;
                WriteRequest::entry_any(kind, bytes[3], &bytes[4..4 + kind.width()])
                    .ok()?
                    .0
            }
        }
    };
    (payload(command) == *bytes).then_some(command)
}

/// The write a payload encodes, when it is exactly an allowlisted one that
/// needs no unlock: a command of [`WRITE_COMMANDS`] with arguments its
/// constructor accepts and every byte after them zero. A firmware or reset
/// keycode and a macro buffer write are refused here, as by the
/// constructors without an [`Unlocked`] proof.
pub fn decode(payload: &[u8; 32]) -> Option<WriteRequest> {
    parse(payload)
        .filter(|c| !c.needs_unlock())
        .map(WriteRequest)
}

/// What the firmware receives from an allowlisted payload, firmware and
/// reset keycodes included. The simulator and the harness accept these.
pub fn receive(payload: &[u8; 32]) -> Option<Received> {
    parse(payload).map(Received)
}

/// True when `payload` is exactly an allowlisted write, firmware and reset
/// keycodes included (they are allowlisted behind an unlock). The
/// simulator and the harness refuse every other non-read packet.
pub fn is_write_payload(payload: &[u8; 32]) -> bool {
    parse(payload).is_some()
}

/// Sends one write and returns the reply. Implementations must not retry: a
/// retried write can land twice, or hide a fault.
pub trait WriteTransport {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError>;

    /// Lets `duration` of the keyboard's time pass between two unlock
    /// polls: a sleep on a real keyboard, the virtual clock on the
    /// simulator and the harness.
    fn wait(&mut self, duration: Duration);
}

impl<T: WriteTransport + ?Sized> WriteTransport for &mut T {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError> {
        (**self).write(request)
    }

    fn wait(&mut self, duration: Duration) {
        (**self).wait(duration)
    }
}

impl<T: WriteTransport + ?Sized> WriteTransport for Box<T> {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError> {
        (**self).write(request)
    }

    fn wait(&mut self, duration: Duration) {
        (**self).wait(duration)
    }
}

/// A transport that reads and writes, as
/// [`crate::DeviceBackend::open_writer`] returns it.
pub trait ReadWrite: crate::ReadTransport + WriteTransport {}
impl<T: crate::ReadTransport + WriteTransport + ?Sized> ReadWrite for T {}
