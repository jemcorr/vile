//! Theme colours and metrics.
//! Maps the core colour tokens onto the `vile-ui` theme.
//!
//! Roles with no CSS token of their own (aliased or taken from a literal in `canvas.css`):
//! `text_faint` = `--muted`, `focus_ring` = `--cursor`, `danger` and `warning` = `--changed`,
//! `success` = `--cursor`, `tooltip_bg` = `--hover`, `tooltip_text` = `--fg`,
//! `scrim` = the literal `#00000066` of `.overlay` (`canvas.css` line 799, written `#0006`).
//! Keycap kinds without a CSS rule (`basic`, `user`, `other`) use `--key-bg`, the `.key rect` default.

// wired in WP2.2
#![allow(dead_code)]

use gpui::{Hsla, Rgba as GpuiRgba};
use vile_app_core::style::{self, KeycapKind, Rgba, ThemeKind};
use vile_ui::theme::{Appearance, Metrics, SYSTEM_UI_FONT, Theme, ThemeColors};

/// The scrim literal from `.canvas-app .overlay` (`#0006`).
const SCRIM: &str = "#00000066";

/// Builds the light and dark themes, in that order.
pub fn themes() -> (Theme, Theme) {
    (
        build(ThemeKind::Light, Appearance::Light),
        build(ThemeKind::Dark, Appearance::Dark),
    )
}

fn build(kind: ThemeKind, appearance: Appearance) -> Theme {
    Theme {
        colors: colors(kind),
        metrics: Metrics::default(),
        ui_font: SYSTEM_UI_FONT.into(),
        appearance,
    }
}

fn colors(kind: ThemeKind) -> ThemeColors {
    let t = |name: &str| to_hsla(token_color(kind, name, 0));
    let key = |k: KeycapKind| t(keycap_token(k));
    ThemeColors {
        background: t("--bg"),
        surface: t("--panel"),
        surface_raised: t("--chrome"),
        surface_sunken: t("--well"),
        control: t("--control"),
        control_hover: t("--hover"),
        border: t("--subtle-edge"),
        border_strong: t("--edge"),
        text: t("--fg"),
        text_muted: t("--muted"),
        text_faint: t("--muted"),
        accent: t("--cursor"),
        accent_text: t("--on-primary"),
        focus_ring: t("--cursor"),
        selection: t("--selected"),
        selection_hover: t("--selected-hover"),
        danger: t("--changed"),
        warning: t("--changed"),
        success: t("--cursor"),
        scrim: to_hsla(style::parse_color(SCRIM).expect("scrim literal parses")),
        tooltip_bg: t("--hover"),
        tooltip_text: t("--fg"),
        key_basic: key(KeycapKind::Basic),
        key_modifier: key(KeycapKind::Modifier),
        key_mods: key(KeycapKind::Mods),
        key_mod_tap: key(KeycapKind::ModTap),
        key_layer_tap: key(KeycapKind::LayerTap),
        key_layer_mod: key(KeycapKind::LayerMod),
        key_layer: key(KeycapKind::Layer),
        key_one_shot_mod: key(KeycapKind::OneShotMod),
        key_tap_dance: key(KeycapKind::TapDance),
        key_macro: key(KeycapKind::Macro),
        key_user: key(KeycapKind::User),
        key_mouse: key(KeycapKind::Mouse),
        key_media: key(KeycapKind::Media),
        key_no: key(KeycapKind::No),
        key_trns: key(KeycapKind::Trns),
        key_other: key(KeycapKind::Other),
        key_text: t("--key-fg"),
        key_border: t("--key-border"),
        changed_marker: t("--changed"),
    }
}

/// The fill token of a keycap kind, as the `.kind-*` rules in `Keycap.svelte` assign it.
fn keycap_token(kind: KeycapKind) -> &'static str {
    match kind {
        KeycapKind::Trns => "--key-trns-bg",
        KeycapKind::No => "--key-no-bg",
        KeycapKind::Layer | KeycapKind::LayerTap | KeycapKind::LayerMod => "--key-layer",
        KeycapKind::Modifier | KeycapKind::ModTap | KeycapKind::Mods | KeycapKind::OneShotMod => {
            "--key-mod"
        }
        KeycapKind::Macro | KeycapKind::TapDance => "--key-macro",
        KeycapKind::Media | KeycapKind::Mouse => "--key-media",
        KeycapKind::Basic | KeycapKind::User | KeycapKind::Other => "--key-bg",
    }
}

/// Resolves a token to a colour. Handles plain colours, `var(--x)` and `color-mix(in srgb, ...)`.
/// Panics on an unknown or unparseable token: the token tables are compiled in, so that is a bug.
fn token_color(kind: ThemeKind, name: &str, depth: u8) -> Rgba {
    let raw = style::token(kind, name).unwrap_or_else(|| panic!("missing token {name}"));
    value_color(kind, raw, depth).unwrap_or_else(|| panic!("unparseable token {name}: {raw}"))
}

fn value_color(kind: ThemeKind, value: &str, depth: u8) -> Option<Rgba> {
    if depth > 8 {
        return None;
    }
    let value = value.trim();
    if let Some(inner) = value
        .strip_prefix("var(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return Some(token_color(kind, inner.trim(), depth + 1));
    }
    if let Some(args) = value
        .strip_prefix("color-mix(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return color_mix(kind, args, depth);
    }
    style::parse_color(value)
}

