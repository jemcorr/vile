//! Buttons, icons, assets and tooltips.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AppContext, AssetSource, Context, FocusHandle, Focusable, IntoElement, Modifiers,
    ParentElement, Render, Styled, TestAppContext, Window, div, point, px,
};
use vile_ui::controls::{Assets, Button, ButtonVariant, Icon};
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

/// vitest: components/tooltips.test.ts "uses the detailed field tooltip while preserving the compact visible description"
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

// vitest-skip: components/tooltips.test.ts "marks a keycap changed from the comparison point and shows the earlier value on hover" needs keycap and baseline view-model fields (a vile concept) and the DOM change mark; vile-ui owns neither
// vitest-skip: components/tooltips.test.ts "keeps the inspector heading compact and explains both the heading and base on hover" Svelte Inspector component and DOM headings; no counterpart in vile-ui
