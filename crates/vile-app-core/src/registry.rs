//! Command ids, labels, key combos and the command palette.
//!
//! Port of `shortcuts.ts`, `palette.ts`, `keymap.ts` and `keycode-hits.ts`. The shortcut table
//! and the palette table are plain statics so that GPUI key bindings, the native menu bar, the
//! command palette and the shortcuts sheet can all read the same data.

use vile_core::metadata::Names;

use crate::geometry::Dir;
use crate::modes::Mode;

macro_rules! command_ids {
    ($($variant:ident => $id:literal,)*) => {
        /// Every shortcut or palette command. One variant per TS id.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum CommandId {
            $(
                #[doc = concat!("The TS id `", $id, "`.")]
                $variant,
            )*
        }

        impl CommandId {
            /// Every variant, in declaration order.
            pub const ALL: &'static [CommandId] = &[$(CommandId::$variant,)*];

            /// The exact TS id string.
            pub fn id(self) -> &'static str {
                match self {
                    $(CommandId::$variant => $id,)*
                }
            }

            /// The variant for a TS id string, or `None` when the id is unknown.
            pub fn from_id(id: &str) -> Option<CommandId> {
                match id {
                    $($id => Some(CommandId::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

command_ids! {
    Open => "open",
    OpenKeyboard => "openKeyboard",
    Save => "save",
    SaveAs => "saveAs",
    Undo => "undo",
    Redo => "redo",
    Palette => "palette",
    ZoomIn => "zoomIn",
    ZoomOut => "zoomOut",
    ZoomFit => "zoomFit",
    CopyKeys => "copyKeys",
    CutKeys => "cutKeys",
    PasteKeys => "pasteKeys",
    DuplicateSlots => "duplicateSlots",
    ClearKeys => "clearKeys",
    EditKey => "editKey",
    NextRegion => "nextRegion",
    PreviousRegion => "previousRegion",
    Workspace1 => "workspace1",
    Workspace2 => "workspace2",
    Workspace3 => "workspace3",
    Workspace4 => "workspace4",
    Workspace5 => "workspace5",
    Workspace6 => "workspace6",
    RenameLayer => "renameLayer",
    ContextMenu => "contextMenu",
    SelectAll => "selectAll",
    FindKeycode => "findKeycode",
    Shortcuts => "shortcuts",
    CompareKeyboard => "compareKeyboard",
    WriteKeyboard => "writeKeyboard",
    CleanJournals => "cleanJournals",
    ExportPng => "exportPng",
    ClearLayer => "clearLayer",
    TransparentLayer => "transparentLayer",
    CopyLayer => "copyLayer",
    PasteLayer => "pasteLayer",
    SwapLayer => "swapLayer",
    MoveLayer => "moveLayer",
    MirrorLeftToRight => "mirrorLeftToRight",
    MirrorRightToLeft => "mirrorRightToLeft",
    MirrorSwap => "mirrorSwap",
    DiffDisk => "diffDisk",
    DiffGit => "diffGit",
    DiffDevice => "diffDevice",
    PanelDiff => "panelDiff",
    PanelCombos => "panelCombos",
    PanelMacros => "panelMacros",
    PanelTapDances => "panelTapDances",
    PanelKeyOverrides => "panelKeyOverrides",
    PanelAltRepeat => "panelAltRepeat",
    ToggleComboOverlay => "toggleComboOverlay",
    CheckUpdates => "checkUpdates",
    RestartToUpdate => "restartToUpdate",
    AutoUpdatesOff => "autoUpdatesOff",
    AutoUpdatesOn => "autoUpdatesOn",
    PanelKeymap => "panelKeymap",
    ThemeSystem => "themeSystem",
    ThemeLight => "themeLight",
    ThemeDark => "themeDark",
    ViewKeyboard => "viewKeyboard",
    ViewMatrix => "viewMatrix",
    ToggleInspector => "toggleInspector",
    GoToLayer => "goToLayer",
    TransparentKeys => "transparentKeys",
    SwapKeys => "swapKeys",
    ToggleVimMode => "toggleVimMode",
}

/// Whether a `navigator.platform` string names an Apple platform.
pub fn is_mac_platform(platform: &str) -> bool {
    let p = platform.to_lowercase();
    ["mac", "iphone", "ipad", "ipod"]
        .iter()
        .any(|n| p.contains(n))
}

/// The platform whose key table applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    /// macOS (and other Apple platforms).
    Mac,
    /// Windows, Linux and everything else.
    Other,
}

/// The key table platform for a `navigator.platform` string.
pub fn platform_of(platform: &str) -> Platform {
    if is_mac_platform(platform) {
        Platform::Mac
    } else {
        Platform::Other
    }
}

/// One key chord. `primary` is Cmd on macOS and Ctrl elsewhere. `ctrl` is a literal Control key,
/// which is needed on macOS only, and it is never set for an ordinary shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Combo {
    /// The key as the DOM names it (`"o"`, `"Tab"`, `"Enter"`, `"="`).
    pub key: &'static str,
    /// Cmd on macOS, Ctrl elsewhere.
    pub primary: bool,
    /// Shift.
    pub shift: bool,
    /// Alt or Option.
    pub alt: bool,
    /// A literal Control key.
    pub ctrl: bool,
}

impl Combo {
    const fn key(key: &'static str) -> Combo {
        Combo {
            key,
            primary: false,
            shift: false,
            alt: false,
            ctrl: false,
        }
    }
    const fn primary(mut self) -> Combo {
        self.primary = true;
        self
    }
    const fn shift(mut self) -> Combo {
        self.shift = true;
        self
    }
    const fn alt(mut self) -> Combo {
        self.alt = true;
        self
    }
    const fn ctrl(mut self) -> Combo {
        self.ctrl = true;
        self
    }
}

const fn c(key: &'static str) -> Combo {
    Combo::key(key)
}

/// The part of the UI a shortcut belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// Works everywhere.
    Global,
    /// The keyboard board.
    Board,
    /// Feature slot grids.
    Slots,
    /// The layer ribbon.
    Ribbon,
    /// The keycode picker.
    Picker,
    /// Dialogs.
    Dialog,
    /// Vim keys (only when vim mode is on).
    Vim,
}

impl Scope {
    /// The TS name of the scope.
    pub fn id(self) -> &'static str {
        match self {
            Scope::Global => "global",
            Scope::Board => "board",
            Scope::Slots => "slots",
            Scope::Ribbon => "ribbon",
            Scope::Picker => "picker",
            Scope::Dialog => "dialog",
            Scope::Vim => "vim",
        }
    }
}

/// A registered shortcut with its combos per platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    /// The command the shortcut runs.
    pub id: CommandId,
    /// The label shown in the shortcuts sheet.
    pub label: &'static str,
    /// Where the shortcut applies.
    pub scope: Scope,
    /// True when the shortcut still works while a text field has focus.
    pub in_text: bool,
    /// Combos on macOS; the first one is the displayed one.
    pub mac: &'static [Combo],
    /// Combos on Windows and Linux; the first one is the displayed one.
    pub other: &'static [Combo],
}

