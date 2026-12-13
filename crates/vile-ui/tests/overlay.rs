//! Overlay stack: dismissal rules, focus trap and restore, sizing, context menu.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Bounds, Context, FocusHandle, Focusable, InteractiveElement, IntoElement, ParentElement,
    Pixels, Point, Render, Styled, TestAppContext, VisualTestContext, Window, div, point, px, size,
};
use vile_ui::overlay::{
    ContextMenu, MenuItem, OverlayId, OverlaySpec, OverlayStack, top_right_offsets,
};
use vile_ui::theme::{Appearance, Metrics, SYSTEM_UI_FONT, Theme, ThemeColors, ThemeMode, init};

struct Root {
    stack: OverlayStack,
    opener: FocusHandle,
    buttons: Vec<FocusHandle>,
    other: FocusHandle,
}

impl Focusable for Root {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.opener.clone()
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(div().size_4().track_focus(&self.opener))
            .child(div().size_4().track_focus(&self.other))
            .child(self.stack.render(window, cx))
    }
}

fn colors() -> ThemeColors {
    let c = gpui::hsla(0., 0., 0.5, 1.);
    ThemeColors {
        background: c,
        surface: c,
        surface_raised: c,
        surface_sunken: c,
        control: c,
        control_hover: c,
        border: c,
        border_strong: c,
        text: c,
        text_muted: c,
        text_faint: c,
        accent: c,
        accent_text: c,
        focus_ring: c,
        selection: c,
        selection_hover: c,
        danger: c,
        warning: c,
        success: c,
        scrim: gpui::hsla(0., 0., 0., 0.4),
        tooltip_bg: c,
        tooltip_text: c,
        key_basic: c,
        key_modifier: c,
        key_mods: c,
        key_mod_tap: c,
        key_layer_tap: c,
        key_layer_mod: c,
        key_layer: c,
        key_one_shot_mod: c,
        key_tap_dance: c,
        key_macro: c,
        key_user: c,
        key_mouse: c,
        key_media: c,
        key_no: c,
        key_trns: c,
        key_other: c,
        key_text: c,
        key_border: c,
        changed_marker: c,
    }
}

fn setup(cx: &mut TestAppContext) -> (gpui::Entity<Root>, &mut VisualTestContext) {
    cx.update(|cx| {
        let theme = |appearance| Theme {
            colors: colors(),
            metrics: Metrics::default(),
            ui_font: SYSTEM_UI_FONT.into(),
            appearance,
        };
        init(
            cx,
            theme(Appearance::Light),
            theme(Appearance::Dark),
            ThemeMode::Light,
        );
    });
    let (root, cx) = cx.add_window_view(|_, cx| Root {
        stack: OverlayStack::new(),
        opener: cx.focus_handle().tab_stop(true),
        buttons: (0..3).map(|_| cx.focus_handle().tab_stop(true)).collect(),
        other: cx.focus_handle().tab_stop(true),
    });
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    (root, cx)
}

fn stack(root: &gpui::Entity<Root>, cx: &mut VisualTestContext) -> OverlayStack {
    root.read_with(cx, |r, _| r.stack.clone())
}

fn text_sheet() -> OverlaySpec {
    OverlaySpec::sheet(|_, _| div().child("sheet").into_any_element())
}

fn popover_at(x: f32, y: f32) -> OverlaySpec {
    OverlaySpec::popover(
        Bounds::new(point(px(x), px(y)), size(px(40.), px(20.))),
        |_, _| div().w(px(100.)).h(px(60.)).child("pop").into_any_element(),
    )
}

fn push(stack: &OverlayStack, spec: OverlaySpec, cx: &mut VisualTestContext) -> OverlayId {
    let stack = stack.clone();
    let id = cx.update(|w, cx| stack.push(spec, w, cx));
    cx.run_until_parked();
    id
}

fn panel_bounds(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds("overlay-panel").expect("panel bounds")
}

fn window_bounds(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.update(|w, _| Bounds::new(Point::default(), w.viewport_size()))
}

#[gpui::test]
fn escape_closes_only_the_topmost(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    push(&stack, text_sheet(), cx);
    push(&stack, popover_at(200., 200.), cx);
    assert_eq!(stack.len(), 2);
    cx.simulate_keystrokes("escape");
    assert_eq!(stack.len(), 1);
    assert!(stack.modal_open());
    cx.simulate_keystrokes("escape");
    assert!(stack.is_empty());
    assert!(!stack.modal_open());
}

