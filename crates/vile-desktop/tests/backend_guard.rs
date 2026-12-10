//! Ensures a debug build without `VILE_REAL_HID=1` never opens real HID hardware.

#[test]
fn debug_build_without_real_hid_cannot_open_real_hid() {
    assert!(
        std::env::var_os(vile_desktop::backend::REAL_HID_VAR).is_none(),
        "VILE_REAL_HID must never be set in agent/CI test runs"
    );
    assert!(
        std::env::var_os(vile_apply::backend::SIM_VAR).is_none(),
        "unexpected VILE_SIM in default backend_guard run"
    );

    let selection = vile_desktop::backend::install().expect("backend selection installs once");

    #[cfg(all(debug_assertions, not(feature = "sim")))]
    {
        use vile_desktop::backend::{DEBUG_NO_REAL_HID, Selection};
        assert_eq!(selection, Selection::Refuse(DEBUG_NO_REAL_HID));
        let err = vile_device::worker::list().expect_err("debug build without sim refuses HID");
        assert!(err.contains(DEBUG_NO_REAL_HID), "unexpected error: {err}");
    }

    #[cfg(all(debug_assertions, feature = "sim"))]
    {
        use vile_desktop::backend::Selection;
        assert!(
            matches!(selection, Selection::Sim(_)),
            "expected simulator selection, got {selection:?}"
        );
        let devices = vile_device::worker::list().expect("simulator lists cleanly");
        assert!(!devices.is_empty(), "default simulator exposes a keyboard");
        assert!(
            devices.iter().all(|d| d.path.starts_with("sim:")),
            "expected sim: device paths, got {devices:?}"
        );
    }
}