impl Shortcut {
    /// The combos for a platform.
    pub fn combos(&self, platform: Platform) -> &'static [Combo] {
        match platform {
            Platform::Mac => self.mac,
            Platform::Other => self.other,
        }
    }
}

/// Every shortcut, in the order of the shortcuts sheet.
pub static SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        id: CommandId::Open,
        label: "Open a layout",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("o").primary()],
        other: &[c("o").primary()],
    },
    Shortcut {
        id: CommandId::OpenKeyboard,
        label: "Open from keyboard…",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("o").primary().shift()],
        other: &[c("o").primary().shift()],
    },
    Shortcut {
        id: CommandId::Save,
        label: "Save",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("s").primary()],
        other: &[c("s").primary()],
    },
    Shortcut {
        id: CommandId::SaveAs,
        label: "Save as…",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("s").primary().shift()],
        other: &[c("s").primary().shift()],
    },
    Shortcut {
        id: CommandId::Undo,
        label: "Undo",
        scope: Scope::Global,
        in_text: false,
        mac: &[c("z").primary()],
        other: &[c("z").primary()],
    },
    Shortcut {
        id: CommandId::Redo,
        label: "Redo",
        scope: Scope::Global,
        in_text: false,
        mac: &[c("z").primary().shift()],
        other: &[c("z").primary().shift(), c("y").primary()],
    },
    Shortcut {
        id: CommandId::Palette,
        label: "Command palette",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("k").primary()],
        other: &[c("k").primary()],
    },
    Shortcut {
        id: CommandId::ZoomIn,
        label: "Zoom in",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("=").primary(), c("+").primary().shift(), c("+").primary()],
        other: &[c("=").primary(), c("+").primary().shift(), c("+").primary()],
    },
    Shortcut {
        id: CommandId::ZoomOut,
        label: "Zoom out",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("-").primary(), c("_").primary().shift()],
        other: &[c("-").primary(), c("_").primary().shift()],
    },
    Shortcut {
        id: CommandId::ZoomFit,
        label: "Fit keyboard",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("0").primary()],
        other: &[c("0").primary()],
    },
    Shortcut {
        id: CommandId::CopyKeys,
        label: "Copy",
        scope: Scope::Board,
        in_text: false,
        mac: &[c("c").primary()],
        other: &[c("c").primary()],
    },
    Shortcut {
        id: CommandId::CutKeys,
        label: "Cut",
        scope: Scope::Board,
        in_text: false,
        mac: &[c("x").primary()],
        other: &[c("x").primary()],
    },
    Shortcut {
        id: CommandId::PasteKeys,
        label: "Paste",
        scope: Scope::Board,
        in_text: false,
        mac: &[c("v").primary()],
        other: &[c("v").primary()],
    },
    Shortcut {
        id: CommandId::DuplicateSlots,
        label: "Duplicate slot",
        scope: Scope::Slots,
        in_text: false,
        mac: &[c("d").primary()],
        other: &[c("d").primary()],
    },
    Shortcut {
        id: CommandId::ClearKeys,
        label: "Clear",
        scope: Scope::Board,
        in_text: false,
        mac: &[c("Delete"), c("Backspace")],
        other: &[c("Delete"), c("Backspace")],
    },
    Shortcut {
        id: CommandId::EditKey,
        label: "Type keycode",
        scope: Scope::Board,
        in_text: false,
        mac: &[c("Enter")],
        other: &[c("Enter")],
    },
    Shortcut {
        id: CommandId::NextRegion,
        label: "Next area",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("Tab").ctrl()],
        other: &[c("Tab").primary()],
    },
    Shortcut {
        id: CommandId::PreviousRegion,
        label: "Previous area",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("Tab").shift().ctrl()],
        other: &[c("Tab").primary().shift()],
    },
    Shortcut {
        id: CommandId::Workspace1,
        label: "Keymap",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("1").primary()],
        other: &[c("1").primary()],
    },
    Shortcut {
        id: CommandId::Workspace2,
        label: "Combos",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("2").primary()],
        other: &[c("2").primary()],
    },
    Shortcut {
        id: CommandId::Workspace3,
        label: "Macros",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("3").primary()],
        other: &[c("3").primary()],
    },
    Shortcut {
        id: CommandId::Workspace4,
        label: "Tap dances",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("4").primary()],
        other: &[c("4").primary()],
    },
    Shortcut {
        id: CommandId::Workspace5,
        label: "Key overrides",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("5").primary()],
        other: &[c("5").primary()],
    },
    Shortcut {
        id: CommandId::Workspace6,
        label: "Alt repeat",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("6").primary()],
        other: &[c("6").primary()],
    },
    Shortcut {
        id: CommandId::RenameLayer,
        label: "Rename layer",
        scope: Scope::Ribbon,
        in_text: false,
        mac: &[c("r").primary()],
        other: &[c("r").primary()],
    },
    Shortcut {
        id: CommandId::ContextMenu,
        label: "Open the context menu",
        scope: Scope::Board,
        in_text: false,
        mac: &[c("Enter").alt()],
        other: &[c("Enter").alt()],
    },
    Shortcut {
        id: CommandId::SelectAll,
        label: "Select all",
        scope: Scope::Board,
        in_text: false,
        mac: &[c("a").primary()],
        other: &[c("a").primary()],
    },
    Shortcut {
        id: CommandId::FindKeycode,
        label: "Find a keycode",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("f").primary()],
        other: &[c("f").primary()],
    },
    Shortcut {
        id: CommandId::Shortcuts,
        label: "Keyboard shortcuts",
        scope: Scope::Global,
        in_text: true,
        mac: &[c("/").primary()],
        other: &[c("/").primary()],
    },
];

