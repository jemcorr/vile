//! Shared test helpers: the owner's Corne profile on `SimKeyboard`.
#![allow(dead_code)]
use vile_core::Document;
use vile_device::{Connection, ReadLimits, Snapshot, read_snapshot};
use vile_sim::{Profile, SimKeyboard, SimTransport, shared};

pub fn fixture() -> Document {
    let path = format!(
        "{}/../../tests/fixtures/corne.vil",
        env!("CARGO_MANIFEST_DIR")
    );
    Document::from_vil_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .0
}

pub fn keyboard(doc: &Document) -> SimKeyboard {
    SimKeyboard::from_document(Profile::named("corne-owner"), doc).unwrap()
}

pub fn connection() -> Connection {
    Connection {
        backend: "sim".into(),
        path: Some("sim:0".into()),
        product: Some("Corne v4".into()),
        serial: Some("vial:f64c2b3c".into()),
        ..Connection::default()
    }
}

pub fn snapshot(keyboard: SimKeyboard) -> Snapshot {
    let mut t = SimTransport::new(shared(keyboard));
    read_snapshot(&mut t, connection(), ReadLimits::default()).unwrap()
}

/// Matrix positions the Corne layout does not use.
pub fn outside(snapshot: &Snapshot) -> Vec<(usize, usize)> {
    let s = &snapshot.shape;
    (0..s.rows)
        .flat_map(|r| (0..s.cols).map(move |c| (r, c)))
        .filter(|p| !s.keys.contains(p))
        .collect()
}

/// The fixture's keyboard with KC_TRNS at every position outside the
/// layout, as the owner's Corne stores it on layers 4 to 9.
pub fn with_trns(doc: &Document) -> SimKeyboard {
    let mut kb = keyboard(doc);
    let probe = snapshot(keyboard(doc));
    for layer in 0..doc.layer_count() {
        for &(r, c) in &outside(&probe) {
            kb.set_keycode(layer, r, c, 0x0001);
        }
    }
    kb
}
