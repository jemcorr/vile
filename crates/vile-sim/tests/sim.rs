//! The simulator mirrors the firmware dispatch and refuses every command
//! outside the read set.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};
use vile_core::Document;
use vile_device::protocol::{self, EXCLUDED_COMMANDS, ReadRequest, ReplyError};
use vile_device::write::{self, WriteRequest, WriteTransport};
use vile_device::{ReadTransport, TransportError};
use vile_sim::{Change, Fault, Profile, SimKeyboard, SimTransport, shared};

fn fixture(name: &str) -> Document {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    Document::from_vil_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .0
}

fn owner() -> SimKeyboard {
    SimKeyboard::from_document(Profile::named("corne-owner"), &fixture("corne.vil")).unwrap()
}

fn ask(kb: &mut SimKeyboard, request: ReadRequest) -> [u8; 32] {
    kb.exchange(request.payload()).unwrap()
}

#[test]
fn every_profile_loads_and_cites_its_sources() {
    for name in Profile::names() {
        let profile = Profile::named(name);
        assert_eq!(profile.capacity.name, name);
        assert!(!profile.capacity.sources.is_empty());
        let mut kb = SimKeyboard::blank(profile);
        let id = protocol::decode_identity(&ask(&mut kb, ReadRequest::Identify));
        assert_eq!(id.vial_protocol, 6);
    }
}

#[test]
fn both_corne_fixtures_seed_the_owner_profile() {
    for name in ["corne.vil", "corne_v32.vil"] {
        SimKeyboard::from_document(Profile::named("corne-owner"), &fixture(name)).unwrap();
    }
    // A document of another shape is refused.
    assert!(
        SimKeyboard::from_document(Profile::named("crkbd-vial"), &fixture("corne.vil")).is_err()
    );
}

#[test]
fn every_excluded_command_fails_immediately() {
    let mut payloads = Vec::new();
    for &(a, b, c) in EXCLUDED_COMMANDS {
        let mut payload = [0; 32];
        payload[0] = a;
        payload[1] = b.unwrap_or(0);
        payload[2] = c.unwrap_or(0);
        payloads.push(payload);
    }
    // Matrix state, uptime, an unknown top-level ID, an unknown Vial command
    // and an unknown dynamic-entry op are refused as well.
    for prefix in [
        [0x02, 0x03, 0],
        [0x02, 0x01, 0],
        [0x14, 0, 0],
        [0xfe, 0x0e, 0],
        [0xfe, 0x0d, 0x09],
    ] {
        let mut payload = [0; 32];
        payload[..3].copy_from_slice(&prefix);
        payloads.push(payload);
    }
    for mut payload in payloads {
        // An excluded ID that happens to be an allowlisted write (set-keycode
        // of KC_NO at 0/0/0, an all-zero entry 0, unlock, poll or lock)
        // gets a stray last byte, which must fail too.
        if write::is_write_payload(&payload) {
            payload[31] = 1;
        }
        let mut kb = owner();
        let before = kb.state().clone();
        let result = catch_unwind(AssertUnwindSafe(|| kb.exchange(payload)));
        assert!(result.is_err(), "{payload:02x?} was accepted");
        assert_eq!(*kb.state(), before);
    }
}

#[test]
fn keymap_and_macro_buffers_follow_the_firmware() {
    let mut kb = owner();
    // corne.vil layer 0 row 0 col 1 is KC_B (0x0005).
    let request = ReadRequest::KeymapBuffer { offset: 2, size: 2 };
    let reply = ask(&mut kb, request);
    request.validate_reply(&reply).unwrap();
    assert_eq!(protocol::buffer_data(request, &reply), [0x00, 0x05]);
    // Past the end reads as zero.
    let request = ReadRequest::KeymapBuffer {
        offset: 10 * 8 * 7 * 2 - 1,
        size: 3,
    };
    let reply = ask(&mut kb, request);
    assert_eq!(protocol::buffer_data(request, &reply)[1..], [0, 0]);
    // Macro 0 is tap KC_QUOTE, KC_SPACE.
    let request = ReadRequest::MacroBuffer { offset: 0, size: 7 };
    let reply = ask(&mut kb, request);
    assert_eq!(
        protocol::buffer_data(request, &reply),
        [1, 1, 0x34, 1, 1, 0x2c, 0]
    );
}