/// The registered shortcut for a command, or `None` when the command has no shortcut entry.
pub fn find_shortcut(id: CommandId) -> Option<&'static Shortcut> {
    SHORTCUTS.iter().find(|entry| entry.id == id)
}

/// The registered shortcut for a command. Panics with `Unknown shortcut: <id>` when there is none.
pub fn shortcut(id: CommandId) -> &'static Shortcut {
    find_shortcut(id).unwrap_or_else(|| panic!("Unknown shortcut: {}", id.id()))
}

/// A key event reduced to the fields the matching rules read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyLike {
    /// The DOM `key` value.
    pub key: String,
    /// Control is down.
    pub ctrl_key: bool,
    /// Meta (Cmd) is down.
    pub meta_key: bool,
    /// Shift is down.
    pub shift_key: bool,
    /// Alt (Option) is down.
    pub alt_key: bool,
}

/// Whether the key event is exactly this combo on this platform. Unrequested modifiers must be up.
pub fn matches(e: &KeyLike, combo: &Combo, platform: Platform) -> bool {
    let mac = platform == Platform::Mac;
    let want_meta = combo.primary && mac;
    let want_ctrl = (combo.primary && !mac) || combo.ctrl;
    if e.meta_key != want_meta || e.ctrl_key != want_ctrl {
        return false;
    }
    if e.shift_key != combo.shift || e.alt_key != combo.alt {
        return false;
    }
    if combo.key.chars().count() == 1 {
        return e.key.to_lowercase() == combo.key.to_lowercase();
    }
    e.key == combo.key
}

