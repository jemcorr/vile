//! The layer bar, its menu and rename dialog, the pill dodging the ribbon, and reveal around the
//! inspector card. Ported from `app/src/components/LayerBar.test.ts`.
//!
//! Skipped vitest detail: `tabindex="0"` on the current tab and `aria-current` (DOM attributes
//! with no GPUI counterpart; the tab stop is checked through focus order instead).

use std::path::PathBuf;

use gpui::{Bounds, Entity, Pixels, TestAppContext, VisualTestContext, px, size};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::registry::CommandId;
use vile_app_core::settings::{BoardZoom, Settings};
use vile_desktop::menus;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_desktop::views::layer_bar::pill_top;
use vile_session::Session;

const SELECT_ALL: &str = if cfg!(target_os = "macos") {
    "cmd-a"
} else {
    "ctrl-a"
};
const RENAME: &str = if cfg!(target_os = "macos") {
    "cmd-r"
} else {
    "ctrl-r"
};

/// corne.vil copied into a fresh temp dir (tests/fixtures is never written).
fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("layer-bar-{tag}"));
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

fn dispatch(shell: &Entity<Shell>, cx: &mut VisualTestContext, cmd: Command) {
    shell.update_in(cx, |s, window, cx| s.dispatch(cmd, window, cx));
    cx.run_until_parked();
}

fn focus_tab(shell: &Entity<Shell>, cx: &mut VisualTestContext, layer: usize) {
    let h = shell
        .read_with(cx, |s, cx| s.layer_bar.read(cx).tab_focus(layer))
        .expect("tab handle");
    shell.update_in(cx, |_, window, cx| window.focus(&h, cx));
    cx.run_until_parked();
}

