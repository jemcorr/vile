//! Enumeration and explicit selection against simulated keyboards.
use vile_core::Document;
use vile_device::protocol::ReadRequest;
use vile_device::{DeviceBackend, ReadLimits, read_matching_with, read_snapshot, select};
use vile_sim::{Fault, Profile, SharedKeyboard, SimBackend, SimKeyboard, shared};

fn corne() -> Document {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/corne.vil"
    );
    Document::from_vil_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .0
}

fn owner() -> SharedKeyboard {
    shared(SimKeyboard::from_document(Profile::named("corne-owner"), &corne()).unwrap())
}

/// True when the keyboard received only keyboard-id requests.
fn only_identified(keyboard: &SharedKeyboard) -> bool {
    let kb = keyboard.lock().unwrap();
    !kb.log().is_empty()
        && kb
            .log()
            .iter()
            .all(|p| *p == ReadRequest::Identify.payload())
}

#[test]
fn two_keyboards_with_one_uid_are_listed_and_neither_is_read_unselected() {
    let (a, b) = (owner(), owner());
    let mut backend = SimBackend::new();
    let path_a = backend.add(a.clone());
    let path_b = backend.add(b.clone());
    let devices = backend.list().unwrap();
    assert_eq!(devices.len(), 2);
    assert!(devices.iter().all(|d| d.usable()));
    assert_eq!(devices[0].uid, devices[1].uid);
    assert_eq!(devices[0].product.as_deref(), Some("Corne v4"));
    assert!(only_identified(&a) && only_identified(&b));

    let error = select(&devices, None).unwrap_err();
    assert!(error.contains("--path"), "{error}");
    assert!(error.contains(&path_a) && error.contains(&path_b));
    // The app's Refresh definition refuses as before.
    assert_eq!(
        read_matching_with(&mut backend, &corne()).unwrap_err(),
        "Multiple keyboards have this UID; connect only the target keyboard"
    );
    assert!(only_identified(&a) && only_identified(&b));

    // An explicit path reads that keyboard only.
    let device = select(&devices, Some(&path_b)).unwrap();
    let mut transport = backend.open(&device.path).unwrap();
    let snapshot = read_snapshot(
        &mut *transport,
        device.connection(backend.name()),
        ReadLimits::default(),
    )
    .unwrap();
    assert!(snapshot.is_baseline());
    assert_eq!(snapshot.connection.path.as_deref(), Some(path_b.as_str()));
    assert!(only_identified(&a));
    assert!(!only_identified(&b));
}

#[test]
fn refresh_definition_reads_only_the_matching_keyboard() {
    let other = shared(SimKeyboard::blank(Profile::named("crkbd-vial")));
    let target = owner();
    let mut backend = SimBackend::new();
    backend.add(other.clone());
    backend.add(target.clone());
    let cache = read_matching_with(&mut backend, &corne()).unwrap();
    assert_eq!(cache.macro_capacity, Some(1583));
    assert!(only_identified(&other));
    assert!(!only_identified(&target));
}

#[test]
fn refresh_definition_keeps_its_errors() {
    let mut backend = SimBackend::new();
    assert_eq!(
        read_matching_with(&mut backend, &corne()).unwrap_err(),
        "No matching Vial keyboard is connected"
    );
    backend.add(shared(SimKeyboard::blank(Profile::named("crkbd-vial"))));
    assert_eq!(
        read_matching_with(&mut backend, &corne()).unwrap_err(),
        "Connected keyboard UID does not match the file"
    );
}

#[test]
fn a_keyboard_that_fails_to_identify_is_listed_with_its_error() {
    let broken = owner();
    broken
        .lock()
        .unwrap()
        .add_fault(Fault::DisconnectAt { at: 1 });
    let mut backend = SimBackend::new();
    let path = backend.add(broken);
    let devices = backend.list().unwrap();
    assert_eq!(
        devices[0].error.as_deref(),
        Some("the keyboard disconnected")
    );
    assert_eq!(devices[0].uid, None);
    let error = select(&devices, Some(&path)).unwrap_err();
    assert!(error.contains("disconnected"), "{error}");
    assert_eq!(
        select(&devices, None).unwrap_err(),
        "the keyboard disconnected"
    );
}

#[test]
fn a_single_keyboard_is_selected_without_a_path() {
    let mut backend = SimBackend::new();
    let path = backend.add(owner());
    let devices = backend.list().unwrap();
    assert_eq!(select(&devices, None).unwrap().path, path);
    assert_eq!(
        select(&devices, Some("sim:9")).unwrap_err(),
        "No Vial keyboard at sim:9"
    );
    assert!(backend.open("sim:9").is_err());
    assert_eq!(
        select(&[], None).unwrap_err(),
        "No Vial keyboard is connected"
    );
}

#[test]
fn descriptors_serialize_the_uid_as_a_string() {
    let mut backend = SimBackend::new();
    backend.add(owner());
    let json = serde_json::to_value(backend.list().unwrap()).unwrap();
    assert_eq!(json[0]["uid"], "5010774632021243529");
    assert_eq!(json[0]["error"], serde_json::Value::Null);
}

#[test]
fn the_device_thread_reads_only_the_selected_unit() {
    use vile_device::worker::read_selected;
    let (a, b) = (owner(), owner());
    let mut backend = SimBackend::new();
    backend.add(a.clone());
    let path_b = backend.add(b.clone());
    let read = read_selected(&mut backend, &path_b, ReadLimits::default()).unwrap();
    assert_eq!(read.device.path, path_b);
    assert!(read.snapshot.unwrap().is_baseline());
    assert!(read.only_reads);
    // One listing request per unit, then the read itself.
    assert!(read.requests > 600, "{}", read.requests);
    assert!(only_identified(&a));
    assert!(
        read_selected(&mut backend, "sim:9", ReadLimits::default())
            .unwrap_err()
            .contains("No Vial keyboard at sim:9")
    );
}

#[test]
fn a_disconnect_during_a_selected_read_yields_no_snapshot() {
    use vile_device::worker::read_selected;
    let keyboard = owner();
    let mut backend = SimBackend::new();
    let path = backend.add(keyboard.clone());
    // The listing sends request 0; the read's 100th request disconnects.
    keyboard
        .lock()
        .unwrap()
        .add_fault(Fault::DisconnectAt { at: 100 });
    let read = read_selected(&mut backend, &path, ReadLimits::default()).unwrap();
    let error = read.snapshot.unwrap_err();
    assert!(error.contains("disconnected"), "{error}");
    assert!(read.only_reads);
}
