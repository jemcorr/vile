//! M2 vendor-extension experiment (test-only firmware code in
//! harness/vendor_ext.c and harness/keyboard_override.c). Questions:
//! do unknown command IDs reach `raw_hid_receive_kb`; does a build with the
//! extension answer every stock read exactly as a build without it; does
//! the extension coexist with a keyboard that already overrides the hook;
//! and do a revision counter and commit flag work there. Nothing in vile
//! sends these packets; vile-device's read allowlist is unchanged.
#![cfg_attr(vile_fw_unavailable, allow(dead_code, unused_imports))]
use vile_core::Document;
use vile_device::{Connection, ReadLimits, read_snapshot};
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

fn owner_sim() -> SimKeyboard {
    let path = format!(
        "{}/../../tests/fixtures/corne.vil",
        env!("CARGO_MANIFEST_DIR")
    );
    let doc = Document::from_vil_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .0;
    SimKeyboard::from_document(Profile::named("corne-owner"), &doc).unwrap()
}

const STOCK: &str = "corne-owner";
const EXT: &str = "corne-owner-ext";
const CHAINED: &str = "corne-owner-ext-chained";

/// A vile extension packet: "vile", sub-command, status 0xFF, arguments.
fn ext(sub: u8, args: &[u8]) -> [u8; 32] {
    let mut p = [0; 32];
    p[..4].copy_from_slice(b"vile");
    p[4] = sub;
    p[5] = 0xff;
    p[6..6 + args.len()].copy_from_slice(args);
    p
}

fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}

#[cfg(not(vile_fw_unavailable))]
mod built {
    use super::*;
    use vile_fw::{Firmware, FirmwareTransport, Stored, experimental_payload_allowed};

    fn seeded(instance: &str) -> Firmware {
        let sim = owner_sim();
        Firmware::seeded_as(instance, sim.profile(), sim.state()).unwrap()
    }

    /// Unknown top-level IDs: every byte outside VIA's 0x01-0x13, the Vial
    /// prefix and id_unhandled.
    fn unknown_ids() -> impl Iterator<Item = u8> {
        (0x14..=0xfd).chain([0x00])
    }

    #[test]
    fn the_experiment_cannot_send_a_known_write() {
        // Known commands outside the read set stay refused.
        for first in [0x03, 0x05, 0x06, 0x07, 0x0a, 0x0b, 0x0f, 0x10, 0x13] {
            let mut p = [0; 32];
            p[0] = first;
            p[1] = 0x02;
            assert!(!experimental_payload_allowed(&p), "0x{first:02x}");
        }
        for sub in [0x04, 0x06, 0x07, 0x08, 0x0b, 0x0c] {
            let mut p = [0; 32];
            p[0] = 0xfe;
            p[1] = sub;
            assert!(!experimental_payload_allowed(&p), "fe {sub:02x}");
        }
        assert!(experimental_payload_allowed(&ext(0, &[])));
    }

    #[test]
    fn stock_firmware_answers_unknown_ids_as_unhandled_and_the_hook_is_reached_with_the_extension()
    {
        if harness_missing() {
            return;
        }
        let mut stock = seeded(STOCK);
        assert_eq!(stock.ext_hook_calls(), None);
        let mut packets = Vec::new();
        for id in unknown_ids() {
            let mut p = [0xa5; 32];
            p[0] = id;
            packets.push(p);
        }
        // Unknown id_get_keyboard_value sub-IDs reach the hook too.
        for sub in 0x06..=0xff {
            let mut p = [0xa5; 32];
            p[0] = 0x02;
            p[1] = sub;
            packets.push(p);
        }
        for p in &packets {
            let reply = stock.exchange_experimental(*p).unwrap();
            let mut expected = *p;
            expected[0] = 0xff;
            if p[0] != 0x76 {
                assert_eq!(reply, expected, "stock {:02x} {:02x}", p[0], p[1]);
            }
        }
        // The stock build answers a vile packet as unhandled.
        assert_eq!(stock.exchange_experimental(ext(0, &[])).unwrap()[0], 0xff);
        drop(stock);

        let mut fw = seeded(EXT);
        let before = fw.ext_hook_calls().unwrap();
        for (n, p) in packets.iter().enumerate() {
            let reply = fw.exchange_experimental(*p).unwrap();
            assert_eq!(fw.ext_hook_calls().unwrap(), before + n as i32 + 1);
            if p[0] != 0x76 {
                let mut expected = *p;
                expected[0] = 0xff;
                assert_eq!(reply, expected);
            }
        }
        // A 0x76 packet without the "ile" magic is not the extension's.
        let mut stranger = ext(0, &[]);
        stranger[1] = b'x';
        assert_eq!(fw.exchange_experimental(stranger).unwrap()[0], 0xff);
        let hello = fw.exchange_experimental(ext(0, &[])).unwrap();
        assert_eq!(&hello[..5], &ext(0, &[])[..5]);
        assert_eq!((hello[5], hello[6], hello[7]), (0, 1, 0x03));
    }

