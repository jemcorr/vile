//! Shared fixtures for the app model tests.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use vile_app_core::app::{AppModel, Command, Effect, KeyTarget, Timer};
use vile_app_core::registry::KeyLike;
use vile_app_core::settings::Settings;
use vile_session::Session;

/// A fixture under the repo's `tests/fixtures`.
pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

/// A fresh copy of a fixture in its own temporary directory, so saves never touch the fixture.
pub fn temp_copy(name: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "vile-app-core-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::copy(fixture(name), &path).unwrap();
    path
}

/// A model on macOS with `corne.vil` (a temporary copy) open.
pub fn corne() -> AppModel {
    let mut session = Session::new();
    session.open_path(&temp_copy("corne.vil")).unwrap();
    AppModel::with_session(session, "MacIntel", Settings::default())
}

/// A model with no document.
pub fn empty() -> AppModel {
    AppModel::new("MacIntel", Settings::default())
}

/// A key press.
pub fn key(name: &str) -> KeyLike {
    KeyLike {
        key: name.into(),
        ctrl_key: false,
        meta_key: false,
        shift_key: false,
        alt_key: false,
    }
}

/// A key press with Cmd (the primary modifier on macOS).
pub fn cmd(name: &str) -> KeyLike {
    KeyLike {
        meta_key: true,
        ..key(name)
    }
}

/// Presses a key on the board.
pub fn press(m: &mut AppModel, k: KeyLike) -> Vec<Effect> {
    m.dispatch(Command::Key {
        key: k,
        target: KeyTarget::Board,
    })
}

/// The request id of the first effect matching `pick`.
pub fn request_of(effects: &[Effect], pick: impl Fn(&Effect) -> Option<u64>) -> u64 {
    effects
        .iter()
        .find_map(pick)
        .unwrap_or_else(|| panic!("no matching effect in {effects:?}"))
}

/// The timers the effects start.
pub fn timers(effects: &[Effect]) -> Vec<(Timer, u64)> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::StartTimer { timer, ms } => Some((*timer, *ms)),
            _ => None,
        })
        .collect()
}

/// The current toast text, or "".
pub fn message(m: &AppModel) -> String {
    m.toast.as_ref().map(|t| t.text.clone()).unwrap_or_default()
}

/// The index and id of the first key on layer 0 that holds a real keycode.
pub fn bound_key(m: &AppModel) -> (usize, String) {
    let v = m.view().unwrap();
    v.layers[0]
        .iter()
        .enumerate()
        .find(|(_, c)| c.wire != "KC_NO" && c.wire != "KC_TRNS")
        .map(|(i, c)| (i, c.id.clone()))
        .unwrap()
}
