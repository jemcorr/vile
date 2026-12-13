//! The shell over the headless model: toolbar state, undo reasons, the palette, the modal guard.

use std::path::PathBuf;

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};
use vile_app_core::app::{AppModel, Command, Toast};
use vile_app_core::focus::RegionId;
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

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
    });
}

fn mount<'a>(cx: &'a mut TestAppContext, tag: &str) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let path = fixture_copy(tag);
    init(cx);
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
fn shell_keeps_shared_chrome_height_and_centers_at_1920(cx: &mut TestAppContext) {
    let (_, cx) = mount(cx, "chrome-bounds");
    for (width, content_width, inset) in [
        (640., 640., 0.),
        (899., 899., 0.),
        (900., 900., 0.),
        (1280., 1280., 0.),
        (2240., 1920., 160.),
    ] {
        cx.simulate_resize(size(px(width), px(820.)));
        cx.run_until_parked();

        let toolbar = cx.debug_bounds("toolbar").unwrap();
        let board_toggle = cx.debug_bounds("board-view-toggle").unwrap();
        let context = cx.debug_bounds("canvas-context").unwrap();
        let tabs = cx.debug_bounds("workspaces").unwrap();
        assert_eq!(toolbar.origin.x, px(inset));
        assert_eq!(toolbar.size, size(px(content_width), px(60.)));
        assert_eq!(board_toggle.size.height, px(40.));
        assert_eq!(context.origin.y, toolbar.bottom());
        assert_eq!(context.origin.x, toolbar.origin.x);
        assert_eq!(context.size, size(px(content_width), px(80.)));
        assert_eq!(tabs.size.height, px(40.));
        assert_eq!(tabs.origin.x, context.origin.x + px(24.));
    }
}

#[gpui::test]
fn empty_actions_wrap_when_their_buttons_cannot_fit_on_one_line(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let model = AppModel::with_session(Session::new(), PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    });
    cx.simulate_resize(size(px(640.), px(540.)));
    cx.run_until_parked();
    assert_eq!(
        cx.debug_bounds("empty-actions").unwrap().size.height,
        px(30.)
    );

    cx.simulate_resize(size(px(240.), px(540.)));
    cx.run_until_parked();
    let empty = cx.debug_bounds("empty-state").unwrap();
    let actions = cx.debug_bounds("empty-actions").unwrap();
    assert_eq!(actions.size.height, px(68.));
    assert!(actions.origin.x >= empty.origin.x);
    assert!(actions.right() <= empty.right());
}

#[gpui::test]
fn long_toast_wraps_above_the_window_edge_at_minimum_size(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "toast-bounds");
    cx.simulate_resize(size(px(640.), px(540.)));
    shell.update_in(cx, |s, _, cx| {
        s.state.update(cx, |st, cx| {
            st.model.toast = Some(Toast {
                text: "The keyboard layout was read from the device and opened for editing. "
                    .repeat(3),
                error: false,
                detail: String::new(),
                sticky: true,
                action: None,
                seq: 1,
            });
            st.model.toast_visible = true;
            cx.notify();
        });
    });
    cx.run_until_parked();

    let toast = cx.debug_bounds("toast-host").unwrap();
    let dismiss = cx.debug_bounds("toast-dismiss").unwrap();
    assert!(toast.size.height > px(48.));
    assert!(toast.size.width <= px(420.));
    assert_eq!(toast.right(), px(616.));
    assert_eq!(toast.bottom(), px(516.));
    assert!(dismiss.right() < toast.right());
    assert!(dismiss.bottom() < toast.bottom());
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

// vitest-skip: lib/regions.test.ts "entryPoint > board: uses the roving key with tabindex 0" GPUI board is one focusable canvas, not per-key DOM tabindex elements

