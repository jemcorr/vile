//! The app's device workflow against simulated keyboards: device-first open,
//! explicit selection, failed reads, comparison with a file and the
//! definition cache.
mod common;

use vile_core::Document;
use vile_device::worker::{DeviceRead, read_selected};
use vile_device::{DeviceBackend, ReadLimits};
use vile_session::{DeviceDto, Session};
use vile_sim::{Change, Fault, Profile, SharedKeyboard, SimBackend, SimKeyboard, shared};

fn corne() -> Document {
    Document::from_vil_bytes(&std::fs::read(common::fixture("corne.vil")).unwrap())
        .unwrap()
        .0
}

fn owner() -> SharedKeyboard {
    shared(SimKeyboard::from_document(Profile::named("corne-owner"), &corne()).unwrap())
}

fn read(backend: &mut SimBackend, path: &str) -> DeviceRead {
    read_selected(backend, path, ReadLimits::default()).unwrap()
}

/// Every request each keyboard received was a read.
fn only_reads(keyboards: &[&SharedKeyboard]) -> bool {
    keyboards.iter().all(|k| {
        k.lock()
            .unwrap()
            .log()
            .iter()
            .all(vile_device::protocol::is_read_payload)
    })
}

#[test]
fn a_keyboard_opens_without_a_file() {
    let keyboard = owner();
    let mut backend = SimBackend::new();
    let path = backend.add(keyboard.clone());
    let mut s = Session::new();
    let v = s.open_device_read(read(&mut backend, &path)).unwrap();
    assert_eq!(v.path, None);
    assert_eq!(v.diff_base, "device");
    assert!(v.diff.is_empty() && !v.dirty);
    assert_eq!(v.layer_count, 10);
    assert_eq!(v.geometry_source, "device");
    assert_eq!(v.board.as_ref().unwrap().keys.len(), 46);
    assert_eq!(v.macro_capacity, Some(1583));
    let keyboard_view = v.keyboard.as_ref().unwrap();
    assert_eq!(keyboard_view.product.as_deref(), Some("Corne v4"));
    assert_eq!(keyboard_view.path, path);
    assert_eq!(keyboard_view.uid, "5010774632021243529");
    assert!(keyboard_view.requests > 600);
    assert!(v.warnings.is_empty(), "{:?}", v.warnings);
    // Save as writes exactly what Vial would export.
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("corne.vil");
    let v = s.save_as(&target).unwrap();
    assert_eq!(v.diff_base, "device");
    assert_eq!(
        std::fs::read(&target).unwrap(),
        std::fs::read(common::fixture("corne.vil")).unwrap()
    );
    assert!(only_reads(&[&keyboard]));
}

#[test]
fn two_units_with_one_uid_are_both_listed_and_only_the_chosen_one_is_read() {
    let (a, b) = (owner(), owner());
    let mut backend = SimBackend::new();
    let path_a = backend.add(a.clone());
    let path_b = backend.add(b.clone());
    let devices: Vec<DeviceDto> = backend.list().unwrap().iter().map(Into::into).collect();
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].uid, devices[1].uid);
    assert_ne!(devices[0].path, devices[1].path);
    assert_ne!(devices[0].serial, devices[1].serial);
    let a_requests = a.lock().unwrap().log().len();
    let mut s = Session::new();
    let v = s.open_device_read(read(&mut backend, &path_b)).unwrap();
    assert_eq!(v.keyboard.unwrap().path, path_b);
    // The second listing sent `a` one more keyboard-id request, nothing else.
    let log = a.lock().unwrap().log().to_vec();
    assert_eq!(log.len(), a_requests + 1);
    assert!(
        log.iter()
            .all(|p| *p == vile_device::ReadRequest::Identify.payload())
    );
    assert_ne!(path_a, path_b);
    assert!(only_reads(&[&a, &b]));
}

#[test]
fn a_failed_or_inconsistent_read_leaves_the_session_unchanged() {
    let (_dir, file) = common::temp_copy("corne.vil");
    let mut s = Session::new();
    let before = s.open_path(&file).unwrap();
    let faults = [
        Fault::DisconnectAt { at: 300 },
        Fault::DropReply { at: 50 },
        Fault::Garble { at: 400, seed: 7 },
        // Between the first pass's keymap and the second's.
        Fault::ConcurrentWrite {
            at: 200,
            change: Change::Keycode {
                layer: 0,
                row: 0,
                col: 1,
                // KC_C where the file holds KC_B.
                code: 0x0006,
            },
        },
    ];
    for fault in faults {
        let keyboard = owner();
        keyboard.lock().unwrap().add_fault(fault.clone());
        let mut backend = SimBackend::new();
        let path = backend.add(keyboard.clone());
        let result = s.open_device_read(read(&mut backend, &path));
        let error = result.err().unwrap_or_else(|| panic!("{fault:?} opened"));
        assert!(error.contains("Corne v4"), "{fault:?}: {error}");
        assert_eq!(s.view().as_ref(), Some(&before), "{fault:?}");
        let keyboard = owner();
        keyboard.lock().unwrap().add_fault(fault.clone());
        let mut backend = SimBackend::new();
        let path = backend.add(keyboard.clone());
        s.compare_device_read(read(&mut backend, &path))
            .unwrap_err();
        assert_eq!(s.view().as_ref(), Some(&before), "{fault:?}");
        assert!(only_reads(&[&keyboard]));
    }
}