#[test]
fn settings_query_pages_by_sixteen() {
    let mut kb = owner();
    let first =
        protocol::decode_settings_query(&ask(&mut kb, ReadRequest::SettingsQuery { after: 0 }));
    assert_eq!(first.len(), 16);
    let last = *first.last().unwrap();
    let second =
        protocol::decode_settings_query(&ask(&mut kb, ReadRequest::SettingsQuery { after: last }));
    assert_eq!(first.len() + second.len(), 26);
    let tapping_term = ask(&mut kb, ReadRequest::SettingValue { qsid: 7 });
    let raw = protocol::decode_setting(&tapping_term).unwrap();
    assert_eq!(protocol::setting_value(7, &raw), Some(150));
    let missing = ask(&mut kb, ReadRequest::SettingValue { qsid: 8 });
    assert_eq!(
        protocol::decode_setting(&missing),
        Err(ReplyError::Status(0xff))
    );
}

#[test]
fn disabled_features_answer_as_compiled_out_firmware() {
    let mut kb = SimKeyboard::blank(Profile::named("crkbd-vial-reduced"));
    let counts = protocol::decode_entry_counts(&ask(&mut kb, ReadRequest::DynamicEntryCounts));
    assert_eq!(
        (
            counts.tap_dance,
            counts.combo,
            counts.key_override,
            counts.alt_repeat_key
        ),
        (0, 0, 0, 0)
    );
    assert_eq!(
        ask(&mut kb, ReadRequest::SettingsQuery { after: 0 }),
        [0xff; 32]
    );
    for request in [
        ReadRequest::TapDance(0),
        ReadRequest::Combo(0),
        ReadRequest::KeyOverride(0),
        ReadRequest::AltRepeatKey(0),
        ReadRequest::SettingValue { qsid: 7 },
        ReadRequest::Encoder { layer: 0, index: 0 },
    ] {
        assert_eq!(ask(&mut kb, request), request.payload(), "{request:?}");
    }
    let encoder = ReadRequest::Encoder { layer: 0, index: 0 };
    assert_eq!(
        encoder.validate_reply(&ask(&mut kb, encoder)),
        Err(ReplyError::Echoed)
    );
}

#[test]
fn unlock_in_progress_echoes_configuration_reads() {
    let mut kb = owner();
    kb.state_mut().unlock_in_progress = true;
    assert_eq!(
        ask(&mut kb, ReadRequest::LayerCount),
        ReadRequest::LayerCount.payload()
    );
    let status = protocol::decode_unlock_status(&ask(&mut kb, ReadRequest::UnlockStatus)).unwrap();
    assert!(status.in_progress);
}

#[test]
fn faults_surface_as_transport_errors_or_altered_replies() {
    let mut t = SimTransport::new(shared(
        owner()
            .with_fault(Fault::DropReply { at: 1 })
            .with_fault(Fault::ShortRead { at: 2, len: 7 })
            .with_fault(Fault::WrongCommandEcho { at: 3 })
            .with_fault(Fault::Garble { at: 4, seed: 9 })
            .with_fault(Fault::EchoWithoutEffect { at: 5 })
            .with_fault(Fault::RepeatPrevious { at: 6 })
            .with_fault(Fault::DisconnectAt { at: 7 }),
    ));
    assert_eq!(
        t.exchange(ReadRequest::LayerCount),
        Err(TransportError::Timeout)
    );
    assert_eq!(
        t.exchange(ReadRequest::LayerCount),
        Err(TransportError::ShortRead(7))
    );
    let wrong = t.exchange(ReadRequest::LayerCount).unwrap();
    assert!(matches!(
        ReadRequest::LayerCount.validate_reply(&wrong),
        Err(ReplyError::WrongEcho { .. })
    ));
    let mut clean = [0; 32];
    clean[0] = 0x11;
    clean[1] = 10;
    assert_ne!(t.exchange(ReadRequest::LayerCount).unwrap(), clean);
    let echoed = t.exchange(ReadRequest::DynamicEntryCounts).unwrap();
    assert_eq!(
        ReadRequest::DynamicEntryCounts.validate_reply(&echoed),
        Err(ReplyError::Echoed)
    );
    let repeated = t.exchange(ReadRequest::MacroCount).unwrap();
    assert_eq!(repeated, echoed);
    for _ in 0..2 {
        assert_eq!(
            t.exchange(ReadRequest::LayerCount),
            Err(TransportError::Disconnected)
        );
    }
}

