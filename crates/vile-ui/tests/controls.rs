//! Buttons, icons, assets and tooltips.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, AppContext, AssetSource, Context, FocusHandle, Focusable, IntoElement, Modifiers,
    ParentElement, Render, SharedString, Styled, TestAppContext, Window, div, point, px,
};
use vile_ui::controls::{
    Assets, Axis, Button, ButtonVariant, Disclosure, Icon, ResizeHandle, ResizeLimit, Segmented,
    Switch,
};
use vile_ui::theme::{
    Appearance, Metrics, SYSTEM_UI_FONT, Theme, ThemeColors, ThemeMode, init as init_theme,
};
use vile_ui::tooltip::Tooltip;

fn theme(appearance: Appearance) -> Theme {
    let c = gpui::hsla(0., 0., 0.5, 1.);
    Theme {
        colors: ThemeColors {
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
            scrim: c,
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
        },
        metrics: Metrics::default(),
        ui_font: SYSTEM_UI_FONT.into(),
        appearance,
    }
}

struct Host {
    focus: FocusHandle,
    clicks: Rc<Cell<usize>>,
    disabled: bool,
}

impl Focusable for Host {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let clicks = self.clicks.clone();
        div().size_full().child(
            Button::new("b", "Save")
                .variant(ButtonVariant::Primary)
                .leading_icon(Icon::Plus)
                .track_focus(&self.focus)
                .disabled_when(self.disabled, "Nothing to save")
                .on_click(move |_, _, _| clicks.set(clicks.get() + 1)),
        )
    }
}

fn press(cx: &mut gpui::VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
}

fn setup(
    cx: &mut TestAppContext,
    disabled: bool,
) -> (Rc<Cell<usize>>, &mut gpui::VisualTestContext) {
    cx.update(|cx| {
        init_theme(
            cx,
            theme(Appearance::Light),
            theme(Appearance::Dark),
            ThemeMode::Light,
        )
    });
    let clicks = Rc::new(Cell::new(0));
    let c = clicks.clone();
    let (host, cx) = cx.add_window_view(move |_, cx| Host {
        focus: cx.focus_handle().tab_stop(true),
        clicks: c,
        disabled,
    });
    host.update_in(cx, |h, window, cx| {
        window.focus(&h.focus, cx);
    });
    cx.run_until_parked();
    (clicks, cx)
}

#[gpui::test]
fn click_fires_once(cx: &mut TestAppContext) {
    let (clicks, cx) = setup(cx, false);
    cx.simulate_click(point(px(5.), px(5.)), Modifiers::none());
    assert_eq!(clicks.get(), 1);
}

#[gpui::test]
fn disabled_does_not_fire(cx: &mut TestAppContext) {
    let (clicks, cx) = setup(cx, true);
    cx.simulate_click(point(px(5.), px(5.)), Modifiers::none());
    press(cx, "enter");
    press(cx, "space");
    assert_eq!(clicks.get(), 0);
}

#[gpui::test]
fn enter_and_space_fire_when_focused(cx: &mut TestAppContext) {
    let (clicks, cx) = setup(cx, false);
    press(cx, "enter");
    assert_eq!(clicks.get(), 1);
    press(cx, "space");
    assert_eq!(clicks.get(), 2);
}

#[test]
fn assets_serve_every_icon() {
    let assets = Assets;
    assert_eq!(Icon::ALL.len(), 16);
    for icon in Icon::ALL {
        let bytes = assets
            .load(icon.path())
            .unwrap()
            .unwrap_or_else(|| panic!("missing {}", icon.path()));
        let text = std::str::from_utf8(&bytes).unwrap().trim();
        assert!(text.starts_with("<svg"), "{}", icon.path());
        assert!(text.ends_with("</svg>"), "{}", icon.path());
        assert!(text.contains("viewBox=\"0 0 24 24\""), "{}", icon.path());
        assert_eq!(icon.path(), format!("icons/{}.svg", icon.name()));
    }
    assert!(assets.load("icons/nope.svg").unwrap().is_none());
    assert_eq!(assets.list("icons").unwrap().len(), Icon::ALL.len());
}

#[gpui::test]
fn tooltip_builder_returns_view_with_text(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| gpui::Empty);
    let build = Tooltip::text("Undo the last change");
    let view = cx.update(|window, cx| build(window, cx));
    let tip = view.downcast::<Tooltip>().expect("a Tooltip view");
    cx.read_entity(&tip, |t, _| {
        assert_eq!(t.text_str(), "Undo the last change");
        assert!(!t.has_key_hint());
    });
}

