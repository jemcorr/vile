//! Snapshots against the simulated keyboard: two passes, faults, bounds.
use std::time::{Duration, Instant};
use vile_core::Document;
use vile_device::protocol::ReadRequest;
use vile_device::{
    Capability, Connection, Domain, ReadError, ReadLimits, TransportError, read_snapshot,
};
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

fn sim() -> Connection {
    Connection {
        backend: "sim".into(),
        ..Connection::default()
    }
}

/// The requests of a clean snapshot of the owner profile.
fn clean_requests() -> Vec<ReadRequest> {
    let mut t = SimTransport::new(shared(owner()));
    read_snapshot(&mut t, sim(), ReadLimits::default()).unwrap();
    t.requests().to_vec()
}

/// The 1-based number of the `nth` request matching `wanted`.
fn nth(requests: &[ReadRequest], wanted: impl Fn(&ReadRequest) -> bool, n: usize) -> usize {
    1 + requests
        .iter()
        .enumerate()
        .filter(|(_, r)| wanted(r))
        .nth(n)
        .unwrap()
        .0
}

fn keymap_chunk(r: &ReadRequest) -> bool {
    matches!(r, ReadRequest::KeymapBuffer { .. })
}

#[test]
fn a_clean_read_is_consistent_and_complete() {
    let mut t = SimTransport::new(shared(owner()));
    let snapshot = read_snapshot(&mut t, sim(), ReadLimits::default()).unwrap();
    assert!(snapshot.consistent && snapshot.is_baseline());
    assert_eq!(snapshot.request_count, t.requests().len());
    assert!(snapshot.started_unix_ms <= snapshot.ended_unix_ms);
    // Two passes: the keymap is read twice, the definition once.
    let keymap_chunks = t.requests().iter().filter(|r| keymap_chunk(r)).count();
    assert_eq!(keymap_chunks, 2 * (10 * 8 * 7 * 2usize).div_ceil(28));
    let sizes = t
        .requests()
        .iter()
        .filter(|r| **r == ReadRequest::DefinitionSize)
        .count();
    assert_eq!(sizes, 1);
    let json: serde_json::Value = serde_json::from_slice(&snapshot.to_json()).unwrap();
    assert_eq!(json["format"], 1);
    assert_eq!(json["consistent"], true);
    assert_eq!(json["capabilities"]["uid"], "5010774632021243529");
    assert_eq!(json["domains"]["keymap"]["status"], "read");
    assert!(
        json["domains"]["keymap"]["raw"]
            .as_str()
            .unwrap()
            .starts_with("0000")
    );
    assert_eq!(json["document"]["uid"], 5010774632021243529u64);
    assert_eq!(json["request_count"], t.requests().len());
}

#[test]
fn a_concurrent_writer_between_passes_is_detected() {
    let requests = clean_requests();
    // The second pass starts with the third identity request.
    let at = nth(&requests, |r| *r == ReadRequest::Identify, 2) + 1;
    let change = Change::Keycode {
        layer: 0,
        row: 0,
        col: 1,
        code: 0x0006,
    };
    let mut t = SimTransport::new(shared(
        owner().with_fault(Fault::ConcurrentWrite { at, change }),
    ));
    let snapshot = read_snapshot(&mut t, sim(), ReadLimits::default()).unwrap();
    assert!(!snapshot.consistent && !snapshot.is_baseline());
    assert_eq!(snapshot.changed_between_passes, [Domain::Keymap]);
    let json: serde_json::Value = serde_json::from_slice(&snapshot.to_json()).unwrap();
    assert_eq!(
        json["changed_between_passes"],
        serde_json::json!(["keymap"])
    );
}

#[test]
fn every_fault_yields_an_error_or_an_inconsistent_snapshot() {
    let requests = clean_requests();
    let total = requests.len();
    // A keymap chunk in each pass.
    let points = [
        nth(&requests, keymap_chunk, 3),
        nth(&requests, keymap_chunk, 25 + 3),
    ];
    for at in points {
        let faults = [
            Fault::DropReply { at },
            Fault::Garble { at, seed: 7 },
            Fault::WrongCommandEcho { at },
            Fault::ShortRead { at, len: 9 },
            Fault::DisconnectAt { at },
            Fault::RepeatPrevious { at },
            Fault::EchoWithoutEffect { at },
        ];
        for fault in faults {
            let mut t = SimTransport::new(shared(owner().with_fault(fault.clone())));
            match read_snapshot(&mut t, sim(), ReadLimits::default()) {
                Ok(snapshot) => {
                    assert!(
                        !snapshot.consistent && !snapshot.is_baseline(),
                        "{fault:?} produced a baseline"
                    );
                    assert_eq!(snapshot.changed_between_passes, [Domain::Keymap]);
                    assert_eq!(fault, Fault::EchoWithoutEffect { at });
                }
                Err(error) => {
                    assert!(
                        matches!(error, ReadError::Transport { .. } | ReadError::Reply { .. }),
                        "{fault:?}: {error:?}"
                    );
                    // No retry: the read stopped at the faulty request.
                    assert_eq!(t.requests().len(), at, "{fault:?}");
                }
            }
        }
    }
    assert!(points[1] < total);
}

