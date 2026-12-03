//! Vial protocol 6 and VIA protocol 9 read codecs. Layouts follow the pinned
//! upstream revisions below; docs/vial-protocol-6.md cites the source lines.
//! Only read requests can be built here. No variant encodes a write, unlock,
//! lock, reset, save or bootloader command.
use serde::Serialize;
use vile_core::{AltRepeatKey, Combo, KeyOverride, Keycode, MacroAction, TapDance};

/// vial-kb/vial-qmk, branch `vial`, used for firmware request and reply layouts.
pub const VIAL_QMK_REVISION: &str = "dd43959ae5c08d8a28d38a1acf7b04e86b14a344";
/// vial-kb/vial-gui, branch `main`, used for host decoding and `.vil` export shape.
pub const VIAL_GUI_REVISION: &str = "aef8222a2d0429a183b2ed692d5f9efcfd383f08";

/// Largest keymap or macro buffer chunk per request (via.c 395, 422).
pub const MAX_CHUNK: u8 = 28;
/// The Vial command prefix (via.h 77).
pub const VIAL_PREFIX: u8 = 0xfe;
/// The reply byte of an unknown or disabled VIA command (via.h 78).
pub const UNHANDLED: u8 = 0xff;

/// Every request the reader can send. Each variant is a read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum ReadRequest {
    /// `vial_get_keyboard_id` (FE 00)
    Identify,
    /// `vial_get_size` (FE 01)
    DefinitionSize,
    /// `vial_get_def` (FE 02), one 32-byte page
    DefinitionChunk(u32),
    /// `id_dynamic_keymap_macro_get_buffer_size` (0D)
    MacroCapacity,
    /// `id_get_protocol_version` (01)
    ViaProtocolVersion,
    /// `id_get_keyboard_value` with `id_layout_options` (02 02)
    LayoutOptions,
    /// `id_dynamic_keymap_get_layer_count` (11)
    LayerCount,
    /// `id_dynamic_keymap_get_buffer` (12); `size` is at most [`MAX_CHUNK`]
    KeymapBuffer { offset: u16, size: u8 },
    /// `id_dynamic_keymap_macro_get_count` (0C)
    MacroCount,
    /// `id_dynamic_keymap_macro_get_buffer` (0E); `size` is at most [`MAX_CHUNK`]
    MacroBuffer { offset: u16, size: u8 },
    /// `vial_get_encoder` (FE 03)
    Encoder { layer: u8, index: u8 },
    /// `vial_get_unlock_status` (FE 05); reported, never acted on
    UnlockStatus,
    /// `vial_qmk_settings_query` (FE 09)
    SettingsQuery { after: u16 },
    /// `vial_qmk_settings_get` (FE 0A)
    SettingValue { qsid: u16 },
    /// `vial_dynamic_entry_op` / `get_number_of_entries` (FE 0D 00)
    DynamicEntryCounts,
    /// `dynamic_vial_tap_dance_get` (FE 0D 01)
    TapDance(u8),
    /// `dynamic_vial_combo_get` (FE 0D 03)
    Combo(u8),
    /// `dynamic_vial_key_override_get` (FE 0D 05)
    KeyOverride(u8),
    /// `dynamic_vial_alt_repeat_key_get` (FE 0D 07)
    AltRepeatKey(u8),
}

impl ReadRequest {
    /// The 32-byte payload, without the HID report ID.
    pub fn payload(self) -> [u8; 32] {
        let mut p = [0; 32];
        let mut vial = |command: u8, rest: &[u8]| {
            p[0] = VIAL_PREFIX;
            p[1] = command;
            p[2..2 + rest.len()].copy_from_slice(rest);
        };
        match self {
            Self::Identify => vial(0x00, &[]),
            Self::DefinitionSize => vial(0x01, &[]),
            Self::DefinitionChunk(block) => vial(0x02, &block.to_le_bytes()),
            Self::Encoder { layer, index } => vial(0x03, &[layer, index]),
            Self::UnlockStatus => vial(0x05, &[]),
            Self::SettingsQuery { after } => vial(0x09, &after.to_le_bytes()),
            Self::SettingValue { qsid } => vial(0x0a, &qsid.to_le_bytes()),
            Self::DynamicEntryCounts => vial(0x0d, &[0x00]),
            Self::TapDance(index) => vial(0x0d, &[0x01, index]),
            Self::Combo(index) => vial(0x0d, &[0x03, index]),
            Self::KeyOverride(index) => vial(0x0d, &[0x05, index]),
            Self::AltRepeatKey(index) => vial(0x0d, &[0x07, index]),
            Self::ViaProtocolVersion => p[0] = 0x01,
            Self::LayoutOptions => p[..2].copy_from_slice(&[0x02, 0x02]),
            Self::LayerCount => p[0] = 0x11,
            Self::MacroCount => p[0] = 0x0c,
            Self::MacroCapacity => p[0] = 0x0d,
            Self::KeymapBuffer { offset, size } | Self::MacroBuffer { offset, size } => {
                assert!(size <= MAX_CHUNK, "buffer chunk above {MAX_CHUNK} bytes");
                p[0] = if matches!(self, Self::KeymapBuffer { .. }) {
                    0x12
                } else {
                    0x0e
                };
                p[1..3].copy_from_slice(&offset.to_be_bytes());
                p[3] = size;
            }
        }
        p
    }

