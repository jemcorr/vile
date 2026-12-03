//! Definition reads and the offline cache, against the simulated keyboard.
use vile_core::Document;
use vile_device::{DefinitionCache, MAX_COMPRESSED, ReadRequest, fetch};
use vile_sim::{Fault, Profile, SimKeyboard, SimTransport, shared};

fn corne() -> Document {
    Document::from_vil_bytes(
        &std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/corne.vil"
        ))
        .unwrap(),
    )
    .unwrap()
    .0
}

fn transport(keyboard: SimKeyboard) -> SimTransport {
    SimTransport::new(shared(keyboard))
}

fn owner(doc: &Document) -> SimKeyboard {
    SimKeyboard::from_document(Profile::named("corne-owner"), doc).unwrap()
}

#[test]
fn fetch_and_offline_cache_round_trip() {
    let doc = corne();
    let mut t = transport(owner(&doc));
    let cache = fetch(&mut t, &doc).unwrap();
    assert_eq!(cache.macro_capacity, Some(1583));
    let dir = tempfile::tempdir().unwrap();
    cache.save(dir.path(), &doc).unwrap();
    let board = DefinitionCache::load(dir.path(), &doc)
        .unwrap()
        .unwrap()
        .board(&doc)
        .unwrap();
    assert_eq!(board.keys.len(), 46);
}

#[test]
fn wrong_identity_stops_before_definition_reads() {
    let mut doc = corne();
    doc.uid += 1;
    let mut t = transport(owner(&corne()));
    assert!(fetch(&mut t, &doc).is_err());
    assert_eq!(t.requests(), [ReadRequest::Identify]);
}

#[test]
fn corrupt_cache_and_disconnect_fail_without_mutation() {
    let doc = corne();
    let keyboard = owner(&doc);
    let before = keyboard.state().clone();
    let mut t = transport(keyboard.with_fault(Fault::DisconnectAt { at: 3 }));
    assert_eq!(
        fetch(&mut t, &doc).unwrap_err(),
        "the keyboard disconnected (request DefinitionChunk(0))"
    );
    assert_eq!(*t.keyboard().lock().unwrap().state(), before);
    let mut t = transport(owner(&doc));
    let mut cache = fetch(&mut t, &doc).unwrap();
    cache.digest = "corrupt".into();
    assert!(cache.board(&doc).is_err());
}

#[test]
fn compressed_limit_is_enforced() {
    let doc = corne();
    let mut keyboard = owner(&doc);
    keyboard.set_compressed_definition(vec![0; MAX_COMPRESSED + 1]);
    let mut t = transport(keyboard);
    assert!(
        fetch(&mut t, &doc)
            .unwrap_err()
            .contains("outside supported bounds")
    );
    assert_eq!(t.requests().len(), 2);
}
