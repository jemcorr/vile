//! Replays a read of the owner's Corne against the harness.
//!
//! `vile device read --output DIR` writes `layout.vil`, `snapshot.json` and
//! `exchanges.txt` (every request and reply). With `VILE_FW_OWNER_READ=DIR`,
//! this test seeds the corne-owner harness with that `layout.vil`, replaces
//! the keymap with the snapshot's raw keymap bytes, sends each logged request
//! and compares every reply byte for byte. Without the variable it skips:
//! the read is the owner's data and stays outside the repository.
//!
//! The raw keymap is needed because a `.vil` stores `-1` for matrix
//! positions outside the layout, so it cannot carry what the keyboard holds
//! there (the owner's Corne holds `KC_TRNS` on some layers).
#![cfg_attr(vile_fw_unavailable, allow(dead_code, unused_imports))]
use std::path::PathBuf;
use vile_core::Document;
use vile_device::parse_hex32;
use vile_sim::{Profile, SimKeyboard};

/// One differing reply: the line number, the request and both replies.
#[derive(Debug)]
pub struct Divergence {
    pub line: usize,
    pub request: String,
    pub device: [u8; 32],
    pub harness: [u8; 32],
}

fn owner_read() -> Option<PathBuf> {
    match std::env::var_os("VILE_FW_OWNER_READ") {
        Some(dir) => Some(PathBuf::from(dir)),
        None => {
            eprintln!("skipped: set VILE_FW_OWNER_READ to a `vile device read` directory");
            None
        }
    }
}

#[cfg(not(vile_fw_unavailable))]
#[test]
fn the_owner_read_replays_on_the_harness_reply_for_reply() {
    use vile_fw::Firmware;
    let Some(dir) = owner_read() else { return };
    let bytes = std::fs::read(dir.join("layout.vil")).expect("layout.vil");
    let doc = Document::from_vil_bytes(&bytes)
        .expect("layout.vil loads")
        .0;
    let mut sim = SimKeyboard::from_document(Profile::named("corne-owner"), &doc).unwrap();
    let snapshot: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("snapshot.json")).expect("snapshot.json"))
            .expect("snapshot.json parses");
    let raw = snapshot["domains"]["keymap"]["raw"]
        .as_str()
        .expect("a read keymap");
    let raw: Vec<u8> = (0..raw.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&raw[i..i + 2], 16).unwrap())
        .collect();
    assert_eq!(raw.len(), sim.state().keymap.len(), "keymap size");
    let from_file = sim.state().keymap.clone();
    let differing = raw
        .chunks(2)
        .zip(from_file.chunks(2))
        .filter(|(a, b)| a != b)
        .count();
    eprintln!("{differing} keycodes differ between the raw read and layout.vil");
    sim.state_mut().keymap = raw;
    let mut fw = Firmware::seeded(sim.profile(), sim.state()).unwrap();
    let log = std::fs::read_to_string(dir.join("exchanges.txt")).expect("exchanges.txt");
    let mut divergences = Vec::new();
    let mut lines = 0;
    for (i, line) in log.lines().enumerate() {
        let mut fields = line.splitn(3, ' ');
        let payload = parse_hex32(fields.next().unwrap()).expect("request hex");
        let device = parse_hex32(fields.next().unwrap())
            .unwrap_or_else(|| panic!("line {}: the device read failed: {line}", i + 1));
        let request = fields.next().unwrap_or("").to_string();
        let harness = fw.exchange_payload(payload).unwrap();
        lines += 1;
        if harness != device {
            divergences.push(Divergence {
                line: i + 1,
                request,
                device,
                harness,
            });
        }
    }
    assert!(lines > 0, "exchanges.txt is empty");
    for d in &divergences {
        eprintln!(
            "line {} {}\n  device  {:02x?}\n  harness {:02x?}",
            d.line, d.request, d.device, d.harness
        );
    }
    assert!(
        divergences.is_empty(),
        "{} of {lines} replies differ",
        divergences.len()
    );
    eprintln!("all {lines} replies are equal");
}