#[gpui::test]
fn outside_click_closes_popover_not_sheet(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    // Popover alone: a click elsewhere closes it.
    push(&stack, popover_at(200., 200.), cx);
    cx.simulate_click(point(px(5.), px(500.)), Default::default());
    assert!(stack.is_empty());
    // Sheet that does not allow scrim close: an outside click keeps it.
    push(&stack, text_sheet(), cx);
    cx.simulate_click(point(px(2.), px(2.)), Default::default());
    assert_eq!(stack.len(), 1);
    cx.simulate_keystrokes("escape");
    // Popover above a scrim-closable sheet: the click closes only the popover.
    push(&stack, text_sheet().close_on_scrim(true), cx);
    push(&stack, popover_at(200., 200.), cx);
    cx.simulate_click(point(px(2.), px(2.)), Default::default());
    assert_eq!(stack.len(), 1);
    assert!(stack.modal_open());
}

#[gpui::test]
fn scrim_press_and_release_closes_but_drag_out_does_not(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    let dialog = || {
        OverlaySpec::dialog(|_, _| div().h(px(80.)).child("rename").into_any_element())
            .close_on_scrim(true)
    };
    push(&stack, dialog(), cx);
    let inside = panel_bounds(cx).center();
    let scrim = point(px(2.), px(2.));
    // Press inside, release on the scrim: stays open.
    cx.simulate_mouse_down(inside, gpui::MouseButton::Left, Default::default());
    cx.simulate_mouse_up(scrim, gpui::MouseButton::Left, Default::default());
    assert_eq!(stack.len(), 1);
    // A later release on the scrim alone must not close either.
    cx.simulate_mouse_up(scrim, gpui::MouseButton::Left, Default::default());
    assert_eq!(stack.len(), 1);
    // Press and release on the scrim: closes.
    cx.simulate_mouse_down(scrim, gpui::MouseButton::Left, Default::default());
    cx.simulate_mouse_up(scrim, gpui::MouseButton::Left, Default::default());
    assert!(stack.is_empty());
}

#[gpui::test]
fn focus_returns_to_the_opener(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    let opener = root.read_with(cx, |r, _| r.opener.clone());
    cx.update(|w, cx| w.focus(&opener, cx));
    push(&stack, text_sheet(), cx);
    assert!(!cx.update(|w, _| opener.is_focused(w)));
    cx.simulate_keystrokes("escape");
    assert!(cx.update(|w, _| opener.is_focused(w)));
}

#[gpui::test]
fn focus_uses_fallback_when_the_opener_is_gone(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    let other = root.read_with(cx, |r, _| r.other.clone());
    let temp = cx.update(|_, cx| cx.focus_handle());
    cx.update(|w, cx| w.focus(&temp, cx));
    push(&stack, text_sheet().fallback_focus(other.clone()), cx);
    drop(temp);
    cx.simulate_keystrokes("escape");
    assert!(cx.update(|w, _| other.is_focused(w)));
}

#[gpui::test]
fn tab_stays_inside_the_modal(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    let buttons = root.read_with(cx, |r, _| r.buttons.clone());
    let content = buttons.clone();
    push(
        &stack,
        OverlaySpec::sheet(move |_, _| {
            div()
                .flex()
                .flex_col()
                .children(content.iter().map(|h| div().size_4().track_focus(h)))
                .into_any_element()
        }),
        cx,
    );
    let focused_index =
        |cx: &mut VisualTestContext| cx.update(|w, _| buttons.iter().position(|b| b.is_focused(w)));
    let mut seen = Vec::new();
    for _ in 0..5 {
        cx.simulate_keystrokes("tab");
        seen.push(focused_index(cx));
    }
    assert_eq!(seen, [Some(0), Some(1), Some(2), Some(0), Some(1)]);
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(focused_index(cx), Some(0));
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(focused_index(cx), Some(2));
}

#[gpui::test]
fn modal_open_tracks_sheets(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    assert!(!stack.modal_open());
    push(&stack, popover_at(10., 10.), cx);
    assert!(!stack.modal_open());
    push(&stack, text_sheet(), cx);
    assert!(stack.modal_open());
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("escape");
    assert!(!stack.modal_open());
}

#[gpui::test]
fn context_menu_keyboard_skips_disabled(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    let log = Rc::new(RefCell::new(Vec::new()));
    let item = |label: &'static str| {
        let log = log.clone();
        MenuItem::new(label, move |_, _| log.borrow_mut().push(label))
    };
    let menu = ContextMenu::new()
        .item(item("first"))
        .item(item("blocked").disabled("not now"))
        .separator()
        .item(item("third"));
    push(
        &stack,
        OverlaySpec::context_menu(point(px(100.), px(100.)), menu),
        cx,
    );
    cx.simulate_keystrokes("down enter");
    assert_eq!(*log.borrow(), ["third"]);
    assert!(stack.is_empty());
}

