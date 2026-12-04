//! Packet vectors for the write commands, derived from vial-qmk
//! `dd43959` (see docs/vial-protocol-6.md, "Write commands"), and the
//! separation of the write allowlist from the read allowlist.
use vile_device::protocol::{self, EXCLUDED_COMMANDS, READ_COMMANDS};
use vile_device::write::{
    self, EntryKind, FIRMWARE_KEYCODES, PollReply, SettingType, UnlockCommand, WRITE_COMMANDS,
    WriteRefusal, WriteReplyError, WriteRequest,
};

fn bytes(prefix: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    out[..prefix.len()].copy_from_slice(prefix);
    out
}

#[test]
fn set_keycode_layout() {
    // via.h 59: id_dynamic_keymap_set_keycode = 0x05.
    // via.c 302-305: layer, row, column, then the keycode big-endian.
    // keycodes.h 218: KC_F24 = 0x0073.
    let w = WriteRequest::set_key(5, 0, 1, 0x0073).unwrap();
    assert_eq!(w.payload(), bytes(&[0x05, 0x05, 0x00, 0x01, 0x00, 0x73]));
    assert_eq!(w.key(), Some((5, 0, 1, 0x0073)));
    let w = WriteRequest::set_key(9, 7, 6, 0x00ff).unwrap();
    assert_eq!(w.payload(), bytes(&[0x05, 0x09, 0x07, 0x06, 0x00, 0xff]));
}

#[test]
fn the_reply_is_the_request() {
    // via.c 466: raw_hid_send(data, length) with the untouched buffer.
    let w = WriteRequest::set_key(5, 0, 1, 0x0073).unwrap();
    assert_eq!(w.validate_reply(&w.payload()), Ok(()));
    let mut reply = w.payload();
    reply[5] = 0x01;
    assert_eq!(
        w.validate_reply(&reply),
        Err(WriteReplyError::NotEcho { index: 5 })
    );
    let mut reply = w.payload();
    reply[0] = protocol::UNHANDLED;
    assert_eq!(w.validate_reply(&reply), Err(WriteReplyError::Unhandled));
}

#[test]
fn every_keycode_but_the_firmware_group_is_built() {
    // keycodes.h 700-704: QK_BOOTLOADER 0x7C00, QK_REBOOT 0x7C01,
    // QK_DEBUG_TOGGLE 0x7C02, QK_CLEAR_EEPROM 0x7C03, QK_MAKE 0x7C04.
    // set_keycode has no firewall for any of them.
    assert_eq!(FIRMWARE_KEYCODES, 0x7c00..=0x7c03);
    for code in [
        0x0000, 0x0001, 0x00ff, 0x0100, 0x4104, 0x5220, 0x7bff, 0x7c04, 0xffff,
    ] {
        let w = WriteRequest::set_key(1, 2, 3, code).unwrap();
        assert_eq!(w.key(), Some((1, 2, 3, code)));
    }
    for code in FIRMWARE_KEYCODES {
        let refused = WriteRequest::set_key(0, 0, 0, code);
        assert_eq!(refused, Err(WriteRefusal::NeedsUnlock(code)));
        assert!(refused.unwrap_err().to_string().starts_with("needs unlock"));
    }
}

#[test]
fn decode_admits_exactly_the_allowlisted_payloads() {
    let w = WriteRequest::set_key(5, 0, 1, 0x0073).unwrap();
    assert_eq!(write::decode(&w.payload()), Some(w));
    // Any keycode but the firmware group.
    assert!(write::is_write_payload(&bytes(&[
        0x05, 0x05, 0x00, 0x01, 0x41, 0x04
    ])));
    // The firmware group: allowlisted (the simulator and the harness take
    // it), but decode refuses it, so no WriteRequest carries it without an
    // unlock.
    for low in 0x00..=0x03 {
        let p = bytes(&[0x05, 0x05, 0x00, 0x01, 0x7c, low]);
        assert!(write::is_write_payload(&p));
        assert_eq!(write::decode(&p), None);
        let received = write::receive(&p).unwrap();
        assert_eq!(received.key(), Some((5, 0, 1, 0x7c00 | u16::from(low))));
        assert!(received.needs_unlock());
    }
    // Any byte after the keycode.
    for i in 6..32 {
        let mut p = w.payload();
        p[i] = 1;
        assert!(!write::is_write_payload(&p), "byte {i}");
    }
    // Every other first byte.
    for first in (0..=u8::MAX).filter(|&b| b != 0x05) {
        let mut p = w.payload();
        p[0] = first;
        assert!(!write::is_write_payload(&p), "0x{first:02x}");
    }
}

