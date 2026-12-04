//! Native firmware harness (layer 3 of the device test plan in
//! docs/vial-replacement-roadmap.md): vial-qmk's own `via.c`, `vial.c`,
//! `dynamic_keymap.c`, `qmk_settings.c` and EEPROM layer, built for the host
//! by `build.rs` and driven through `FirmwareTransport`, a
//! `vile_device::ReadTransport` and `vile_device::write::WriteTransport`.
//!
//! Test-only. This crate links GPL-2.0-or-later vial-qmk code, so every
//! binary that contains it is a combined work under the GPL. Neither the app
//! nor a release build of the CLI may depend on it.
//!
//! Only `ReadRequest` payloads and allowlisted `WriteRequest` payloads reach
//! `raw_hid_receive` from vile; writes run through vial-qmk's own handlers
//! (M3). The configuration is seeded through the firmware's own storage
//! functions (`dynamic_keymap_set_*`, `via_set_layout_options`,
//! `qmk_settings_set`), never through a HID request.
//!
//! # Build
//!
//! `tools/fetch-vial-qmk.sh` fetches vial-qmk at the commit pinned in
//! `build.rs` into the git-ignored `.cache/`. `build.rs` compiles it with
//! `cc` once per profile in [`PROFILES`], embeds that profile's vile-sim
//! `vial.json` with vial-qmk's own `util/vial_generate_definition.py`, and
//! links a shared library per profile. The crate loads each library with
//! `libloading`, so the firmware globals of two profiles never meet. Without
//! the sources, python3, or on Windows, the crate builds empty, warns, and
//! its tests skip; with `VILE_FW_REQUIRED=1` they fail instead.
//!
//! Profiles:
//!
//! - `corne-owner`: the owner's `crkbd/rev4_1/standard` build with the
//!   `vial` keymap (tap dance, combos, key overrides, alt repeat, QMK
//!   settings, encoders, VialRGB flag).
//! - `crkbd-vial-reduced`: the stock 8x6 crkbd definition on an ATmega32U4
//!   store (1024 bytes, 4 layers), with combos, tap dance, key overrides,
//!   alt repeat (`REPEAT_KEY_ENABLE`), QMK settings, encoders and lighting
//!   off.
//! - `corne-owner-ext` and `corne-owner-ext-chained`: corne-owner plus the
//!   M2 vendor-extension experiment (`harness/vendor_ext.c`), the second on
//!   a keyboard that already overrides `raw_hid_receive_kb`
//!   (`harness/keyboard_override.c`). Experimental firmware code, never
//!   shipped; only [`Firmware::exchange_experimental`] sends its packets.
//!
//! Upstream sources compiled unmodified: `quantum/via.c`, `vial.c`,
//! `dynamic_keymap.c`, `qmk_settings.c` (corne-owner only), `eeconfig.c`, `keycode_config.c`,
//! `bitwise.c`, `keymap_introspection.c`, `nvm/eeprom/nvm_dynamic_keymap.c`,
//! `nvm_via.c`, `nvm_eeconfig.c`, `platforms/timer.c`, and QMK's host test
//! backends `platforms/test/eeprom.c` (in-memory store) and
//! `platforms/test/timer.c` (virtual clock).
//!
//! Vile-owned files in `harness/`: `<profile>/config.h` (each profile's
//! build configuration, each value cited), `keymap.c` (every layer KC_NO),
//! `version.h`, `harness_keyboard.h` and `shim.c`. The feature seeders in
//! `shim.c` report an error for a feature the profile is built without.
//!
//! # Stubs
//!
//! `shim.c` replaces only code outside the protocol layer; no stub decodes
//! or answers a protocol command:
//!
//! - `raw_hid_send`: captures the reply buffer.
//! - `matrix_is_on`, `matrix_get_row`: an injectable switch state.
//! - `bootloader_jump`, `action_exec`, `register_code16`,
//!   `unregister_code16`, `send_string`, `send_string_with_delay`: counted,
//!   no effect (key output and reboot).
//! - `clear_keyboard`, `process_tap_dance_action_on_dance_finished`,
//!   `get_chordal_hold_default`, `is_flow_tap_key`, `set_autoshift_timeout`:
//!   key-processing hooks, no effect.
//! - `default_layer_state` and the eight `mk_*` mouse-key tunables: plain
//!   variables (their owners, `action_layer.c` and `mousekey.c`, pull in the
//!   HID report path).
//!
//! # Configuration differences from the owner's board
//!
//! - VialRGB: `VIALRGB_ENABLE` is defined for `vial.c` only, so the identify
//!   reply carries the VialRGB flag. `via.c` is built without it, because
//!   `vialrgb.c` needs the RGB Matrix stack; lighting commands therefore
//!   answer `id_unhandled` here. Vile reads no lighting.
//! - Revision: the board's revision is unknown. Its serial `vial:f64c2b3c`
//!   is a constant in vial-qmk's `builddefs/build_vial.mk`, not a commit.
//! - The flash keymap is all KC_NO, not the owner's; tests seed the stored
//!   configuration instead, or compare with `SimKeyboard::factory`.
#[cfg(not(vile_fw_unavailable))]
mod harness;
#[cfg(not(vile_fw_unavailable))]
pub use harness::{Firmware, FirmwareTransport, Stored, WaitHook, experimental_payload_allowed};

/// The vile-sim profiles the harness is built for, one shared library each;
/// see `harness/<profile>/config.h` and `PROFILES` in `build.rs`.
pub const PROFILES: &[&str] = &[
    "corne-owner",
    "crkbd-vial-reduced",
    "corne-owner-ext",
    "corne-owner-ext-chained",
    "bdn9-rev2",
    "southpaw-fullsize",
    "elora",
    "bigbae",
    "winry315",
];

/// The profiles that model a keyboard, as opposed to a test-only firmware
/// experiment: `tests/boards.rs` runs every read and write suite on each.
/// Each has a vile-sim profile of the same name.
pub const BOARDS: &[&str] = &[
    "corne-owner",
    "crkbd-vial-reduced",
    "bdn9-rev2",
    "southpaw-fullsize",
    "elora",
    "bigbae",
    "winry315",
];

/// Why the harness is not built, or None when it is.
pub fn unavailable() -> Option<&'static str> {
    #[cfg(vile_fw_unavailable)]
    {
        Some(env!("VILE_FW_UNAVAILABLE"))
    }
    #[cfg(not(vile_fw_unavailable))]
    {
        None
    }
}

/// The vial-qmk revision the harness is built from.
pub fn source_commit() -> Option<&'static str> {
    option_env!("VILE_FW_COMMIT")
}
