//! vial-qmk's protocol code on the host, read by Vile's own reader and
//! compared with `SimKeyboard` on the same seeded layout.
//!
//! Every test skips with the build script's reason when the harness is not
//! built (sources not fetched, or no python3). Set VILE_FW_REQUIRED=1 to make
//! a missing harness fail instead.
#![cfg_attr(vile_fw_unavailable, allow(dead_code, unused_imports))]
use vile_core::Document;
use vile_device::protocol::ReadRequest as R;
use vile_device::{Connection, Domain, ReadLimits, ReadTransport, Snapshot, read_snapshot};
use vile_sim::{Profile, SimKeyboard, SimTransport, shared};

/// True, after printing the reason, when the harness is not built.
fn harness_missing() -> bool {
    match vile_fw::unavailable() {
        None => false,
        Some(reason) => {
            assert!(
                std::env::var_os("VILE_FW_REQUIRED").is_none(),
                "VILE_FW_REQUIRED is set but the harness is unavailable: {reason}"
            );
            eprintln!("skipped: vile-fw harness unavailable: {reason}");
            true
        }
    }
}

#[test]
fn the_harness_is_built_or_says_why_not() {
    match vile_fw::unavailable() {
        None => assert!(vile_fw::source_commit().is_some()),
        Some(reason) => {
            assert!(!reason.is_empty());
            harness_missing();
        }
    }
}

fn fixture(name: &str) -> Document {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    Document::from_vil_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .0
}

fn owner_sim() -> SimKeyboard {
    SimKeyboard::from_document(Profile::named(vile_fw::PROFILE), &fixture("corne.vil")).unwrap()
}

fn sim_snapshot(sim: SimKeyboard) -> Snapshot {
    let mut t = SimTransport::new(shared(sim));
    read_snapshot(&mut t, Connection::default(), ReadLimits::default()).unwrap()
}

/// Divergence: `vial_get_unlock_status` puts the unlock combo's matrix
/// positions (row, col pairs, 0xFF-terminated) in bytes 2.. (vial.c,
/// vial_get_unlock_status); `SimKeyboard` leaves them 0xFF. The harness
/// combo is the stock crkbd one, (0,0) and (0,1).
fn is_unlock_keys_divergence(request: R, fw: &[u8; 32], sim: &[u8; 32]) -> bool {
    request == R::UnlockStatus
        && fw[..2] == sim[..2]
        && fw[2..6] == [0, 0, 0, 1]
        && sim[2..6] == [0xff; 4]
        && fw[6..] == sim[6..]
}

#[cfg(not(vile_fw_unavailable))]
mod built {
    use super::*;
    use vile_fw::{Firmware, FirmwareTransport};

    fn seeded(sim: &SimKeyboard) -> FirmwareTransport {
        FirmwareTransport::new(Firmware::seeded(sim.profile(), sim.state()).unwrap())
    }

    /// The compressed definition the firmware embeds.
    fn definition(fw: &mut FirmwareTransport) -> Vec<u8> {
        let size = fw.exchange(R::DefinitionSize).unwrap();
        let size = u32::from_le_bytes(size[..4].try_into().unwrap()) as usize;
        let mut def = Vec::new();
        for page in 0..size.div_ceil(32) {
            def.extend(fw.exchange(R::DefinitionChunk(page as u32)).unwrap());
        }
        def.truncate(size);
        def
    }

    #[test]
    fn identity_and_capacities_match_the_owner_board() {
        if harness_missing() {
            return;
        }
        let mut t = seeded(&owner_sim());
        let id = t.exchange(R::Identify).unwrap();
        assert_eq!(&id[..4], &6u32.to_le_bytes(), "Vial protocol 6");
        assert_eq!(&id[4..12], &5010774632021243529u64.to_le_bytes());
        assert_eq!(id[12], 1, "VialRGB flag");
        // 1583 is what the real Corne reports: the EEPROM layout of the
        // harness build matches the owner's firmware.
        let cap = t.exchange(R::MacroCapacity).unwrap();
        assert_eq!(u16::from_be_bytes([cap[1], cap[2]]), 1583);
        let counts = t.exchange(R::DynamicEntryCounts).unwrap();
        assert_eq!(&counts[..4], &[32, 32, 32, 32]);
        assert_eq!(counts[31], 3, "feature byte: Caps Word and Layer Lock");
    }