#[test]
fn write_and_read_allowlists_are_apart() {
    for w in WRITE_COMMANDS {
        assert!(!READ_COMMANDS.contains(w));
        // The read side still refuses the command.
        let p = bytes(&[w.0, w.1.unwrap_or(0), w.2.unwrap_or(0)]);
        assert!(protocol::matches_command(&p, EXCLUDED_COMMANDS), "{w:02x?}");
        assert!(!protocol::is_read_payload(&p), "{w:02x?}");
    }
    let w = WriteRequest::set_key(5, 0, 1, 0x0073).unwrap();
    assert!(!protocol::is_read_payload(&w.payload()));
}

/// Combo 4: KC_F21 + KC_F22 -> KC_F23 (keycodes.h 215-217: 0x70-0x72).
fn combo_bytes() -> [u8; 10] {
    [0x70, 0x00, 0x71, 0x00, 0x00, 0x00, 0x00, 0x00, 0x72, 0x00]
}

#[test]
fn set_entry_layouts() {
    // vial.h 50, 56-62: vial_dynamic_entry_op = 0x0D; set sub-commands
    // 02 tap dance, 04 combo, 06 key override, 08 alt repeat key.
    // vial.c 276-283: index at msg[3], the entry copied from msg[4];
    // vial.h 123-127: uint16_t input[4], output, little-endian on every
    // target vial-qmk builds for.
    let w = WriteRequest::set_entry(EntryKind::Combo, 4, &combo_bytes()).unwrap();
    let mut want = vec![0xfe, 0x0d, 0x04, 0x04];
    want.extend(combo_bytes());
    assert_eq!(w.payload(), bytes(&want));
    assert_eq!(
        w.entry(),
        Some((EntryKind::Combo, 4, combo_bytes().to_vec()))
    );
    assert_eq!(w.key(), None);

    // vial.h 93-99: tap dance on_tap, on_hold, on_double_tap,
    // on_tap_hold, custom_tapping_term.
    let td = [0x04, 0x00, 0x05, 0x00, 0x06, 0x00, 0x07, 0x00, 0xc8, 0x00];
    let w = WriteRequest::set_entry(EntryKind::TapDance, 31, &td).unwrap();
    let mut want = vec![0xfe, 0x0d, 0x02, 0x1f];
    want.extend(td);
    assert_eq!(w.payload(), bytes(&want));

    // vial.h 161-169: key override; layers is not a keycode.
    let ko = [0x04, 0x00, 0x05, 0x00, 0x00, 0x7c, 0x01, 0x02, 0x04, 0x07];
    let w = WriteRequest::set_entry(EntryKind::KeyOverride, 0, &ko).unwrap();
    assert_eq!(
        w.payload()[..14],
        [&[0xfe, 0x0d, 0x06, 0x00][..], &ko[..]].concat()[..]
    );

    // vial.h 204-210: alt repeat key, 6 bytes.
    let ar = [0x04, 0x00, 0x05, 0x00, 0x02, 0x08];
    let w = WriteRequest::set_entry(EntryKind::AltRepeatKey, 2, &ar).unwrap();
    assert_eq!(
        w.payload(),
        bytes(&[0xfe, 0x0d, 0x08, 0x02, 0x04, 0x00, 0x05, 0x00, 0x02, 0x08])
    );
    assert_eq!(
        WriteRequest::set_entry(EntryKind::AltRepeatKey, 0, &combo_bytes()),
        Err(WriteRefusal::EntryWidth {
            kind: EntryKind::AltRepeatKey,
            got: 10
        })
    );
}

