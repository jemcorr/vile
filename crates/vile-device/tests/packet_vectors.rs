//! Packet vectors for every read command, derived from the pinned upstream
//! source (see docs/vial-protocol-6.md). Each test cites the lines that fix
//! the request and reply layout. Requests are the 32-byte payload without the
//! HID report ID.
use vile_core::{AltRepeatKey, Combo, KeyOverride, Keycode, TapDance};
use vile_device::ReadRequest;
use vile_device::protocol::{self, EntryCounts, Identity, ReplyError, UnlockStatus};

fn bytes(prefix: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    out[..prefix.len()].copy_from_slice(prefix);
    out
}

/// A reply that starts with `prefix` and keeps the request bytes after it,
/// as the firmware sends the request buffer back (via.c 464-466).
fn echo_with(request: [u8; 32], prefix: &[u8]) -> [u8; 32] {
    let mut out = request;
    out[..prefix.len()].copy_from_slice(prefix);
    out
}

fn assert_request(request: ReadRequest, expected: &[u8]) {
    assert_eq!(request.payload(), bytes(expected), "{request:?}");
}

#[test]
fn identify() {
    // vial.c 94-107: memset 0, protocol LE u32, UID 8 bytes, byte 12 VialRGB.
    // keyboard_comm.py 125-126: struct.unpack("<IQ", data[0:12]).
    assert_request(ReadRequest::Identify, &[0xfe, 0x00]);
    let uid: u64 = 5010774632021243529;
    let mut reply = bytes(&[6, 0, 0, 0]);
    reply[4..12].copy_from_slice(&uid.to_le_bytes());
    reply[12] = 1;
    assert_eq!(
        protocol::decode_identity(&reply),
        Identity {
            vial_protocol: 6,
            uid,
            vialrgb: true
        }
    );
    reply[12] = 0;
    assert!(!protocol::decode_identity(&reply).vialrgb);
    // No echo check: the firmware clears the buffer.
    assert!(ReadRequest::Identify.validate_reply(&reply).is_ok());
}

#[test]
fn definition_size_and_chunks() {
    // vial.c 109-116: size LE u32 in bytes 0..4.
    assert_request(ReadRequest::DefinitionSize, &[0xfe, 0x01]);
    let reply = echo_with(ReadRequest::DefinitionSize.payload(), &[0x34, 0x12, 0, 0]);
    assert_eq!(protocol::decode_definition_size(&reply), 0x1234);
    // vial.c 118-120 reads a 2-byte page; keyboard_comm.py 136 packs "<BBI".
    assert_request(
        ReadRequest::DefinitionChunk(0x0102),
        &[0xfe, 0x02, 0x02, 0x01, 0, 0],
    );
}

#[test]
fn via_protocol_version() {
    // via.c 227-231: big-endian u16 in bytes 1..3; via.h 42 is 0x0009.
    assert_request(ReadRequest::ViaProtocolVersion, &[0x01]);
    let reply = bytes(&[0x01, 0x00, 0x09]);
    ReadRequest::ViaProtocolVersion
        .validate_reply(&reply)
        .unwrap();
    assert_eq!(protocol::decode_via_protocol(&reply), 9);
}

#[test]
fn layout_options() {
    // via.c 232-249: command 02, sub-ID 02, big-endian u32 in bytes 2..6.
    // keyboard_comm.py 226-228: struct.unpack(">I", data[2:6]).
    assert_request(ReadRequest::LayoutOptions, &[0x02, 0x02]);
    let reply = bytes(&[0x02, 0x02, 0x01, 0x02, 0x03, 0x04]);
    ReadRequest::LayoutOptions.validate_reply(&reply).unwrap();
    assert_eq!(protocol::decode_layout_options(&reply), 0x0102_0304);
    // A sub-ID echo other than 02 is not a layout-options reply.
    let wrong = bytes(&[0x02, 0x03, 0, 0, 0, 1]);
    assert!(matches!(
        ReadRequest::LayoutOptions.validate_reply(&wrong),
        Err(ReplyError::WrongEcho { .. })
    ));
}

