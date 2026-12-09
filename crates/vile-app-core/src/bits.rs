//! Modifier and option bit names and labels (from `bits.ts`).

/// A bit position and its wire-facing name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitName {
    /// Bit position (0 is the least significant bit).
    pub bit: u32,
    /// Name shown next to the bit.
    pub name: &'static str,
}

/// 8-bit modifier masks used by key overrides and alt repeat keys.
pub const MOD_BITS: &[BitName] = &[
    BitName {
        bit: 0,
        name: "LCTL",
    },
    BitName {
        bit: 1,
        name: "LSFT",
    },
    BitName {
        bit: 2,
        name: "LALT",
    },
    BitName {
        bit: 3,
        name: "LGUI",
    },
    BitName {
        bit: 4,
        name: "RCTL",
    },
    BitName {
        bit: 5,
        name: "RSFT",
    },
    BitName {
        bit: 6,
        name: "RALT",
    },
    BitName {
        bit: 7,
        name: "RGUI",
    },
];

/// Option bits of a key override.
pub const KEY_OVERRIDE_OPTION_BITS: &[BitName] = &[
    BitName {
        bit: 0,
        name: "activation: trigger down",
    },
    BitName {
        bit: 1,
        name: "activation: required mod down",
    },
    BitName {
        bit: 2,
        name: "activation: negative mod up",
    },
    BitName {
        bit: 3,
        name: "one mod",
    },
    BitName {
        bit: 4,
        name: "no reregister trigger",
    },
    BitName {
        bit: 5,
        name: "no unregister on other key down",
    },
    BitName {
        bit: 7,
        name: "enabled",
    },
];

/// Option bits of an alt repeat entry.
pub const ALT_REPEAT_OPTION_BITS: &[BitName] = &[
    BitName {
        bit: 0,
        name: "default to this alt key",
    },
    BitName {
        bit: 1,
        name: "bidirectional",
    },
    BitName {
        bit: 2,
        name: "ignore mod handedness",
    },
    BitName {
        bit: 3,
        name: "enabled",
    },
];

/// Short names for modifier masks, shown next to the wire names.
pub const MOD_LABELS: &[(&str, &str)] = &[
    ("LCTL", "L Ctrl"),
    ("LSFT", "L Shift"),
    ("LALT", "L Alt"),
    ("LGUI", "L Gui"),
    ("RCTL", "R Ctrl"),
    ("RSFT", "R Shift"),
    ("RALT", "R Alt"),
    ("RGUI", "R Gui"),
];

/// Short labels for key override options.
pub const KEY_OVERRIDE_OPTION_LABELS: &[(&str, &str)] = &[
    ("activation: trigger down", "Activate on key press"),
    (
        "activation: required mod down",
        "Activate on modifier press",
    ),
    (
        "activation: negative mod up",
        "Activate on excluded release",
    ),
    ("one mod", "Any one modifier"),
    ("no reregister trigger", "Don't resend the key"),
    ("no unregister on other key down", "Stay on for other keys"),
    ("enabled", "Enabled"),
];

/// Hover text for key override options.
pub const KEY_OVERRIDE_OPTION_TITLES: &[(&str, &str)] = &[
    (
        "activation: trigger down",
        "Turns on when the trigger key is pressed while the modifiers are held",
    ),
    (
        "activation: required mod down",
        "Turns on when a required modifier is pressed while the trigger is held",
    ),
    (
        "activation: negative mod up",
        "Turns on when an excluded modifier is released",
    ),
    (
        "one mod",
        "One of the trigger modifiers is enough, instead of all of them",
    ),
    (
        "no reregister trigger",
        "When the override ends, don't press the trigger key again",
    ),
    (
        "no unregister on other key down",
        "Pressing another key doesn't end the override",
    ),
    ("enabled", "Turn this override on or off"),
];

/// Short labels for alt repeat options.
pub const ALT_REPEAT_OPTION_LABELS: &[(&str, &str)] = &[
    ("default to this alt key", "Use as default alternate"),
    ("bidirectional", "Works both ways"),
    ("ignore mod handedness", "Ignore left/right"),
    ("enabled", "Enabled"),
];

/// Hover text for alt repeat options.
pub const ALT_REPEAT_OPTION_TITLES: &[(&str, &str)] = &[
    (
        "default to this alt key",
        "Used when no other alt repeat entry matches the last key",
    ),
    (
        "bidirectional",
        "Alt Repeat after the alternate key sends the original key",
    ),
    (
        "ignore mod handedness",
        "Treat left and right modifiers as the same",
    ),
    ("enabled", "Turn this entry on or off"),
];

/// Looks up a label or title by its key in one of the label tables above.
pub fn lookup(table: &[(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// Returns true when bit `bit` of `value` is set. Shifts wrap modulo 32, like JS `1 << bit`.
pub fn has_bit(value: u32, bit: u32) -> bool {
    value & 1u32.wrapping_shl(bit) != 0
}

/// Returns `value` with bit `bit` flipped. Shifts wrap modulo 32, like JS `1 << bit`.
pub fn toggle_bit(value: u32, bit: u32) -> u32 {
    value ^ 1u32.wrapping_shl(bit)
}

/// The names of the set modifier bits joined with "+", or "none".
pub fn mod_names(mask: u32) -> String {
    let names: Vec<&str> = MOD_BITS
        .iter()
        .filter(|m| has_bit(mask, m.bit))
        .map(|m| m.name)
        .collect();
    if names.is_empty() {
        "none".to_string()
    } else {
        names.join("+")
    }
}