#[test]
fn entries_refuse_the_firmware_group_in_every_keycode() {
    // vial.c 259-262, 280, 298, 316-317: Vial's firewall covers only some
    // fields and only QK_BOOT; vile refuses the group in every keycode word.
    for code in FIRMWARE_KEYCODES {
        let [lo, hi] = code.to_le_bytes();
        for word in 0..5 {
            let mut combo = [0; 10];
            combo[word * 2..word * 2 + 2].copy_from_slice(&[lo, hi]);
            assert_eq!(
                WriteRequest::set_entry(EntryKind::Combo, 0, &combo),
                Err(WriteRefusal::NeedsUnlock(code))
            );
        }
    }
    // The tap dance tapping term and the key override layer mask are not
    // keycodes.
    let mut td = [0; 10];
    td[8..10].copy_from_slice(&0x7c00u16.to_le_bytes());
    assert!(WriteRequest::set_entry(EntryKind::TapDance, 0, &td).is_ok());
    let mut ko = [0; 10];
    ko[4..6].copy_from_slice(&0x7c00u16.to_le_bytes());
    assert!(WriteRequest::set_entry(EntryKind::KeyOverride, 0, &ko).is_ok());
}

#[test]
fn set_setting_layouts() {
    // vial.h 48: vial_qmk_settings_set = 0x0B. vial.c 216-218: qsid
    // little-endian at msg[2], the value from msg[4];
    // qmk_settings.c 112-118: `sz` bytes copied into the field.
    // QSID 7 tapping_term, uint16_t (qmk_settings.c 52, .h 117): 200.
    let w = WriteRequest::set_setting(7, 200).unwrap();
    assert_eq!(w.payload(), bytes(&[0xfe, 0x0b, 0x07, 0x00, 0xc8, 0x00]));
    assert_eq!(w.setting(), Some((7, 200)));
    // QSID 20 tapping_toggle, uint8_t (qmk_settings.c 65, .h 124).
    let w = WriteRequest::set_setting(20, 5).unwrap();
    assert_eq!(w.payload(), bytes(&[0xfe, 0x0b, 0x14, 0x00, 0x05]));
    // QSID 22, a bit of tapping_v2 (qmk_settings.c 67, 121-129).
    let w = WriteRequest::set_setting(22, 1).unwrap();
    assert_eq!(w.payload(), bytes(&[0xfe, 0x0b, 0x16, 0x00, 0x01]));
    // QSID 21, the magic flags, 4 bytes (qmk_settings.c 66, 154-175).
    let w = WriteRequest::set_setting(21, 0x3ff).unwrap();
    assert_eq!(
        w.payload(),
        bytes(&[0xfe, 0x0b, 0x15, 0x00, 0xff, 0x03, 0x00, 0x00])
    );
}

#[test]
fn settings_are_typed() {
    let cases = [
        (1, SettingType::Byte),
        (2, SettingType::Word),
        (3, SettingType::Byte),
        (4, SettingType::Word),
        (5, SettingType::Byte),
        (6, SettingType::Word),
        (7, SettingType::Word),
        (9, SettingType::Word),
        (17, SettingType::Word),
        (18, SettingType::Word),
        (19, SettingType::Word),
        (20, SettingType::Byte),
        (21, SettingType::Magic),
        (22, SettingType::Flag),
        (23, SettingType::Flag),
        (24, SettingType::Flag),
        (25, SettingType::Word),
        (26, SettingType::Flag),
        (27, SettingType::Word),
    ];
    for (qsid, ty) in cases {
        assert_eq!(write::setting_type(qsid), Some(ty), "qsid {qsid}");
        // The type's width agrees with the read side's table.
        assert_eq!(
            protocol::setting_width(qsid),
            Some(ty.width()),
            "qsid {qsid}"
        );
        assert!(WriteRequest::set_setting(qsid, ty.max()).is_ok());
        assert_eq!(
            WriteRequest::set_setting(qsid, ty.max() + 1),
            Err(WriteRefusal::SettingRange {
                qsid,
                value: ty.max() + 1,
                max: ty.max()
            })
        );
    }
    for qsid in [0, 8, 28, 0xffff] {
        assert_eq!(
            WriteRequest::set_setting(qsid, 0),
            Err(WriteRefusal::UnknownSetting(qsid))
        );
    }
}

