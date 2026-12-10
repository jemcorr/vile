//! End-to-end integration tests for the keyboard picker, opening/comparing a keyboard, and
//! refreshing a layout's definition against the simulated worker thread (WP4.2).

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use vile_app_core::app::{AppModel, Command, PickerMode};
use vile_app_core::registry::CommandId;
use vile_app_core::settings::Settings;
use vile_desktop::menus;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::{Shell, toolbar};
use vile_session::Session;

fn install_two_keyboards() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne_v32.vil");
        let spec = format!("corne-owner={},crkbd-vial", fixture.display());
        vile_device::worker::install(Box::new(move || vile_apply::backend::sim(&spec)))
            .expect("simulator worker installs once");
    });
}

fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("kb-picker-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn mount(
    cx: &mut TestAppContext,
    file: Option<PathBuf>,
    run_start: bool,
) -> (Entity<Shell>, &mut VisualTestContext) {
    install_two_keyboards();
    cx.executor().allow_parking();
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
        menus::install_handlers(cx);
    });
    let (shell, vcx) = cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        if let Some(path) = file {
            session.open_path(&path).unwrap();
        }
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        let mut shell = Shell::new(model, window, cx);
        if run_start {
            shell.start(window, cx);
        }
        shell
    });
    vcx.run_until_parked();
    vcx.update(|window, _| window.refresh());
    vcx.run_until_parked();
    (shell, vcx)
}

fn dispatch(shell: &Entity<Shell>, cx: &mut VisualTestContext, cmd: Command) {
    shell.update_in(cx, |s, window, cx| s.dispatch(cmd, window, cx));
    cx.run_until_parked();
}

fn wait_until(
    shell: &Entity<Shell>,
    cx: &mut VisualTestContext,
    mut pred: impl FnMut(&AppModel) -> bool,
) {
    for _ in 0..400 {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        if shell.read_with(cx, |s, cx| pred(s.model(cx))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for async device worker result");
}

fn click_selector(cx: &mut VisualTestContext, sel: &str) {
    let leak: &'static str = Box::leak(sel.to_string().into_boxed_str());
    let at = cx
        .debug_bounds(leak)
        .unwrap_or_else(|| panic!("{sel} is drawn"))
        .center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

#[gpui::test]
fn open_from_keyboard_lists_and_reads_device(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, None, false);
    dispatch(&shell, cx, Command::Run(CommandId::OpenKeyboard));
    wait_until(&shell, cx, |m| {
        m.sheets
            .picker
            .as_ref()
            .is_some_and(|p| p.devices.is_some())
    });

    assert!(cx.debug_bounds("keyboard-picker-dialog").is_some());
    assert!(cx.debug_bounds("keyboard-picker-pick-0").is_some());
    assert!(cx.debug_bounds("keyboard-picker-pick-1").is_some());

    click_selector(cx, "keyboard-picker-pick-0");
    wait_until(&shell, cx, |m| !m.busy() && m.sheets.picker.is_none());

    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        let view = m.view().expect("keyboard view loaded");
        assert!(view.path.is_none());
        assert!(view.keyboard.is_some());
        assert!(view.board.is_some());
        let bar = toolbar::state(m);
        assert_eq!(bar.doc_type, "Read from keyboard");
        assert!(bar.keyboard_title.is_some());
    });
    assert!(cx.debug_bounds("keyboard-picker-dialog").is_none());
}

#[gpui::test]
fn compare_with_keyboard_refuses_other_uid_and_sets_device_diff(cx: &mut TestAppContext) {
    let path = fixture_copy("compare");
    let (shell, cx) = mount(cx, Some(path), true);
    wait_until(&shell, cx, |m| {
        !m.busy() && m.view().is_some_and(|v| v.board.is_some())
    });
    shell.read_with(cx, |s, cx| {
        assert!(!s.model(cx).toast_visible, "definition refresh succeeded");
    });

    dispatch(&shell, cx, Command::Run(CommandId::CompareKeyboard));
    wait_until(&shell, cx, |m| {
        m.sheets
            .picker
            .as_ref()
            .is_some_and(|p| p.devices.is_some())
    });

    // Device 0 matches corne.vil UID; Device 1 (crkbd-vial) has another UID and has no Pick button.
    assert!(cx.debug_bounds("keyboard-picker-row-0").is_some());
    assert!(cx.debug_bounds("keyboard-picker-row-1").is_some());
    assert!(cx.debug_bounds("keyboard-picker-pick-0").is_some());
    assert!(cx.debug_bounds("keyboard-picker-pick-1").is_none());

    click_selector(cx, "keyboard-picker-pick-0");
    wait_until(&shell, cx, |m| !m.busy() && m.sheets.picker.is_none());

    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        let view = m.view().expect("view stays open after compare");
        assert_eq!(view.diff_base, "device");
        let count = m.count_text();
        assert!(
            count.contains("vs keyboard") || count == "Matches keyboard",
            "unexpected compare count: {count}"
        );
    });
}

#[gpui::test]
fn refresh_cancel_and_escape_work_in_keyboard_picker(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, None, false);
    dispatch(&shell, cx, Command::Run(CommandId::OpenKeyboard));
    wait_until(&shell, cx, |m| {
        m.sheets
            .picker
            .as_ref()
            .is_some_and(|p| p.devices.is_some())
    });
    shell.read_with(cx, |s, cx| {
        assert_eq!(
            s.model(cx).sheets.picker.as_ref().map(|p| p.mode),
            Some(PickerMode::Open)
        );
    });

    click_selector(cx, "keyboard-picker-refresh");
    wait_until(&shell, cx, |m| {
        m.sheets
            .picker
            .as_ref()
            .is_some_and(|p| p.devices.is_some())
    });

    click_selector(cx, "keyboard-picker-cancel");
    shell.read_with(cx, |s, cx| assert!(s.model(cx).sheets.picker.is_none()));
    assert!(cx.debug_bounds("keyboard-picker-dialog").is_none());

    // Escape closes a reopened picker as well.
    dispatch(&shell, cx, Command::Run(CommandId::OpenKeyboard));
    wait_until(&shell, cx, |m| {
        m.sheets
            .picker
            .as_ref()
            .is_some_and(|p| p.devices.is_some())
    });
    assert!(cx.debug_bounds("keyboard-picker-dialog").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| assert!(s.model(cx).sheets.picker.is_none()));
    assert!(cx.debug_bounds("keyboard-picker-dialog").is_none());
}
