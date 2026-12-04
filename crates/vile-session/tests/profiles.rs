//! The app's device-first open, edit, save and compare on every simulator
//! profile. Every expected value comes from the profile's `capacity.json`
//! and its definition, not from the Corne.
mod common;

use std::collections::BTreeSet;

use vile_device::ReadLimits;
use vile_device::worker::read_selected;
use vile_session::{OpDto, Session};
use vile_sim::{Profile, SimBackend, SimKeyboard, shared};

#[test]
fn every_profile_opens_edits_saves_and_compares() {
    for name in Profile::names() {
        let profile = Profile::named(name);
        let cap = profile.capacity.clone();
        let shape = vile_core::geometry::definition_shape(
            &serde_json::from_slice(&profile.definition).unwrap(),
        )
        .unwrap();
        let mut kb = SimKeyboard::factory(profile);
        for (i, pair) in kb.state_mut().keymap.chunks_mut(2).enumerate() {
            pair.copy_from_slice(&(0x0004 + (i % 26) as u16).to_be_bytes());
        }
        let keyboard = shared(kb);
        let mut backend = SimBackend::new();
        let path = backend.add(keyboard.clone());

        let mut s = Session::new();
        let read = read_selected(&mut backend, &path, ReadLimits::default()).unwrap();
        let v = s.open_device_read(read).unwrap();
        assert_eq!(v.layer_count, usize::from(cap.layers), "{name}");
        assert_eq!(v.geometry_source, "device", "{name}");
        assert_eq!(
            v.macro_capacity,
            Some(usize::from(cap.macro_buffer_size)),
            "{name}"
        );
        assert!(v.warnings.is_empty(), "{name}: {:?}", v.warnings);
        assert!(v.diff.is_empty() && !v.dirty, "{name}");
        let board = v.board.as_ref().unwrap();
        assert!(!board.keys.is_empty(), "{name}");
        let ids: BTreeSet<&str> = board.keys.iter().map(|k| k.id.as_str()).collect();
        assert_eq!(ids.len(), board.keys.len(), "{name}: key ids are unique");
        for k in &board.keys {
            assert!(
                shape.keys.contains(&(k.row, k.col)),
                "{name}: {} is not a definition key",
                k.id
            );
        }
        assert_eq!(v.combos.len(), usize::from(cap.combo), "{name}");
        assert_eq!(v.tap_dances.len(), usize::from(cap.tap_dance), "{name}");
        assert_eq!(
            v.key_overrides.len(),
            usize::from(cap.key_override),
            "{name}"
        );
        assert_eq!(v.macros.len(), usize::from(cap.macro_count), "{name}");

        // Edit a visible key on the last layer, save, and compare the file
        // with the keyboard: one difference, at that key.
        let id = board.keys.last().unwrap().id.clone();
        let layer = v.layer_count - 1;
        let v = s
            .apply_op(OpDto::SetKeys {
                layer,
                keys: vec![id.clone()],
                keycode: "KC_F24".into(),
            })
            .unwrap();
        assert!(v.dirty, "{name}");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("layout.vil");
        s.save_as(&file).unwrap();
        let mut s = Session::new();
        s.open_path(&file).unwrap();
        let read = read_selected(&mut backend, &path, ReadLimits::default()).unwrap();
        let v = s.compare_device_read(read).unwrap();
        assert_eq!(v.diff.len(), 1, "{name}: {:?}", v.diff);
        assert_eq!(v.diff[0].new, "KC_F24", "{name}");
        let cell = v.layers[layer].iter().find(|c| c.id == id).unwrap();
        assert!(cell.changed, "{name}");
        assert!(
            keyboard
                .lock()
                .unwrap()
                .log()
                .iter()
                .all(vile_device::protocol::is_read_payload),
            "{name}: only reads"
        );
    }
}