#[test]
fn a_rejected_reply_names_the_request() {
    let requests = clean_requests();
    let at = nth(&requests, keymap_chunk, 0);
    let mut t = SimTransport::new(shared(owner().with_fault(Fault::WrongCommandEcho { at })));
    let error = read_snapshot(&mut t, sim(), ReadLimits::default()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "reply byte 0 is 0x11, expected the request's 0x12 (request KeymapBuffer { offset: 0, size: 28 })"
    );
}

#[test]
fn a_slow_keyboard_ends_at_the_deadline() {
    let deadline = Duration::from_millis(150);
    let delay = Duration::from_millis(5);
    let mut t = SimTransport::new(shared(owner().with_fault(Fault::Slow { from: 1, delay })));
    let start = Instant::now();
    let error = read_snapshot(&mut t, sim(), ReadLimits { deadline }).unwrap_err();
    let elapsed = start.elapsed();
    assert!(matches!(error, ReadError::Deadline { .. }), "{error:?}");
    // The read stops at the first request that ends past the deadline; a
    // read without a deadline would take seconds.
    assert!(
        elapsed < deadline + Duration::from_millis(100),
        "{elapsed:?}"
    );
}

#[test]
fn a_stalled_keyboard_times_out_on_its_request() {
    let mut t = SimTransport::new(shared(owner().with_fault(Fault::Stall {
        from: 40,
        delay: Duration::from_millis(20),
    })));
    let error = read_snapshot(&mut t, sim(), ReadLimits::default()).unwrap_err();
    assert!(matches!(
        error,
        ReadError::Transport {
            error: TransportError::Timeout,
            ..
        }
    ));
    assert_eq!(t.requests().len(), 40);
}

#[test]
fn an_unlock_started_between_passes_is_refused() {
    let requests = clean_requests();
    // The second unlock-status request opens the second pass.
    let at = nth(&requests, |r| *r == ReadRequest::UnlockStatus, 1);
    let change = Change::UnlockInProgress(true);
    let mut t = SimTransport::new(shared(
        owner().with_fault(Fault::ConcurrentWrite { at, change }),
    ));
    let error = read_snapshot(&mut t, sim(), ReadLimits::default()).unwrap_err();
    assert!(
        error.to_string().contains("unlock is in progress"),
        "{error}"
    );
    assert_eq!(t.requests().len(), at, "nothing is read after the refusal");
}

#[test]
fn an_unlock_in_progress_is_refused_before_any_configuration_read() {
    let mut kb = owner();
    kb.state_mut().unlock_in_progress = true;
    let mut t = SimTransport::new(shared(kb));
    let error = read_snapshot(&mut t, sim(), ReadLimits::default()).unwrap_err();
    assert!(error.to_string().contains("unlock is in progress"));
    assert_eq!(t.requests().len(), 2);
}

#[test]
fn another_via_protocol_is_refused() {
    let mut profile = Profile::named("corne-owner");
    profile.capacity.via_protocol = 10;
    let kb = SimKeyboard::from_document(profile, &fixture("corne.vil")).unwrap();
    let mut t = SimTransport::new(shared(kb));
    let error = read_snapshot(&mut t, sim(), ReadLimits::default()).unwrap_err();
    assert_eq!(error.to_string(), "Unsupported VIA protocol 10; expected 9");
    assert!(
        t.requests()
            .iter()
            .all(|r| !matches!(r, ReadRequest::KeymapBuffer { .. }))
    );
}

#[test]
fn a_different_keyboard_in_the_second_pass_is_refused() {
    let requests = clean_requests();
    let at = nth(&requests, |r| *r == ReadRequest::Identify, 2);
    let mut t = SimTransport::new(shared(owner().with_fault(Fault::Garble { at, seed: 11 })));
    let error = read_snapshot(&mut t, sim(), ReadLimits::default()).unwrap_err();
    assert!(matches!(error, ReadError::Refused { .. }), "{error:?}");
}

#[test]
fn reduced_firmware_snapshot_reports_absences() {
    let mut t = SimTransport::new(shared(SimKeyboard::blank(Profile::named(
        "crkbd-vial-reduced",
    ))));
    let snapshot = read_snapshot(&mut t, sim(), ReadLimits::default()).unwrap();
    assert!(snapshot.is_baseline());
    assert_eq!(snapshot.capabilities.combo, Capability::Absent);
    let json: serde_json::Value = serde_json::from_slice(&snapshot.to_json()).unwrap();
    assert_eq!(json["domains"]["combo"]["status"], "unsupported");
    assert_eq!(json["capabilities"]["combo"]["status"], "absent");
}
