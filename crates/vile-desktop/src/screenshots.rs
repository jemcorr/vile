//! `vile-app --screenshots <dir>`: renders the shell offscreen with `tests/fixtures/corne.vil`
//! open, in light and dark at 1100×760, and writes `shell-<theme>.png`. Review aid, not a
//! pixel test. Must run on the process main thread (macOS platform), hence a binary flag.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyWindowHandle, AppContext as _, VisualTestAppContext, px, size};
use vile_app_core::app::AppModel;
use vile_app_core::settings::Settings;
use vile_session::Session;
use vile_ui::controls::Assets;

use crate::startup::PLATFORM;
use crate::views::Shell;

/// The fixture the screenshots show.
pub fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil")
}

/// A model with corne.vil open (read only) and the simulator's definition attached, so the
/// board has real geometry.
fn model() -> AppModel {
    let mut session = Session::new();
    session.open_path(&fixture()).expect("open corne.vil");
    match session
        .document()
        .cloned()
        .and_then(|doc| {
            let cache = vile_device::worker::refresh_definition(doc.clone())?;
            Ok((cache.board(&doc)?, cache.macro_capacity))
        })
        .and_then(|(board, cap)| session.attach_board(board, cap))
    {
        Ok(_) => {}
        Err(e) => eprintln!("geometry: {e}; using the matrix fallback"),
    }
    AppModel::with_session(session, PLATFORM, Settings::default())
}

/// Writes the screenshots into `dir`.
pub fn write(dir: &Path) {
    std::fs::create_dir_all(dir).expect("create output dir");
    crate::apply::install_simulator();
    let platform = gpui_platform::current_platform(false);
    let mut cx = VisualTestAppContext::with_asset_source(platform, Arc::new(Assets));
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = crate::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Light);
    });
    for (mode, name) in [
        (vile_ui::theme::ThemeMode::Light, "light"),
        (vile_ui::theme::ThemeMode::Dark, "dark"),
    ] {
        cx.update(|cx| vile_ui::theme::set_mode(cx, mode));
        let model = model();
        let window = cx
            .open_offscreen_window(size(px(1100.), px(760.)), |window, cx| {
                cx.new(|cx| Shell::new(model, window, cx))
            })
            .expect("open window");
        let any: AnyWindowHandle = window.into();
        cx.run_until_parked();
        cx.capture_screenshot(any).expect("layout capture");
        let path = dir.join(format!("shell-{name}.png"));
        cx.capture_screenshot(any)
            .expect("capture")
            .save(&path)
            .expect("write png");
        println!("wrote {}", path.display());
        cx.update_window(any, |_, window, _| window.remove_window())
            .expect("close window");
        cx.run_until_parked();
    }
}
