//! Toast host: action and dismiss clicks, and no tab stops while hidden.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Context, FocusHandle, Focusable, InteractiveElement, IntoElement, Modifiers,
    ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window, div, point,
};
use vile_ui::controls::{Button, ButtonVariant};
use vile_ui::theme::{
    Appearance, Metrics, SYSTEM_UI_FONT, Theme, ThemeColors, ThemeMode, init as init_theme,
};
use vile_ui::toast::{Toast, ToastData};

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

#[derive(Clone, Default)]
struct Log {
    actions: Rc<Cell<usize>>,
    dismissed: Rc<Cell<usize>>,
}

struct Host {
    before: FocusHandle,
    visible: bool,
    dismissible: bool,
    log: Log,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let actions = self.log.actions.clone();
        let dismissed = self.log.dismissed.clone();
        let data = ToastData::new("Saved", "Dismiss message")
            .detail("Layout written to keyboard")
            .action("Undo", move |_, _| actions.set(actions.get() + 1))
            .dismissible(self.dismissible);
        div()
            .size_full()
            .child(
                div().debug_selector(|| "before".into()).child(
                    Button::new("before", "Before")
                        .variant(ButtonVariant::Secondary)
                        .track_focus(&self.before),
                ),
            )
            .child(
                div().debug_selector(|| "toast".into()).child(
                    Toast::new("toast", data)
                        .visible(self.visible)
                        .on_dismiss(move |_, _, _| dismissed.set(dismissed.get() + 1)),
                ),
            )
    }
}

impl Focusable for Host {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.before.clone()
    }
}

fn setup(
    cx: &mut TestAppContext,
    visible: bool,
    dismissible: bool,
) -> (gpui::Entity<Host>, Log, &mut VisualTestContext) {
    cx.update(|cx| {
        init_theme(
            cx,
            theme(Appearance::Light),
            theme(Appearance::Dark),
            ThemeMode::Light,
        )
    });
    let log = Log::default();
    let l = log.clone();
    let (host, cx) = cx.add_window_view(move |_, cx| Host {
        before: cx.focus_handle().tab_stop(true),
        visible,
        dismissible,
        log: l,
    });
    host.update_in(cx, |h, window, cx| window.focus(&h.before, cx));
    settle(cx);
    (host, log, cx)
}

/// Draws one frame so focus and bounds are recorded.
fn settle(cx: &mut VisualTestContext) {
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

fn center_of(cx: &mut VisualTestContext, selector: &'static str) -> gpui::Point<gpui::Pixels> {
    let b = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("no bounds for {selector}"));
    point(
        b.origin.x + b.size.width / 2.,
        b.origin.y + b.size.height / 2.,
    )
}

#[gpui::test]
fn action_click_runs_action(cx: &mut TestAppContext) {
    let (_, log, cx) = setup(cx, true, true);
    let p = center_of(cx, "toast-action");
    cx.simulate_click(p, Modifiers::none());
    settle(cx);
    assert_eq!(log.actions.get(), 1);
    assert_eq!(log.dismissed.get(), 0);
}

#[gpui::test]
fn dismiss_click_calls_on_dismiss(cx: &mut TestAppContext) {
    let (_, log, cx) = setup(cx, true, true);
    let p = center_of(cx, "toast-dismiss");
    cx.simulate_click(p, Modifiers::none());
    settle(cx);
    assert_eq!(log.dismissed.get(), 1);
    assert_eq!(log.actions.get(), 0);
}

#[gpui::test]
fn hidden_toast_has_no_tab_stops(cx: &mut TestAppContext) {
    let (_, log, cx) = setup(cx, false, true);
    // Tab from the button before the toast: the toast has no focusable child to land on.
    cx.update(|w, cx| w.focus_next(cx));
    settle(cx);
    assert!(cx.debug_bounds("toast-action").is_none());
    assert!(cx.debug_bounds("toast-dismiss").is_none());
    assert_eq!(log.actions.get(), 0);
    assert_eq!(log.dismissed.get(), 0);
}

#[gpui::test]
fn visible_toast_is_in_tab_order(cx: &mut TestAppContext) {
    let (_, _, cx) = setup(cx, true, true);
    cx.update(|w, cx| w.focus_next(cx));
    settle(cx);
    assert!(cx.debug_bounds("toast-action").is_some());
    assert!(cx.debug_bounds("toast-dismiss").is_some());
}

#[gpui::test]
fn a_toast_that_is_not_dismissible_has_no_dismiss_button(cx: &mut TestAppContext) {
    let (_, _, cx) = setup(cx, true, false);
    assert!(cx.debug_bounds("toast-action").is_some());
    assert!(cx.debug_bounds("toast-dismiss").is_none());
}