    #[test]
    fn a_full_snapshot_of_the_firmware_matches_the_simulator() {
        if harness_missing() {
            return;
        }
        let sim = owner_sim();
        let mut fw = seeded(&sim);
        let a = read_snapshot(&mut fw, Connection::default(), ReadLimits::default()).unwrap();
        let b = sim_snapshot(sim);
        assert!(a.consistent && a.is_baseline());
        assert_eq!(a.domains, b.domains);
        assert_eq!(a.decoded.document, b.decoded.document);
        assert_eq!(a.capabilities.definition_compressed_bytes, 528);
        assert_eq!(b.capabilities.definition_compressed_bytes, 596);
        let mut fw_caps = a.capabilities.clone();
        fw_caps.definition_compressed_bytes = b.capabilities.definition_compressed_bytes;
        assert_eq!(fw_caps, b.capabilities);
        assert_eq!(a.definition_digest, b.definition_digest);
        assert_eq!(a.export().unwrap(), b.export().unwrap());
        // Divergence: the firmware embeds vial_generate_definition.py output
        // (minified JSON, 528 bytes, 17 pages); SimKeyboard compresses the
        // unminified file (19 pages). The real Corne answered 614 requests.
        assert_eq!(a.request_count, 614);
        assert_eq!(b.request_count, 616);
    }

    #[test]
    fn every_snapshot_reply_matches_the_simulator_but_the_unlock_keys() {
        if harness_missing() {
            return;
        }
        let mut sim = owner_sim();
        let mut fw = seeded(&sim);
        sim.set_compressed_definition(definition(&mut fw));
        let skip = fw.firmware.log().len();
        let requests_before = fw.requests().len();
        read_snapshot(&mut fw, Connection::default(), ReadLimits::default()).unwrap();
        let requests = &fw.requests()[requests_before..];
        let log = &fw.firmware.log()[skip..];
        assert_eq!(requests.len(), log.len());
        let mut unlock_keys = 0;
        for (request, &(payload, reply)) in requests.iter().zip(log) {
            assert_eq!(request.payload(), payload);
            let expected = sim.handle(payload);
            if is_unlock_keys_divergence(*request, &reply, &expected) {
                unlock_keys += 1;
                continue;
            }
            assert_eq!(reply, expected, "{request:?}");
        }
        assert_eq!(unlock_keys, 2, "probe and second-pass unlock status");
    }

    #[test]
    fn edge_requests_match_the_simulator() {
        if harness_missing() {
            return;
        }
        let mut sim = owner_sim();
        let mut fw = seeded(&sim);
        sim.set_compressed_definition(definition(&mut fw));
        let mut requests = vec![
            R::Identify,
            R::DefinitionSize,
            R::DefinitionChunk(16),
            R::DefinitionChunk(17),
            R::DefinitionChunk(1000),
            R::MacroCapacity,
            R::ViaProtocolVersion,
            R::LayoutOptions,
            R::LayerCount,
            R::MacroCount,
            R::UnlockStatus,
            R::DynamicEntryCounts,
            R::KeymapBuffer {
                offset: 1110,
                size: 28,
            },
            R::KeymapBuffer {
                offset: 1120,
                size: 28,
            },
            R::KeymapBuffer {
                offset: 65535,
                size: 28,
            },
            R::KeymapBuffer { offset: 0, size: 0 },
            R::MacroBuffer {
                offset: 1573,
                size: 28,
            },
            R::MacroBuffer {
                offset: 1583,
                size: 28,
            },
            R::MacroBuffer {
                offset: 65535,
                size: 28,
            },
            R::MacroBuffer { offset: 0, size: 0 },
            R::Encoder { layer: 9, index: 3 },
            R::Encoder {
                layer: 10,
                index: 0,
            },
            R::Encoder { layer: 0, index: 4 },
            R::Encoder {
                layer: 255,
                index: 255,
            },
            R::TapDance(31),
            R::TapDance(32),
            R::TapDance(255),
            R::Combo(32),
            R::KeyOverride(32),
            R::AltRepeatKey(32),
        ];
        for after in [0, 1, 7, 8, 13, 14, 26, 27, 28, 0xfffe, 0xffff] {
            requests.push(R::SettingsQuery { after });
        }
        for qsid in [0, 1, 2, 7, 8, 9, 17, 18, 21, 26, 27, 28, 0xffff] {
            requests.push(R::SettingValue { qsid });
        }
        for request in requests {
            let reply = fw.exchange(request).unwrap();
            let expected = sim.handle(request.payload());
            if !is_unlock_keys_divergence(request, &reply, &expected) {
                assert_eq!(reply, expected, "{request:?}");
            }
        }
    }

