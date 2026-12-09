//! Panels, workspaces and editing modes (from `modes.ts`).

/// The input mode of the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    Normal,
    Insert,
    Palette,
    Editor,
}

/// A feature workspace beside the keymap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Panel {
    Combos,
    Macros,
    TapDances,
    KeyOverrides,
    AltRepeat,
}

impl Panel {
    /// Every panel in display order (`PANELS` in `modes.ts`).
    pub const ALL: [Panel; 5] = [
        Panel::Combos,
        Panel::Macros,
        Panel::TapDances,
        Panel::KeyOverrides,
        Panel::AltRepeat,
    ];

    /// The TS name of the panel, used where texts or ids are keyed by it.
    pub fn id(self) -> &'static str {
        match self {
            Panel::Combos => "combos",
            Panel::Macros => "macros",
            Panel::TapDances => "tapDances",
            Panel::KeyOverrides => "keyOverrides",
            Panel::AltRepeat => "altRepeat",
        }
    }
}

/// Where a change row or a slot use leads when activated (`ChangeJump` in `changes.ts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeJump {
    /// Select these keys on a layer.
    Keys { layer: usize, key_ids: Vec<String> },
    /// Show a layer.
    Layer { layer: usize },
    /// Open a feature slot.
    Slot { panel: Panel, index: usize },
}