/// The first id, in the order given, that has a combo matching the event on this platform.
/// Panics when an id has no shortcut entry, as `shortcut` does.
pub fn match_shortcut(e: &KeyLike, ids: &[CommandId], platform: Platform) -> Option<CommandId> {
    ids.iter().copied().find(|&id| {
        shortcut(id)
            .combos(platform)
            .iter()
            .any(|combo| matches(e, combo, platform))
    })
}

fn key_label(key: &str) -> String {
    match key {
        "ArrowLeft" => "←".to_string(),
        "ArrowRight" => "→".to_string(),
        "ArrowUp" => "↑".to_string(),
        "ArrowDown" => "↓".to_string(),
        "-" => "−".to_string(),
        _ if key.chars().count() == 1 => key.to_uppercase(),
        _ => key.to_string(),
    }
}

/// The display label of a combo, such as `⇧⌘S` or `Ctrl+Shift+S`.
pub fn format_combo(combo: &Combo, platform: Platform) -> String {
    let key = key_label(combo.key);
    if platform == Platform::Mac {
        return format!(
            "{}{}{}{}{}",
            if combo.ctrl { "⌃" } else { "" },
            if combo.alt { "⌥" } else { "" },
            if combo.shift { "⇧" } else { "" },
            if combo.primary { "⌘" } else { "" },
            key
        );
    }
    format!(
        "{}{}{}{}",
        if combo.primary || combo.ctrl {
            "Ctrl+"
        } else {
            ""
        },
        if combo.alt { "Alt+" } else { "" },
        if combo.shift { "Shift+" } else { "" },
        key
    )
}

/// The label of a shortcut's first combo on the platform, or "" when it has none.
/// Panics when the command has no shortcut entry, as `shortcut` does.
pub fn format_shortcut(id: CommandId, platform: &str) -> String {
    let p = platform_of(platform);
    match shortcut(id).combos(p).first() {
        Some(first) => format_combo(first, p),
        None => String::new(),
    }
}

/// The shortcut label for a command, or "" when the command has no shortcut entry.
pub fn shortcut_label(id: CommandId, platform: &str) -> String {
    if find_shortcut(id).is_some() {
        format_shortcut(id, platform)
    } else {
        String::new()
    }
}

/// Shown keys of a hint, per platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyHintKeys {
    /// The text on macOS.
    pub mac: &'static str,
    /// The text on Windows and Linux.
    pub other: &'static str,
}

/// A key handled outside the registry, listed in the shortcuts sheet for documentation only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyHint {
    /// The label shown in the sheet.
    pub label: &'static str,
    /// Where the key applies.
    pub scope: Scope,
    /// The key text per platform.
    pub keys: KeyHintKeys,
}

const fn hint(
    scope: Scope,
    label: &'static str,
    mac: &'static str,
    other: &'static str,
) -> KeyHint {
    KeyHint {
        label,
        scope,
        keys: KeyHintKeys { mac, other },
    }
}