/// vitest: components/tooltips.test.ts "shared behavior hovers > uses the detailed field tooltip while preserving the compact visible description"
#[gpui::test]
fn detailed_tooltip_text_is_kept_whole(cx: &mut TestAppContext) {
    // The hover text is the caller's detail plus the wire name on a second line; the visible
    // label stays compact. Only the tooltip side is testable here.
    let (_, cx) = cx.add_window_view(|_, _| gpui::Empty);
    let detail = "Hold with a movement key.\nKC_ACL0";
    let view = cx.update(|window, cx| Tooltip::text(detail)(window, cx));
    let tip = view.downcast::<Tooltip>().unwrap();
    cx.read_entity(&tip, |t, _| assert_eq!(t.text_str(), detail));
}

// ===== Switch, segmented, chip, disclosure, resize tests =====

/// Renders whatever `build` returns, with one focus handle the builder can track.
struct Probe {
    focus: FocusHandle,
    build: Box<dyn Fn(&FocusHandle) -> AnyElement>,
}

impl Focusable for Probe {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child((self.build)(&self.focus))
    }
}

fn mount(
    cx: &mut TestAppContext,
    build: impl Fn(&FocusHandle) -> AnyElement + 'static,
) -> &mut gpui::VisualTestContext {
    cx.update(|cx| {
        init_theme(
            cx,
            theme(Appearance::Light),
            theme(Appearance::Dark),
            ThemeMode::Light,
        )
    });
    let (probe, cx) = cx.add_window_view(move |_, cx| Probe {
        focus: cx.focus_handle().tab_stop(true),
        build: Box::new(build),
    });
    probe.update_in(cx, |p, window, cx| window.focus(&p.focus, cx));
    cx.run_until_parked();
    cx
}