#[test]
fn vial_writes_reply_with_a_status() {
    // vial.c 218, 281: byte 0 becomes the status, the rest is untouched.
    let w = WriteRequest::set_entry(EntryKind::Combo, 4, &combo_bytes()).unwrap();
    let mut reply = w.payload();
    reply[0] = 0;
    assert_eq!(w.validate_reply(&reply), Ok(()));
    // An index at or above the count: -1.
    reply[0] = 0xff;
    assert_eq!(w.validate_reply(&reply), Err(WriteReplyError::Status(0xff)));
    // Skipped during an unlock (via.c 215-223) or compiled out: echoed.
    assert_eq!(
        w.validate_reply(&w.payload()),
        Err(WriteReplyError::Status(0xfe))
    );
    let mut reply = w.payload();
    reply[0] = 0;
    reply[12] = 0;
    assert_eq!(
        w.validate_reply(&reply),
        Err(WriteReplyError::NotEcho { index: 12 })
    );
    let w = WriteRequest::set_setting(7, 200).unwrap();
    let mut reply = w.payload();
    reply[0] = 0;
    assert_eq!(w.validate_reply(&reply), Ok(()));
}

#[test]
fn decode_admits_exactly_the_allowlisted_vial_writes() {
    let combo = WriteRequest::set_entry(EntryKind::Combo, 4, &combo_bytes()).unwrap();
    let setting = WriteRequest::set_setting(7, 200).unwrap();
    for w in [combo, setting] {
        assert_eq!(write::decode(&w.payload()), Some(w));
        assert!(!protocol::is_read_payload(&w.payload()));
    }
    // Bytes past the entry or the setting's width.
    for i in 14..32 {
        let mut p = combo.payload();
        p[i] = 1;
        assert!(!write::is_write_payload(&p), "combo byte {i}");
    }
    for i in 6..32 {
        let mut p = setting.payload();
        p[i] = 1;
        assert!(!write::is_write_payload(&p), "setting byte {i}");
    }
    // Alt repeat keys end at byte 10.
    let ar = WriteRequest::set_entry(EntryKind::AltRepeatKey, 0, &[4, 0, 5, 0, 0, 0]).unwrap();
    let mut p = ar.payload();
    p[10] = 1;
    assert!(!write::is_write_payload(&p));
    // Every other dynamic entry op: gets, the count and unknown ops.
    for op in (0..=u8::MAX).filter(|op| ![2, 4, 6, 8].contains(op)) {
        let mut p = combo.payload();
        p[2] = op;
        assert!(!write::is_write_payload(&p), "op 0x{op:02x}");
    }
    // Every other Vial command with these arguments: settings reset (0C),
    // encoder set (04, whose direction byte 0xc8 is refused), and the rest. Unlock (06), poll (07) and lock (08)
    // take no argument, so a payload with one is refused too.
    for cmd in (0..=u8::MAX).filter(|c| ![0x0b, 0x0d].contains(c)) {
        let mut p = setting.payload();
        p[1] = cmd;
        assert!(!write::is_write_payload(&p), "vial 0x{cmd:02x}");
    }
    // A firmware keycode in a combo: allowlisted for the firmware side,
    // refused by decode.
    let mut p = combo.payload();
    p[12..14].copy_from_slice(&0x7c00u16.to_le_bytes());
    assert!(write::is_write_payload(&p));
    assert_eq!(write::decode(&p), None);
    assert!(write::receive(&p).unwrap().needs_unlock());
    // An unknown or out-of-range setting.
    assert!(!write::is_write_payload(&bytes(&[
        0xfe, 0x0b, 0x08, 0x00, 0x01
    ])));
    assert!(!write::is_write_payload(&bytes(&[
        0xfe, 0x0b, 0x16, 0x00, 0x02
    ])));
    assert!(!write::is_write_payload(&bytes(&[
        0xfe, 0x0b, 0x15, 0x00, 0x00, 0x04, 0x00, 0x00
    ])));
}