#[test]
fn layer_count() {
    // via.c 416-419: count in byte 1. keyboard_comm.py 104: data[1].
    assert_request(ReadRequest::LayerCount, &[0x11]);
    let reply = bytes(&[0x11, 10]);
    ReadRequest::LayerCount.validate_reply(&reply).unwrap();
    assert_eq!(protocol::decode_count(&reply), 10);
}

#[test]
fn keymap_buffer() {
    // via.c 420-426: offset big-endian in bytes 1..3, size in byte 3, data
    // from byte 4. keyboard_comm.py 205: struct.pack(">BHB", 0x12, offset, sz).
    let request = ReadRequest::KeymapBuffer {
        offset: 0x0138,
        size: 28,
    };
    assert_request(request, &[0x12, 0x01, 0x38, 28]);
    let mut reply = request.payload();
    reply[4] = 0x00;
    reply[5] = 0x05; // KC_B, big-endian (nvm_dynamic_keymap.c 128-133)
    request.validate_reply(&reply).unwrap();
    assert_eq!(protocol::buffer_data(request, &reply)[..2], [0x00, 0x05]);
    assert_eq!(protocol::buffer_data(request, &reply).len(), 28);
    // The offset echo must match.
    let mut wrong = reply;
    wrong[2] = 0x39;
    assert!(matches!(
        request.validate_reply(&wrong),
        Err(ReplyError::WrongEcho { .. })
    ));
}

#[test]
fn macro_count_size_and_buffer() {
    // via.c 383-386: count in byte 1. macro.py 143: data[1].
    assert_request(ReadRequest::MacroCount, &[0x0c]);
    assert_eq!(protocol::decode_count(&bytes(&[0x0c, 16])), 16);
    // via.c 387-392: big-endian u16 in bytes 1..3. macro.py 145.
    assert_request(ReadRequest::MacroCapacity, &[0x0d]);
    assert_eq!(
        protocol::decode_macro_capacity(&bytes(&[0x0d, 0x06, 0x2f])),
        1583
    );
    // via.c 393-399, macro.py 154-155: ">BHB", data from byte 4.
    let request = ReadRequest::MacroBuffer {
        offset: 1568,
        size: 15,
    };
    assert_request(request, &[0x0e, 0x06, 0x20, 15]);
    let reply = echo_with(request.payload(), &[0x0e, 0x06, 0x20, 15, b'a']);
    request.validate_reply(&reply).unwrap();
    assert_eq!(protocol::buffer_data(request, &reply)[0], b'a');
    assert_eq!(protocol::buffer_data(request, &reply).len(), 15);
}

#[test]
fn unhandled_via_command_is_reported() {
    // via.c 199-202 and 457: an unknown or disabled command sets byte 0 to 0xFF.
    let reply = bytes(&[0xff]);
    assert_eq!(
        ReadRequest::LayerCount.validate_reply(&reply),
        Err(ReplyError::Unhandled)
    );
}

#[test]
fn encoder() {
    // vial.c 129-140: layer in byte 2, index in byte 3; reply bytes 0..2 hold
    // direction 0 and bytes 2..4 direction 1, big-endian.
    // keyboard_comm.py 220-223: struct.unpack(">H", data[0:2]) and data[2:4].
    let request = ReadRequest::Encoder { layer: 3, index: 1 };
    assert_request(request, &[0xfe, 0x03, 3, 1]);
    let reply = echo_with(request.payload(), &[0x00, 0x80, 0x00, 0x81]);
    request.validate_reply(&reply).unwrap();
    assert_eq!(protocol::decode_encoder(&reply), [0x0080, 0x0081]);
}

#[test]
fn unlock_status() {
    // vial.c 146-161: memset 0xFF; byte 0 unlocked, byte 1 in progress.
    assert_request(ReadRequest::UnlockStatus, &[0xfe, 0x05]);
    let mut reply = [0xff; 32];
    reply[0] = 0;
    reply[1] = 0;
    reply[2] = 0;
    reply[3] = 1;
    assert_eq!(
        protocol::decode_unlock_status(&reply),
        Ok(UnlockStatus {
            unlocked: false,
            in_progress: false
        })
    );
    reply[1] = 1;
    assert!(protocol::decode_unlock_status(&reply).unwrap().in_progress);
    reply[0] = 7;
    assert!(protocol::decode_unlock_status(&reply).is_err());
}