/// Keys listed in the shortcuts sheet that the registry does not handle.
pub static KEY_HINTS: &[KeyHint] = &[
    hint(Scope::Board, "Move the cursor", "← → ↑ ↓", "← → ↑ ↓"),
    hint(
        Scope::Board,
        "Grow the selection",
        "⇧ arrows",
        "Shift+arrows",
    ),
    hint(Scope::Board, "Select or deselect a key", "Space", "Space"),
    hint(Scope::Board, "Choose layer 0–9 (Keymap)", "0–9", "0–9"),
    hint(Scope::Board, "Clear selection or close", "Escape", "Escape"),
    hint(Scope::Ribbon, "Next or previous layer", "← →", "← →"),
    hint(Scope::Slots, "Move between slots", "← → ↑ ↓", "← → ↑ ↓"),
    hint(Scope::Slots, "Edit the active slot", "Enter", "Enter"),
    hint(Scope::Picker, "Move the highlight", "↑ ↓", "↑ ↓"),
    hint(
        Scope::Picker,
        "Pick the highlighted keycode",
        "Enter",
        "Enter",
    ),
    hint(
        Scope::Picker,
        "Back to the search field",
        "Escape",
        "Escape",
    ),
    hint(
        Scope::Dialog,
        "Next or previous control",
        "Tab / ⇧Tab",
        "Tab / Shift+Tab",
    ),
    hint(Scope::Dialog, "Close", "Escape", "Escape"),
    hint(
        Scope::Global,
        "Move inside a group",
        "Arrows, Home, End",
        "Arrows, Home, End",
    ),
];

/// Vim mode keys, listed in the shortcuts sheet while vim mode is on.
pub static VIM_HINTS: &[KeyHint] = &[
    hint(Scope::Vim, "Move", "h j k l", "h j k l"),
    hint(Scope::Vim, "First or last", "gg  G", "gg  G"),
    hint(Scope::Vim, "Visual selection", "v", "v"),
    hint(Scope::Vim, "Next or previous layer", "gt  gT", "gt  gT"),
    hint(
        Scope::Vim,
        "Next or previous area",
        "⌃w w  ⌃w W",
        "Ctrl+W W  Ctrl+W Shift+W",
    ),
    hint(Scope::Vim, "Page down or up", "⌃d  ⌃u", "Ctrl+D  Ctrl+U"),
    hint(Scope::Vim, "Clear", "x", "x"),
    hint(Scope::Vim, "Cut", "dd", "dd"),
    hint(Scope::Vim, "Copy", "yy", "yy"),
    hint(Scope::Vim, "Paste", "p", "p"),
    hint(Scope::Vim, "Undo or redo", "u  ⌃r", "u  Ctrl+R"),
    hint(Scope::Vim, "Type keycode", "i", "i"),
    hint(Scope::Vim, "Open the picker", "c", "c"),
    hint(Scope::Vim, "Command palette", ":", ":"),
    hint(Scope::Vim, "Find keycode", "/", "/"),
    hint(Scope::Vim, "This sheet", "?", "?"),
];

/// The Tauri accelerator for a command's first mac combo, or `None` when it has none.
/// Single letters are uppercased. Other keys (digits, `=`, `-`, `/`, `Tab`, `Enter`) pass through.
pub fn accelerator_for(id: CommandId) -> Option<String> {
    let combo = find_shortcut(id)?.mac.first()?;
    let mut parts: Vec<String> = Vec::new();
    if combo.primary {
        parts.push("CmdOrCtrl".into());
    }
    if combo.ctrl {
        parts.push("Ctrl".into());
    }
    if combo.alt {
        parts.push("Alt".into());
    }
    if combo.shift {
        parts.push("Shift".into());
    }
    let mut chars = combo.key.chars();
    let single_letter =
        matches!((chars.next(), chars.next()), (Some(ch), None) if ch.is_ascii_alphabetic());
    parts.push(if single_letter {
        combo.key.to_uppercase()
    } else {
        combo.key.to_string()
    });
    Some(parts.join("+"))
}

/// The GPUI key name for a TS key name. Single characters are lowercased.
fn gpui_key(key: &str) -> String {
    match key {
        "ArrowLeft" => "left".into(),
        "ArrowRight" => "right".into(),
        "ArrowUp" => "up".into(),
        "ArrowDown" => "down".into(),
        "Enter" => "enter".into(),
        "Escape" => "escape".into(),
        "Backspace" => "backspace".into(),
        "Delete" => "delete".into(),
        "Tab" => "tab".into(),
        " " => "space".into(),
        other => other.to_lowercase(),
    }
}