fn layer(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> usize {
    shell.read_with(cx, |s, cx| s.model(cx).ui.layer)
}

fn layer_count(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> usize {
    shell.read_with(cx, |s, cx| s.model(cx).view().unwrap().layer_count)
}

fn layer_name(shell: &Entity<Shell>, cx: &mut VisualTestContext, l: usize) -> Option<String> {
    shell.read_with(cx, |s, cx| {
        s.model(cx).view().unwrap().names.layers.get(&l).cloned()
    })
}

fn rename_open(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    shell.read_with(cx, |s, cx| s.model(cx).sheets.rename.is_some())
}

/// vitest: components/LayerBar.test.ts "LayerBar > renders a tablist whose tabs mark the current layer"
#[gpui::test]
fn renders_a_tab_per_layer_and_marks_the_current(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "tabs");
    let n = layer_count(&shell, cx);
    assert!(n > 1);
    assert!(cx.debug_bounds("layer-ribbon").is_some());
    for i in 0..n {
        assert!(
            cx.debug_bounds(Box::leak(format!("layer-tab-{i}").into_boxed_str()))
                .is_some()
        );
    }
    dispatch(&shell, cx, Command::SelectLayer(1));
    assert_eq!(layer(&shell, cx), 1);
    // Only the current tab is a Tab stop: Tab from before the ribbon lands on it.
    let tabs: Vec<_> = (0..n)
        .map(|i| shell.read_with(cx, |s, cx| s.layer_bar.read(cx).tab_focus(i).unwrap()))
        .collect();
    let stops: Vec<bool> = tabs.iter().map(|h| h.tab_stop).collect();
    assert_eq!(stops.iter().filter(|s| **s).count(), 1);
    assert!(stops[1]);
    let title = shell.read_with(cx, |s, cx| s.model(cx).layer_tab_title(1));
    assert_eq!(title, "Layer 1 · 1");
}

#[gpui::test]
fn displays_layer_indices_above_1200_even_for_default_labels(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "labels");
    cx.simulate_resize(size(px(1400.), px(800.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("layer-tab-label-0-L0").is_some());
    assert!(cx.debug_bounds("layer-tab-index-0").is_some());

    dispatch(
        &shell,
        cx,
        Command::OpenRename {
            kind: "layer",
            index: 0,
        },
    );
    dispatch(&shell, cx, Command::RenameSubmit("Navigation".into()));
    assert!(cx.debug_bounds("layer-tab-label-0-L0").is_none());
    assert!(cx.debug_bounds("layer-tab-label-0-Navigation").is_some());
    assert!(cx.debug_bounds("layer-tab-index-0").is_some());

    cx.simulate_resize(size(px(1200.), px(760.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("layer-tab-label-0-Navigation").is_some());
    assert!(cx.debug_bounds("layer-tab-index-0").is_none());
}

#[gpui::test]
fn compact_ribbon_fits_six_tabs_and_reveals_a_tab_selected_by_keyboard(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "compact");
    cx.simulate_resize(size(px(640.), px(540.)));
    cx.run_until_parked();
    let ribbon = bounds(cx, "layer-ribbon");
    let inspector = bounds(cx, "inspector-card");
    let sixth_tab = bounds(cx, "layer-tab-5");
    assert!(
        sixth_tab.right() <= ribbon.right() && ribbon.right() <= inspector.left(),
        "sixth tab {sixth_tab:?}, ribbon {ribbon:?}, inspector {inspector:?}"
    );

    focus_tab(&shell, cx, 0);
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    assert_eq!(layer(&shell, cx), 9);
    let last_tab = bounds(cx, "layer-tab-9");
    assert_eq!(bounds(cx, "layer-ribbon"), ribbon);
    assert!(
        last_tab.left() >= ribbon.left() && last_tab.right() <= ribbon.right(),
        "last tab {last_tab:?}, ribbon {ribbon:?}"
    );
}

#[gpui::test]
fn changed_layer_keeps_its_tab_width(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "changed");
    let tab = bounds(cx, "layer-tab-0");
    assert!(cx.debug_bounds("layer-tab-changed-0").is_none());
    dispatch(&shell, cx, Command::Run(CommandId::ClearLayer));
    assert!(cx.debug_bounds("layer-tab-changed-0").is_some());
    assert_eq!(bounds(cx, "layer-tab-0").size, tab.size);
}

/// vitest: components/LayerBar.test.ts "LayerBar > ArrowRight on the current tab selects the next layer"
#[gpui::test]
fn arrow_right_selects_the_next_layer(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "arrow");
    dispatch(&shell, cx, Command::SelectLayer(1));
    focus_tab(&shell, cx, 1);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(layer(&shell, cx), 2);
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    assert_eq!(layer(&shell, cx), 1);
    // Focus follows the selection.
    let h = shell.read_with(cx, |s, cx| s.layer_bar.read(cx).tab_focus(1).unwrap());
    assert!(cx.update(|w, _| h.is_focused(w)));
}

/// vitest: components/LayerBar.test.ts "LayerBar > End selects the last tab"
#[gpui::test]
fn end_selects_the_last_tab(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "end");
    let n = layer_count(&shell, cx);
    focus_tab(&shell, cx, 0);
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    assert_eq!(layer(&shell, cx), n - 1);
    cx.simulate_keystrokes("home");
    cx.run_until_parked();
    assert_eq!(layer(&shell, cx), 0);
}

/// vitest: components/LayerBar.test.ts "LayerBar > Ctrl+R calls onrename for the tab's layer"
#[gpui::test]
fn rename_shortcut_opens_the_dialog_for_the_layer(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "rename-key");
    dispatch(&shell, cx, Command::SelectLayer(2));
    focus_tab(&shell, cx, 2);
    cx.simulate_keystrokes(RENAME);
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        let r = s.model(cx).sheets.rename.clone().expect("rename open");
        assert_eq!((r.kind, r.index), ("layer", 2));
        assert_eq!(s.model(cx).ui.layer, 2);
    });
    let panel = bounds(cx, "overlay-panel");
    assert_eq!(panel.size.width, px(320.));
    assert!(
        (f32::from(panel.size.height) - 172.).abs() <= 2.,
        "{panel:?}"
    );
    // The same shortcut closes it.
    cx.simulate_keystrokes(RENAME);
    cx.run_until_parked();
    assert!(!rename_open(&shell, cx));
    assert!(cx.debug_bounds("rename-dialog").is_none());
}