#[test]
fn settings_query() {
    // vial.c 200-208 and qmk_settings.c 230-247: little-endian u16 IDs above
    // the requested one; the rest of the buffer stays 0xFF.
    let request = ReadRequest::SettingsQuery { after: 0x0110 };
    assert_request(request, &[0xfe, 0x09, 0x10, 0x01]);
    let mut reply = [0xff; 32];
    reply[0..6].copy_from_slice(&[25, 0, 26, 0, 27, 0]);
    assert_eq!(protocol::decode_settings_query(&reply), vec![25, 26, 27]);
    // Without QMK_SETTINGS the whole buffer is 0xFF (vial.c 205).
    assert!(protocol::decode_settings_query(&[0xff; 32]).is_empty());
}

#[test]
fn setting_value() {
    // vial.c 210-215: byte 0 status, value from byte 1 (qmk_settings.c 95-111).
    let request = ReadRequest::SettingValue { qsid: 21 };
    assert_request(request, &[0xfe, 0x0a, 21, 0]);
    let reply = echo_with(request.payload(), &[0, 0x81, 0x02, 0, 0]);
    let raw = protocol::decode_setting(&reply).unwrap();
    assert_eq!(raw[..4], [0x81, 0x02, 0, 0]);
    // editor/qmk_settings.py 262-269 with qmk_settings.json width 4 for QSID 21.
    assert_eq!(protocol::setting_width(21), Some(4));
    assert_eq!(protocol::setting_value(21, &raw), Some(0x0281));
    assert_eq!(protocol::setting_width(2), Some(2));
    assert_eq!(protocol::setting_width(1), Some(1));
    assert_eq!(protocol::setting_width(8), None);
    // qmk_settings.c 257-267: unknown ID returns -1, stored as 0xFF.
    let failed = echo_with(request.payload(), &[0xff]);
    assert_eq!(
        protocol::decode_setting(&failed),
        Err(ReplyError::Status(0xff))
    );
    // Without QMK_SETTINGS the request is echoed: status byte 0xFE.
    assert_eq!(
        protocol::decode_setting(&request.payload()),
        Err(ReplyError::Status(0xfe))
    );
}

#[test]
fn dynamic_entry_counts() {
    // vial.c 229-246: memset 0; counts in bytes 0..4; feature bits in byte 31.
    // dynamic.py 23-37.
    assert_request(ReadRequest::DynamicEntryCounts, &[0xfe, 0x0d, 0x00]);
    let mut reply = bytes(&[32, 16, 8, 4]);
    reply[31] = 0b11;
    assert_eq!(
        protocol::decode_entry_counts(&reply),
        EntryCounts {
            tap_dance: 32,
            combo: 16,
            key_override: 8,
            alt_repeat_key: 4,
            features: 0b11
        }
    );
}

#[test]
fn tap_dance_entry() {
    // vial.h 93-100 and vial.c 248-254: status in byte 0, five LE u16 from byte 1.
    // tap_dance.py 15: "<HHHHH".
    let request = ReadRequest::TapDance(5);
    assert_request(request, &[0xfe, 0x0d, 0x01, 5]);
    let reply = echo_with(
        request.payload(),
        &[
            0, 0x04, 0x00, 0xe1, 0x00, 0x05, 0x00, 0x00, 0x00, 0xc8, 0x00,
        ],
    );
    assert_eq!(
        protocol::decode_tap_dance(&reply),
        Ok(TapDance {
            on_tap: Keycode(0x0004),
            on_hold: Keycode(0x00e1),
            on_double_tap: Keycode(0x0005),
            on_tap_hold: Keycode(0x0000),
            tapping_term: 200
        })
    );
    // nvm_dynamic_keymap.c 303-305: index out of range returns -1.
    let failed = echo_with(request.payload(), &[0xff]);
    assert_eq!(
        protocol::decode_tap_dance(&failed),
        Err(ReplyError::Status(0xff))
    );
}

