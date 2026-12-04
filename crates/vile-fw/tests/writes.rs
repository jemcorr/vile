//! Allowlisted writes through vial-qmk's own `raw_hid_receive` handler on the
//! harness, compared with `SimKeyboard`, which must store and answer the same.
#![cfg_attr(
    vile_fw_unavailable,
    allow(dead_code, unused_imports, clippy::needless_return)
)]
use vile_core::Document;
use vile_device::ReadTransport;
use vile_device::protocol::{MAX_CHUNK, ReadRequest};
use vile_device::write::{WriteRequest, WriteTransport};
use vile_sim::{Profile, SimKeyboard};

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

fn owner() -> SimKeyboard {
    let path = format!(
        "{}/../../tests/fixtures/corne.vil",
        env!("CARGO_MANIFEST_DIR")
    );
    let doc = Document::from_vil_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .0;
    SimKeyboard::from_document(Profile::named("corne-owner"), &doc).unwrap()
}

/// The whole keymap, read with keymap buffer requests.
fn keymap(t: &mut dyn ReadTransport, size: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(size);
    while out.len() < size {
        let chunk = (size - out.len()).min(usize::from(MAX_CHUNK)) as u8;
        let r = ReadRequest::KeymapBuffer {
            offset: out.len() as u16,
            size: chunk,
        };
        let reply = t.exchange(r).unwrap();
        r.validate_reply(&reply).unwrap();
        out.extend_from_slice(&reply[4..4 + usize::from(chunk)]);
    }
    out
}

/// Layer 5 r0c1: KC_TRNS in corne.vil, on a layer nothing switches to.
fn f24() -> WriteRequest {
    WriteRequest::set_key(5, 0, 1, 0x0073).unwrap()
}

#[test]
fn writes_store_and_answer_as_the_simulator_does() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use vile_fw::{Firmware, FirmwareTransport};
        let sim = vile_sim::shared(owner());
        let mut st = vile_sim::SimTransport::new(sim.clone());
        let state = sim.lock().unwrap().state().clone();
        let mut ft = FirmwareTransport::new(
            Firmware::seeded(&Profile::named("corne-owner"), &state).unwrap(),
        );
        let size = state.keymap.len();
        assert_eq!(keymap(&mut ft, size), keymap(&mut st, size));
        let script = [
            f24(),
            // Overwrite the same key.
            WriteRequest::set_key(5, 0, 1, 0x0004).unwrap(),
            WriteRequest::set_key(0, 3, 3, 0x0000).unwrap(),
            // Out of range on each axis: echoed, nothing stored
            // (nvm_dynamic_keymap.c 138).
            WriteRequest::set_key(10, 0, 0, 0x0073).unwrap(),
            WriteRequest::set_key(0, 8, 0, 0x0073).unwrap(),
            WriteRequest::set_key(0, 0, 7, 0x0073).unwrap(),
            WriteRequest::set_key(5, 0, 1, 0x0001).unwrap(),
            WriteRequest::set_key(9, 7, 6, 0x00ff).unwrap(),
            // Keycodes past QK_BASIC: layer-tap, modified, QK_MAKE, the
            // highest value.
            WriteRequest::set_key(4, 0, 1, 0x4104).unwrap(),
            WriteRequest::set_key(4, 0, 2, 0x0270).unwrap(),
            WriteRequest::set_key(4, 0, 3, 0x7c04).unwrap(),
            WriteRequest::set_key(4, 0, 4, 0xffff).unwrap(),
        ];
        for w in script {
            let (a, b) = (ft.write(w).unwrap(), st.write(w).unwrap());
            assert_eq!(a, b, "{w:?}");
            assert_eq!(a, w.payload(), "{w:?}");
            assert_eq!(keymap(&mut ft, size), keymap(&mut st, size), "{w:?}");
        }
        assert_eq!(ft.writes(), &script);
        assert_eq!(
            keymap(&mut ft, size),
            sim.lock().unwrap().state().keymap,
            "the harness store equals the simulator state"
        );
        // No key output and no bootloader jump.
        assert_eq!(ft.firmware.side_effects(), (0, 0));
    }
}

#[test]
fn one_write_changes_only_its_own_eeprom_bytes() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use vile_fw::{Firmware, FirmwareTransport};
        let state = owner().state().clone();
        let mut ft = FirmwareTransport::new(
            Firmware::seeded(&Profile::named("corne-owner"), &state).unwrap(),
        );
        let before = ft.firmware.eeprom();
        ft.write(f24()).unwrap();
        let after = ft.firmware.eeprom();
        let changed: Vec<usize> = (0..before.len())
            .filter(|&i| before[i] != after[i])
            .collect();
        // KC_TRNS 0x0001 → KC_F24 0x0073: only the low byte differs.
        assert_eq!(changed.len(), 1, "{changed:?}");
        assert_eq!(after[changed[0]], 0x73);
        assert_eq!(after[changed[0] - 1], 0x00);
        // Persistent: the store survives the start-up sequence.
        ft.firmware.reboot();
        assert_eq!(ft.firmware.eeprom(), after);
    }
}

#[test]
fn unlock_in_progress_skips_the_write_and_echoes_it() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use vile_fw::{Firmware, FirmwareTransport};
        let state = owner().state().clone();
        let mut ft = FirmwareTransport::new(
            Firmware::seeded(&Profile::named("corne-owner"), &state).unwrap(),
        );
        let before = ft.firmware.eeprom();
        ft.firmware.set_unlock_in_progress(true);
        // via.c 215-223: skipped, and the buffer goes back unchanged.
        assert_eq!(ft.write(f24()).unwrap(), f24().payload());
        assert_eq!(ft.firmware.eeprom(), before);
        // The simulator does the same.
        let mut kb = owner();
        kb.state_mut().unlock_in_progress = true;
        assert_eq!(kb.exchange(f24().payload()).unwrap(), f24().payload());
        assert_eq!(kb.state().keymap, state.keymap);
    }
}

#[test]
fn the_harness_refuses_a_write_outside_the_allowlist() {
    if harness_missing() {
        return;
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        use std::panic::{AssertUnwindSafe, catch_unwind};
        use vile_fw::Firmware;
        let state = owner().state().clone();
        let mut fw = Firmware::seeded(&Profile::named("corne-owner"), &state).unwrap();
        let before = fw.eeprom();
        let mut qk_boot = f24().payload();
        qk_boot[4..6].copy_from_slice(&0x7c00u16.to_be_bytes());
        let mut set_buffer = [0u8; 32];
        set_buffer[..4].copy_from_slice(&[0x13, 0x00, 0x00, 0x02]);
        for payload in [qk_boot, set_buffer] {
            assert!(catch_unwind(AssertUnwindSafe(|| fw.exchange_write(payload))).is_err());
            // A write payload is not a read either.
            assert!(catch_unwind(AssertUnwindSafe(|| fw.exchange_payload(payload))).is_err());
        }
        assert!(catch_unwind(AssertUnwindSafe(|| fw.exchange_payload(f24().payload()))).is_err());
        assert_eq!(fw.eeprom(), before);
    }
}