/// vitest: components/LayerBar.test.ts "LayerBar > Alt+Enter calls onmenu with the tab's layer"
#[gpui::test]
fn alt_enter_opens_the_layer_menu(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "menu");
    focus_tab(&shell, cx, 3);
    cx.simulate_keystrokes("alt-enter");
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        assert_eq!(m.sheets.menu, Some(vile_app_core::app::MenuKind::Layer));
        assert_eq!(m.ui.layer, 3);
        assert!(!s.overlays.is_empty());
    });
    let panel = bounds(cx, "overlay-panel");
    assert_eq!(panel.size, size(px(246.), px(363.)));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert!(s.model(cx).sheets.menu.is_none());
        assert!(s.overlays.is_empty());
    });
}

#[gpui::test]
fn right_click_opens_the_menu_and_a_pick_runs_the_command(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "rclick");
    let b = cx.debug_bounds("layer-tab-1").unwrap();
    cx.simulate_mouse_down(
        b.center(),
        gpui::MouseButton::Right,
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert_eq!(
            s.model(cx).sheets.menu,
            Some(vile_app_core::app::MenuKind::Layer)
        );
        assert_eq!(s.model(cx).ui.layer, 1);
    });
    // The first item is "Rename…" and is selected.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(rename_open(&shell, cx));
    assert!(shell.read_with(cx, |s, cx| s.model(cx).sheets.menu.is_none()));
}

#[gpui::test]
fn rename_updates_the_name_and_is_undoable(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "rename-do");
    let before = layer_name(&shell, cx, 0);
    focus_tab(&shell, cx, 0);
    cx.simulate_keystrokes(RENAME);
    cx.run_until_parked();
    assert!(rename_open(&shell, cx));
    cx.simulate_keystrokes(SELECT_ALL);
    cx.simulate_input("Nav layer");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!rename_open(&shell, cx));
    assert_eq!(layer_name(&shell, cx, 0).as_deref(), Some("Nav layer"));
    assert!(cx.debug_bounds("layer-title").is_some());
    dispatch(&shell, cx, Command::Run(CommandId::Undo));
    assert_eq!(layer_name(&shell, cx, 0), before);
}

#[gpui::test]
fn rename_honours_the_length_limit(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "rename-max");
    focus_tab(&shell, cx, 0);
    cx.simulate_keystrokes(RENAME);
    cx.simulate_keystrokes(SELECT_ALL);
    cx.simulate_input(&"x".repeat(130));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(layer_name(&shell, cx, 0), Some("x".repeat(100)));
}

#[gpui::test]
fn escape_cancels_the_rename(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "rename-esc");
    let before = layer_name(&shell, cx, 0);
    focus_tab(&shell, cx, 0);
    cx.simulate_keystrokes(RENAME);
    cx.simulate_keystrokes(SELECT_ALL);
    cx.simulate_input("zzz");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!rename_open(&shell, cx));
    assert!(cx.debug_bounds("rename-dialog").is_none());
    assert_eq!(layer_name(&shell, cx, 0), before);
    // Focus is back on the tab.
    let h = shell.read_with(cx, |s, cx| s.layer_bar.read(cx).tab_focus(0).unwrap());
    assert!(cx.update(|w, _| h.is_focused(w)));
}

#[test]
fn pill_moves_below_the_ribbon_only_where_they_collide() {
    let ws = Bounds::new(gpui::point(px(0.), px(100.)), size(px(1000.), px(600.)));
    let pill = size(px(160.), px(40.));
    let ribbon = |right: f32| {
        Bounds::new(
            gpui::point(px(300.), px(110.)),
            size(px(right - 300.), px(40.)),
        )
    };
    // Clear of the pill (pill left is 824; the gap is 8).
    assert_eq!(pill_top(ws, ribbon(700.), pill), None);
    assert_eq!(pill_top(ws, ribbon(816.), pill), None);
    // Reaching the pill: below the ribbon's bottom (150) plus 8, from the workspace top (100).
    assert_eq!(pill_top(ws, ribbon(830.), pill), Some(58.0));
    // A ribbon on another row does not collide.
    let low = Bounds::new(gpui::point(px(300.), px(400.)), size(px(600.), px(40.)));
    assert_eq!(pill_top(ws, low, pill), None);
    assert_eq!(pill_top(ws, Bounds::default(), pill), None);
}

