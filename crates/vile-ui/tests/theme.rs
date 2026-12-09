//! Theme global, mode switching and system appearance tracking.

use gpui::{Hsla, TestAppContext, WindowAppearance, hsla};
use vile_ui::theme::{
    ActiveTheme, Appearance, Metrics, SYSTEM_UI_FONT, Theme, ThemeColors, ThemeMode, init, mode,
    observe_window, resolve, set_mode,
};

fn colors(c: Hsla) -> ThemeColors {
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
    }
}

fn theme(appearance: Appearance, lightness: f32) -> Theme {
    Theme {
        colors: colors(hsla(0., 0., lightness, 1.)),
        metrics: Metrics::default(),
        ui_font: SYSTEM_UI_FONT.into(),
        appearance,
    }
}

fn setup(cx: &mut TestAppContext, m: ThemeMode) {
    cx.update(|cx| {
        init(
            cx,
            theme(Appearance::Light, 0.95),
            theme(Appearance::Dark, 0.1),
            m,
        )
    });
}

fn current(cx: &mut TestAppContext) -> Appearance {
    cx.update(|cx| cx.theme().appearance)
}

#[gpui::test]
fn init_exposes_theme(cx: &mut TestAppContext) {
    setup(cx, ThemeMode::Dark);
    cx.update(|cx| {
        assert_eq!(cx.theme().appearance, Appearance::Dark);
        assert_eq!(cx.theme().colors.background.l, 0.1);
        assert_eq!(cx.theme().ui_font.as_ref(), SYSTEM_UI_FONT);
        assert_eq!(mode(cx), ThemeMode::Dark);
    });
}

#[gpui::test]
fn set_mode_switches(cx: &mut TestAppContext) {
    setup(cx, ThemeMode::Light);
    assert_eq!(current(cx), Appearance::Light);
    cx.update(|cx| set_mode(cx, ThemeMode::Dark));
    assert_eq!(current(cx), Appearance::Dark);
    cx.update(|cx| set_mode(cx, ThemeMode::Light));
    assert_eq!(current(cx), Appearance::Light);
}

// `TestWindow::simulate_appearance_change` is `pub` on a type GPUI does not export, and
// `TestAppContext::test_window` is `pub(crate)`, so tests cannot simulate an appearance change.
// The change path is `apply(window.appearance())`, covered by `resolve_table` plus these.
#[gpui::test]
fn observe_window_applies_window_appearance(cx: &mut TestAppContext) {
    setup(cx, ThemeMode::System);
    let window = cx.add_window(|_, _| gpui::Empty);
    window
        .update(cx, |_, window, cx| observe_window(window, cx))
        .unwrap();
    // The test platform reports a light window.
    assert_eq!(current(cx), Appearance::Light);
}

#[gpui::test]
fn forced_mode_ignores_window_appearance(cx: &mut TestAppContext) {
    setup(cx, ThemeMode::Dark);
    let window = cx.add_window(|_, _| gpui::Empty);
    window
        .update(cx, |_, window, cx| observe_window(window, cx))
        .unwrap();
    assert_eq!(current(cx), Appearance::Dark);
}

#[test]
fn resolve_table() {
    use Appearance::*;
    use WindowAppearance as W;
    assert_eq!(resolve(ThemeMode::Light, W::Dark), Light);
    assert_eq!(resolve(ThemeMode::Dark, W::Light), Dark);
    assert_eq!(resolve(ThemeMode::System, W::Light), Light);
    assert_eq!(resolve(ThemeMode::System, W::VibrantLight), Light);
    assert_eq!(resolve(ThemeMode::System, W::Dark), Dark);
    assert_eq!(resolve(ThemeMode::System, W::VibrantDark), Dark);
}