/// A GPUI keystroke string for a combo, such as `cmd-shift-o` on Mac and `ctrl-shift-o` elsewhere.
/// `primary` is cmd on Mac and ctrl elsewhere; a literal `ctrl` is ctrl on both.
pub fn gpui_keystroke(c: &Combo, p: Platform) -> String {
    let mut parts: Vec<String> = Vec::new();
    if c.primary {
        parts.push(if p == Platform::Mac { "cmd" } else { "ctrl" }.into());
    }
    if c.ctrl && !(c.primary && p == Platform::Other) {
        parts.push("ctrl".into());
    }
    if c.alt {
        parts.push("alt".into());
    }
    if c.shift {
        parts.push("shift".into());
    }
    parts.push(gpui_key(c.key));
    parts.join("-")
}

/// The short label of a layer tab: its name, or `L<n>`.
pub fn layer_tab_name(names: Option<&Names>, layer: usize) -> String {
    match names.and_then(|n| n.layers.get(&layer)) {
        Some(name) if !name.is_empty() => name.clone(),
        _ => format!("L{layer}"),
    }
}

/// Whether the platform's primary modifier alone is down (no other of ctrl, meta or alt).
pub fn primary_modifier_down(e: &KeyLike, platform: &str) -> bool {
    if is_mac_platform(platform) {
        e.meta_key && !e.ctrl_key && !e.alt_key
    } else {
        e.ctrl_key && !e.meta_key && !e.alt_key
    }
}

/// The label of the primary modifier: `⌘` or `Ctrl+`.
pub fn primary_modifier_label(platform: &str) -> &'static str {
    if is_mac_platform(platform) {
        "⌘"
    } else {
        "Ctrl+"
    }
}

/// What a key press does in normal mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Move the cursor; `extend` grows the selection.
    Move {
        /// The direction.
        dir: Dir,
        /// True when Shift extends the selection.
        extend: bool,
    },
    /// Jump to the first or last key; `extend` grows the selection.
    Edge {
        /// True for the last key.
        last: bool,
        /// True when Shift extends the selection.
        extend: bool,
    },
    /// Choose a layer.
    Layer(u32),
    /// Clear selection or close.
    Escape,
    /// Type a keycode.
    Insert,
    /// Clear the selected keys.
    Clear,
    /// Copy.
    Copy,
    /// Cut.
    Cut,
    /// Paste.
    Paste,
    /// Undo.
    Undo,
    /// Redo.
    Redo,
    /// Open the command palette.
    Palette,
    /// Save.
    Save,
    /// Save as.
    SaveAs,
    /// Open a layout.
    Open,
    /// Open from the keyboard.
    OpenKeyboard,
    /// Zoom in.
    ZoomIn,
    /// Zoom out.
    ZoomOut,
    /// Fit the keyboard.
    ZoomFit,
}

/// Shortcut id to the action it runs, in the TS key order.
const PRIMARY_ACTIONS: &[(CommandId, Action)] = &[
    (CommandId::Open, Action::Open),
    (CommandId::OpenKeyboard, Action::OpenKeyboard),
    (CommandId::Save, Action::Save),
    (CommandId::SaveAs, Action::SaveAs),
    (CommandId::Undo, Action::Undo),
    (CommandId::Redo, Action::Redo),
    (CommandId::Palette, Action::Palette),
    (CommandId::ZoomIn, Action::ZoomIn),
    (CommandId::ZoomOut, Action::ZoomOut),
    (CommandId::ZoomFit, Action::ZoomFit),
    (CommandId::CopyKeys, Action::Copy),
    (CommandId::CutKeys, Action::Cut),
    (CommandId::PasteKeys, Action::Paste),
];

/// The action for a key press in the given mode, or `None` when the key does nothing.
/// Letter keys without the primary modifier never act: the keyboard firmware types them.
pub fn action_for(mode: Mode, e: &KeyLike, platform: &str) -> Option<Action> {
    if mode != Mode::Normal {
        return None;
    }
    let ids: Vec<CommandId> = PRIMARY_ACTIONS.iter().map(|(id, _)| *id).collect();
    if let Some(id) = match_shortcut(e, &ids, platform_of(platform)) {
        return PRIMARY_ACTIONS
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, a)| *a);
    }
    if e.ctrl_key || e.meta_key || e.alt_key {
        return None;
    }
    let mut chars = e.key.chars();
    if let (Some(d), None) = (chars.next(), chars.next())
        && d.is_ascii_digit()
    {
        return Some(Action::Layer(d.to_digit(10)?));
    }
    let dir = match e.key.as_str() {
        "ArrowLeft" => Some(Dir::Left),
        "ArrowRight" => Some(Dir::Right),
        "ArrowUp" => Some(Dir::Up),
        "ArrowDown" => Some(Dir::Down),
        _ => None,
    };
    if let Some(dir) = dir {
        return Some(Action::Move {
            dir,
            extend: e.shift_key,
        });
    }
    match e.key.as_str() {
        "Home" => {
            return Some(Action::Edge {
                last: false,
                extend: e.shift_key,
            });
        }
        "End" => {
            return Some(Action::Edge {
                last: true,
                extend: e.shift_key,
            });
        }
        _ => {}
    }
    match e.key.as_str() {
        "Delete" | "Backspace" => Some(Action::Clear),
        "Enter" => Some(Action::Insert),
        "Escape" => Some(Action::Escape),
        _ => None,
    }
}