    #[test]
    fn the_extension_leaves_every_stock_read_unchanged() {
        if harness_missing() {
            return;
        }
        for instance in [EXT, CHAINED] {
            let mut a = FirmwareTransport::new(seeded(STOCK));
            let snap_a =
                read_snapshot(&mut a, Connection::default(), ReadLimits::default()).unwrap();
            let log_a = a.firmware.log().to_vec();
            let eeprom_a = a.firmware.eeprom();
            drop(a);
            let mut b = FirmwareTransport::new(seeded(instance));
            let calls = b.firmware.ext_hook_calls().unwrap();
            let snap_b =
                read_snapshot(&mut b, Connection::default(), ReadLimits::default()).unwrap();
            assert_eq!(b.firmware.log(), &log_a[..], "{instance}: every reply");
            assert_eq!(b.firmware.eeprom(), eeprom_a, "{instance}: store");
            assert_eq!(snap_b.domains, snap_a.domains);
            assert_eq!(snap_b.capabilities, snap_a.capabilities);
            assert_eq!(snap_b.request_count, 614);
            // A stock read never reaches the hook.
            assert_eq!(b.firmware.ext_hook_calls(), Some(calls), "{instance}");
        }
    }

    #[test]
    fn the_revision_steps_when_any_writer_changes_the_store() {
        if harness_missing() {
            return;
        }
        let mut fw = seeded(EXT);
        let ask = |fw: &mut Firmware| {
            let r = fw.exchange_experimental(ext(1, &[])).unwrap();
            assert_eq!(r[5], 0);
            (le32(&r[6..]), le32(&r[10..]))
        };
        let (rev0, digest0) = ask(&mut fw);
        assert_eq!(ask(&mut fw), (rev0, digest0));
        // A full read leaves it alone.
        let mut t = FirmwareTransport::new(fw);
        read_snapshot(&mut t, Connection::default(), ReadLimits::default()).unwrap();
        let mut fw = t.firmware;
        assert_eq!(ask(&mut fw), (rev0, digest0));
        // Another writer stores a keycode: the next query steps.
        fw.store(Stored::Keycode {
            layer: 0,
            row: 0,
            col: 1,
            code: 0x0014,
        })
        .unwrap();
        let (rev1, digest1) = ask(&mut fw);
        assert_eq!(rev1, rev0 + 1);
        assert_ne!(digest1, digest0);
        // Two changes between queries step it once; the digest still differs.
        fw.store(Stored::Setting(1, &[9])).unwrap();
        fw.store(Stored::MacroBuffer(b"x\0")).unwrap();
        let (rev2, digest2) = ask(&mut fw);
        assert_eq!(rev2, rev1 + 1);
        assert_ne!(digest2, digest1);
        // Storing the value already there is no change.
        fw.store(Stored::Setting(1, &[9])).unwrap();
        assert_eq!(ask(&mut fw), (rev2, digest2));
        // A restart keeps the store, so the digest survives; the RAM
        // counter does not reset in the harness (its globals persist), but
        // on hardware it restarts at 0 on power-up.
        fw.reboot();
        assert_eq!(ask(&mut fw).1, digest2);
    }

    #[test]
    fn the_commit_flag_is_advisory_and_bound_to_one_transaction() {
        if harness_missing() {
            return;
        }
        let mut fw = seeded(EXT);
        let status = |fw: &mut Firmware| {
            let r = fw.exchange_experimental(ext(4, &[])).unwrap();
            (r[6], le32(&r[7..]))
        };
        let tx = 7u32.to_le_bytes();
        assert_eq!(status(&mut fw).0, 0);
        assert_eq!(fw.exchange_experimental(ext(2, &tx)).unwrap()[5], 0);
        assert_eq!(
            fw.exchange_experimental(ext(2, &[1, 0, 0, 0])).unwrap()[5],
            1
        );
        assert_eq!(status(&mut fw), (1, 7));
        // While open, stock reads still answer: the flag blocks nothing.
        let mut t = FirmwareTransport::new(fw);
        assert!(
            read_snapshot(&mut t, Connection::default(), ReadLimits::default())
                .unwrap()
                .is_baseline()
        );
        let mut fw = t.firmware;
        assert_eq!(
            fw.exchange_experimental(ext(3, &[8, 0, 0, 0])).unwrap()[5],
            2
        );
        assert_eq!(fw.exchange_experimental(ext(3, &tx)).unwrap()[5], 0);
        assert_eq!(status(&mut fw).0, 0);
        assert_eq!(fw.exchange_experimental(ext(3, &tx)).unwrap()[5], 2);
    }

    #[test]
    fn during_an_unlock_the_firmware_skips_extension_packets_and_the_status_byte_shows_it() {
        if harness_missing() {
            return;
        }
        let mut fw = seeded(EXT);
        fw.set_unlock_in_progress(true);
        let calls = fw.ext_hook_calls().unwrap();
        let p = ext(1, &[]);
        // via.c 215-223 echoes the buffer unchanged: byte 0 stays 0x76, so
        // only the untouched 0xFF status tells the host it was skipped.
        assert_eq!(fw.exchange_experimental(p).unwrap(), p);
        assert_eq!(fw.ext_hook_calls().unwrap(), calls);
        fw.set_unlock_in_progress(false);
        assert_eq!(fw.exchange_experimental(p).unwrap()[5], 0);
    }

    #[test]
    fn a_keyboard_with_its_own_override_keeps_its_command_and_chains_to_the_extension() {
        if harness_missing() {
            return;
        }
        let mut fw = seeded(CHAINED);
        let calls = fw.ext_hook_calls().unwrap();
        let mut own = [0; 32];
        own[0] = 0x55;
        assert_eq!(fw.exchange_experimental(own).unwrap()[..2], [0x55, 0x42]);
        let hello = fw.exchange_experimental(ext(0, &[])).unwrap();
        assert_eq!((hello[0], hello[5], hello[6]), (0x76, 0, 1));
        let mut unknown = [0; 32];
        unknown[0] = 0x60;
        assert_eq!(fw.exchange_experimental(unknown).unwrap()[0], 0xff);
        assert_eq!(fw.ext_hook_calls(), Some(calls + 3));
    }
}