#[test]
fn unlock_command_layouts() {
    // vial.h 43-45: vial_unlock_start 0x06, vial_unlock_poll 0x07,
    // vial_lock 0x08, under id_vial_prefix 0xFE; no argument.
    for (w, cmd, kind) in [
        (WriteRequest::unlock_start(), 0x06, UnlockCommand::Start),
        (WriteRequest::unlock_poll(), 0x07, UnlockCommand::Poll),
        (WriteRequest::lock(), 0x08, UnlockCommand::Lock),
    ] {
        assert_eq!(w.payload(), bytes(&[0xfe, cmd]));
        assert_eq!(write::decode(&w.payload()), Some(w));
        assert_eq!(w.unlock(), Some(kind));
        assert!(!w.needs_unlock());
        assert!(!protocol::is_read_payload(&w.payload()));
        // Any byte after the command.
        for i in 2..32 {
            let mut p = w.payload();
            p[i] = 1;
            assert!(!write::is_write_payload(&p), "0x{cmd:02x} byte {i}");
        }
    }
}

#[test]
fn unlock_start_and_lock_replies_are_echoes() {
    // vial.c 162-167, 196-201: the buffer is returned unchanged.
    for w in [WriteRequest::unlock_start(), WriteRequest::lock()] {
        assert_eq!(w.validate_reply(&w.payload()), Ok(()));
        let mut reply = w.payload();
        reply[0] = 0;
        assert_eq!(
            w.validate_reply(&reply),
            Err(WriteReplyError::NotEcho { index: 0 })
        );
    }
}

#[test]
fn poll_reply_layout() {
    // vial.c 192-194: msg[0] = vial_unlocked, msg[1] =
    // vial_unlock_in_progress, msg[2] = vial_unlock_counter.
    let poll = WriteRequest::unlock_poll();
    let reply = bytes(&[0x00, 0x01, 0x31]);
    assert_eq!(
        write::decode_poll(&reply),
        Ok(PollReply {
            unlocked: false,
            in_progress: true,
            counter: 49
        })
    );
    assert_eq!(poll.validate_reply(&reply), Ok(()));
    // Flags other than 0 or 1, and bytes past the counter.
    assert!(write::decode_poll(&bytes(&[0x02])).is_err());
    assert!(write::decode_poll(&bytes(&[0x00, 0xfe])).is_err());
    // An echo of the request (FE 07) is not a poll reply.
    assert!(poll.validate_reply(&poll.payload()).is_err());
    assert!(write::decode_poll(&bytes(&[0x01, 0x00, 0x00, 0x00, 0x01])).is_err());
}

#[test]
fn set_encoder_layout() {
    // vial.h 41: vial_set_encoder = 0x04. vial.c 141-143: layer, index,
    // clockwise, then the keycode big-endian. Direction 0 is
    // counter-clockwise (vial.c 133: the read's first word is clockwise 0).
    let w = WriteRequest::set_encoder(2, 3, 1, 0x0073).unwrap();
    assert_eq!(
        w.payload(),
        bytes(&[0xfe, 0x04, 0x02, 0x03, 0x01, 0x00, 0x73])
    );
    assert_eq!(w.encoder(), Some((2, 3, 1, 0x0073)));
    assert!(!w.needs_unlock());
    assert_eq!(write::decode(&w.payload()), Some(w));
    assert!(!protocol::is_read_payload(&w.payload()));
    // vial.c 141-143 leaves the buffer as it is: the reply is the request.
    assert_eq!(w.validate_reply(&w.payload()), Ok(()));
    let mut reply = w.payload();
    reply[6] = 0;
    assert_eq!(
        w.validate_reply(&reply),
        Err(WriteReplyError::NotEcho { index: 6 })
    );
    assert_eq!(
        WriteRequest::set_encoder(0, 0, 2, 0x0004),
        Err(WriteRefusal::EncoderDirection(2))
    );
    for code in FIRMWARE_KEYCODES {
        assert_eq!(
            WriteRequest::set_encoder(0, 0, 0, code),
            Err(WriteRefusal::NeedsUnlock(code))
        );
        // Allowlisted for the firmware side, refused by decode.
        let p = bytes(&[0xfe, 0x04, 0x00, 0x00, 0x00, 0x7c, (code & 0xff) as u8]);
        assert!(write::is_write_payload(&p));
        assert_eq!(write::decode(&p), None);
        assert!(write::receive(&p).unwrap().needs_unlock());
    }
    // A direction byte above 1, and any byte after the keycode.
    assert!(!write::is_write_payload(&bytes(&[
        0xfe, 0x04, 0x00, 0x00, 0x02, 0x00, 0x04
    ])));
    for i in 7..32 {
        let mut p = w.payload();
        p[i] = 1;
        assert!(!write::is_write_payload(&p), "byte {i}");
    }
}

