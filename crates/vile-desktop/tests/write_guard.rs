//! Verifies that holding `Writes` shares state with `AppModel` and holds window close,
//! `CloseWindow` (⌘W), `Quit` (⌘Q / Quit menu), and `Restart` (F1).

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Entity, SharedString, TestAppContext, VisualTestContext};
use vile_app_core::app::AppModel;
use vile_app_core::guards::WRITE_RUNNING_TEXT;
use vile_app_core::settings::Settings;
use vile_desktop::apply::{Notice, Writes};
use vile_desktop::menus::{self, CloseWindow};
use vile_desktop::startup::{self, PLATFORM};
use vile_desktop::views::Shell;
use vile_desktop::{Quit, Restart};
use vile_session::Session;

fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("write-guard-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn mount(cx: &mut TestAppContext, path: PathBuf) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
        menus::install_handlers(cx);
    });
    let (shell, vcx) = cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        session.open_path(&path).unwrap();
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    });
    vcx.run_until_parked();
    (shell, vcx)
}

fn notice(cx: &VisualTestContext) -> Option<SharedString> {
    cx.read_global::<Notice, _>(|n, _| n.0.clone())
}

#[gpui::test]
fn write_guard_holds_close_quit_restart_and_shares_model_state(cx: &mut TestAppContext) {
    let restarts = Rc::new(Cell::new(0));
    let counter = restarts.clone();
    cx.update(|cx| {
        cx.on_app_restart(move |_| counter.set(counter.get() + 1))
            .detach();
    });

    let (shell, vcx) = mount(cx, fixture_copy("shared"));
    let token = vcx.read_global::<Writes, _>(|w, _| w.0.begin());

    shell.read_with(vcx, |s, cx| {
        assert!(
            s.model(cx).writing(),
            "Shell::new must share the Writes guard with AppModel"
        );
    });

    assert!(
        !vcx.simulate_close(),
        "window close button refused during write"
    );
    assert_eq!(notice(vcx).as_deref(), Some(WRITE_RUNNING_TEXT));

    vcx.update(|_, cx| cx.set_global(Notice::default()));
    vcx.dispatch_action(CloseWindow);
    assert_eq!(notice(vcx).as_deref(), Some(WRITE_RUNNING_TEXT));
    shell.read_with(vcx, |s, cx| {
        assert!(
            s.model(cx).sheets.unsaved.is_none(),
            "CloseWindow must not open unsaved sheet while held by write guard"
        );
    });

    vcx.update(|_, cx| cx.set_global(Notice::default()));
    vcx.dispatch_action(Quit);
    assert_eq!(notice(vcx).as_deref(), Some(WRITE_RUNNING_TEXT));

    vcx.update(|_, cx| cx.set_global(Notice::default()));
    vcx.dispatch_action(Restart);
    assert_eq!(restarts.get(), 0, "restart refused during write");
    assert_eq!(notice(vcx).as_deref(), Some(WRITE_RUNNING_TEXT));

    drop(token);
    shell.read_with(vcx, |s, cx| {
        assert!(!s.model(cx).writing());
    });
    vcx.dispatch_action(Restart);
    assert_eq!(restarts.get(), 1, "restart runs once write completes");
    vcx.dispatch_action(CloseWindow);
    vcx.run_until_parked();
    assert!(
        cx.windows().is_empty(),
        "window closes once write completes"
    );
}
