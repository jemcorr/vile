//! Packet vectors for the one write command, derived from vial-qmk
//! `dd43959` (see docs/vial-protocol-6.md, "Write commands"), and the
//! separation of the write allowlist from the read allowlist.
use vile_device::protocol::{self, EXCLUDED_COMMANDS, READ_COMMANDS};
use vile_device::write::{
    self, QK_BASIC_MAX, WRITE_COMMANDS, WriteRefusal, WriteReplyError, WriteRequest,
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
    let w = WriteRequest::set_basic_key(5, 0, 1, 0x0073).unwrap();
    assert_eq!(w.payload(), bytes(&[0x05, 0x05, 0x00, 0x01, 0x00, 0x73]));
    assert_eq!(w.key(), (5, 0, 1, 0x0073));
    let w = WriteRequest::set_basic_key(9, 7, 6, 0x00ff).unwrap();
    assert_eq!(w.payload(), bytes(&[0x05, 0x09, 0x07, 0x06, 0x00, 0xff]));
}

#[test]
fn the_reply_is_the_request() {
    // via.c 466: raw_hid_send(data, length) with the untouched buffer.
    let w = WriteRequest::set_basic_key(5, 0, 1, 0x0073).unwrap();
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
fn only_basic_keycodes_are_built() {
    // keycodes.h 37-38: QK_BASIC 0x0000-0x00FF. QK_BOOT is 0x7C00, and
    // set_keycode has no firewall for it.
    assert!(WriteRequest::set_basic_key(0, 0, 0, 0x0000).is_ok());
    assert!(WriteRequest::set_basic_key(0, 0, 0, 0x0001).is_ok());
    assert!(WriteRequest::set_basic_key(0, 0, 0, QK_BASIC_MAX).is_ok());
    for code in [0x0100, 0x7c00, 0xffff, 0x5220] {
        assert_eq!(
            WriteRequest::set_basic_key(0, 0, 0, code),
            Err(WriteRefusal::NotBasic(code))
        );
    }
}

#[test]
fn decode_admits_exactly_the_allowlisted_payloads() {
    let w = WriteRequest::set_basic_key(5, 0, 1, 0x0073).unwrap();
    assert_eq!(write::decode(&w.payload()), Some(w));
    // A keycode outside QK_BASIC.
    assert!(!write::is_write_payload(&bytes(&[
        0x05, 0x05, 0x00, 0x01, 0x7c, 0x00
    ])));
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
        assert!(EXCLUDED_COMMANDS.contains(w));
    }
    let w = WriteRequest::set_basic_key(5, 0, 1, 0x0073).unwrap();
    assert!(!protocol::is_read_payload(&w.payload()));
}