#[test]
fn combo_entry() {
    // vial.h 123-127 and vial.c 269-275. combo.py 15: "<HHHHH".
    let request = ReadRequest::Combo(31);
    assert_request(request, &[0xfe, 0x0d, 0x03, 31]);
    let reply = echo_with(
        request.payload(),
        &[0, 0x16, 0, 0x0b, 0, 0, 0, 0, 0, 0x29, 0],
    );
    assert_eq!(
        protocol::decode_combo(&reply),
        Ok(Combo {
            keys: [Keycode(0x16), Keycode(0x0b), Keycode(0), Keycode(0)],
            output: Keycode(0x29)
        })
    );
}

#[test]
fn key_override_entry() {
    // vial.h 161-180 and vial.c 287-293. key_override.py 87: "<HHHBBBB".
    let request = ReadRequest::KeyOverride(2);
    assert_request(request, &[0xfe, 0x0d, 0x05, 2]);
    let reply = echo_with(
        request.payload(),
        &[0, 0x2a, 0, 0x4c, 0, 0xff, 0x80, 0x02, 0x01, 0x20, 0x87],
    );
    assert_eq!(
        protocol::decode_key_override(&reply),
        Ok(KeyOverride {
            trigger: Keycode(0x2a),
            replacement: Keycode(0x4c),
            layers: 0x80ff,
            trigger_mods: 0x02,
            negative_mod_mask: 0x01,
            suppressed_mods: 0x20,
            options: 0x87
        })
    );
}

#[test]
fn alt_repeat_key_entry() {
    // vial.h 204-217 and vial.c 305-311. alt_repeat_key.py 74: "<HHBB".
    let request = ReadRequest::AltRepeatKey(0);
    assert_request(request, &[0xfe, 0x0d, 0x07, 0]);
    let reply = echo_with(request.payload(), &[0, 0x50, 0, 0x4f, 0, 0x01, 0x09]);
    assert_eq!(
        protocol::decode_alt_repeat_key(&reply),
        Ok(AltRepeatKey {
            keycode: Keycode(0x50),
            alt_keycode: Keycode(0x4f),
            allowed_mods: 0x01,
            options: 0x09
        })
    );
    // A disabled feature is compiled out and echoes: status byte 0xFE.
    assert_eq!(
        protocol::decode_alt_repeat_key(&request.payload()),
        Err(ReplyError::Status(0xfe))
    );
}

#[test]
fn macro_bytes_decode_and_reencode() {
    // macro.py 54-135 and macro_action.py 7-15, 70-87, 145-149.
    use vile_core::MacroAction;
    let raw = [
        b'h', b'i', // text
        1, 1, 0x04, 1, 1, 0x05, // two basic taps merge
        1, 4, 11, 2, // delay (11 - 1) + (2 - 1) * 255 = 265
        1, 5, 0x34, 0x12, // 16-bit tap 0x1234
        1, 6, 0x02, 0xff, // 16-bit press 0xFF02 decodes to 0x0200
        1, 3, 0xe1, // basic release
    ];
    let actions = protocol::decode_macro(&raw).unwrap();
    assert_eq!(
        actions,
        vec![
            MacroAction::Text("hi".into()),
            MacroAction::Tap(vec![Keycode(0x04), Keycode(0x05)]),
            MacroAction::Delay(265),
            MacroAction::Tap(vec![Keycode(0x1234)]),
            MacroAction::Down(vec![Keycode(0x0200)]),
            MacroAction::Up(vec![Keycode(0xe1)]),
        ]
    );
    assert_eq!(protocol::encode_macro(&actions), raw);
    // A truncated sequence does not reproduce its bytes, so it is undecodable.
    assert!(protocol::decode_macro(&[1, 5, 0x34]).is_err());
    // A non-ASCII byte becomes a Latin-1 character in Vial and re-encodes as
    // two UTF-8 bytes, so it is undecodable as well.
    assert!(protocol::decode_macro(&[0xe9]).is_err());
}

#[test]
fn macro_buffer_split() {
    // macro.py 156-161: split on NUL, keep macro_count parts, pad with empties.
    let buffer = b"ab\0\0c\0\0\0\0";
    assert_eq!(
        protocol::split_macros(buffer, 4),
        vec![b"ab".to_vec(), vec![], b"c".to_vec(), vec![]]
    );
    assert_eq!(protocol::split_macros(b"x", 2), vec![b"x".to_vec(), vec![]]);
}
