mod common;

use vile_core::{DiffBase, Editor, Pos, ops};

fn pos(row: usize, col: usize) -> Pos {
    Pos { row, col }
}

#[test]
fn a_keyboard_read_is_a_diff_base_that_survives_edits_and_saves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.vil");
    std::fs::write(&path, common::fixture_bytes("corne.vil")).unwrap();
    let (mut ed, _) = Editor::open(&path).unwrap();
    assert!(!ed.use_device_base(), "no keyboard read yet");
    assert_eq!(ed.diff_base(), DiffBase::Disk);

    // The keyboard holds F24 where the file holds its own key.
    let mut device = ed.doc().clone();
    let b = common::kc(&device, "KC_F24");
    ops::set_keys(&mut device, 0, &[pos(0, 1)], b).unwrap();
    ed.set_diff_base_device(device.clone());
    assert_eq!(ed.diff_base(), DiffBase::Device);
    assert_eq!(ed.base_doc(), &device);
    assert_eq!(ed.diff().len(), 1);
    assert!(!ed.is_dirty(), "the file itself is unchanged");

    // Making the file match the keyboard empties the comparison.
    ed.apply(|doc| ops::set_keys(doc, 0, &[pos(0, 1)], b))
        .unwrap();
    assert!(ed.diff().is_empty());
    assert!(ed.undo());
    assert_eq!(ed.diff().len(), 1);
    assert!(ed.redo());
    ed.save().unwrap();
    assert_eq!(ed.diff_base(), DiffBase::Device);
    assert!(ed.diff().is_empty());

    // Switching away keeps the read; switching back restores it.
    ed.set_diff_base_disk();
    assert_eq!(ed.base_doc(), ed.disk_doc());
    assert!(ed.use_device_base());
    assert_eq!(ed.device_doc(), Some(&device));
}

#[test]
fn a_document_opened_from_the_keyboard_has_no_file() {
    let device = common::load("corne.vil");
    let mut ed = Editor::new(device.clone(), None, None);
    ed.set_diff_base_device(device);
    assert!(ed.path().is_none());
    assert!(!ed.is_dirty());
    assert!(ed.diff().is_empty());
    assert!(matches!(ed.save(), Err(vile_core::SaveError::NoPath)));
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("from-keyboard.vil");
    ed.save_as(&target).unwrap();
    assert_eq!(
        std::fs::read(&target).unwrap(),
        common::fixture_bytes("corne.vil")
    );
    assert_eq!(ed.path(), Some(target.as_path()));
}

#[test]
fn a_document_with_no_file_is_clean_once_the_keyboard_holds_it() {
    let device = common::load("corne.vil");
    let mut ed = Editor::new(device.clone(), None, None);
    ed.set_diff_base_device(device.clone());
    let f24 = common::kc(&device, "KC_F24");
    ed.apply(|doc| ops::set_keys(doc, 5, &[pos(0, 1)], f24))
        .unwrap();
    assert!(ed.is_dirty(), "the keyboard does not hold the edit yet");

    // A read that still lacks the edit keeps it pending.
    ed.set_diff_base_device(device.clone());
    assert!(ed.is_dirty());

    // A read that holds the edit leaves nothing pending.
    let mut written = device.clone();
    ops::set_keys(&mut written, 5, &[pos(0, 1)], f24).unwrap();
    ed.set_diff_base_device(written);
    assert!(!ed.is_dirty());
    assert!(ed.diff().is_empty());

    // Undo brings back a difference from the keyboard.
    assert!(ed.undo());
    assert!(ed.is_dirty());
}

#[test]
fn a_file_stays_dirty_when_the_keyboard_holds_its_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.vil");
    std::fs::write(&path, common::fixture_bytes("corne.vil")).unwrap();
    let (mut ed, _) = Editor::open(&path).unwrap();
    let f24 = common::kc(ed.doc(), "KC_F24");
    ed.apply(|doc| ops::set_keys(doc, 5, &[pos(0, 1)], f24))
        .unwrap();
    ed.set_diff_base_device(ed.doc().clone());
    assert!(ed.diff().is_empty(), "the keyboard matches");
    assert!(ed.is_dirty(), "the file does not hold the edit");
}
