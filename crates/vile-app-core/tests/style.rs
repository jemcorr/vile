use vile_app_core::style::{
    DARK, KeycapKind, LIGHT_OVERRIDES, Rgba, ThemeKind, color, keycap_kind, parse_color, token,
};

/// Counts from `app/src/canvas.css`: 32 declarations in the `:root` block, 24 in `:root[data-theme="light"]`.
#[test]
fn token_counts_match_the_css_blocks() {
    assert_eq!(DARK.len(), 32);
    assert_eq!(LIGHT_OVERRIDES.len(), 24);
}

#[test]
fn dark_tokens_have_exact_values() {
    assert_eq!(token(ThemeKind::Dark, "--bg"), Some("#141416"));
    assert_eq!(token(ThemeKind::Dark, "--fg"), Some("#efeff2"));
    assert_eq!(token(ThemeKind::Dark, "--key-media"), Some("#1f4440"));
    assert_eq!(token(ThemeKind::Dark, "--cursor"), Some("#94bffa"));
    assert_eq!(token(ThemeKind::Dark, "--r-control"), Some("7px"));
    assert_eq!(token(ThemeKind::Dark, "--space-5"), Some("24px"));
    assert_eq!(
        token(ThemeKind::Dark, "--font-mono"),
        Some(r#"ui-monospace, "SF Mono", Menlo, monospace"#)
    );
    assert_eq!(
        token(ThemeKind::Dark, "--key-no-bg"),
        Some("color-mix(in srgb, var(--key-bg) 35%, var(--bg))")
    );
}

#[test]
fn light_overrides_win_and_fall_back_to_dark() {
    assert_eq!(token(ThemeKind::Light, "--bg"), Some("#f5f5f7"));
    assert_eq!(token(ThemeKind::Light, "--key-media"), Some("#d5eeea"));
    assert_eq!(token(ThemeKind::Light, "--changed"), Some("#a26115"));
    assert_eq!(token(ThemeKind::Light, "--r-control"), Some("7px"));
    assert_eq!(token(ThemeKind::Light, "--key-fg"), Some("#282830"));
    assert_eq!(
        token(ThemeKind::Light, "--font-mono"),
        Some(r#"ui-monospace, "SF Mono", Menlo, monospace"#)
    );
}

#[test]
fn unknown_token_is_none() {
    assert_eq!(token(ThemeKind::Dark, "--nope"), None);
    assert_eq!(token(ThemeKind::Light, "bg"), None);
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Option<Rgba> {
    Some(Rgba { r, g, b, a })
}

#[test]
fn parses_hex_forms() {
    assert_eq!(parse_color("#141416"), rgba(0x14, 0x14, 0x16, 1.0));
    assert_eq!(parse_color("#fff"), rgba(255, 255, 255, 1.0));
    assert_eq!(parse_color("#F0A"), rgba(0xff, 0x00, 0xaa, 1.0));
    assert_eq!(parse_color("#00000080"), rgba(0, 0, 0, 128.0 / 255.0));
    assert_eq!(parse_color("#ffffffff"), rgba(255, 255, 255, 1.0));
}

#[test]
fn parses_rgb_and_rgba_functions() {
    assert_eq!(parse_color("rgb(1, 2, 3)"), rgba(1, 2, 3, 1.0));
    assert_eq!(parse_color("rgb(1,2,3)"), rgba(1, 2, 3, 1.0));
    assert_eq!(parse_color("rgba(1, 2, 3, 0.5)"), rgba(1, 2, 3, 0.5));
    assert_eq!(parse_color("rgba(0, 0, 0, 0)"), rgba(0, 0, 0, 0.0));
}

#[test]
fn parses_transparent() {
    assert_eq!(parse_color("transparent"), rgba(0, 0, 0, 0.0));
}

#[test]
fn rejects_everything_else() {
    for value in [
        "var(--bg)",
        "color-mix(in srgb, #fff 50%, #000)",
        "#12",
        "#1234",
        "#ggg",
        "#",
        "",
        "7px",
        "rgb(256, 0, 0)",
        "rgb(1, 2)",
        "rgb(1, 2, 3, 4)",
        "rgba(0, 0, 0, 1.5)",
        "rgba(0, 0, 0, -0.1)",
        "rgba(0, 0, 0, nan)",
        "rgb(10%, 0, 0)",
        "red",
    ] {
        assert_eq!(parse_color(value), None, "input {value:?}");
    }
}

#[test]
fn color_resolves_tokens_by_theme() {
    assert_eq!(color(ThemeKind::Light, "--fg"), rgba(0x24, 0x24, 0x29, 1.0));
    assert_eq!(color(ThemeKind::Dark, "--fg"), rgba(0xef, 0xef, 0xf2, 1.0));
    assert_eq!(color(ThemeKind::Dark, "--space-1"), None);
    assert_eq!(color(ThemeKind::Dark, "--nope"), None);
}

#[test]
fn color_mix_tokens_do_not_resolve() {
    assert_eq!(color(ThemeKind::Dark, "--key-no-bg"), None);
    assert_eq!(color(ThemeKind::Light, "--key-trns-bg"), None);
}

#[test]
fn keycap_kind_mouse_and_media_come_from_category() {
    assert_eq!(keycap_kind(0, "Mouse"), KeycapKind::Mouse);
    assert_eq!(keycap_kind(0x0004, "Mouse"), KeycapKind::Mouse);
    assert_eq!(keycap_kind(0x5200, "Media"), KeycapKind::Media);
    assert_eq!(keycap_kind(0x0004, "Basic"), KeycapKind::Basic);
}

#[test]
fn keycap_kind_no_and_trns() {
    assert_eq!(keycap_kind(0, "Basic"), KeycapKind::No);
    assert_eq!(keycap_kind(1, "Basic"), KeycapKind::Trns);
    assert_eq!(keycap_kind(2, "Basic"), KeycapKind::Basic);
}

#[test]
fn keycap_kind_basic_and_modifier_below_0100() {
    assert_eq!(keycap_kind(0x04, ""), KeycapKind::Basic);
    assert_eq!(keycap_kind(0xdf, ""), KeycapKind::Basic);
    assert_eq!(keycap_kind(0xe0, ""), KeycapKind::Modifier);
    assert_eq!(keycap_kind(0xe7, ""), KeycapKind::Modifier);
    assert_eq!(keycap_kind(0xe8, ""), KeycapKind::Basic);
    assert_eq!(keycap_kind(0xff, ""), KeycapKind::Basic);
}

#[test]
fn keycap_kind_mods_and_mod_tap() {
    assert_eq!(keycap_kind(0x0100, ""), KeycapKind::Mods);
    assert_eq!(keycap_kind(0x1fff, ""), KeycapKind::Mods);
    assert_eq!(keycap_kind(0x2000, ""), KeycapKind::ModTap);
    assert_eq!(keycap_kind(0x3fff, ""), KeycapKind::ModTap);
}

#[test]
fn keycap_kind_layer_tap_and_layer_mod() {
    assert_eq!(keycap_kind(0x4000, ""), KeycapKind::LayerTap);
    assert_eq!(keycap_kind(0x4fff, ""), KeycapKind::LayerTap);
    assert_eq!(keycap_kind(0x5000, ""), KeycapKind::LayerMod);
    assert_eq!(keycap_kind(0x51ff, ""), KeycapKind::LayerMod);
}

#[test]
fn keycap_kind_layer_and_one_shot_mod() {
    assert_eq!(keycap_kind(0x5200, ""), KeycapKind::Layer);
    assert_eq!(keycap_kind(0x529f, ""), KeycapKind::Layer);
    assert_eq!(keycap_kind(0x52a0, ""), KeycapKind::OneShotMod);
    assert_eq!(keycap_kind(0x52bf, ""), KeycapKind::OneShotMod);
    assert_eq!(keycap_kind(0x52c0, ""), KeycapKind::Layer);
    assert_eq!(keycap_kind(0x52ff, ""), KeycapKind::Layer);
    assert_eq!(keycap_kind(0x5300, ""), KeycapKind::Other);
}

#[test]
fn keycap_kind_tap_dance_macro_user() {
    assert_eq!(keycap_kind(0x5700, ""), KeycapKind::TapDance);
    assert_eq!(keycap_kind(0x57ff, ""), KeycapKind::TapDance);
    assert_eq!(keycap_kind(0x5800, ""), KeycapKind::Other);
    assert_eq!(keycap_kind(0x7700, ""), KeycapKind::Macro);
    assert_eq!(keycap_kind(0x77ff, ""), KeycapKind::Macro);
    assert_eq!(keycap_kind(0x7800, ""), KeycapKind::Other);
    assert_eq!(keycap_kind(0x7e00, ""), KeycapKind::User);
    assert_eq!(keycap_kind(0x7e3f, ""), KeycapKind::User);
    assert_eq!(keycap_kind(0x7e40, ""), KeycapKind::Other);
}

#[test]
fn keycap_kind_other_at_the_top_of_the_range() {
    assert_eq!(keycap_kind(0xffff, ""), KeycapKind::Other);
}

#[test]
fn keycap_kind_ids_match_the_typescript_strings() {
    let pairs = [
        (KeycapKind::Mouse, "mouse"),
        (KeycapKind::Media, "media"),
        (KeycapKind::No, "no"),
        (KeycapKind::Trns, "trns"),
        (KeycapKind::Modifier, "modifier"),
        (KeycapKind::Basic, "basic"),
        (KeycapKind::Mods, "mods"),
        (KeycapKind::ModTap, "modTap"),
        (KeycapKind::LayerTap, "layerTap"),
        (KeycapKind::LayerMod, "layerMod"),
        (KeycapKind::Layer, "layer"),
        (KeycapKind::OneShotMod, "oneShotMod"),
        (KeycapKind::TapDance, "tapDance"),
        (KeycapKind::Macro, "macro"),
        (KeycapKind::User, "user"),
        (KeycapKind::Other, "other"),
    ];
    for (kind, id) in pairs {
        assert_eq!(kind.id(), id);
    }
}
