//! The type-a-keycode dialog, the key context menu and focus reporting. Ported from the
//! "explicit keycode completion" cases of `app/src/components/interactions.test.ts`; the hits
//! come from corne.vil's real catalog instead of mocks.

use std::path::PathBuf;

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};
use vile_app_core::app::{AppModel, Command, MenuKind};
use vile_app_core::focus::RegionId;
use vile_app_core::modes::Mode;
use vile_app_core::settings::Settings;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_session::Session;

/// Ctrl+Tab is Ctrl on every platform.
const CYCLE_NEXT: &str = "ctrl-tab";

/// corne.vil copied into a fresh temp dir (tests/fixtures is never written).
fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("keycode-dialog-{tag}"));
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
        let b =
            vile_desktop::menus::bindings(vile_desktop::menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
    });
    let (shell, vcx) = cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        session.open_path(&path).unwrap();
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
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

/// The id of a key on layer 0 that has a keycode.
fn a_key(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    shell.read_with(cx, |s, cx| {
        let v = s.model(cx).view().unwrap();
        v.layers[0]
            .iter()
            .find(|c| !c.label.is_empty())
            .unwrap()
            .id
            .clone()
    })
}

fn wire(shell: &Entity<Shell>, cx: &mut VisualTestContext, id: &str) -> String {
    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        let v = m.view().unwrap();
        let cell = v.layers[m.ui.layer].iter().find(|c| c.id == id).unwrap();
        cell.wire.clone()
    })
}

fn mode(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Mode {
    shell.read_with(cx, |s, cx| s.model(cx).ui.mode)
}

fn open_dialog(shell: &Entity<Shell>, cx: &mut VisualTestContext, id: &str) {
    dispatch(shell, cx, Command::EditKey(id.into()));
    assert_eq!(mode(shell, cx), Mode::Insert);
    assert!(cx.debug_bounds("keycode-dialog").is_some());
}

fn core(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> vile_app_core::picker::KeycodeInput {
    shell.read_with(cx, |s, cx| {
        s.keycode_overlay.dialog().unwrap().read(cx).core.clone()
    })
}

fn resolve(
    shell: &Entity<Shell>,
    cx: &mut VisualTestContext,
    text: &str,
) -> Result<String, String> {
    shell.read_with(cx, |s, cx| s.model(cx).session().resolve_keycode(text))
}

fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

fn key(cx: &mut VisualTestContext, k: &str) {
    cx.simulate_keystrokes(k);
    cx.run_until_parked();
}

#[gpui::test]
fn results_shrink_in_short_windows_and_reveal_the_active_hit(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "compact-hits");
    cx.simulate_resize(size(px(640.), px(540.)));
    let id = a_key(&shell, cx);
    open_dialog(&shell, cx, &id);
    type_text(cx, "kc_");
    let panel = cx.debug_bounds("overlay-panel").expect("panel");
    let hits = cx.debug_bounds("keycode-hits").expect("results");
    let count = core(&shell, cx).hits.len();
    assert_eq!(panel.size.width, px(610.));
    assert_eq!(hits.size.height, px(216.));
    assert!(count >= 11);
    for _ in 1..count {
        key(cx, "down");
    }
    let last = cx
        .debug_bounds(Box::leak(
            format!("keycode-hit-{}", count - 1).into_boxed_str(),
        ))
        .expect("last result");
    assert_eq!(core(&shell, cx).active, count - 1);
    assert!(last.top() >= hits.top() && last.bottom() <= hits.bottom());
    cx.simulate_resize(size(px(1100.), px(760.)));
    let hits = cx.debug_bounds("keycode-hits").expect("results");
    assert_eq!(hits.size.height, px(264.));
}

/// vitest: components/interactions.test.ts "explicit keycode completion > assigns the highlighted (first) suggestion when typed input is not a keycode"
#[gpui::test]
fn first_suggestion_is_assigned_when_the_text_is_not_a_keycode(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "first");
    let id = a_key(&shell, cx);
    open_dialog(&shell, cx, &id);
    type_text(cx, "escpe");
    let c = core(&shell, cx);
    assert_eq!(c.text, "escpe");
    assert!(resolve(&shell, cx, "escpe").is_err());
    let first = c.hits[0].insert.clone();
    assert_eq!(c.rows()[0].name, c.hits[0].name);
    assert!(c.rows()[0].active);
    let expected = resolve(&shell, cx, &first).unwrap();
    key(cx, "enter");
    assert_eq!(wire(&shell, cx, &id), expected);
    assert_eq!(mode(&shell, cx), Mode::Normal);
    assert!(cx.debug_bounds("keycode-dialog").is_none());
}

