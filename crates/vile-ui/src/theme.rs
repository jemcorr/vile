//! Theme colours, metrics and light/dark mode handling.
//!
//! The caller supplies a light and a dark [`Theme`]. [`init`] stores the active one as a GPUI
//! global, and [`ActiveTheme::theme`] reads it (`cx.theme()`). With [`ThemeMode::System`] the
//! active theme follows the window appearance once [`observe_window`] runs for a window.
//! No contrast adjustment happens: a dark theme stays exactly as the caller defined it.

use gpui::{App, Global, Hsla, Pixels, SharedString, Subscription, Window, WindowAppearance, px};

/// The name GPUI resolves to the platform UI font (`.AppleSystemUIFont` on macOS, the
/// text system's fallback family on Linux). See `gpui::Font::default`.
pub const SYSTEM_UI_FONT: &str = ".SystemUIFont";

/// Light or dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Appearance {
    /// A light theme.
    Light,
    /// A dark theme.
    Dark,
}

/// Which theme the app uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ThemeMode {
    /// Follow the window (operating system) appearance.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

/// Resolves a mode and a window appearance to a theme appearance.
/// Vibrant variants count as their plain variant.
pub fn resolve(mode: ThemeMode, window: WindowAppearance) -> Appearance {
    match mode {
        ThemeMode::Light => Appearance::Light,
        ThemeMode::Dark => Appearance::Dark,
        ThemeMode::System => match window {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Appearance::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
        },
    }
}

/// Semantic colour roles.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeColors {
    /// App background (`--bg`).
    pub background: Hsla,
    /// Panels and cards (`--panel`).
    pub surface: Hsla,
    /// Toolbars, bars and popups (`--chrome`).
    pub surface_raised: Hsla,
    /// Recessed areas such as wells and inputs (`--well`).
    pub surface_sunken: Hsla,
    /// Idle control fill (`--control`).
    pub control: Hsla,
    /// Hovered control fill (`--hover`).
    pub control_hover: Hsla,
    /// Subtle divider (`--subtle-edge`).
    pub border: Hsla,
    /// Stronger border (`--edge`).
    pub border_strong: Hsla,
    /// Primary text (`--fg`).
    pub text: Hsla,
    /// Secondary text (`--muted`).
    pub text_muted: Hsla,
    /// Tertiary text.
    pub text_faint: Hsla,
    /// Accent (`--cursor`).
    pub accent: Hsla,
    /// Text on an accent fill (`--on-primary`).
    pub accent_text: Hsla,
    /// Keyboard focus ring.
    pub focus_ring: Hsla,
    /// Selected item fill (`--selected`).
    pub selection: Hsla,
    /// Selected item fill when hovered (`--selected-hover`).
    pub selection_hover: Hsla,
    /// Error colour.
    pub danger: Hsla,
    /// Warning colour.
    pub warning: Hsla,
    /// Success colour.
    pub success: Hsla,
    /// Backdrop behind modal overlays.
    pub scrim: Hsla,
    /// Tooltip fill.
    pub tooltip_bg: Hsla,
    /// Tooltip text.
    pub tooltip_text: Hsla,
    /// Keycap fill, basic keys (`--key-bg`).
    pub key_basic: Hsla,
    /// Keycap fill, modifier keys.
    pub key_modifier: Hsla,
    /// Keycap fill, modifier masks.
    pub key_mods: Hsla,
    /// Keycap fill, mod-tap keys.
    pub key_mod_tap: Hsla,
    /// Keycap fill, layer-tap keys.
    pub key_layer_tap: Hsla,
    /// Keycap fill, layer-mod keys.
    pub key_layer_mod: Hsla,
    /// Keycap fill, layer keys.
    pub key_layer: Hsla,
    /// Keycap fill, one-shot modifiers.
    pub key_one_shot_mod: Hsla,
    /// Keycap fill, tap dance keys.
    pub key_tap_dance: Hsla,
    /// Keycap fill, macro keys.
    pub key_macro: Hsla,
    /// Keycap fill, user keys.
    pub key_user: Hsla,
    /// Keycap fill, mouse keys.
    pub key_mouse: Hsla,
    /// Keycap fill, media keys.
    pub key_media: Hsla,
    /// Keycap fill, "no" keys.
    pub key_no: Hsla,
    /// Keycap fill, transparent keys.
    pub key_trns: Hsla,
    /// Keycap fill, any other key.
    pub key_other: Hsla,
    /// Keycap legend text (`--key-fg`).
    pub key_text: Hsla,
    /// Keycap outline (`--key-border`).
    pub key_border: Hsla,
    /// Marker for a changed key (`--changed`).
    pub changed_marker: Hsla,
}

