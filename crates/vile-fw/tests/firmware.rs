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

const OWNER: &str = "corne-owner";
const REDUCED: &str = "crkbd-vial-reduced";

fn owner_sim() -> SimKeyboard {
    SimKeyboard::from_document(Profile::named(OWNER), &fixture("corne.vil")).unwrap()
}

/// The reduced profile with a keymap, layout options and macros that differ
/// from both blank and factory state.
fn reduced_sim() -> SimKeyboard {
    let mut sim = SimKeyboard::blank(Profile::named(REDUCED));
    let state = sim.state_mut();
    for (i, pair) in state.keymap.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        // KC_A to KC_Z, repeated, as big-endian keycodes.
        *pair = (0x0004 + (i % 26) as u16).to_be_bytes();
    }
    state.layout_options = 0;
    let text = b"hello\0world\0";
    state.macros[..text.len()].copy_from_slice(text);
    sim
}

fn sim_snapshot(sim: SimKeyboard) -> Snapshot {
    let mut t = SimTransport::new(shared(sim));
    read_snapshot(&mut t, Connection::default(), ReadLimits::default()).unwrap()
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

    /// Every fixture encoder holds one keycode in both directions, so a
    /// swapped direction hides. Distinct values per direction must read
    /// back in the same order from the firmware and the simulator.
    #[test]
    fn encoder_directions_read_back_in_vial_order() {
        if harness_missing() {
            return;
        }
        let mut sim = owner_sim();
        for (i, pair) in sim.state_mut().encoders.iter_mut().enumerate() {
            *pair = [0x0004 + i as u16, 0x0100 + i as u16];
        }
        let mut fw = seeded(&sim);
        let reply = fw.exchange(R::Encoder { layer: 0, index: 1 }).unwrap();
        // Bytes 0-1: counter-clockwise, direction 0 in a .vil.
        assert_eq!(&reply[..4], &[0x00, 0x05, 0x01, 0x01]);
        let a = read_snapshot(&mut fw, Connection::default(), ReadLimits::default()).unwrap();
        let b = sim_snapshot(sim);
        assert_eq!(a.domains, b.domains);
        assert_eq!(
            a.decoded.document.encoder_layout,
            b.decoded.document.encoder_layout
        );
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
        assert_eq!(a.capabilities, b.capabilities);
        assert_eq!(a.capabilities.definition_compressed_bytes, 528);
        assert_eq!(a.definition_digest, b.definition_digest);
        assert_eq!(a.export().unwrap(), b.export().unwrap());
        // The real Corne answered 614 requests too.
        assert_eq!(a.request_count, 614);
        assert_eq!(b.request_count, 614);
    }

    #[test]
    fn every_snapshot_reply_matches_the_simulator() {
        if harness_missing() {
            return;
        }
        let mut sim = owner_sim();
        let mut fw = seeded(&sim);
        assert_eq!(definition(&mut fw), sim.profile().compressed);
        let skip = fw.firmware.log().len();
        let requests_before = fw.requests().len();
        read_snapshot(&mut fw, Connection::default(), ReadLimits::default()).unwrap();
        let requests = &fw.requests()[requests_before..];
        let log = &fw.firmware.log()[skip..];
        assert_eq!(requests.len(), log.len());
        for (request, &(payload, reply)) in requests.iter().zip(log) {
            assert_eq!(request.payload(), payload);
            let expected = sim.handle(payload);
            assert_eq!(reply, expected, "{request:?}");
        }
    }

    #[test]
    fn edge_requests_match_the_simulator() {
        if harness_missing() {
            return;
        }
        let mut sim = owner_sim();
        let mut fw = seeded(&sim);
        assert_eq!(definition(&mut fw), sim.profile().compressed);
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
            assert_eq!(reply, expected, "{request:?}");
        }
    }

    #[test]
    fn unlock_in_progress_filtering_matches_the_simulator() {
        if harness_missing() {
            return;
        }
        let mut sim = owner_sim();
        let mut fw = seeded(&sim);
        assert_eq!(definition(&mut fw), sim.profile().compressed);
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
            assert_eq!(reply, expected, "{request:?}");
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

    /// On an erased store the firmware writes its own defaults; they equal
    /// `SimKeyboard::factory`.
    #[test]
    fn factory_defaults_match_the_simulator() {
        if harness_missing() {
            return;
        }
        for fill in [0x00, 0xff] {
            let mut fw = FirmwareTransport::new(Firmware::erased(OWNER, fill));
            let a = read_snapshot(&mut fw, Connection::default(), ReadLimits::default()).unwrap();
            let b = sim_snapshot(SimKeyboard::factory(Profile::named(OWNER)));
            assert_eq!(a.domains, b.domains);
            assert_eq!(a.decoded.document, b.decoded.document);
            let blank = sim_snapshot(SimKeyboard::blank(Profile::named(OWNER)));
            let differing: Vec<Domain> = Domain::ALL
                .into_iter()
                .filter(|d| a.domains.get(d) != blank.domains.get(d))
                .collect();
            assert_eq!(
                differing,
                [Domain::TapDance, Domain::KeyOverride, Domain::Settings]
            );
        }
    }

    #[test]
    fn every_profile_is_built() {
        if harness_missing() {
            return;
        }
        for name in vile_fw::PROFILES {
            assert_eq!(Firmware::erased(name, 0xff).profile(), *name);
        }
    }

    #[test]
    fn reduced_identity_and_capacities_match_the_simulator() {
        if harness_missing() {
            return;
        }
        let mut sim = reduced_sim();
        let mut fw = seeded(&sim);
        let id = fw.exchange(R::Identify).unwrap();
        assert_eq!(id[12], 0, "no VialRGB flag");
        let counts = fw.exchange(R::DynamicEntryCounts).unwrap();
        assert_eq!(&counts[..4], &[0, 0, 0, 0], "every dynamic feature off");
        assert_eq!(counts[31], 0, "no Caps Word or Layer Lock");
        for request in [
            R::Identify,
            R::MacroCapacity,
            R::DynamicEntryCounts,
            R::LayerCount,
            R::MacroCount,
            R::UnlockStatus,
        ] {
            let reply = fw.exchange(request).unwrap();
            assert_eq!(reply, sim.handle(request.payload()), "{request:?}");
        }
    }

    /// The firmware embeds crkbd-vial's vial.json; its bytes equal the
    /// checked-in `crkbd-vial/vial.json.xz` the simulator serves.
    #[test]
    fn reduced_definition_matches_the_fixture() {
        if harness_missing() {
            return;
        }
        let sim = reduced_sim();
        let mut fw = seeded(&sim);
        assert_eq!(definition(&mut fw), sim.profile().compressed);
        assert_eq!(
            sim.profile().compressed,
            Profile::named("crkbd-vial").compressed
        );
    }

    #[test]
    fn a_reduced_snapshot_matches_the_simulator_reply_for_reply() {
        if harness_missing() {
            return;
        }
        let mut sim = reduced_sim();
        let mut fw = seeded(&sim);
        let a = read_snapshot(&mut fw, Connection::default(), ReadLimits::default()).unwrap();
        let b = sim_snapshot(reduced_sim());
        assert!(a.consistent && a.is_baseline());
        assert_eq!(a.domains, b.domains);
        assert_eq!(a.decoded.document, b.decoded.document);
        assert_eq!(a.capabilities, b.capabilities);
        assert_eq!(a.request_count, b.request_count);
        assert_eq!(a.export().unwrap(), b.export().unwrap());
        for (request, &(payload, reply)) in fw.requests().iter().zip(fw.firmware.log()) {
            assert_eq!(reply, sim.handle(payload), "{request:?}");
        }
    }

    #[test]
    fn reduced_edge_requests_match_the_simulator() {
        if harness_missing() {
            return;
        }
        let mut sim = reduced_sim();
        let mut fw = seeded(&sim);
        let keymap = (4 * 8 * 6 * 2) as u16;
        let mut requests = vec![
            R::KeymapBuffer {
                offset: keymap - 28,
                size: 28,
            },
            R::KeymapBuffer {
                offset: keymap - 10,
                size: 28,
            },
            R::KeymapBuffer {
                offset: keymap,
                size: 28,
            },
            R::Encoder { layer: 0, index: 0 },
            R::TapDance(0),
            R::Combo(0),
            R::KeyOverride(0),
            R::AltRepeatKey(0),
        ];
        for after in [0, 1, 0xffff] {
            requests.push(R::SettingsQuery { after });
        }
        for qsid in [0, 1, 2, 0xffff] {
            requests.push(R::SettingValue { qsid });
        }
        let size = u16::from_be_bytes({
            let cap = fw.exchange(R::MacroCapacity).unwrap();
            [cap[1], cap[2]]
        });
        for offset in [size - 28, size - 10, size, 0xffff] {
            requests.push(R::MacroBuffer { offset, size: 28 });
        }
        for request in requests {
            let reply = fw.exchange(request).unwrap();
            assert_eq!(reply, sim.handle(request.payload()), "{request:?}");
        }
    }

    #[test]
    fn reduced_seeding_refuses_disabled_features() {
        if harness_missing() {
            return;
        }
        let owner = owner_sim();
        let mut state = reduced_sim().state().clone();
        state.combo = owner.state().combo.clone();
        let err = Firmware::seeded(&Profile::named(REDUCED), &state)
            .err()
            .expect("combos are off");
        assert!(err.contains("built without combo"), "{err}");
    }

    #[test]
    fn reduced_factory_defaults_match_the_simulator() {
        if harness_missing() {
            return;
        }
        for fill in [0x00, 0xff] {
            let mut fw = FirmwareTransport::new(Firmware::erased(REDUCED, fill));
            let a = read_snapshot(&mut fw, Connection::default(), ReadLimits::default()).unwrap();
            let b = sim_snapshot(SimKeyboard::factory(Profile::named(REDUCED)));
            let blank = sim_snapshot(SimKeyboard::blank(Profile::named(REDUCED)));
            assert_eq!(a.domains, b.domains);
            assert_eq!(a.decoded.document, b.decoded.document);
            // With every dynamic feature and settings off, factory state is
            // blank state.
            assert_eq!(a.domains, blank.domains);
        }
    }
}