#[test]
fn set_layout_options_layout() {
    // via.h 57, 83: id_set_keyboard_value = 0x03, id_layout_options = 0x02.
    // via.c 284-286: the value big-endian.
    let w = WriteRequest::set_layout_options(0x0102_0304);
    assert_eq!(w.payload(), bytes(&[0x03, 0x02, 0x01, 0x02, 0x03, 0x04]));
    assert_eq!(w.layout_options(), Some(0x0102_0304));
    assert_eq!(write::decode(&w.payload()), Some(w));
    assert!(!protocol::is_read_payload(&w.payload()));
    // via.c 466: the reply is the request; 0xFF in byte 0 is id_unhandled.
    assert_eq!(w.validate_reply(&w.payload()), Ok(()));
    let mut reply = w.payload();
    reply[0] = protocol::UNHANDLED;
    assert_eq!(w.validate_reply(&reply), Err(WriteReplyError::Unhandled));
    // Other keyboard values (backlight, RGB, the matrix state) and bytes
    // after the value.
    for value_id in (0..=u8::MAX).filter(|v| *v != 0x02) {
        let mut p = w.payload();
        p[1] = value_id;
        assert!(!write::is_write_payload(&p), "value 0x{value_id:02x}");
    }
    for i in 6..32 {
        let mut p = w.payload();
        p[i] = 1;
        assert!(!write::is_write_payload(&p), "byte {i}");
    }
}

#[test]
fn macro_chunk_layout_needs_an_unlock() {
    // via.h 72: id_dynamic_keymap_macro_set_buffer = 0x0F. via.c 406-409:
    // offset big-endian, size (at most 28), then the bytes. vial.c gates it
    // on vial_unlocked (via.c 402-404), so no WriteRequest carries it
    // without the Unlocked proof: decode refuses it.
    let p = bytes(&[0x0f, 0x06, 0x2e, 0x02, 0x41, 0x00]);
    assert!(write::is_write_payload(&p));
    assert_eq!(write::decode(&p), None);
    let r = write::receive(&p).unwrap();
    assert_eq!(r.macro_chunk(), Some((0x062e, vec![0x41, 0x00])));
    assert!(r.needs_unlock());
    assert_eq!(r.payload(), p);
    assert!(!protocol::is_read_payload(&p));
    // 28 bytes fill the packet.
    let mut full = [0x5a; 32];
    full[..4].copy_from_slice(&[0x0f, 0x00, 0x1c, 28]);
    assert_eq!(
        write::receive(&full).unwrap().macro_chunk(),
        Some((28, vec![0x5a; 28]))
    );
    // Size 0 or above 28, and a nonzero byte after the size's bytes.
    assert!(!write::is_write_payload(&bytes(&[0x0f, 0x00, 0x00, 0x00])));
    assert!(!write::is_write_payload(&bytes(&[0x0f, 0x00, 0x00, 29])));
    for i in 6..32 {
        let mut q = p;
        q[i] = 1;
        assert!(!write::is_write_payload(&q), "byte {i}");
    }
}