    #[test]
    fn unlock_in_progress_filtering_matches_the_simulator() {
        if harness_missing() {
            return;
        }
        let mut sim = owner_sim();
        let mut fw = seeded(&sim);
        sim.set_compressed_definition(definition(&mut fw));
        fw.firmware.set_unlock_in_progress(true);
        sim.state_mut().unlock_in_progress = true;
        for request in [
            R::Identify,
            R::DefinitionSize,
            R::DefinitionChunk(0),
            R::UnlockStatus,
            R::ViaProtocolVersion,
            R::LayerCount,
            R::LayoutOptions,
            R::MacroCapacity,
            R::KeymapBuffer {
                offset: 0,
                size: 28,
            },
            R::MacroBuffer {
                offset: 0,
                size: 28,
            },
            R::Encoder { layer: 0, index: 0 },
            R::SettingsQuery { after: 0 },
            R::SettingValue { qsid: 2 },
            R::DynamicEntryCounts,
            R::Combo(0),
        ] {
            let reply = fw.exchange(request).unwrap();
            let expected = sim.handle(request.payload());
            if !is_unlock_keys_divergence(request, &reply, &expected) {
                assert_eq!(reply, expected, "{request:?}");
            }
        }
        let refused = read_snapshot(&mut fw, Connection::default(), ReadLimits::default());
        assert!(refused.is_err());
    }

    #[test]
    fn reads_leave_the_store_and_the_host_untouched() {
        if harness_missing() {
            return;
        }
        let mut fw = seeded(&owner_sim());
        let before = fw.firmware.eeprom();
        read_snapshot(&mut fw, Connection::default(), ReadLimits::default()).unwrap();
        assert_eq!(fw.firmware.eeprom(), before);
        assert_eq!(fw.firmware.side_effects(), (0, 0));
        assert_eq!(fw.firmware.lock_state(), (false, false));
    }

    /// Divergence: on an erased store the firmware writes its own defaults
    /// (dynamic_keymap_reset, qmk_settings_reset); `SimKeyboard::blank` is
    /// all zero. Both read cleanly; only the values differ.
    #[test]
    fn factory_defaults_differ_from_the_blank_simulator() {
        if harness_missing() {
            return;
        }
        for fill in [0x00, 0xff] {
            let mut fw = FirmwareTransport::new(Firmware::erased(fill));
            let a = read_snapshot(&mut fw, Connection::default(), ReadLimits::default()).unwrap();
            let b = sim_snapshot(SimKeyboard::blank(Profile::named(vile_fw::PROFILE)));
            let doc = &a.decoded.document;
            for td in doc.tap_dance.iter().flatten() {
                assert_eq!(td.tapping_term, 180, "TAPPING_TERM");
            }
            for ko in doc.key_override.iter().flatten() {
                assert_eq!((ko.layers, ko.options), (0xffff, 0x07));
            }
            let differing: Vec<Domain> = Domain::ALL
                .into_iter()
                .filter(|d| a.domains.get(d) != b.domains.get(d))
                .collect();
            // Keymap and encoders differ only because the harness keymap.c
            // has one KC_NO layer, so layers 1-9 reset to KC_TRNS.
            assert_eq!(
                differing,
                [
                    Domain::Keymap,
                    Domain::Encoders,
                    Domain::TapDance,
                    Domain::KeyOverride,
                    Domain::Settings
                ]
            );
        }
    }
}