    /// The bytes the firmware leaves in place and that identify the reply.
    fn echo(self) -> &'static [usize] {
        match self {
            Self::ViaProtocolVersion
            | Self::LayerCount
            | Self::MacroCount
            | Self::MacroCapacity => &[0],
            Self::LayoutOptions => &[0, 1],
            Self::KeymapBuffer { .. } | Self::MacroBuffer { .. } => &[0, 1, 2, 3],
            _ => &[],
        }
    }

    /// Commands whose handler always rewrites the buffer, so an unchanged echo
    /// means the firmware skipped or lacked the handler (vial.c 92, 327;
    /// via.c 215-223).
    fn always_rewrites(self) -> bool {
        matches!(
            self,
            Self::Identify
                | Self::Encoder { .. }
                | Self::UnlockStatus
                | Self::SettingsQuery { .. }
                | Self::DynamicEntryCounts
        )
    }

    /// Checks the bytes the firmware echoes. Status bytes are checked by the
    /// decoders.
    pub fn validate_reply(self, reply: &[u8; 32]) -> Result<(), ReplyError> {
        let request = self.payload();
        if request[0] != VIAL_PREFIX && reply[0] == UNHANDLED {
            return Err(ReplyError::Unhandled);
        }
        for &i in self.echo() {
            if reply[i] != request[i] {
                return Err(ReplyError::WrongEcho {
                    byte: i,
                    expected: request[i],
                    actual: reply[i],
                });
            }
        }
        if self.always_rewrites() && *reply == request {
            return Err(ReplyError::Echoed);
        }
        Ok(())
    }
}

/// Why a reply was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum ReplyError {
    /// The firmware answered `id_unhandled`: the command is unknown or disabled.
    Unhandled,
    /// An echoed byte differs from the request.
    WrongEcho {
        byte: usize,
        expected: u8,
        actual: u8,
    },
    /// The request came back unchanged: the handler is compiled out or the
    /// firmware skipped it.
    Echoed,
    /// A nonzero status byte.
    Status(u8),
    /// A value outside its documented range.
    Invalid(String),
}

impl std::fmt::Display for ReplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unhandled => write!(f, "the firmware does not handle this command"),
            Self::WrongEcho {
                byte,
                expected,
                actual,
            } => write!(
                f,
                "reply byte {byte} is 0x{actual:02x}, expected the request's 0x{expected:02x}"
            ),
            Self::Echoed => write!(f, "the firmware returned the request unchanged"),
            Self::Status(status) => write!(f, "the firmware returned status 0x{status:02x}"),
            Self::Invalid(message) => write!(f, "{message}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Identity {
    pub vial_protocol: u32,
    pub uid: u64,
    /// Byte 12 of the keyboard-id reply (vial.c 103-105).
    pub vialrgb: bool,
}

pub fn decode_identity(reply: &[u8; 32]) -> Identity {
    Identity {
        vial_protocol: u32::from_le_bytes(reply[0..4].try_into().unwrap()),
        uid: u64::from_le_bytes(reply[4..12].try_into().unwrap()),
        vialrgb: reply[12] == 1,
    }
}

pub fn decode_definition_size(reply: &[u8; 32]) -> u32 {
    u32::from_le_bytes(reply[0..4].try_into().unwrap())
}

pub fn decode_via_protocol(reply: &[u8; 32]) -> u16 {
    u16::from_be_bytes([reply[1], reply[2]])
}

