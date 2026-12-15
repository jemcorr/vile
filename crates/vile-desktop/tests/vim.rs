//! Vim motions through the shell: capture-phase translation of keys to the board model.

use std::path::PathBuf;

use gpui::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext};
use vile_app_core::app::AppModel;
use vile_app_core::settings::Settings;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_device::ReadLimits;
use vile_device::worker::read_selected;
use vile_session::Session;
use vile_session::dto::BoardKeyDto;

/// corne.vil copied into a fresh temp dir (tests/fixtures is never written).
fn corne_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("vim-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

/// A model over a device read of the simulated `spec` (`profile` or `profile=file.vil`).
fn device_model(spec: &str) -> AppModel {
    let mut backend = vile_apply::backend::sim(spec).unwrap();
    let path = backend.list().unwrap()[0].path.clone();
    let read = read_selected(backend.as_mut(), &path, ReadLimits::default()).unwrap();
    let mut session = Session::new();
    session.open_device_read(read).unwrap();
    AppModel::with_session(session, PLATFORM, Settings::default())
}

fn corne_model(tag: &str) -> AppModel {
    device_model(&format!("corne-owner={}", corne_copy(tag).display()))
}

fn vim_corne_model(tag: &str) -> AppModel {
    let mut model = corne_model(tag);
    model.settings.vim_mode = true;
    model
}

fn mount(cx: &mut TestAppContext, model: AppModel) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
    });
    let (shell, vcx) = cx.add_window_view(move |window, cx| Shell::new(model, window, cx));
    vcx.run_until_parked();
    vcx.update(|window, _| window.refresh());
    vcx.run_until_parked();
    (shell, vcx)
}

fn keys(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<BoardKeyDto> {
    shell.read_with(cx, |s, cx| {
        vile_desktop::views::board::paint::board_keys(s.model(cx))
    })
}

fn bounds(cx: &mut VisualTestContext, id: &str) -> Option<Bounds<Pixels>> {
    let sel: &'static str = Box::leak(format!("key-{id}").into_boxed_str());
    cx.debug_bounds(sel)
}

fn centre(cx: &mut VisualTestContext, id: &str) -> gpui::Point<Pixels> {
    bounds(cx, id)
        .unwrap_or_else(|| panic!("{id} has no bounds"))
        .center()
}

fn click(cx: &mut VisualTestContext, at: gpui::Point<Pixels>, m: Modifiers) {
    cx.simulate_click(at, m);
    cx.run_until_parked();
}

fn click_key(cx: &mut VisualTestContext, id: &str, m: Modifiers) {
    let at = centre(cx, id);
    click(cx, at, m);
}

fn cursor(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    shell.read_with(cx, |s, cx| s.model(cx).ui.cursor.clone())
}

fn selection(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<String> {
    shell.read_with(cx, |s, cx| s.model(cx).ui.selection.clone())
}

#[gpui::test]
fn vim_off_leaves_l_alone(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("off"));
    let id = keys(&shell, vcx)[0].id.clone();
    click_key(vcx, &id, Modifiers::default());
    vcx.simulate_keystrokes("l");
    vcx.run_until_parked();
    assert_eq!(cursor(&shell, vcx), id);
}

#[gpui::test]
fn vim_l_moves_like_right(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, vim_corne_model("l"));
    let id = keys(&shell, vcx)[0].id.clone();
    click_key(vcx, &id, Modifiers::default());
    vcx.simulate_keystrokes("l");
    vcx.run_until_parked();
    let vim_cursor = cursor(&shell, vcx);

    let (shell2, vcx2) = mount(cx, vim_corne_model("right"));
    let id2 = keys(&shell2, vcx2)[0].id.clone();
    click_key(vcx2, &id2, Modifiers::default());
    vcx2.simulate_keystrokes("right");
    vcx2.run_until_parked();
    let arrow_cursor = cursor(&shell2, vcx2);

    assert_ne!(vim_cursor, id);
    assert_eq!(vim_cursor, arrow_cursor);
}

#[gpui::test]
fn vim_g_and_shift_g_jump_to_edges(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, vim_corne_model("gg"));
    let ks = keys(&shell, vcx);
    let first = ks[0].id.clone();
    let last = ks[ks.len() - 1].id.clone();
    let middle = ks[ks.len() / 2].id.clone();
    click_key(vcx, &middle, Modifiers::default());
    vcx.simulate_keystrokes("g");
    vcx.run_until_parked();
    vcx.simulate_keystrokes("g");
    vcx.run_until_parked();
    assert_eq!(cursor(&shell, vcx), first);
    vcx.simulate_keystrokes("shift-g");
    vcx.run_until_parked();
    assert_eq!(cursor(&shell, vcx), last);
}

#[gpui::test]
fn vim_visual_extends_and_escape_leaves(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, vim_corne_model("visual"));
    let first = keys(&shell, vcx)[0].id.clone();
    click_key(vcx, &first, Modifiers::default());
    vcx.simulate_keystrokes("v");
    vcx.run_until_parked();
    vcx.simulate_keystrokes("l");
    vcx.run_until_parked();
    assert_eq!(selection(&shell, vcx).len(), 2);
    assert!(shell.read_with(vcx, |s, _| s.vim.visual()));
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(!shell.read_with(vcx, |s, _| s.vim.visual()));
}