#[test]
fn a_file_compares_with_its_keyboard() {
    let (_dir, file) = common::temp_copy("corne.vil");
    let keyboard = owner();
    // The keyboard holds C (0x0006) where the file holds B.
    keyboard.lock().unwrap().set_keycode(0, 0, 1, 0x0006);
    let mut backend = SimBackend::new();
    let path = backend.add(keyboard.clone());
    let mut s = Session::new();
    s.open_path(&file).unwrap();
    let v = s.compare_device_read(read(&mut backend, &path)).unwrap();
    assert_eq!(v.diff_base, "device");
    assert_eq!(v.diff.len(), 1, "{:?}", v.diff);
    assert_eq!(v.diff[0].old, "KC_C");
    assert_eq!(v.diff[0].new, "KC_B");
    assert!(!v.dirty, "the file itself is unchanged");
    assert!(v.keyboard.is_some());
    let cell = v.layers[0].iter().find(|c| c.id == "r0c1").unwrap();
    assert!(cell.changed);
    assert_eq!(cell.previous, "KC_C");
    // Back to the last save and to the keyboard again.
    assert!(s.set_diff_base("disk").unwrap().diff.is_empty());
    assert_eq!(s.set_diff_base("device").unwrap().diff.len(), 1);
}

#[test]
fn a_keyboard_with_another_uid_is_not_compared() {
    let (_dir, file) = common::temp_copy("corne.vil");
    let other = shared(SimKeyboard::factory(Profile::named("crkbd-vial")));
    let mut backend = SimBackend::new();
    let path = backend.add(other);
    let mut s = Session::new();
    let before = s.open_path(&file).unwrap();
    let error = s
        .compare_device_read(read(&mut backend, &path))
        .unwrap_err();
    assert!(error.contains("not the open layout's keyboard"), "{error}");
    assert_eq!(s.view(), Some(before));
    assert!(
        s.set_diff_base("device")
            .unwrap_err()
            .contains("Read the keyboard first")
    );
}

#[test]
fn a_changed_definition_replaces_the_cache_and_says_so() {
    let cache_dir = tempfile::tempdir().unwrap();
    let keyboard = owner();
    let mut backend = SimBackend::new();
    let path = backend.add(keyboard);
    let mut s = Session::new();
    s.set_cache_dir(cache_dir.path().to_path_buf());

    // First read: the cache is written, and nothing is reported.
    let v = s.open_device_read(read(&mut backend, &path)).unwrap();
    assert!(v.warnings.is_empty(), "{:?}", v.warnings);
    let cache_file = cache_dir.path().join("5010774632021243529.json");
    let mut cached: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&cache_file).unwrap()).unwrap();
    let digest = cached["digest"].as_str().unwrap().to_string();
    assert_eq!(digest, v.keyboard.as_ref().unwrap().definition_digest);

    // Same UID, other definition: a cache from older firmware.
    cached["definition"]["name"] = "Corne (older build)".into();
    let older = serde_json::to_vec(&cached["definition"]).unwrap();
    cached["digest"] = vile_core::metadata::fingerprint(&older).into();
    std::fs::write(&cache_file, serde_json::to_vec(&cached).unwrap()).unwrap();

    let v = s.open_device_read(read(&mut backend, &path)).unwrap();
    assert!(
        v.warnings
            .iter()
            .any(|w| w.contains("definition changed since it was cached")),
        "{:?}",
        v.warnings
    );
    let cached: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&cache_file).unwrap()).unwrap();
    assert_eq!(cached["digest"], digest.as_str());
}

#[test]
fn a_keyboard_layout_written_back_has_nothing_pending() {
    let keyboard = owner();
    let mut backend = SimBackend::new();
    let path = backend.add(keyboard.clone());
    let mut s = Session::new();
    s.open_device_read(read(&mut backend, &path)).unwrap();
    let op =
        serde_json::from_str(r#"{"type":"setKeys","layer":5,"keys":["r0c1"],"keycode":"KC_F24"}"#)
            .unwrap();
    assert!(s.apply_op(op).unwrap().dirty);
    // What a verified write leaves on the keyboard (KC_F24 = 0x0073).
    keyboard.lock().unwrap().set_keycode(5, 0, 1, 0x0073);
    let v = s.compare_device_read(read(&mut backend, &path)).unwrap();
    assert!(v.diff.is_empty(), "{:?}", v.diff);
    assert!(!v.dirty, "the keyboard holds every edit");
}

#[test]
fn a_keyboard_whose_macro_buffer_is_marked_unfinished_says_so() {
    let keyboard = owner();
    {
        let mut kb = keyboard.lock().unwrap();
        let macros = &mut kb.state_mut().macros;
        let flag = macros.len() - 1;
        macros[flag] = 0xFF;
    }
    let mut backend = SimBackend::new();
    let path = backend.add(keyboard.clone());
    let mut s = Session::new();
    let v = s.open_device_read(read(&mut backend, &path)).unwrap();
    assert!(
        v.warnings
            .iter()
            .any(|w| w.starts_with("The keyboard plays no macro")),
        "{:?}",
        v.warnings
    );
}
