//! The shell over the headless model: toolbar state, undo reasons, the palette, the modal guard.

use std::path::PathBuf;

use gpui::{Entity, TestAppContext, VisualTestContext};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::modes::Mode;
use vile_app_core::registry::CommandId;
use vile_app_core::settings::Settings;
use vile_desktop::menus::{self, RunCommand};
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::{Shell, toolbar};
use vile_session::Session;

/// corne.vil copied into a fresh temp dir (tests/fixtures is never written).
fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("shell-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn mount<'a>(cx: &'a mut TestAppContext, tag: &str) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let path = fixture_copy(tag);
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
    });
    cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        session.open_path(&path).unwrap();
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    })
}

fn bar(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> toolbar::ToolbarState {
    shell.read_with(cx, |s, cx| toolbar::state(s.model(cx)))
}

fn dispatch(shell: &Entity<Shell>, cx: &mut VisualTestContext, cmd: Command) {
    shell.update_in(cx, |s, window, cx| s.dispatch(cmd, window, cx));
    cx.run_until_parked();
}

fn first_key(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    shell.read_with(cx, |s, cx| {
        // A key with a keycode on layer 0, so clearing it is a change.
        let view = s.model(cx).view().unwrap();
        view.layers[0]
            .iter()
            .find(|c| !c.label.is_empty())
            .unwrap()
            .id
            .clone()
    })
}

/// The palette shortcut as GPUI names it on this platform.
const PALETTE_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-k"
} else {
    "ctrl-k"
};

#[gpui::test]
fn toolbar_tracks_the_model(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "toolbar");
    let s = bar(&shell, cx);
    assert_eq!(s.file_name, "corne.vil");
    assert_eq!(s.count_text, "No changes");
    let reason = shell.read_with(cx, |s, cx| s.model(cx).reason(CommandId::Undo));
    assert!(!reason.is_empty());
    assert!(!s.undo.enabled());
    assert_eq!(s.undo.reason, reason);

    let id = first_key(&shell, cx);
    dispatch(&shell, cx, Command::ClickKey { id, toggle: false });
    dispatch(&shell, cx, Command::Run(CommandId::ClearKeys));
    let s = bar(&shell, cx);
    assert!(s.undo.enabled(), "undo still disabled: {}", s.undo.reason);
    assert_eq!(s.count_text, "1 change");
    assert!(s.dirty);
}

#[gpui::test]
fn palette_opens_on_its_shortcut_and_closes_on_escape(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "palette");
    shell.update_in(cx, |s, window, cx| window.focus(&s.board_focus.clone(), cx));
    cx.simulate_keystrokes(PALETTE_KEY);
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert!(s.palette_open());
        assert_eq!(s.model(cx).ui.mode, Mode::Palette);
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert!(!s.palette_open());
        assert!(s.overlays.is_empty());
        assert_eq!(s.model(cx).ui.mode, Mode::Normal);
    });
}

#[gpui::test]
fn menu_commands_are_blocked_behind_a_sheet(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "guard");
    let id = first_key(&shell, cx);
    dispatch(&shell, cx, Command::ClickKey { id, toggle: false });
    dispatch(&shell, cx, Command::OpenChanges);
    assert!(shell.read_with(cx, |s, cx| s.modal_open(cx)));
    assert!(!menus::modal_allows(&RunCommand {
        id: CommandId::ClearKeys
    }));
    shell.update_in(cx, |s, window, cx| window.focus(&s.board_focus.clone(), cx));
    cx.dispatch_action(RunCommand {
        id: CommandId::ClearKeys,
    });
    cx.run_until_parked();
    assert_eq!(bar(&shell, cx).count_text, "No changes");

    // The same action runs once the sheet is closed.
    dispatch(&shell, cx, Command::CloseReview);
    cx.dispatch_action(RunCommand {
        id: CommandId::ClearKeys,
    });
    cx.run_until_parked();
    assert_eq!(bar(&shell, cx).count_text, "1 change");
}

#[gpui::test]
fn palette_runs_a_command(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "palette-run");
    let id = first_key(&shell, cx);
    dispatch(&shell, cx, Command::ClickKey { id, toggle: false });
    dispatch(&shell, cx, Command::Run(CommandId::ClearKeys));
    assert_eq!(bar(&shell, cx).count_text, "1 change");
    shell.update_in(cx, |s, window, cx| window.focus(&s.board_focus.clone(), cx));
    cx.simulate_keystrokes(PALETTE_KEY);
    cx.simulate_input("Undo");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert!(!s.palette_open());
        assert_eq!(s.model(cx).ui.mode, Mode::Normal);
    });
    assert_eq!(bar(&shell, cx).count_text, "No changes");
}