#[test]
fn concurrent_writer_changes_state_between_requests() {
    let change = Change::Keycode {
        layer: 0,
        row: 0,
        col: 1,
        code: 0x0006,
    };
    let mut kb = owner().with_fault(Fault::ConcurrentWrite { at: 2, change });
    let request = ReadRequest::KeymapBuffer { offset: 2, size: 2 };
    assert_eq!(
        protocol::buffer_data(request, &ask(&mut kb, request)),
        [0, 5]
    );
    assert_eq!(
        protocol::buffer_data(request, &ask(&mut kb, request)),
        [0, 6]
    );
}

#[test]
fn stall_waits_then_times_out() {
    let mut kb = owner().with_fault(Fault::Stall {
        from: 1,
        delay: Duration::from_millis(20),
    });
    let start = Instant::now();
    assert_eq!(
        kb.exchange(ReadRequest::LayerCount.payload()),
        Err(TransportError::Timeout)
    );
    assert!(start.elapsed() >= Duration::from_millis(20));
}

#[test]
fn release_crates_do_not_depend_on_the_simulator() {
    // The app and the CLI may name vile-sim only as an optional or development
    // dependency, never as a normal one.
    for manifest in ["../../app/src-tauri/Cargo.toml", "../vile-cli/Cargo.toml"] {
        let path = format!("{}/{manifest}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(path).unwrap();
        let mut section = String::new();
        for line in text.lines() {
            if line.starts_with('[') {
                section = line.to_string();
            }
            if line.starts_with("vile-sim") {
                assert!(
                    section == "[dev-dependencies]" || line.contains("optional = true"),
                    "{manifest} depends on vile-sim in {section}"
                );
            }
        }
    }
}

#[test]
fn factory_state_holds_the_firmware_defaults() {
    let kb = SimKeyboard::factory(Profile::named("corne-owner"));
    let state = kb.state();
    assert!(
        state
            .tap_dance
            .iter()
            .all(|td| td[8..] == 180u16.to_le_bytes())
    );
    assert!(
        state
            .key_override
            .iter()
            .all(|ko| ko[4..6] == [0xff, 0xff] && ko[9] == 0x07)
    );
    assert_eq!(state.settings[&7], 180u16.to_le_bytes());
    assert_eq!(state.settings[&6], 5000u16.to_le_bytes());
    assert!(state.keymap.iter().all(|b| *b == 0));
    let reduced = SimKeyboard::factory(Profile::named("crkbd-vial-reduced"));
    let blank = SimKeyboard::blank(Profile::named("crkbd-vial-reduced"));
    assert_eq!(reduced.state(), blank.state());
}

fn key(kb: &mut SimKeyboard, layer: u8, row: u8, col: u8) -> u16 {
    let p = kb.profile();
    let offset = ((usize::from(layer) * p.rows + usize::from(row)) * p.cols + usize::from(col)) * 2;
    let reply = ask(
        kb,
        ReadRequest::KeymapBuffer {
            offset: offset as u16,
            size: 2,
        },
    );
    u16::from_be_bytes([reply[4], reply[5]])
}

fn f24() -> WriteRequest {
    // Layer 5 r0c1 holds KC_TRNS in corne.vil.
    WriteRequest::set_key(5, 0, 1, 0x0073).unwrap()
}

#[test]
fn a_write_stores_the_keycode_and_echoes_the_request() {
    let keyboard = shared(owner());
    let mut t = SimTransport::new(keyboard.clone());
    let mut kb = keyboard.lock().unwrap();
    assert_eq!(key(&mut kb, 5, 0, 1), 0x0001);
    drop(kb);
    let reply = t.write(f24()).unwrap();
    assert_eq!(reply, f24().payload());
    assert_eq!(f24().validate_reply(&reply), Ok(()));
    assert_eq!(t.writes(), &[f24()]);
    let mut kb = keyboard.lock().unwrap();
    assert_eq!(key(&mut kb, 5, 0, 1), 0x0073);
    // Only that key changed.
    let mut expected = owner();
    expected.set_keycode(5, 0, 1, 0x0073);
    assert_eq!(kb.state(), expected.state());
}

#[test]
fn an_out_of_range_write_is_echoed_and_stores_nothing() {
    // nvm_dynamic_keymap.c 138: the update returns for a layer, row or column
    // outside the build.
    for (layer, row, col) in [(10, 0, 0), (0, 8, 0), (0, 0, 7)] {
        let mut kb = owner();
        let before = kb.state().clone();
        let w = WriteRequest::set_key(layer, row, col, 0x0073).unwrap();
        assert_eq!(kb.exchange(w.payload()).unwrap(), w.payload());
        assert_eq!(*kb.state(), before);
    }
}

#[test]
fn unlock_in_progress_skips_a_write_and_echoes_it() {
    let mut kb = owner();
    kb.state_mut().unlock_in_progress = true;
    let before = kb.state().clone();
    assert_eq!(kb.exchange(f24().payload()).unwrap(), f24().payload());
    assert_eq!(*kb.state(), before);
}

#[test]
fn faults_apply_to_writes() {
    // Echo without write: the request comes back, nothing is stored.
    let mut kb = owner().with_fault(Fault::EchoWithoutEffect { at: 1 });
    assert_eq!(kb.exchange(f24().payload()).unwrap(), f24().payload());
    assert_eq!(key(&mut kb, 5, 0, 1), 0x0001);
    // Lost acknowledgement: stored, but the reply never arrives.
    let mut kb = owner().with_fault(Fault::DropReply { at: 1 });
    assert_eq!(kb.exchange(f24().payload()), Err(TransportError::Timeout));
    assert_eq!(key(&mut kb, 5, 0, 1), 0x0073);
    // Disconnect before the write: nothing stored.
    let mut kb = owner().with_fault(Fault::DisconnectAt { at: 1 });
    assert_eq!(
        kb.exchange(f24().payload()),
        Err(TransportError::Disconnected)
    );
    kb.clear_faults();
    assert_eq!(key(&mut kb, 5, 0, 1), 0x0001);
    // Another writer on the same key just before the write: ours lands last.
    let mut kb = owner().with_fault(Fault::ConcurrentWrite {
        at: 1,
        change: Change::Keycode {
            layer: 5,
            row: 0,
            col: 1,
            code: 0x0004,
        },
    });
    kb.exchange(f24().payload()).unwrap();
    assert_eq!(key(&mut kb, 5, 0, 1), 0x0073);
}

#[test]
fn a_locked_keyboard_stores_qk_boot_from_set_keycode_and_filters_entries() {
    // via.c 302-305: set_keycode has no firewall, so a locked keyboard
    // stores QK_BOOT; vile's constructors are the guard.
    let mut payload = f24().payload();
    payload[4..6].copy_from_slice(&0x7c00u16.to_be_bytes());
    let mut kb = owner();
    assert_eq!(kb.exchange(payload).unwrap(), payload);
    assert_eq!(key(&mut kb, 5, 0, 1), 0x7c00);
    // vial.c 80-84, 276-281: a combo's output passes the firewall (QK_BOOT
    // becomes 0 while locked), its inputs do not.
    let mut combo = [0u8; 32];
    combo[..4].copy_from_slice(&[0xfe, 0x0d, 0x04, 0x01]);
    combo[4..6].copy_from_slice(&0x7c00u16.to_le_bytes());
    combo[12..14].copy_from_slice(&0x7c00u16.to_le_bytes());
    let mut kb = owner();
    assert_eq!(kb.exchange(combo).unwrap()[0], 0);
    assert_eq!(&kb.state().combo[1][..2], &0x7c00u16.to_le_bytes());
    assert_eq!(&kb.state().combo[1][8..10], &[0, 0]);
    // Unlocked, the output is stored.
    kb.state_mut().unlocked = true;
    kb.exchange(combo).unwrap();
    assert_eq!(&kb.state().combo[1][8..10], &0x7c00u16.to_le_bytes());
}