#[gpui::test]
fn long_content_stays_inside_the_window(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    push(
        &stack,
        OverlaySpec::sheet(|_, _| {
            div()
                .child("x".repeat(400))
                .children((0..200).map(|i| div().child(format!("row {i}"))))
                .into_any_element()
        }),
        cx,
    );
    let check = |cx: &mut VisualTestContext| {
        let win = window_bounds(cx);
        for sel in ["overlay-panel", "overlay-scroll"] {
            let b = cx.debug_bounds(sel).expect(sel);
            assert!(
                b.left() >= win.left()
                    && b.top() >= win.top()
                    && b.right() <= win.right()
                    && b.bottom() <= win.bottom(),
                "{sel} {b:?} outside {win:?}"
            );
        }
    };
    check(cx);
    cx.simulate_resize(size(px(300.), px(200.)));
    cx.run_until_parked();
    check(cx);
}

#[gpui::test]
fn popover_flips_above_and_stays_in_the_window(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    let win = window_bounds(cx);
    let trigger_y = win.bottom().as_f32() - 30.;
    let trigger_x = win.right().as_f32() - 20.;
    push(&stack, popover_at(trigger_x, trigger_y), cx);
    let b = panel_bounds(cx);
    assert!(b.bottom().as_f32() <= trigger_y, "flipped above: {b:?}");
    assert!(b.right() <= win.right(), "clamped horizontally: {b:?}");
}

#[gpui::test]
fn top_right_sheet_is_anchored_like_svelte(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    push(
        &stack,
        OverlaySpec::sheet_top_right(|_, _| div().h(px(40.)).child("sheet").into_any_element())
            .width(px(560.)),
        cx,
    );
    let win = window_bounds(cx);
    let (top, right) = top_right_offsets(win.size.width);
    let b = panel_bounds(cx);
    assert_eq!(b.top(), top);
    assert_eq!(b.right(), win.right() - right);
    assert_eq!(b.size.width, px(560.).min(win.size.width - px(32.)));
    assert!(stack.modal_open());
}

#[gpui::test]
fn top_right_sheet_fits_small_windows(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    push(
        &stack,
        OverlaySpec::sheet_top_right(|_, _| {
            div()
                .children((0..200).map(|i| div().child(format!("row {i}"))))
                .into_any_element()
        })
        .width(px(560.)),
        cx,
    );
    cx.simulate_resize(size(px(400.), px(300.)));
    cx.run_until_parked();
    let b = panel_bounds(cx);
    assert_eq!(b.top(), px(68.));
    assert_eq!(b.right(), px(400. - 16.));
    assert_eq!(b.bottom(), px(300. - 24.));
    assert_eq!(b.size.width, px(400. - 32.));
}

#[test]
fn top_right_offsets_follow_the_svelte_css() {
    let off = |w: f32| {
        let (t, r) = top_right_offsets(px(w));
        (t.as_f32(), r.as_f32())
    };
    assert_eq!(off(700.), (68., 16.));
    assert_eq!(off(760.), (68., 16.));
    assert_eq!(off(1200.), (68., 24.));
    assert_eq!(off(1920.), (68., 24.));
    assert_eq!(off(2560.), (68., 344.));
}

#[gpui::test]
fn context_menu_at_window_edge_stays_inside_window(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    let win = window_bounds(cx);
    let menu = ContextMenu::new()
        .item(MenuItem::new("First item", |_, _| {}))
        .item(MenuItem::new("Disabled item", |_, _| {}).disabled("Select a key first"))
        .separator()
        .item(MenuItem::new("Last item", |_, _| {}));
    push(
        &stack,
        OverlaySpec::context_menu(point(win.right() - px(10.), win.bottom() - px(10.)), menu),
        cx,
    );
    let b = panel_bounds(cx);
    assert_eq!(b.size.width, px(246.));
    assert!(
        b.left() >= win.left()
            && b.top() >= win.top()
            && b.right() <= win.right()
            && b.bottom() <= win.bottom(),
        "context menu {b:?} escaped window {win:?}"
    );
}

#[gpui::test]
fn can_close_blocks_escape_until_allowed(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    let stack = stack(&root, cx);
    let allow = Rc::new(std::cell::Cell::new(false));
    let guard = allow.clone();
    push(
        &stack,
        OverlaySpec::sheet(|_, _| div().child("locked").into_any_element())
            .can_close(move |_| guard.get()),
        cx,
    );
    assert_eq!(stack.len(), 1);
    cx.simulate_keystrokes("escape");
    assert_eq!(
        stack.len(),
        1,
        "Escape must not close while guard returns false"
    );

    allow.set(true);
    cx.simulate_keystrokes("escape");
    assert_eq!(stack.len(), 0, "Escape closes once guard returns true");
}