/// Whether a palette command takes an argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandArg {
    /// No argument.
    None,
    /// A layer number.
    Layer,
}

impl CommandArg {
    /// The TS name of the argument kind.
    pub fn id(self) -> &'static str {
        match self {
            CommandArg::None => "none",
            CommandArg::Layer => "layer",
        }
    }
}

/// A command palette entry. Its shortcut label comes from `shortcut_label`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteCommand {
    /// The command.
    pub id: CommandId,
    /// The title shown and searched in the palette.
    pub title: &'static str,
    /// The argument the command asks for.
    pub arg: CommandArg,
}

/// The palette commands, in palette order.
pub static COMMANDS: &[PaletteCommand] = &[
    PaletteCommand {
        id: CommandId::Open,
        title: "Open file…",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::OpenKeyboard,
        title: "Open from keyboard…",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::CompareKeyboard,
        title: "Compare with keyboard…",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::WriteKeyboard,
        title: "Write to keyboard…",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::CleanJournals,
        title: "Clean up journals…",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::Save,
        title: "Save",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::SaveAs,
        title: "Save as…",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ExportPng,
        title: "Export PNG…",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::Undo,
        title: "Undo",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::Redo,
        title: "Redo",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::RenameLayer,
        title: "Layer: rename…",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ClearLayer,
        title: "Layer: clear to KC_NO",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::TransparentLayer,
        title: "Layer: make transparent",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::CopyLayer,
        title: "Layer: copy",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::PasteLayer,
        title: "Layer: paste",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::SwapLayer,
        title: "Layer: swap with…",
        arg: CommandArg::Layer,
    },
    PaletteCommand {
        id: CommandId::MoveLayer,
        title: "Layer: move to…",
        arg: CommandArg::Layer,
    },
    PaletteCommand {
        id: CommandId::MirrorLeftToRight,
        title: "Layer: mirror left to right",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::MirrorRightToLeft,
        title: "Layer: mirror right to left",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::MirrorSwap,
        title: "Layer: swap halves",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::DiffDisk,
        title: "Compare with the last save",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::DiffGit,
        title: "Compare with the last Git commit",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::DiffDevice,
        title: "Compare with the last keyboard read",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::PanelDiff,
        title: "Review changes",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::PanelCombos,
        title: "Panel: combos",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::PanelMacros,
        title: "Panel: macros",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::PanelTapDances,
        title: "Panel: tap dances",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::PanelKeyOverrides,
        title: "Panel: key overrides",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::PanelAltRepeat,
        title: "Panel: alt repeat keys",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ToggleComboOverlay,
        title: "View: toggle combo overlay",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ZoomIn,
        title: "View: zoom in",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ZoomOut,
        title: "View: zoom out",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ZoomFit,
        title: "View: fit keyboard",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::CheckUpdates,
        title: "Check for updates",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::RestartToUpdate,
        title: "Restart to update",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::AutoUpdatesOff,
        title: "Updates: turn off automatic checks",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::AutoUpdatesOn,
        title: "Updates: turn on automatic checks",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::PanelKeymap,
        title: "Panel: keymap",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ThemeSystem,
        title: "Theme: follow system",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ThemeLight,
        title: "Theme: light",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ThemeDark,
        title: "Theme: dark",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ViewKeyboard,
        title: "View: keyboard layout",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ViewMatrix,
        title: "View: matrix",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ToggleInspector,
        title: "View: show or hide the inspector",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ToggleVimMode,
        title: "View: vim keys",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::GoToLayer,
        title: "Layer: go to…",
        arg: CommandArg::Layer,
    },
    PaletteCommand {
        id: CommandId::FindKeycode,
        title: "Find a keycode",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::Shortcuts,
        title: "Help: keyboard shortcuts",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::ClearKeys,
        title: "Clear selected keys",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::TransparentKeys,
        title: "Make selected keys transparent",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::CopyKeys,
        title: "Copy selected keys",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::CutKeys,
        title: "Cut selected keys",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::PasteKeys,
        title: "Paste keys",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::SwapKeys,
        title: "Swap selected keys with…",
        arg: CommandArg::None,
    },
    PaletteCommand {
        id: CommandId::EditKey,
        title: "Type keycode",
        arg: CommandArg::None,
    },
];