/// Parses the arguments of `color-mix(in srgb, A p%, B)`. `B` gets the remaining `100 - p`.
/// Each side is a colour value; `A` may omit the percentage (then 50%).
fn color_mix(kind: ThemeKind, args: &str, depth: u8) -> Option<Rgba> {
    let parts = split_top_level(args);
    if parts.len() != 3 || parts[0].split_whitespace().collect::<Vec<_>>() != ["in", "srgb"] {
        return None;
    }
    let (a_value, a_pct) = split_percent(parts[1])?;
    let (b_value, b_pct) = split_percent(parts[2])?;
    let (pa, pb) = match (a_pct, b_pct) {
        (Some(a), Some(b)) => (a, b),
        (Some(a), None) => (a, 100.0 - a),
        (None, Some(b)) => (100.0 - b, b),
        (None, None) => (50.0, 50.0),
    };
    let total = pa + pb;
    if total <= 0.0 {
        return None;
    }
    let (wa, wb) = (pa / total, pb / total);
    let a = value_color(kind, a_value, depth + 1)?;
    let b = value_color(kind, b_value, depth + 1)?;
    let mix = |x: u8, y: u8| {
        (f32::from(x) * wa + f32::from(y) * wb)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Some(Rgba {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: a.a * wa + b.a * wb,
    })
}

/// Splits on commas that are not inside parentheses.
fn split_top_level(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(s[start..].trim());
    out
}

/// Splits `"<colour> <p>%"` into the colour and the optional percentage.
fn split_percent(s: &str) -> Option<(&str, Option<f32>)> {
    let s = s.trim();
    if let Some((head, tail)) = s.rsplit_once(char::is_whitespace)
        && let Some(num) = tail.strip_suffix('%')
        && let Ok(p) = num.parse::<f32>()
    {
        return Some((head.trim(), Some(p)));
    }
    Some((s, None))
}

fn to_hsla(c: Rgba) -> Hsla {
    GpuiRgba {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: c.a,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expect(kind: ThemeKind, name: &str) -> Hsla {
        to_hsla(style::color(kind, name).unwrap_or_else(|| panic!("no plain colour {name}")))
    }

    #[test]
    fn roles_come_from_tokens() {
        let (light, dark) = themes();
        for (theme, kind) in [(&light, ThemeKind::Light), (&dark, ThemeKind::Dark)] {
            let c = &theme.colors;
            assert_eq!(c.background, expect(kind, "--bg"));
            assert_eq!(c.surface, expect(kind, "--panel"));
            assert_eq!(c.surface_raised, expect(kind, "--chrome"));
            assert_eq!(c.border, expect(kind, "--subtle-edge"));
            assert_eq!(c.border_strong, expect(kind, "--edge"));
            assert_eq!(c.text, expect(kind, "--fg"));
            assert_eq!(c.text_muted, expect(kind, "--muted"));
            assert_eq!(c.accent, expect(kind, "--cursor"));
            assert_eq!(c.accent_text, expect(kind, "--on-primary"));
            assert_eq!(c.selection, expect(kind, "--selected"));
            assert_eq!(c.key_basic, expect(kind, "--key-bg"));
            assert_eq!(c.key_layer, expect(kind, "--key-layer"));
            assert_eq!(c.key_layer_tap, expect(kind, "--key-layer"));
            assert_eq!(c.key_mod_tap, expect(kind, "--key-mod"));
            assert_eq!(c.key_macro, expect(kind, "--key-macro"));
            assert_eq!(c.key_media, expect(kind, "--key-media"));
            assert_eq!(c.key_text, expect(kind, "--key-fg"));
            assert_eq!(c.key_border, expect(kind, "--key-border"));
            assert_eq!(c.changed_marker, expect(kind, "--changed"));
        }
        assert_eq!(light.appearance, Appearance::Light);
        assert_eq!(dark.appearance, Appearance::Dark);
    }

    #[test]
    fn dark_differs_from_light() {
        let (light, dark) = themes();
        assert_ne!(light.colors.background, dark.colors.background);
        assert_ne!(light.colors.text, dark.colors.text);
    }

    #[test]
    fn color_mix_is_computed() {
        // dark: mix(#2c2d33 35%, #141416): r = 44*.35 + 20*.65 = 28.4, g = 45*.35 + 20*.65 = 28.75,
        // b = 51*.35 + 22*.65 = 32.15
        let c = token_color(ThemeKind::Dark, "--key-no-bg", 0);
        assert_eq!((c.r, c.g, c.b, c.a), (28, 29, 32, 1.0));
        // light: mix(#fff 67.5%, #f5f5f7): r = 255*.675 + 245*.325 = 251.75, b = 255*.675 + 247*.325 = 252.4
        let c = token_color(ThemeKind::Light, "--key-trns-bg", 0);
        assert_eq!((c.r, c.g, c.b), (252, 252, 252));
        let (light, dark) = themes();
        assert_eq!(
            dark.colors.key_no,
            to_hsla(token_color(ThemeKind::Dark, "--key-no-bg", 0))
        );
        assert_ne!(light.colors.key_trns, light.colors.key_basic);
    }

    #[test]
    fn color_mix_forms() {
        let k = ThemeKind::Dark;
        let m = |s| color_mix(k, s, 0).map(|c| (c.r, c.g, c.b));
        assert_eq!(m("in srgb, #000000 25%, #ffffff"), Some((191, 191, 191)));
        assert_eq!(m("in srgb, #000000, #ffffff"), Some((128, 128, 128)));
        assert_eq!(m("in srgb, var(--bg) 100%, #ffffff"), Some((20, 20, 22)));
        assert_eq!(m("in oklab, #000000, #ffffff"), None);
    }

    #[test]
    fn every_token_resolves() {
        for kind in [ThemeKind::Light, ThemeKind::Dark] {
            for (name, value) in style::DARK {
                if value.starts_with('#') || value.starts_with("color-mix") {
                    token_color(kind, name, 0);
                }
            }
        }
    }
}