pub fn decode_layout_options(reply: &[u8; 32]) -> u32 {
    u32::from_be_bytes(reply[2..6].try_into().unwrap())
}

/// Layer count or macro count, both in byte 1.
pub fn decode_count(reply: &[u8; 32]) -> u8 {
    reply[1]
}

pub fn decode_macro_capacity(reply: &[u8; 32]) -> u16 {
    u16::from_be_bytes([reply[1], reply[2]])
}

/// The data bytes of a keymap or macro buffer reply.
pub fn buffer_data(request: ReadRequest, reply: &[u8; 32]) -> &[u8] {
    match request {
        ReadRequest::KeymapBuffer { size, .. } | ReadRequest::MacroBuffer { size, .. } => {
            &reply[4..4 + usize::from(size)]
        }
        _ => &[],
    }
}

/// [direction 0 (counter-clockwise), direction 1 (clockwise)].
pub fn decode_encoder(reply: &[u8; 32]) -> [u16; 2] {
    [
        u16::from_be_bytes([reply[0], reply[1]]),
        u16::from_be_bytes([reply[2], reply[3]]),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UnlockStatus {
    pub unlocked: bool,
    pub in_progress: bool,
}

pub fn decode_unlock_status(reply: &[u8; 32]) -> Result<UnlockStatus, ReplyError> {
    let flag = |b: u8| match b {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(ReplyError::Invalid(format!(
            "unlock status byte 0x{b:02x} is not 0 or 1"
        ))),
    };
    Ok(UnlockStatus {
        unlocked: flag(reply[0])?,
        in_progress: flag(reply[1])?,
    })
}

/// Setting IDs in one query reply, up to the 0xFFFF end marker.
pub fn decode_settings_query(reply: &[u8; 32]) -> Vec<u16> {
    reply
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|qsid| *qsid != 0xffff)
        .collect()
}

/// The 31 bytes after the status byte of a successful setting read.
pub fn decode_setting(reply: &[u8; 32]) -> Result<[u8; 31], ReplyError> {
    status(reply)?;
    Ok(reply[1..].try_into().unwrap())
}

/// Storage width of a setting the GUI understands (qmk_settings.json at
/// [`VIAL_GUI_REVISION`], booleans default to 1). None for an unknown ID,
/// which stays opaque.
pub fn setting_width(qsid: u16) -> Option<usize> {
    match qsid {
        1 | 3 | 5 | 20 | 22 | 23 | 24 | 26 => Some(1),
        21 => Some(4),
        2 | 4 | 6 | 7 | 9..=19 | 25 | 27 => Some(2),
        _ => None,
    }
}

/// The little-endian value of a known setting.
pub fn setting_value(qsid: u16, raw: &[u8; 31]) -> Option<u32> {
    let width = setting_width(qsid)?;
    let mut bytes = [0; 4];
    bytes[..width].copy_from_slice(&raw[..width]);
    Some(u32::from_le_bytes(bytes))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct EntryCounts {
    pub tap_dance: u8,
    pub combo: u8,
    pub key_override: u8,
    pub alt_repeat_key: u8,
    /// Byte 31: bit 0 Caps Word, bit 1 Layer Lock (vial.c 236-244).
    pub features: u8,
}

pub fn decode_entry_counts(reply: &[u8; 32]) -> EntryCounts {
    EntryCounts {
        tap_dance: reply[0],
        combo: reply[1],
        key_override: reply[2],
        alt_repeat_key: reply[3],
        features: reply[31],
    }
}

fn status(reply: &[u8; 32]) -> Result<(), ReplyError> {
    match reply[0] {
        0 => Ok(()),
        s => Err(ReplyError::Status(s)),
    }
}

fn le16(reply: &[u8; 32], at: usize) -> u16 {
    u16::from_le_bytes([reply[at], reply[at + 1]])
}

fn kc(reply: &[u8; 32], at: usize) -> Keycode {
    Keycode(le16(reply, at))
}

pub fn decode_tap_dance(reply: &[u8; 32]) -> Result<TapDance, ReplyError> {
    status(reply)?;
    Ok(TapDance {
        on_tap: kc(reply, 1),
        on_hold: kc(reply, 3),
        on_double_tap: kc(reply, 5),
        on_tap_hold: kc(reply, 7),
        tapping_term: le16(reply, 9),
    })
}

pub fn decode_combo(reply: &[u8; 32]) -> Result<Combo, ReplyError> {
    status(reply)?;
    Ok(Combo {
        keys: [kc(reply, 1), kc(reply, 3), kc(reply, 5), kc(reply, 7)],
        output: kc(reply, 9),
    })
}

pub fn decode_key_override(reply: &[u8; 32]) -> Result<KeyOverride, ReplyError> {
    status(reply)?;
    Ok(KeyOverride {
        trigger: kc(reply, 1),
        replacement: kc(reply, 3),
        layers: le16(reply, 5),
        trigger_mods: reply[7],
        negative_mod_mask: reply[8],
        suppressed_mods: reply[9],
        options: reply[10],
    })
}

pub fn decode_alt_repeat_key(reply: &[u8; 32]) -> Result<AltRepeatKey, ReplyError> {
    status(reply)?;
    Ok(AltRepeatKey {
        keycode: kc(reply, 1),
        alt_keycode: kc(reply, 3),
        allowed_mods: reply[5],
        options: reply[6],
    })
}

/// Raw bytes of a tap dance entry, for consistency checks and the snapshot.
pub fn entry_bytes(request: ReadRequest, reply: &[u8; 32]) -> &[u8] {
    let len = match request {
        ReadRequest::TapDance(_) | ReadRequest::Combo(_) | ReadRequest::KeyOverride(_) => 10,
        ReadRequest::AltRepeatKey(_) => 6,
        _ => 0,
    };
    &reply[1..1 + len]
}

/// Splits the macro buffer as the GUI does (macro.py 156-161): NUL
/// separated, exactly `count` parts, missing ones empty.
pub fn split_macros(buffer: &[u8], count: usize) -> Vec<Vec<u8>> {
    let mut parts: Vec<Vec<u8>> = buffer.split(|b| *b == 0).map(<[u8]>::to_vec).collect();
    parts.resize(count.max(parts.len()), Vec::new());
    parts.truncate(count);
    parts
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroDecodeError;

const SS_QMK_PREFIX: u8 = 1;
const SS_TAP: u8 = 1;
const SS_DOWN: u8 = 2;
const SS_UP: u8 = 3;
const SS_DELAY: u8 = 4;
const EXT_TAP: u8 = 5;
const EXT_DOWN: u8 = 6;
const EXT_UP: u8 = 7;

/// Decodes one macro with the GUI's protocol >= 2 rules (macro.py 54-135).
/// Fails unless re-encoding reproduces `bytes` exactly.
pub fn decode_macro(bytes: &[u8]) -> Result<Vec<MacroAction>, MacroDecodeError> {
    let mut out: Vec<MacroAction> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != SS_QMK_PREFIX {
            let ch = char::from(bytes[i]);
            match out.last_mut() {
                Some(MacroAction::Text(text)) => text.push(ch),
                _ => out.push(MacroAction::Text(ch.to_string())),
            }
            i += 1;
            continue;
        }
        let Some(&action) = bytes.get(i + 1) else {
            break;
        };
        let (kind, code, len) = match action {
            SS_TAP | SS_DOWN | SS_UP => match bytes.get(i + 2) {
                Some(&code) => (action, u16::from(code), 3),
                None => break,
            },
            EXT_TAP | EXT_DOWN | EXT_UP => {
                if i + 4 > bytes.len() {
                    break;
                }
                let mut code = u16::from_le_bytes([bytes[i + 2], bytes[i + 3]]);
                if code > 0xff00 {
                    code = (code & 0xff) << 8;
                }
                (action - 4, code, 4)
            }
            SS_DELAY => {
                if i + 4 > bytes.len() {
                    break;
                }
                let delay = (i64::from(bytes[i + 2]) - 1) + (i64::from(bytes[i + 3]) - 1) * 255;
                out.push(MacroAction::Delay(
                    u32::try_from(delay).map_err(|_| MacroDecodeError)?,
                ));
                i += 4;
                continue;
            }
            _ => {
                i += 2;
                continue;
            }
        };
        let code = Keycode(code);
        match (kind, out.last_mut()) {
            (SS_TAP, Some(MacroAction::Tap(keys)))
            | (SS_DOWN, Some(MacroAction::Down(keys)))
            | (SS_UP, Some(MacroAction::Up(keys))) => keys.push(code),
            (SS_TAP, _) => out.push(MacroAction::Tap(vec![code])),
            (SS_DOWN, _) => out.push(MacroAction::Down(vec![code])),
            _ => out.push(MacroAction::Up(vec![code])),
        }
        i += len;
    }
    if encode_macro(&out) == bytes {
        Ok(out)
    } else {
        Err(MacroDecodeError)
    }
}

/// Encodes one macro as the GUI does for protocol >= 2 (macro_action.py
/// 43-44, 73-87, 145-149).
pub fn encode_macro(actions: &[MacroAction]) -> Vec<u8> {
    let mut out = Vec::new();
    let keys = |out: &mut Vec<u8>, keys: &[Keycode], basic: u8| {
        for key in keys {
            let code = key.code();
            out.push(SS_QMK_PREFIX);
            if code < 256 {
                out.extend([basic, code as u8]);
            } else {
                let wire = if code % 256 == 0 {
                    0xff00 | (code >> 8)
                } else {
                    code
                };
                out.push(basic + 4);
                out.extend(wire.to_le_bytes());
            }
        }
    };
    for action in actions {
        match action {
            MacroAction::Tap(k) => keys(&mut out, k, SS_TAP),
            MacroAction::Down(k) => keys(&mut out, k, SS_DOWN),
            MacroAction::Up(k) => keys(&mut out, k, SS_UP),
            MacroAction::Text(text) => out.extend(text.as_bytes()),
            MacroAction::Delay(delay) => out.extend([
                SS_QMK_PREFIX,
                SS_DELAY,
                (delay % 255 + 1) as u8,
                (delay / 255 + 1) as u8,
            ]),
        }
    }
    out
}

/// Every (command, sub-command, dynamic-entry op) prefix the reader may send.
/// `None` means the byte is a parameter, not part of the command ID.
pub const READ_COMMANDS: &[(u8, Option<u8>, Option<u8>)] = &[
    (0x01, None, None),
    (0x02, Some(0x02), None),
    (0x0c, None, None),
    (0x0d, None, None),
    (0x0e, None, None),
    (0x11, None, None),
    (0x12, None, None),
    (VIAL_PREFIX, Some(0x00), None),
    (VIAL_PREFIX, Some(0x01), None),
    (VIAL_PREFIX, Some(0x02), None),
    (VIAL_PREFIX, Some(0x03), None),
    (VIAL_PREFIX, Some(0x05), None),
    (VIAL_PREFIX, Some(0x09), None),
    (VIAL_PREFIX, Some(0x0a), None),
    (VIAL_PREFIX, Some(0x0d), Some(0x00)),
    (VIAL_PREFIX, Some(0x0d), Some(0x01)),
    (VIAL_PREFIX, Some(0x0d), Some(0x03)),
    (VIAL_PREFIX, Some(0x0d), Some(0x05)),
    (VIAL_PREFIX, Some(0x0d), Some(0x07)),
];

/// Command prefixes that write, reset, unlock, lock, jump to the bootloader,
/// drive lighting or read the matrix. None may ever be sent.
pub const EXCLUDED_COMMANDS: &[(u8, Option<u8>, Option<u8>)] = &[
    (0x02, Some(0x03), None),
    (0x03, None, None),
    (0x04, None, None),
    (0x05, None, None),
    (0x06, None, None),
    (0x07, None, None),
    (0x08, None, None),
    (0x09, None, None),
    (0x0a, None, None),
    (0x0b, None, None),
    (0x0f, None, None),
    (0x10, None, None),
    (0x13, None, None),
    (VIAL_PREFIX, Some(0x04), None),
    (VIAL_PREFIX, Some(0x06), None),
    (VIAL_PREFIX, Some(0x07), None),
    (VIAL_PREFIX, Some(0x08), None),
    (VIAL_PREFIX, Some(0x0b), None),
    (VIAL_PREFIX, Some(0x0c), None),
    (VIAL_PREFIX, Some(0x0d), Some(0x02)),
    (VIAL_PREFIX, Some(0x0d), Some(0x04)),
    (VIAL_PREFIX, Some(0x0d), Some(0x06)),
    (VIAL_PREFIX, Some(0x0d), Some(0x08)),
];

/// True when `payload` starts with one of `commands`.
pub fn matches_command(payload: &[u8; 32], commands: &[(u8, Option<u8>, Option<u8>)]) -> bool {
    commands.iter().any(|&(a, b, c)| {
        payload[0] == a && b.is_none_or(|b| payload[1] == b) && c.is_none_or(|c| payload[2] == c)
    })
}

/// True when a raw payload is one of the read commands and none of the
/// excluded ones. The simulator uses this to fail on any other packet.
pub fn is_read_payload(payload: &[u8; 32]) -> bool {
    matches_command(payload, READ_COMMANDS) && !matches_command(payload, EXCLUDED_COMMANDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lists every variant without a wildcard, so a new variant cannot compile
    /// until it is added here and checked.
    fn every_request() -> Vec<ReadRequest> {
        let mut all = Vec::new();
        let witness = |r: ReadRequest| match r {
            ReadRequest::Identify
            | ReadRequest::DefinitionSize
            | ReadRequest::DefinitionChunk(_)
            | ReadRequest::MacroCapacity
            | ReadRequest::ViaProtocolVersion
            | ReadRequest::LayoutOptions
            | ReadRequest::LayerCount
            | ReadRequest::KeymapBuffer { .. }
            | ReadRequest::MacroCount
            | ReadRequest::MacroBuffer { .. }
            | ReadRequest::Encoder { .. }
            | ReadRequest::UnlockStatus
            | ReadRequest::SettingsQuery { .. }
            | ReadRequest::SettingValue { .. }
            | ReadRequest::DynamicEntryCounts
            | ReadRequest::TapDance(_)
            | ReadRequest::Combo(_)
            | ReadRequest::KeyOverride(_)
            | ReadRequest::AltRepeatKey(_) => r,
        };
        for v in [
            ReadRequest::Identify,
            ReadRequest::DefinitionSize,
            ReadRequest::MacroCapacity,
            ReadRequest::ViaProtocolVersion,
            ReadRequest::LayoutOptions,
            ReadRequest::LayerCount,
            ReadRequest::MacroCount,
            ReadRequest::UnlockStatus,
            ReadRequest::DynamicEntryCounts,
        ] {
            all.push(witness(v));
        }
        for n in 0..=u8::MAX {
            all.push(witness(ReadRequest::TapDance(n)));
            all.push(witness(ReadRequest::Combo(n)));
            all.push(witness(ReadRequest::KeyOverride(n)));
            all.push(witness(ReadRequest::AltRepeatKey(n)));
            all.push(witness(ReadRequest::Encoder {
                layer: n,
                index: n.wrapping_mul(7),
            }));
        }
        for v in [0u16, 1, 2, 0x00ff, 0x0100, 0x7fff, 0xfffe, 0xffff] {
            all.push(witness(ReadRequest::DefinitionChunk(u32::from(v))));
            all.push(witness(ReadRequest::DefinitionChunk(u32::from(v) << 16)));
            all.push(witness(ReadRequest::SettingsQuery { after: v }));
            all.push(witness(ReadRequest::SettingValue { qsid: v }));
            for size in [0, 1, MAX_CHUNK] {
                all.push(witness(ReadRequest::KeymapBuffer { offset: v, size }));
                all.push(witness(ReadRequest::MacroBuffer { offset: v, size }));
            }
        }
        all
    }

    #[test]
    fn every_request_is_a_read_and_never_an_excluded_command() {
        let all = every_request();
        assert!(all.len() > 1000);
        for request in all {
            let p = request.payload();
            assert!(
                matches_command(&p, READ_COMMANDS),
                "{request:?} is not in the read set"
            );
            assert!(
                !matches_command(&p, EXCLUDED_COMMANDS),
                "{request:?} builds an excluded command"
            );
            assert!(is_read_payload(&p));
        }
    }

    #[test]
    fn read_and_excluded_sets_are_disjoint() {
        for excluded in EXCLUDED_COMMANDS {
            assert!(!READ_COMMANDS.contains(excluded));
        }
        // Every byte value outside the read set at the top level is refused.
        for first in 0..=u8::MAX {
            let mut p = [0; 32];
            p[0] = first;
            p[1] = 0x02;
            let read = matches!(first, 0x01 | 0x02 | 0x0c | 0x0d | 0x0e | 0x11 | 0x12 | 0xfe);
            assert_eq!(matches_command(&p, READ_COMMANDS), read, "0x{first:02x}");
        }
    }

    #[test]
    fn oversized_chunks_cannot_be_built() {
        let result = std::panic::catch_unwind(|| {
            ReadRequest::KeymapBuffer {
                offset: 0,
                size: MAX_CHUNK + 1,
            }
            .payload()
        });
        assert!(result.is_err());
    }
}