fn bounds(cx: &mut VisualTestContext, sel: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}"))
}

#[gpui::test]
fn the_pill_dodges_the_ribbon_in_a_narrow_window(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "pill");
    dispatch(&shell, cx, Command::Run(CommandId::ToggleInspector));
    assert!(shell.read_with(cx, |s, cx| s.model(cx).settings.inspector_collapsed));
    let top_of = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        bounds(cx, "inspector-card")
    };
    cx.simulate_resize(size(px(1400.), px(800.)));
    let wide = top_of(cx);
    let ribbon = bounds(cx, "layer-ribbon");
    assert!(
        wide.origin.y < ribbon.bottom(),
        "wide: pill on the ribbon row"
    );
    cx.simulate_resize(size(px(520.), px(800.)));
    let narrow = top_of(cx);
    let ribbon = bounds(cx, "layer-ribbon");
    assert!(
        narrow.origin.y >= ribbon.bottom(),
        "narrow: pill {:?} below ribbon {:?}",
        narrow,
        ribbon
    );
}

#[gpui::test]
fn reveal_keeps_a_key_out_from_under_the_card(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "reveal");
    dispatch(&shell, cx, Command::SetBoardZoom(BoardZoom::Scale(1.6)));
    cx.run_until_parked();
    let card = bounds(cx, "inspector-card");
    let ids: Vec<String> = shell.read_with(cx, |s, cx| {
        s.model(cx).view().unwrap().layers[0]
            .iter()
            .map(|c| c.id.clone())
            .collect()
    });
    let mut checked = 0;
    for id in ids {
        shell.update(cx, |s, cx| {
            s.board.update(cx, |b, cx| b.reveal(&id, cx));
        });
        cx.run_until_parked();
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        let sel: &'static str = Box::leak(format!("key-{id}").into_boxed_str());
        let Some(k) = cx.debug_bounds(sel) else {
            continue;
        };
        checked += 1;
        assert!(
            !k.intersects(&card),
            "key {id} {k:?} is under the card {card:?}"
        );
    }
    assert!(checked > 10);
}

/// vitest: lib/regions.test.ts "entryPoint > ribbon: uses the current layer, else the first button"
#[gpui::test]
fn ribbon_entry_point_focuses_the_current_layer_tab(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "entry-ribbon");
    dispatch(&shell, cx, Command::SelectLayer(2));
    dispatch(
        &shell,
        cx,
        Command::FocusIn(Some(vile_app_core::focus::RegionId::Board)),
    );
    let tab2 = shell.read_with(cx, |s, cx| s.layer_bar.read(cx).tab_focus(2).unwrap());
    shell.update_in(cx, |s, window, cx| {
        s.run_effects(
            vec![vile_app_core::app::Effect::Focus(
                vile_app_core::app::FocusTarget::Region(vile_app_core::focus::RegionId::Ribbon),
            )],
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.update(|w, _| tab2.is_focused(w)));
}

#[gpui::test]
fn choose_layer_dialog_swaps_and_cancels(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "choose-layer");
    let before0 = layer_name(&shell, cx, 0);
    let before2 = layer_name(&shell, cx, 2);
    dispatch(&shell, cx, Command::Run(CommandId::SwapLayer));
    assert!(cx.debug_bounds("choose-layer-dialog").is_some());
    assert!(shell.read_with(cx, |s, cx| s.model(cx).modal_open()));
    // Click layer 2 in the dialog.
    let btn2 = bounds(cx, "choose-layer-2");
    cx.simulate_click(btn2.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("choose-layer-dialog").is_none());
    assert_eq!(layer(&shell, cx), 2);
    assert_eq!(layer_name(&shell, cx, 2), before0);
    assert_eq!(layer_name(&shell, cx, 0), before2);

    // Cancel via Escape keeps selection and closes the dialog.
    dispatch(&shell, cx, Command::Run(CommandId::MoveLayer));
    assert!(cx.debug_bounds("choose-layer-dialog").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("choose-layer-dialog").is_none());
    assert!(shell.read_with(cx, |s, cx| s.model(cx).sheets.layer_action.is_none()));
}