/// The layout facts `command_reason` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReasonView {
    /// An undo step exists.
    pub can_undo: bool,
    /// A redo step exists.
    pub can_redo: bool,
    /// The board, or `None` when there is none.
    pub board: Option<ReasonBoard>,
    /// The keyboard has been read.
    pub keyboard: bool,
}

/// The board facts `command_reason` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReasonBoard {
    /// The definition supplies validated left/right pairs.
    pub can_mirror: bool,
}

/// Why a command is unavailable, or "" when it is available.
pub fn command_reason(
    id: CommandId,
    view: Option<&ReasonView>,
    has_selection: bool,
) -> &'static str {
    use CommandId::*;
    if matches!(
        id,
        Open | OpenKeyboard
            | CleanJournals
            | CheckUpdates
            | RestartToUpdate
            | AutoUpdatesOff
            | AutoUpdatesOn
            | ThemeSystem
            | ThemeLight
            | ThemeDark
            | Shortcuts
            | ToggleVimMode
    ) {
        return "";
    }
    let Some(view) = view else {
        return "Open a layout first";
    };
    if id == DiffDevice && !view.keyboard {
        return "Read the keyboard first";
    }
    if id == Undo && !view.can_undo {
        return "Nothing to undo";
    }
    if id == Redo && !view.can_redo {
        return "Nothing to redo";
    }
    if id.id().starts_with("mirror") && !view.board.is_some_and(|b| b.can_mirror) {
        return "The definition does not supply validated left/right pairs";
    }
    if matches!(
        id,
        ClearKeys | TransparentKeys | CopyKeys | CutKeys | PasteKeys | SwapKeys | EditKey
    ) && !has_selection
    {
        return "Select a key first";
    }
    ""
}

/// How well a title matches a query: 3 prefix, 2 word prefix, 1 substring, 0.5 subsequence, else `None`.
fn score(title: &str, q: &str) -> Option<f64> {
    let t = title.to_lowercase();
    if t.starts_with(q) {
        return Some(3.0);
    }
    if t.split(|ch: char| ch.is_whitespace() || ch == ':')
        .any(|word| word.starts_with(q))
    {
        return Some(2.0);
    }
    if t.contains(q) {
        return Some(1.0);
    }
    let qc: Vec<char> = q.chars().collect();
    let mut i = 0;
    for ch in t.chars() {
        if i < qc.len() && ch == qc[i] {
            i += 1;
        }
    }
    (i == qc.len()).then_some(0.5)
}

/// The commands matching a query, best matches first; all of them for an empty query.
pub fn filter_commands<'a>(query: &str, commands: &'a [PaletteCommand]) -> Vec<&'a PaletteCommand> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return commands.iter().collect();
    }
    let mut scored: Vec<(&PaletteCommand, f64)> = commands
        .iter()
        .filter_map(|c| score(c.title, &q).map(|s| (c, s)))
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    scored.into_iter().map(|(c, _)| c).collect()
}

/// A layer number typed by the user, or `None` when it is not a number below `layer_count`.
pub fn parse_layer_arg(text: &str, layer_count: usize) -> Option<usize> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: usize = trimmed.parse().ok()?;
    (n < layer_count).then_some(n)
}

/// The label to show beside a keycode hit. A label that only repeats the code's name
/// (`KC_UNDO` -> "UNDO", or any prefix-stripped form of the name) adds nothing, so it is omitted.
pub fn hit_label(name: &str, label: &str) -> String {
    let text = label.replace('\n', " ");
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    let normalize = |value: &str| -> String {
        value
            .to_uppercase()
            .chars()
            .filter(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit())
            .collect()
    };
    let target = normalize(text);
    let parts: Vec<&str> = name.split('_').collect();
    for i in 0..parts.len() {
        if normalize(&parts[i..].join("_")) == target {
            return String::new();
        }
    }
    text.to_string()
}