fn options(labels: &[&'static str]) -> Vec<(SharedString, SharedString)> {
    labels
        .iter()
        .map(|l| (SharedString::from(*l), SharedString::from(*l)))
        .collect()
}

#[gpui::test]
fn switch_toggles_once_per_click(cx: &mut TestAppContext) {
    let toggles = Rc::new(RefCell::new(Vec::new()));
    let t = toggles.clone();
    let cx = mount(cx, move |_| {
        let t = t.clone();
        Switch::new("s", "Haptics", false)
            .on_toggle(move |next, _, _| t.borrow_mut().push(next))
            .into_any_element()
    });
    cx.simulate_click(point(px(5.), px(5.)), Modifiers::none());
    assert_eq!(*toggles.borrow(), vec![true]);
}

#[gpui::test]
fn switch_disabled_does_not_toggle(cx: &mut TestAppContext) {
    let toggles = Rc::new(RefCell::new(Vec::new()));
    let t = toggles.clone();
    let cx = mount(cx, move |_| {
        let t = t.clone();
        Switch::new("s", "Haptics", false)
            .disabled("Locked by firmware")
            .on_toggle(move |next, _, _| t.borrow_mut().push(next))
            .into_any_element()
    });
    cx.simulate_click(point(px(5.), px(5.)), Modifiers::none());
    press(cx, "space");
    assert!(toggles.borrow().is_empty());
}

#[gpui::test]
fn segmented_right_moves_selection(cx: &mut TestAppContext) {
    let picks = Rc::new(RefCell::new(Vec::new()));
    let p = picks.clone();
    let cx = mount(cx, move |focus| {
        let p = p.clone();
        Segmented::new("seg", options(&["a", "b", "c"]), 0)
            .track_focus(focus)
            .on_select(move |i, _, _| p.borrow_mut().push(i))
            .into_any_element()
    });
    press(cx, "right");
    assert_eq!(*picks.borrow(), vec![1]);
}

#[gpui::test]
fn segmented_right_wraps_to_first(cx: &mut TestAppContext) {
    let picks = Rc::new(RefCell::new(Vec::new()));
    let p = picks.clone();
    let cx = mount(cx, move |focus| {
        let p = p.clone();
        Segmented::new("seg", options(&["a", "b", "c"]), 2)
            .track_focus(focus)
            .on_select(move |i, _, _| p.borrow_mut().push(i))
            .into_any_element()
    });
    press(cx, "right");
    assert_eq!(*picks.borrow(), vec![0]);
}

#[gpui::test]
fn segmented_left_wraps_to_last(cx: &mut TestAppContext) {
    let picks = Rc::new(RefCell::new(Vec::new()));
    let p = picks.clone();
    let cx = mount(cx, move |focus| {
        let p = p.clone();
        Segmented::new("seg", options(&["a", "b", "c"]), 0)
            .track_focus(focus)
            .on_select(move |i, _, _| p.borrow_mut().push(i))
            .into_any_element()
    });
    press(cx, "left");
    assert_eq!(*picks.borrow(), vec![2]);
}

#[gpui::test]
fn disclosure_click_reports_next_state(cx: &mut TestAppContext) {
    let toggles = Rc::new(RefCell::new(Vec::new()));
    let t = toggles.clone();
    let cx = mount(cx, move |_| {
        let t = t.clone();
        Disclosure::new("d", "Advanced", false)
            .on_toggle(move |next, _, _| t.borrow_mut().push(next))
            .into_any_element()
    });
    cx.simulate_click(point(px(5.), px(5.)), Modifiers::none());
    assert_eq!(*toggles.borrow(), vec![true]);
}

#[gpui::test]
fn disclosure_open_click_closes(cx: &mut TestAppContext) {
    let toggles = Rc::new(RefCell::new(Vec::new()));
    let t = toggles.clone();
    let cx = mount(cx, move |_| {
        let t = t.clone();
        Disclosure::new("d", "Advanced", true)
            .on_toggle(move |next, _, _| t.borrow_mut().push(next))
            .into_any_element()
    });
    cx.simulate_click(point(px(5.), px(5.)), Modifiers::none());
    assert_eq!(*toggles.borrow(), vec![false]);
}

#[gpui::test]
fn resize_keys_emit_signed_steps(cx: &mut TestAppContext) {
    let deltas = Rc::new(RefCell::new(Vec::new()));
    let d = deltas.clone();
    let cx = mount(cx, move |focus| {
        let d = d.clone();
        ResizeHandle::new("r", Axis::Vertical, "Sidebar width")
            .track_focus(focus)
            .on_drag(move |delta, _, _| d.borrow_mut().push(delta))
            .into_any_element()
    });
    press(cx, "left");
    press(cx, "right");
    press(cx, "shift-left");
    assert_eq!(*deltas.borrow(), vec![10., -10., 40.]);
}

#[gpui::test]
fn resize_horizontal_uses_up_and_down(cx: &mut TestAppContext) {
    let deltas = Rc::new(RefCell::new(Vec::new()));
    let d = deltas.clone();
    let cx = mount(cx, move |focus| {
        let d = d.clone();
        ResizeHandle::new("r", Axis::Horizontal, "Panel height")
            .track_focus(focus)
            .on_drag(move |delta, _, _| d.borrow_mut().push(delta))
            .into_any_element()
    });
    press(cx, "up");
    press(cx, "down");
    assert_eq!(*deltas.borrow(), vec![10., -10.]);
}

#[gpui::test]
fn resize_home_and_end_ask_for_the_limits(cx: &mut TestAppContext) {
    let limits = Rc::new(RefCell::new(Vec::new()));
    let l = limits.clone();
    let cx = mount(cx, move |focus| {
        let l = l.clone();
        ResizeHandle::new("r", Axis::Vertical, "Sidebar width")
            .track_focus(focus)
            .on_limit(move |limit, _, _| l.borrow_mut().push(limit))
            .into_any_element()
    });
    press(cx, "home");
    press(cx, "end");
    assert_eq!(*limits.borrow(), vec![ResizeLimit::Min, ResizeLimit::Max]);
}

#[gpui::test]
fn resize_commit_runs_after_each_key_step_and_limit(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    let cx = mount(cx, move |focus| {
        let (a, b, c) = (l.clone(), l.clone(), l.clone());
        ResizeHandle::new("r", Axis::Vertical, "Sidebar width")
            .track_focus(focus)
            .on_drag(move |_, _, _| a.borrow_mut().push("drag"))
            .on_limit(move |_, _, _| b.borrow_mut().push("limit"))
            .on_commit(move |_, _| c.borrow_mut().push("commit"))
            .into_any_element()
    });
    press(cx, "left");
    press(cx, "end");
    assert_eq!(*log.borrow(), vec!["drag", "commit", "limit", "commit"]);
}

#[gpui::test]
fn resize_commit_runs_once_after_a_mouse_drag(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    let cx = mount(cx, move |focus| {
        let (a, b, c) = (l.clone(), l.clone(), l.clone());
        ResizeHandle::new("r", Axis::Vertical, "Sidebar width")
            .track_focus(focus)
            .on_drag(move |_, _, _| a.borrow_mut().push("drag"))
            .on_reset(move |_, _| b.borrow_mut().push("reset"))
            .on_commit(move |_, _| c.borrow_mut().push("commit"))
            .into_any_element()
    });
    let from = point(px(4.), px(20.));
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, Modifiers::none());
    for x in [14., 30.] {
        cx.simulate_mouse_move(
            point(px(x), px(20.)),
            gpui::MouseButton::Left,
            Modifiers::none(),
        );
    }
    cx.simulate_mouse_up(
        point(px(1.), px(20.)),
        gpui::MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    let log_now = log.borrow().clone();
    assert!(log_now.contains(&"drag"), "{log_now:?}");
    assert_eq!(
        log_now.iter().filter(|e| **e == "commit").count(),
        1,
        "{log_now:?}"
    );
    assert_eq!(log_now.last(), Some(&"commit"));
}
