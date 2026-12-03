//! Domain readers and decoding against the simulated keyboard.
use vile_core::{Document, Keycode, Slot};
use vile_device::protocol::ReadRequest;
use vile_device::{
    Decoded, Domain, DomainRead, DomainStatus, ReadLimits, decode, probe, read_domains,
};
use vile_sim::{Profile, SimKeyboard, SimTransport, shared};

fn fixture_bytes(name: &str) -> Vec<u8> {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(path).unwrap()
}

fn fixture(name: &str) -> Document {
    Document::from_vil_bytes(&fixture_bytes(name)).unwrap().0
}

fn read(keyboard: SimKeyboard) -> (Decoded, SimTransport) {
    let mut t = SimTransport::new(shared(keyboard));
    let probe = probe(&mut t, ReadLimits::default()).unwrap();
    let (reads, _) = read_domains(&mut t, &probe, ReadLimits::default()).unwrap();
    (decode(&probe.report, &probe.shape, &reads), t)
}

#[test]
fn owner_fixtures_decode_to_their_own_bytes() {
    for name in ["corne.vil", "corne_v32.vil"] {
        let kb = SimKeyboard::from_document(Profile::named("corne-owner"), &fixture(name)).unwrap();
        let (decoded, _) = read(kb);
        assert!(decoded.complete(), "{name}: {:?}", decoded.status);
        assert!(decoded.undecodable_macros.is_empty());
        assert!(decoded.opaque_settings.is_empty());
        assert_eq!(
            String::from_utf8(decoded.document.to_vil_bytes()).unwrap(),
            String::from_utf8(fixture_bytes(name)).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn every_domain_is_read_in_bounded_chunks() {
    let kb =
        SimKeyboard::from_document(Profile::named("corne-owner"), &fixture("corne.vil")).unwrap();
    let (_, t) = read(kb);
    let mut keymap = 0;
    let mut macros = 0;
    for request in t.requests() {
        match *request {
            ReadRequest::KeymapBuffer { offset, size } => {
                assert_eq!(usize::from(offset), keymap);
                assert!(size <= 28);
                keymap += usize::from(size);
            }
            ReadRequest::MacroBuffer { offset, size } => {
                assert_eq!(usize::from(offset), macros);
                macros += usize::from(size);
            }
            ReadRequest::Encoder { layer, index } => assert!(layer < 10 && index < 4),
            _ => {}
        }
    }
    assert_eq!(keymap, 10 * 8 * 7 * 2);
    assert_eq!(macros, 1583);
}

#[test]
fn an_undecodable_macro_keeps_its_bytes() {
    let mut kb =
        SimKeyboard::from_document(Profile::named("corne-owner"), &fixture("corne.vil")).unwrap();
    // Macro 0 begins with tap KC_QUOTE; action 0x09 does not exist.
    kb.state_mut().macros[1] = 0x09;
    let mut t = SimTransport::new(shared(kb));
    let probe = probe(&mut t, ReadLimits::default()).unwrap();
    let (reads, _) = read_domains(&mut t, &probe, ReadLimits::default()).unwrap();
    let DomainRead::Read { raw } = &reads[&Domain::Macros] else {
        panic!("macros were not read");
    };
    assert_eq!(raw[..3], [0x01, 0x09, 0x34]);
    let decoded = decode(&probe.report, &probe.shape, &reads);
    assert_eq!(decoded.undecodable_macros, [0]);
    assert!(matches!(
        decoded.status[&Domain::Macros],
        DomainStatus::Undecodable(_)
    ));
    assert!(!decoded.complete());
}

#[test]
fn unknown_keycodes_stay_numeric() {
    let mut kb =
        SimKeyboard::from_document(Profile::named("corne-owner"), &fixture("corne.vil")).unwrap();
    kb.set_keycode(0, 0, 1, 0x7f7f);
    let (decoded, _) = read(kb);
    assert_eq!(decoded.document.layout[0][0][1], Slot::Key(Keycode(0x7f7f)));
    let text = String::from_utf8(decoded.document.to_vil_bytes()).unwrap();
    let reloaded = Document::from_vil_bytes(text.as_bytes()).unwrap().0;
    assert_eq!(reloaded.layout[0][0][1], Slot::Key(Keycode(0x7f7f)));
}

#[test]
fn unknown_setting_ids_stay_opaque() {
    let mut profile = Profile::named("corne-owner");
    profile.capacity.settings.as_mut().unwrap().push(200);
    let mut kb = SimKeyboard::from_document(profile, &fixture("corne.vil")).unwrap();
    kb.state_mut().settings.insert(200, vec![0xab, 0xcd]);
    let (decoded, _) = read(kb);
    assert!(decoded.complete());
    let opaque = &decoded.opaque_settings[&200];
    assert_eq!(opaque.len(), 31);
    assert_eq!(opaque[..2], [0xab, 0xcd]);
    let settings = decoded.document.settings.as_ref().unwrap();
    assert!(settings.iter().all(|s| s.qsid != "200"));
    assert_eq!(settings.len(), 26);
}

#[test]
fn reduced_firmware_exports_vial_empty_sections() {
    let (decoded, t) = read(SimKeyboard::blank(Profile::named("crkbd-vial-reduced")));
    for domain in [
        Domain::Encoders,
        Domain::LayoutOptions,
        Domain::TapDance,
        Domain::Combo,
        Domain::KeyOverride,
        Domain::AltRepeatKey,
        Domain::Settings,
    ] {
        assert_eq!(
            decoded.status[&domain],
            DomainStatus::Unsupported,
            "{domain:?}"
        );
    }
    assert!(decoded.complete());
    // No disabled feature is queried entry by entry.
    assert!(t.requests().iter().all(|r| !matches!(
        r,
        ReadRequest::TapDance(_)
            | ReadRequest::Combo(_)
            | ReadRequest::KeyOverride(_)
            | ReadRequest::AltRepeatKey(_)
            | ReadRequest::SettingValue { .. }
            | ReadRequest::Encoder { .. }
            | ReadRequest::LayoutOptions
    )));
    // keyboard_comm.py 387-407 always writes every section: empty lists, an
    // empty settings object, one empty encoder list per layer and -1.
    let bytes = decoded.document.to_vil_bytes();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["encoder_layout"], serde_json::json!([[], [], [], []]));
    assert_eq!(json["layout_options"], -1);
    for key in ["tap_dance", "combo", "key_override", "alt_repeat_key"] {
        assert_eq!(json[key], serde_json::json!([]), "{key}");
    }
    assert_eq!(json["settings"], serde_json::json!({}));
    // Vile loads the export without a problem.
    let (reloaded, report) = Document::from_vil_bytes(&bytes).unwrap();
    assert!(report.canonical, "{:?}", report.warnings);
    assert_eq!(reloaded, decoded.document);
}
