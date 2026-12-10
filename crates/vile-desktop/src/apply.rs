//! Simulator setup and the app-wide write guard (`Writes`, `Notice`, `quit_or_restart_allowed`,
//! `wait_for_writes`) shared between the Apply sheet and window/app close handlers.
//!
//! Runtime device backend selection (`sim`, `VILE_REAL_HID`, release HID) lives in
//! [`crate::backend`].

use std::time::{Duration, Instant};

use gpui::{App, Global, SharedString};
use vile_app_core::guards::{WRITE_RUNNING_TEXT, WriteGuard};

/// The fixture the simulated Corne holds: an older revision of the open
/// layout, so a review has real changes.
pub const SIM_LAYOUT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/corne_v32.vil"
);

/// Gives the device thread the default simulator, never real HID. Used by off-screen screenshot
/// mode (`crate::screenshots`).
#[cfg(feature = "sim")]
pub fn install_simulator() {
    let spec = format!("corne-owner={SIM_LAYOUT}");
    vile_device::worker::install(Box::new(move || vile_apply::backend::sim(&spec)))
        .expect("simulator installs before the device thread starts");
}

/// The app-wide count of keyboard writes in progress.
#[derive(Clone, Default)]
pub struct Writes(pub WriteGuard);

impl Global for Writes {}

/// The latest refusal to show in the board's status line.
#[derive(Default)]
pub struct Notice(pub Option<SharedString>);

impl Global for Notice {}

/// Longest the app waits for a write when macOS terminates it anyway (Dock
/// Quit, logout). Covers the 30 s unlock hold (`vile_device::unlock::TIMEOUT`)
/// plus the writes and read-back that follow it.
pub const TERMINATE_WAIT: Duration = Duration::from_secs(90);

/// False while a keyboard write runs; then it also posts the refusal text.
pub fn quit_or_restart_allowed(cx: &mut App) -> bool {
    if cx.default_global::<Writes>().0.busy() {
        cx.set_global(Notice(Some(WRITE_RUNNING_TEXT.into())));
        cx.refresh_windows();
        false
    } else {
        true
    }
}

/// Blocks the main thread until no write runs, at most `limit`. For the
/// terminate path only, where GPUI cannot cancel. Returns true if idle.
pub fn wait_for_writes(guard: &WriteGuard, limit: Duration) -> bool {
    let start = Instant::now();
    while guard.busy() {
        if start.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}
