//! Capability discovery against the simulated keyboard.
use vile_core::{Document, Slot};
use vile_device::protocol::ReadRequest;
use vile_device::{Capability, ReadError, ReadLimits, probe};
use vile_sim::{Fault, Profile, SimKeyboard, SimTransport, shared};

fn corne() -> Document {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/corne.vil"
    );
    Document::from_vil_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .0
}

fn owner() -> SimKeyboard {
    SimKeyboard::from_document(Profile::named("corne-owner"), &corne()).unwrap()
}

/// The 1-based number of the first request matching `wanted` in a clean probe.
fn position(keyboard: SimKeyboard, wanted: ReadRequest) -> usize {
    let mut t = SimTransport::new(shared(keyboard));
    probe(&mut t, ReadLimits::default()).unwrap();
    1 + t.requests().iter().position(|r| *r == wanted).unwrap()
}

#[test]
fn owner_profile_reports_every_capability() {
    let mut t = SimTransport::new(shared(owner()));
    let probe = probe(&mut t, ReadLimits::default()).unwrap();
    let r = &probe.report;
    assert_eq!((r.vial_protocol, r.uid), (6, 5010774632021243529));
    assert!(r.vialrgb);
    assert_eq!(r.via_protocol, Capability::Present(9));
    let unlock = r.unlock.present().unwrap();
    assert!(!unlock.unlocked && !unlock.in_progress);
    assert_eq!((r.matrix_rows, r.matrix_cols), (8, 7));
    assert_eq!(r.encoders, Capability::Present(4));
    assert!(r.layout_labels);
    assert_eq!(r.layers, Capability::Present(10));
    assert_eq!(r.macro_count, Capability::Present(16));
    assert_eq!(r.macro_buffer_size, Capability::Present(1583));
    for count in [&r.tap_dance, &r.combo, &r.key_override, &r.alt_repeat_key] {
        assert_eq!(*count, Capability::Present(32));
    }
    let features = r.features.present().unwrap();
    assert!(features.caps_word && features.layer_lock);
    let settings = r.settings.present().unwrap();
    assert_eq!(settings.len(), 26);
    assert!(!settings.contains(&8));
    assert_eq!(probe.requests, t.requests().len());
    assert_eq!(r.definition_digest.len(), 64);
    // The UID is a string so JSON readers that use doubles keep it exact.
    let json = serde_json::to_value(r).unwrap();
    assert_eq!(json["uid"], "5010774632021243529");
    assert_eq!(json["layers"]["status"], "present");
    // A probe sends no request outside the read set; the simulator would panic.
    assert!(
        t.requests()
            .iter()
            .all(|r| vile_device::protocol::is_read_payload(&r.payload()))
    );
}

#[test]
fn definition_shape_matches_the_file_keys() {
    let doc = corne();
    let mut t = SimTransport::new(shared(owner()));
    let probe = probe(&mut t, ReadLimits::default()).unwrap();
    // Every non-padding slot of a file layer sits on a key of the definition.
    for (row, cols) in doc.layout[0].iter().enumerate() {
        for (col, slot) in cols.iter().enumerate() {
            let on_key = probe.shape.keys.contains(&(row, col));
            assert_eq!(*slot != Slot::Absent, on_key, "({row}, {col})");
        }
    }
}

#[test]
fn reduced_firmware_reports_absences() {
    let mut t = SimTransport::new(shared(SimKeyboard::blank(Profile::named(
        "crkbd-vial-reduced",
    ))));
    let r = probe(&mut t, ReadLimits::default()).unwrap().report;
    for absent in [&r.tap_dance, &r.combo, &r.key_override, &r.alt_repeat_key] {
        assert_eq!(*absent, Capability::Absent);
    }
    assert_eq!(r.settings, Capability::Absent);
    assert_eq!(r.encoders, Capability::Absent);
    assert!(!r.layout_labels);
    assert_eq!(r.layers, Capability::Present(4));
}

#[test]
fn a_rejected_reply_is_a_failure_not_zero() {
    let at = position(owner(), ReadRequest::LayerCount);
    let mut t = SimTransport::new(shared(owner().with_fault(Fault::WrongCommandEcho { at })));
    let r = probe(&mut t, ReadLimits::default()).unwrap().report;
    assert!(matches!(r.layers, Capability::Failed(_)), "{:?}", r.layers);
    assert_eq!(r.macro_count, Capability::Present(16));

    // An echoed entry-count reply fails every dynamic-entry field.
    let at = position(owner(), ReadRequest::DynamicEntryCounts);
    let mut t = SimTransport::new(shared(owner().with_fault(Fault::EchoWithoutEffect { at })));
    let r = probe(&mut t, ReadLimits::default()).unwrap().report;
    for failed in [&r.tap_dance, &r.combo, &r.key_override, &r.alt_repeat_key] {
        assert!(matches!(failed, Capability::Failed(_)));
    }
    assert!(matches!(r.features, Capability::Failed(_)));
}

#[test]
fn transport_failures_end_the_probe() {
    let at = position(owner(), ReadRequest::MacroCount);
    let mut t = SimTransport::new(shared(owner().with_fault(Fault::DisconnectAt { at })));
    let error = probe(&mut t, ReadLimits::default()).unwrap_err();
    assert!(matches!(
        error,
        ReadError::Transport {
            request: ReadRequest::MacroCount,
            ..
        }
    ));
    assert_eq!(t.requests().len(), at, "nothing is sent after a disconnect");

    let mut t = SimTransport::new(shared(owner().with_fault(Fault::DropReply { at: 2 })));
    assert!(matches!(
        probe(&mut t, ReadLimits::default()),
        Err(ReadError::Transport { .. })
    ));
}

#[test]
fn unlock_in_progress_is_refused_before_configuration_reads() {
    let mut kb = owner();
    kb.state_mut().unlock_in_progress = true;
    let mut t = SimTransport::new(shared(kb));
    let error = probe(&mut t, ReadLimits::default()).unwrap_err();
    assert!(matches!(error, ReadError::Refused { .. }), "{error:?}");
    assert!(error.to_string().contains("unlock is in progress"));
    assert_eq!(
        t.requests(),
        [ReadRequest::Identify, ReadRequest::UnlockStatus]
    );
}

#[test]
fn a_different_keyboard_after_the_definition_is_refused() {
    let identify_again = {
        let mut clean = SimTransport::new(shared(owner()));
        probe(&mut clean, ReadLimits::default()).unwrap();
        1 + clean
            .requests()
            .iter()
            .enumerate()
            .filter(|(_, r)| **r == ReadRequest::Identify)
            .nth(1)
            .unwrap()
            .0
    };
    let mut t = SimTransport::new(shared(owner().with_fault(Fault::Garble {
        at: identify_again,
        seed: 3,
    })));
    let error = probe(&mut t, ReadLimits::default()).unwrap_err();
    assert!(matches!(error, ReadError::Refused { .. }), "{error:?}");
}
