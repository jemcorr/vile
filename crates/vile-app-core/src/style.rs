//! Colour tokens from `app/src/canvas.css`, colour parsing and the keycap kind mapping from `Keycap.svelte`.

/// The theme a token lookup uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeKind {
    /// The default dark theme, the `:root` block.
    Dark,
    /// The light theme, `:root[data-theme="light"]`, which overrides some dark values.
    Light,
}

/// Every custom property declared in the `:root` block of `canvas.css`, in file order.
pub const DARK: &[(&str, &str)] = &[
    ("--bg", "#141416"),
    ("--fg", "#efeff2"),
    ("--muted", "#a2a2ab"),
    ("--chrome", "#1c1c1f"),
    ("--panel", "#1a1a1d"),
    ("--well", "#111113"),
    ("--control", "#29292e"),
    ("--hover", "#34343b"),
    ("--edge", "#35353c"),
    ("--subtle-edge", "#2b2b31"),
    ("--key-bg", "#2c2d33"),
    ("--key-fg", "#efeff2"),
    (
        "--key-no-bg",
        "color-mix(in srgb, var(--key-bg) 35%, var(--bg))",
    ),
    (
        "--key-trns-bg",
        "color-mix(in srgb, var(--key-bg) 67.5%, var(--bg))",
    ),
    ("--key-border", "#45464f"),
    ("--key-layer", "#27394e"),
    ("--key-mod", "#423a2b"),
    ("--key-macro", "#3c304d"),
    ("--key-media", "#1f4440"),
    ("--selected", "#2e5585"),
    ("--selected-hover", "#3a679d"),
    ("--changed", "#efad60"),
    ("--cursor", "#94bffa"),
    ("--on-primary", "#19191c"),
    ("--r-control", "7px"),
    ("--r-panel", "12px"),
    ("--space-1", "4px"),
    ("--space-2", "8px"),
    ("--space-3", "12px"),
    ("--space-4", "16px"),
    ("--space-5", "24px"),
    ("--font-mono", "ui-monospace, \"SF Mono\", Menlo, monospace"),
];

/// Custom properties declared in `:root[data-theme="light"]`, in file order.
pub const LIGHT_OVERRIDES: &[(&str, &str)] = &[
    ("--bg", "#f5f5f7"),
    ("--fg", "#242429"),
    ("--muted", "#676771"),
    ("--chrome", "#fbfbfc"),
    ("--panel", "#fafafb"),
    ("--well", "#efeff2"),
    ("--control", "#ebebef"),
    ("--hover", "#e1e1e7"),
    ("--edge", "#d6d6de"),
    ("--subtle-edge", "#e3e3e9"),
    ("--key-bg", "#ffffff"),
    ("--key-fg", "#282830"),
    (
        "--key-no-bg",
        "color-mix(in srgb, var(--key-bg) 35%, var(--bg))",
    ),
    (
        "--key-trns-bg",
        "color-mix(in srgb, var(--key-bg) 67.5%, var(--bg))",
    ),
    ("--key-border", "#ccccd6"),
    ("--key-layer", "#e1e9f5"),
    ("--key-mod", "#f1e9db"),
    ("--key-macro", "#eae1f2"),
    ("--key-media", "#d5eeea"),
    ("--selected", "#d2e2fa"),
    ("--selected-hover", "#bdd5f7"),
    ("--changed", "#a26115"),
    ("--cursor", "#4276b5"),
    ("--on-primary", "#ffffff"),
];

/// Returns the raw CSS value of a custom property, such as `"#141416"` or `"color-mix(...)"`.
/// Light returns its override, or the dark value when light does not override the name.
pub fn token(theme: ThemeKind, name: &str) -> Option<&'static str> {
    if theme == ThemeKind::Light
        && let Some(value) = find(LIGHT_OVERRIDES, name)
    {
        return Some(value);
    }
    find(DARK, name)
}

fn find(table: &'static [(&'static str, &'static str)], name: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| *value)
}

/// An sRGB colour. `a` runs from 0.0 (transparent) to 1.0 (opaque).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// Alpha, 0.0 to 1.0.
    pub a: f32,
}

/// Parses `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(r, g, b)`, `rgba(r, g, b, a)` and `transparent`.
/// Returns None for anything else, including `var(...)` and `color-mix(...)`.
pub fn parse_color(value: &str) -> Option<Rgba> {
    let value = value.trim().to_ascii_lowercase();
    if value == "transparent" {
        return Some(Rgba {
            r: 0,
            g: 0,
            b: 0,
            a: 0.0,
        });
    }
    if let Some(hex) = value.strip_prefix('#') {
        return parse_hex(hex);
    }
    if let Some(args) = value
        .strip_prefix("rgba(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<&str> = args.split(',').map(str::trim).collect();
        if parts.len() != 4 {
            return None;
        }
        let a: f32 = parts[3].parse().ok()?;
        if !(0.0..=1.0).contains(&a) {
            return None;
        }
        return Some(Rgba {
            a,
            ..parse_rgb_channels(&parts[..3])?
        });
    }
    if let Some(args) = value
        .strip_prefix("rgb(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<&str> = args.split(',').map(str::trim).collect();
        if parts.len() != 3 {
            return None;
        }
        return parse_rgb_channels(&parts);
    }
    None
}