/// vitest: components/interactions.test.ts "explicit keycode completion > assigns the hit the arrows chose, and typed keycodes before an unmoved highlight"
#[gpui::test]
fn arrows_choose_the_hit_and_typed_keycodes_win_otherwise(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "arrows");
    let id = a_key(&shell, cx);
    open_dialog(&shell, cx, &id);
    type_text(cx, "KC_A");
    let c = core(&shell, cx);
    assert!(c.hits.len() >= 2, "{:?}", c.hits);
    let second = c.hits[1].insert.clone();
    assert_ne!(second, "KC_A");
    // The typed text is a keycode; the first hit does not replace it.
    key(cx, "enter");
    assert_eq!(wire(&shell, cx, &id), "KC_A");
    // Once the arrows move the highlight, Enter takes it.
    open_dialog(&shell, cx, &id);
    type_text(cx, "KC_A");
    key(cx, "down");
    key(cx, "up");
    key(cx, "down");
    assert_eq!(core(&shell, cx).active, 1);
    let expected = resolve(&shell, cx, &second).unwrap();
    key(cx, "enter");
    assert_eq!(wire(&shell, cx, &id), expected);
}

/// vitest: components/interactions.test.ts "explicit keycode completion > completes a template hit into the text instead of assigning it"
#[gpui::test]
fn a_template_hit_is_completed_not_assigned(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "template");
    let id = a_key(&shell, cx);
    let before = wire(&shell, cx, &id);
    open_dialog(&shell, cx, &id);
    type_text(cx, "LT0");
    assert_eq!(core(&shell, cx).hits[0].insert, "LT0(");
    key(cx, "enter");
    assert_eq!(mode(&shell, cx), Mode::Insert);
    assert_eq!(wire(&shell, cx, &id), before);
    assert_eq!(core(&shell, cx).text, "LT0(");
}

/// vitest: components/interactions.test.ts "explicit keycode completion > assigns a suggestion only after explicit selection"
#[gpui::test]
fn a_clicked_suggestion_fills_the_field_and_enter_assigns_it(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "click");
    let id = a_key(&shell, cx);
    open_dialog(&shell, cx, &id);
    type_text(cx, "escpe");
    let before = wire(&shell, cx, &id);
    let first = core(&shell, cx).hits[0].clone();
    let b = cx.debug_bounds("keycode-hit-0").expect("first row");
    cx.simulate_click(b.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(wire(&shell, cx, &id), before);
    assert_eq!(core(&shell, cx).text, first.insert);
    assert_eq!(
        core(&shell, cx).rows()[0].title,
        format!("{}\n{}", first.description, first.name)
    );
    let focused = shell.read_with(cx, |s, cx| {
        s.keycode_overlay.dialog().unwrap().read(cx).input_focus(cx)
    });
    assert!(cx.update(|window, _| focused.is_focused(window)));
    let expected = resolve(&shell, cx, &first.insert).unwrap();
    key(cx, "enter");
    assert_eq!(wire(&shell, cx, &id), expected);
}

#[gpui::test]
fn the_dialog_starts_with_the_inspected_wire_and_tab_completes(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "start");
    let id = a_key(&shell, cx);
    let w = wire(&shell, cx, &id);
    open_dialog(&shell, cx, &id);
    assert_eq!(core(&shell, cx).text, w);
    type_text(cx, "esc");
    let first = core(&shell, cx).hits[0].insert.clone();
    key(cx, "tab");
    assert_eq!(core(&shell, cx).text, first);
    assert_eq!(mode(&shell, cx), Mode::Insert);
}

#[gpui::test]
fn escape_and_cancel_close_without_assigning(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "cancel");
    let id = a_key(&shell, cx);
    let before = wire(&shell, cx, &id);
    open_dialog(&shell, cx, &id);
    type_text(cx, "KC_TAB");
    key(cx, "escape");
    assert_eq!(mode(&shell, cx), Mode::Normal);
    assert!(cx.debug_bounds("keycode-dialog").is_none());
    assert_eq!(wire(&shell, cx, &id), before);
    open_dialog(&shell, cx, &id);
    let b = cx.debug_bounds("keycode-cancel").expect("cancel row");
    let at = gpui::point(b.left() + gpui::px(24.), b.center().y);
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(mode(&shell, cx), Mode::Normal);
    assert_eq!(wire(&shell, cx, &id), before);
}

#[gpui::test]
fn an_invalid_keycode_shows_the_error_under_the_field(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "invalid");
    let id = a_key(&shell, cx);
    let before = wire(&shell, cx, &id);
    open_dialog(&shell, cx, &id);
    type_text(cx, "zzzzqqqq");
    assert!(core(&shell, cx).hits.is_empty());
    assert!(cx.debug_bounds("keycode-error").is_none());
    key(cx, "enter");
    let err = resolve(&shell, cx, "zzzzqqqq").unwrap_err();
    assert!(!err.is_empty());
    assert_eq!(core(&shell, cx).error, err);
    assert!(cx.debug_bounds("keycode-error").is_some());
    assert_eq!(mode(&shell, cx), Mode::Insert);
    assert_eq!(wire(&shell, cx, &id), before);
    // The next search clears it.
    type_text(cx, "x");
    assert!(core(&shell, cx).error.is_empty());
}