/// vitest: App.test.ts "keyboard navigation fixes > removes the hidden toast's buttons from the Tab order"
#[gpui::test]
fn removes_hidden_toast_buttons_from_tab_order(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "toast-tab-order");
    assert!(cx.debug_bounds("toast-host").is_none());
    shell.read_with(cx, |s, cx| {
        assert!(!s.model(cx).regions.visible().contains(&RegionId::Toast));
    });

    shell.update_in(cx, |s, _, cx| {
        s.state.update(cx, |st, cx| {
            st.model.toast = Some(Toast {
                text: "Updated".into(),
                error: false,
                detail: String::new(),
                sticky: false,
                action: None,
                seq: 1,
            });
            st.model.toast_visible = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("toast-host").is_some());
    assert!(cx.debug_bounds("toast-dismiss").is_none());
    shell.read_with(cx, |s, cx| {
        assert!(!s.model(cx).regions.visible().contains(&RegionId::Toast));
    });

    shell.update_in(cx, |s, _, cx| {
        s.state.update(cx, |st, cx| {
            st.model.toast = Some(Toast {
                text: "Read failed".into(),
                error: true,
                detail: String::new(),
                sticky: true,
                action: None,
                seq: 2,
            });
            st.model.toast_visible = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("toast-host").is_some());
    assert!(cx.debug_bounds("toast-dismiss").is_some());
    shell.read_with(cx, |s, cx| {
        assert!(s.model(cx).regions.visible().contains(&RegionId::Toast));
    });

    dispatch(&shell, cx, Command::DismissToast);
    assert!(cx.debug_bounds("toast-host").is_none());
    assert!(cx.debug_bounds("toast-dismiss").is_none());
    shell.read_with(cx, |s, cx| {
        assert!(!s.model(cx).regions.visible().contains(&RegionId::Toast));
    });
}

/// vitest: App.test.ts "desktop editing workflow > keeps selection through board controls, drag, and canceled background gestures"
#[gpui::test]
fn keeps_selection_through_board_controls_drag_and_canceled_background_gestures(
    cx: &mut TestAppContext,
) {
    let (shell, cx) = mount(cx, "blank-chrome");
    let id = first_key(&shell, cx);
    dispatch(
        &shell,
        cx,
        Command::ClickKey {
            id: id.clone(),
            toggle: false,
        },
    );
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).ui.selection, vec![id.clone()])
    });

    let control = cx
        .debug_bounds("workspace-keymap")
        .expect("workspace-keymap")
        .center();
    cx.simulate_mouse_down(control, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(control, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).ui.selection, vec![id.clone()])
    });

    let spacer = cx
        .debug_bounds("toolbar-spacer")
        .expect("toolbar-spacer")
        .center();
    cx.simulate_mouse_down(spacer, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        gpui::point(spacer.x + px(30.), spacer.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(
        gpui::point(spacer.x + px(30.), spacer.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).ui.selection, vec![id.clone()])
    });

    cx.simulate_mouse_down(spacer, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_down(spacer, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(spacer, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).ui.selection, vec![id.clone()])
    });

    cx.simulate_mouse_down(spacer, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(
        gpui::point(spacer.x + px(20.), spacer.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).ui.selection, vec![id.clone()])
    });

    cx.simulate_mouse_down(spacer, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(spacer, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| assert!(s.model(cx).ui.selection.is_empty()));
}

#[gpui::test]
fn region_cycle_inspector_entry_picker_escape_and_changes_dot(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "regions-and-escape");
    assert!(cx.debug_bounds("changes-dot").is_some());

    dispatch(&shell, cx, Command::Menu(CommandId::NextRegion));
    shell.update_in(cx, |s, window, cx| {
        assert_eq!(s.model(cx).regions.current(), Some(RegionId::Inspector));
        assert!(s.inspector.read(cx).entry_focus().is_focused(window));
    });

    dispatch(&shell, cx, Command::Menu(CommandId::NextRegion));
    dispatch(&shell, cx, Command::Menu(CommandId::NextRegion));
    dispatch(&shell, cx, Command::Menu(CommandId::NextRegion));
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).regions.current(), Some(RegionId::Workspaces));
    });

    dispatch(&shell, cx, Command::Menu(CommandId::NextRegion));
    dispatch(&shell, cx, Command::Menu(CommandId::NextRegion));
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).regions.current(), Some(RegionId::Board));
    });

    let id = first_key(&shell, cx);
    dispatch(&shell, cx, Command::ClickKey { id, toggle: false });
    shell.update_in(cx, |s, window, cx| {
        s.picker.update(cx, |p, cx| p.open_basic(window, cx));
        window.focus(&s.board_focus.clone(), cx);
    });
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| assert!(s.picker.read(cx).is_open()));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| assert!(!s.picker.read(cx).is_open()));
}