/// Sizes taken from `app/src/canvas.css`.
#[derive(Debug, Clone, PartialEq)]
pub struct Metrics {
    /// 4px (`--space-1`).
    pub space_1: Pixels,
    /// 8px (`--space-2`).
    pub space_2: Pixels,
    /// 12px (`--space-3`).
    pub space_3: Pixels,
    /// 16px (`--space-4`).
    pub space_4: Pixels,
    /// 24px (`--space-5`).
    pub space_5: Pixels,
    /// Control radius, 7px (`--r-control`).
    pub radius_control: Pixels,
    /// Panel radius, 12px (`--r-panel`).
    pub radius_panel: Pixels,
    /// 9px.
    pub font_size_xxs: Pixels,
    /// 10px.
    pub font_size_xs: Pixels,
    /// 11px.
    pub font_size_sm: Pixels,
    /// 12px.
    pub font_size_md: Pixels,
    /// Body size, 13px (`body`).
    pub font_size_base: Pixels,
    /// 14px.
    pub font_size_lg: Pixels,
    /// 16px.
    pub font_size_xl: Pixels,
    /// 19px.
    pub font_size_xxl: Pixels,
    /// 25px.
    pub font_size_display: Pixels,
    /// Body line height as a multiple of the font size, 1.4.
    pub line_height_base: f32,
    /// 1.2 (titles).
    pub line_height_tight: f32,
    /// 1.25 (captions).
    pub line_height_snug: f32,
    /// 1.65 (help text).
    pub line_height_relaxed: f32,
    /// Standard control height, 30px.
    pub control_height: Pixels,
    /// Compact control height, 24px.
    pub control_height_sm: Pixels,
    /// Smallest control height, 20px.
    pub control_height_xs: Pixels,
    /// Bar height, 39px.
    pub bar_height: Pixels,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            space_1: px(4.),
            space_2: px(8.),
            space_3: px(12.),
            space_4: px(16.),
            space_5: px(24.),
            radius_control: px(7.),
            radius_panel: px(12.),
            font_size_xxs: px(9.),
            font_size_xs: px(10.),
            font_size_sm: px(11.),
            font_size_md: px(12.),
            font_size_base: px(13.),
            font_size_lg: px(14.),
            font_size_xl: px(16.),
            font_size_xxl: px(19.),
            font_size_display: px(25.),
            line_height_base: 1.4,
            line_height_tight: 1.2,
            line_height_snug: 1.25,
            line_height_relaxed: 1.65,
            control_height: px(30.),
            control_height_sm: px(24.),
            control_height_xs: px(20.),
            bar_height: px(39.),
        }
    }
}

/// The active theme. Stored as a GPUI global.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// Colour roles.
    pub colors: ThemeColors,
    /// Sizes.
    pub metrics: Metrics,
    /// UI font family. Use [`SYSTEM_UI_FONT`] for the platform font.
    pub ui_font: SharedString,
    /// Light or dark.
    pub appearance: Appearance,
}

impl Global for Theme {}

/// Holds both themes and the mode.
struct ThemeRegistry {
    light: Theme,
    dark: Theme,
    mode: ThemeMode,
}

impl Global for ThemeRegistry {}

/// Reads the active theme from the app context.
pub trait ActiveTheme {
    /// The active theme. Panics when [`init`] has not run.
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

/// Stores both themes and activates the one `mode` selects.
/// Call [`observe_window`] for each window so `ThemeMode::System` tracks appearance changes.
pub fn init(cx: &mut App, light: Theme, dark: Theme, mode: ThemeMode) {
    cx.set_global(ThemeRegistry { light, dark, mode });
    apply(cx, cx.window_appearance());
}

/// Changes the mode and refreshes all windows.
pub fn set_mode(cx: &mut App, mode: ThemeMode) {
    cx.global_mut::<ThemeRegistry>().mode = mode;
    apply(cx, cx.window_appearance());
}

/// The current mode.
pub fn mode(cx: &App) -> ThemeMode {
    cx.global::<ThemeRegistry>().mode
}

/// Makes `ThemeMode::System` follow this window's appearance. Call it once per window.
/// The observer lives as long as the window; the returned subscription is already detached.
pub fn observe_window(window: &mut Window, cx: &mut App) {
    apply(cx, window.appearance());
    window
        .observe_window_appearance(|window, cx| apply(cx, window.appearance()))
        .detach();
}

/// Same as [`observe_window`], but the caller owns the subscription.
pub fn observe_window_owned(window: &mut Window, cx: &mut App) -> Subscription {
    apply(cx, window.appearance());
    window.observe_window_appearance(|window, cx| apply(cx, window.appearance()))
}

/// Picks the theme for the current mode and `system` appearance, then refreshes windows
/// when the active theme changed.
fn apply(cx: &mut App, system: WindowAppearance) {
    let registry = cx.global::<ThemeRegistry>();
    let theme = match resolve(registry.mode, system) {
        Appearance::Light => registry.light.clone(),
        Appearance::Dark => registry.dark.clone(),
    };
    let mode = registry.mode;
    // Native window chrome follows the forced mode. `None` resumes system tracking.
    cx.set_window_appearance(match mode {
        ThemeMode::System => None,
        ThemeMode::Light => Some(WindowAppearance::Light),
        ThemeMode::Dark => Some(WindowAppearance::Dark),
    });
    if cx.try_global::<Theme>() != Some(&theme) {
        cx.set_global(theme);
        cx.refresh_windows();
    }
}