#[gpui::test]
fn enter_on_the_board_cursor_opens_the_dialog(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "enter");
    let id = a_key(&shell, cx);
    dispatch(
        &shell,
        cx,
        Command::ClickKey {
            id: id.clone(),
            toggle: false,
        },
    );
    shell.update_in(cx, |s, window, cx| window.focus(&s.board_focus, cx));
    shell.update_in(cx, |s, window, cx| {
        s.dispatch(
            Command::Key {
                key: vile_app_core::registry::KeyLike {
                    key: "ArrowRight".into(),
                    ctrl_key: false,
                    meta_key: false,
                    shift_key: false,
                    alt_key: false,
                },
                target: vile_app_core::app::KeyTarget::Board,
            },
            window,
            cx,
        )
    });
    let cursor = shell.read_with(cx, |s, cx| s.model(cx).ui.cursor.clone());
    assert!(!cursor.is_empty());
    key(cx, "enter");
    assert_eq!(mode(&shell, cx), Mode::Insert);
    assert!(cx.debug_bounds("keycode-dialog").is_some());
}

#[gpui::test]
fn right_click_on_a_key_opens_the_menu_and_an_item_runs(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "rclick");
    let id = a_key(&shell, cx);
    let b = cx
        .debug_bounds(Box::leak(format!("key-{id}").into_boxed_str()))
        .expect("key marker");
    cx.simulate_mouse_down(b.center(), MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        assert_eq!(m.sheets.menu, Some(MenuKind::Keys));
        assert!(m.ui.selection.contains(&id));
        assert!(!s.overlays.is_empty());
    });
    // The first item is "Clear keys" and is selected.
    key(cx, "enter");
    shell.read_with(cx, |s, cx| {
        assert!(s.model(cx).sheets.menu.is_none());
        assert!(s.overlays.is_empty());
    });
    assert_ne!(wire(&shell, cx, &id), "");
    assert!(shell.read_with(cx, |s, cx| {
        s.model(cx).view().unwrap().layers[0]
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .changed
    }));
}

#[gpui::test]
fn alt_enter_opens_the_menu_and_type_keycode_opens_the_dialog(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "altenter");
    let id = a_key(&shell, cx);
    dispatch(
        &shell,
        cx,
        Command::ClickKey {
            id: id.clone(),
            toggle: false,
        },
    );
    shell.update_in(cx, |s, window, cx| {
        s.dispatch(
            Command::Key {
                key: vile_app_core::registry::KeyLike {
                    key: "ArrowRight".into(),
                    ctrl_key: false,
                    meta_key: false,
                    shift_key: false,
                    alt_key: false,
                },
                target: vile_app_core::app::KeyTarget::Board,
            },
            window,
            cx,
        );
        window.focus(&s.board_focus, cx);
    });
    cx.run_until_parked();
    key(cx, "alt-enter");
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).sheets.menu, Some(MenuKind::Keys));
    });
    // Up from nothing lands on the last item (Cancel); one more up is "Type keycode…".
    key(cx, "up");
    key(cx, "up");
    key(cx, "enter");
    assert_eq!(mode(&shell, cx), Mode::Insert);
    assert!(cx.debug_bounds("keycode-dialog").is_some());
    shell.read_with(cx, |s, cx| assert!(s.model(cx).sheets.menu.is_none()));
}

/// Svelte's `focusin` handler tells the model which region holds focus, so Ctrl+Tab goes to the
/// region after it.
#[gpui::test]
fn focus_is_reported_per_region_and_ctrl_tab_continues_from_it(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "focusin");
    shell.update_in(cx, |s, window, cx| window.focus(&s.inspector_focus, cx));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |s, cx| s.model(cx).regions.current()),
        Some(RegionId::Inspector)
    );
    key(cx, CYCLE_NEXT);
    assert_eq!(
        shell.read_with(cx, |s, cx| s.model(cx).regions.current()),
        Some(RegionId::Picker)
    );
    shell.update_in(cx, |s, window, cx| window.focus(&s.board_focus, cx));
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |s, cx| s.model(cx).regions.current()),
        Some(RegionId::Board)
    );
}

#[gpui::test]
fn shift_tab_moves_focus_to_cancel_instead_of_completing(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "shift-tab");
    let id = a_key(&shell, cx);
    open_dialog(&shell, cx, &id);
    type_text(cx, "KC_B");
    let before = core(&shell, cx).text;
    key(cx, "shift-tab");
    let after = core(&shell, cx).text;
    assert_eq!(after, before, "Shift+Tab must not complete the keycode");
    let h = shell.read_with(cx, |s, cx| {
        s.keycode_overlay.dialog().unwrap().read(cx).input_focus(cx)
    });
    let input_focused = cx.update(|w, _| h.is_focused(w));
    assert!(!input_focused, "Shift+Tab moved focus out of the input");
}