/// Reads three integer channels from `rgb()` arguments, each 0 to 255. Alpha is opaque.
fn parse_rgb_channels(parts: &[&str]) -> Option<Rgba> {
    Some(Rgba {
        r: parts[0].parse().ok()?,
        g: parts[1].parse().ok()?,
        b: parts[2].parse().ok()?,
        a: 1.0,
    })
}

/// Reads the digits of a hex colour, without the leading `#`.
fn parse_hex(hex: &str) -> Option<Rgba> {
    if !hex.is_ascii() {
        return None;
    }
    let digits: Vec<u8> = hex
        .bytes()
        .map(|b| (b as char).to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    let (r, g, b, a) = match digits.len() {
        3 => (digits[0] * 17, digits[1] * 17, digits[2] * 17, 255),
        6 => (
            digits[0] * 16 + digits[1],
            digits[2] * 16 + digits[3],
            digits[4] * 16 + digits[5],
            255,
        ),
        8 => (
            digits[0] * 16 + digits[1],
            digits[2] * 16 + digits[3],
            digits[4] * 16 + digits[5],
            digits[6] * 16 + digits[7],
        ),
        _ => return None,
    };
    Some(Rgba {
        r,
        g,
        b,
        a: f32::from(a) / 255.0,
    })
}

/// Resolves a colour token and parses it. A value of exactly `var(--x)` resolves one level through the same theme first.
pub fn color(theme: ThemeKind, name: &str) -> Option<Rgba> {
    let value = token(theme, name)?;
    let resolved = match value
        .trim()
        .strip_prefix("var(--")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        Some(inner) => token(theme, &format!("--{inner}"))?,
        None => value,
    };
    parse_color(resolved)
}

/// The colour class of a keycap, as `keycapKind` in `app/src/components/Keycap.svelte` returns it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeycapKind {
    /// Picker category `Mouse`.
    Mouse,
    /// Picker category `Media`.
    Media,
    /// Keycode 0.
    No,
    /// Keycode 1.
    Trns,
    /// Keycodes 0xe0 to 0xe7.
    Modifier,
    /// Other basic keycodes below 0x0100.
    Basic,
    /// Modifier mask keycodes, 0x0100 to 0x1fff.
    Mods,
    /// Mod-tap keycodes, 0x2000 to 0x3fff.
    ModTap,
    /// Layer-tap keycodes, 0x4000 to 0x4fff.
    LayerTap,
    /// Layer-mod keycodes, 0x5000 to 0x51ff.
    LayerMod,
    /// Layer keycodes.
    Layer,
    /// One-shot mod keycodes, 0x52a0 to 0x52bf.
    OneShotMod,
    /// Tap dance keycodes, 0x5700 to 0x57ff.
    TapDance,
    /// Macro keycodes, 0x7700 to 0x77ff.
    Macro,
    /// User keycodes, 0x7e00 to 0x7e3f.
    User,
    /// Anything else.
    Other,
}

impl KeycapKind {
    /// The TypeScript string for this kind, such as `"modTap"` or `"layerTap"`.
    pub fn id(&self) -> &'static str {
        match self {
            KeycapKind::Mouse => "mouse",
            KeycapKind::Media => "media",
            KeycapKind::No => "no",
            KeycapKind::Trns => "trns",
            KeycapKind::Modifier => "modifier",
            KeycapKind::Basic => "basic",
            KeycapKind::Mods => "mods",
            KeycapKind::ModTap => "modTap",
            KeycapKind::LayerTap => "layerTap",
            KeycapKind::LayerMod => "layerMod",
            KeycapKind::Layer => "layer",
            KeycapKind::OneShotMod => "oneShotMod",
            KeycapKind::TapDance => "tapDance",
            KeycapKind::Macro => "macro",
            KeycapKind::User => "user",
            KeycapKind::Other => "other",
        }
    }
}

/// Assigns a keycap kind from a keycode and its picker category. The category `Mouse` or `Media` wins over the code.
pub fn keycap_kind(code: u16, category: &str) -> KeycapKind {
    use KeycapKind::*;
    if category == "Mouse" {
        return Mouse;
    }
    if category == "Media" {
        return Media;
    }
    match code {
        0 => No,
        1 => Trns,
        0x0002..=0x00ff => {
            if (0xe0..=0xe7).contains(&code) {
                Modifier
            } else {
                Basic
            }
        }
        0x0100..=0x1fff => Mods,
        0x2000..=0x3fff => ModTap,
        0x4000..=0x4fff => LayerTap,
        0x5000..=0x51ff => LayerMod,
        0x5200..=0x529f => Layer,
        0x52a0..=0x52bf => OneShotMod,
        0x52c0..=0x52ff => Layer,
        0x5700..=0x57ff => TapDance,
        0x7700..=0x77ff => Macro,
        0x7e00..=0x7e3f => User,
        _ => Other,
    }
}
