//! Native menu bar structure built from the registry (from `native-menu.ts`).
//!
//! Pure data: no GPUI, no Tauri. The desktop crate turns a `MenuSpec` list into the native menu.
//! The enabled, checked and blocked rules of the TS `refresh` and `run` functions are plain
//! functions here so that they can be tested without a window.

use std::collections::HashMap;

use crate::registry::{CommandId, Platform, accelerator_for};

/// What a menu item runs. `Quit` and `CloseWindow` are menu-only ids with no registry entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuCommand {
    /// A registry command.
    Command(CommandId),
    /// Quit the app (TS id `quit`).
    Quit,
    /// Close the window (TS id `closeWindow`).
    CloseWindow,
}

impl MenuCommand {
    /// The TS id string of the item.
    pub fn id(self) -> &'static str {
        match self {
            MenuCommand::Command(c) => c.id(),
            MenuCommand::Quit => "quit",
            MenuCommand::CloseWindow => "closeWindow",
        }
    }
}

/// A system-provided item. The native layer supplies the label and behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Predefined {
    /// About box.
    About,
    /// The macOS Services submenu.
    Services,
    /// Hide the app.
    Hide,
    /// Hide the other apps.
    HideOthers,
    /// Show every app again.
    ShowAll,
    /// Cut.
    Cut,
    /// Copy.
    Copy,
    /// Paste.
    Paste,
    /// Select all.
    SelectAll,
    /// Minimize the window.
    Minimize,
    /// Zoom or maximize the window.
    Maximize,
    /// Toggle full screen.
    Fullscreen,
    /// Bring every window of the app to the front.
    BringAllToFront,
}

impl Predefined {
    /// True for items that exist on macOS only. `menu_bar` drops them on other platforms.
    pub fn mac_only(self) -> bool {
        matches!(
            self,
            Predefined::Services
                | Predefined::Hide
                | Predefined::HideOthers
                | Predefined::ShowAll
                | Predefined::BringAllToFront
        )
    }
}

/// One menu entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItemSpec {
    /// An item that runs a command.
    Command {
        /// What it runs.
        command: MenuCommand,
        /// The label.
        label: &'static str,
        /// The Tauri accelerator string (`CmdOrCtrl+S`), if any.
        accelerator: Option<String>,
    },
    /// Undo or Redo: goes to the focused text field's own undo stack first (`editCommand`).
    Edit {
        /// `Undo` or `Redo`.
        command: CommandId,
        /// The label.
        label: &'static str,
        /// The Tauri accelerator string.
        accelerator: Option<String>,
    },
    /// An item with a check mark.
    Check {
        /// The command.
        command: CommandId,
        /// The label.
        label: &'static str,
        /// The Tauri accelerator string.
        accelerator: Option<String>,
    },
    /// A system item.
    Predefined(Predefined),
    /// A separator line.
    Separator,
}

/// A special role a submenu has for the OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuRole {
    /// The Window menu (`setAsWindowsMenuForNSApp`).
    Window,
    /// The Help menu (`setAsHelpMenuForNSApp`).
    Help,
}

/// One top-level menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuSpec {
    /// The menu title.
    pub text: &'static str,
    /// Its role for the OS, if any.
    pub role: Option<MenuRole>,
    /// Its items.
    pub items: Vec<MenuItemSpec>,
}

fn cmd(id: CommandId, label: &'static str) -> MenuItemSpec {
    MenuItemSpec::Command {
        command: MenuCommand::Command(id),
        label,
        accelerator: accelerator_for(id),
    }
}

fn fixed(command: MenuCommand, label: &'static str, accelerator: &str) -> MenuItemSpec {
    MenuItemSpec::Command {
        command,
        label,
        accelerator: Some(accelerator.to_string()),
    }
}

fn edit(id: CommandId, label: &'static str) -> MenuItemSpec {
    MenuItemSpec::Edit {
        command: id,
        label,
        accelerator: accelerator_for(id),
    }
}

fn check(id: CommandId, label: &'static str) -> MenuItemSpec {
    MenuItemSpec::Check {
        command: id,
        label,
        accelerator: accelerator_for(id),
    }
}

fn pre(p: Predefined) -> MenuItemSpec {
    MenuItemSpec::Predefined(p)
}

const SEP: MenuItemSpec = MenuItemSpec::Separator;

/// Removes leading, trailing and doubled separators.
fn tidy(items: Vec<MenuItemSpec>) -> Vec<MenuItemSpec> {
    let mut out: Vec<MenuItemSpec> = Vec::new();
    for item in items {
        if item == SEP && matches!(out.last(), None | Some(MenuItemSpec::Separator)) {
            continue;
        }
        out.push(item);
    }
    while out.last() == Some(&SEP) {
        out.pop();
    }
    out
}

/// The menu bar: vile, File, Edit, View, Go, Window, Help, in the TS order. On other platforms the
/// macOS-only system items (Services, Hide, Hide Others, Show All, Bring All to Front) are dropped.
pub fn menu_bar(platform: Platform) -> Vec<MenuSpec> {
    use CommandId as C;
    let menus = vec![
        MenuSpec {
            text: "vile",
            role: None,
            items: vec![
                pre(Predefined::About),
                cmd(C::CheckUpdates, "Check for Updates…"),
                SEP,
                pre(Predefined::Services),
                SEP,
                pre(Predefined::Hide),
                pre(Predefined::HideOthers),
                pre(Predefined::ShowAll),
                SEP,
                fixed(MenuCommand::Quit, "Quit vile", "CmdOrCtrl+Q"),
            ],
        },
        MenuSpec {
            text: "File",
            role: None,
            items: vec![
                cmd(C::Open, "Open…"),
                cmd(C::OpenKeyboard, "Open from Keyboard…"),
                cmd(C::CompareKeyboard, "Compare with Keyboard…"),
                cmd(C::WriteKeyboard, "Write to Keyboard…"),
                SEP,
                cmd(C::Save, "Save"),
                cmd(C::SaveAs, "Save As…"),
                cmd(C::ExportPng, "Export PNG…"),
                SEP,
                cmd(C::CleanJournals, "Clean Up Journals…"),
                SEP,
                fixed(MenuCommand::CloseWindow, "Close Window", "CmdOrCtrl+W"),
            ],
        },
        MenuSpec {
            text: "Edit",
            role: None,
            items: vec![
                edit(C::Undo, "Undo"),
                edit(C::Redo, "Redo"),
                SEP,
                pre(Predefined::Cut),
                pre(Predefined::Copy),
                pre(Predefined::Paste),
                pre(Predefined::SelectAll),
            ],
        },
        MenuSpec {
            text: "View",
            role: None,
            items: vec![
                check(C::ViewKeyboard, "Keyboard Layout"),
                check(C::ViewMatrix, "Matrix"),
                SEP,
                check(C::ThemeSystem, "Theme: System"),
                check(C::ThemeLight, "Theme: Light"),
                check(C::ThemeDark, "Theme: Dark"),
                SEP,
                cmd(C::ToggleInspector, "Show or Hide Inspector"),
                check(C::ToggleVimMode, "Vim Keys"),
                SEP,
                cmd(C::ZoomIn, "Zoom In"),
                cmd(C::ZoomOut, "Zoom Out"),
                cmd(C::ZoomFit, "Fit Keyboard"),
                SEP,
                pre(Predefined::Fullscreen),
            ],
        },
        MenuSpec {
            text: "Go",
            role: None,
            items: vec![
                cmd(C::Workspace1, "Keymap"),
                cmd(C::Workspace2, "Combos"),
                cmd(C::Workspace3, "Macros"),
                cmd(C::Workspace4, "Tap Dances"),
                cmd(C::Workspace5, "Key Overrides"),
                cmd(C::Workspace6, "Alt Repeat"),
                SEP,
                cmd(C::NextRegion, "Next Area"),
                cmd(C::PreviousRegion, "Previous Area"),
                SEP,
                cmd(C::GoToLayer, "Go to Layer…"),
                cmd(C::FindKeycode, "Find Keycode"),
                cmd(C::Palette, "Command Palette"),
            ],
        },
        MenuSpec {
            text: "Window",
            role: Some(MenuRole::Window),
            items: vec![
                pre(Predefined::Minimize),
                pre(Predefined::Maximize),
                SEP,
                pre(Predefined::BringAllToFront),
            ],
        },
        MenuSpec {
            text: "Help",
            role: Some(MenuRole::Help),
            items: vec![cmd(C::Shortcuts, "Keyboard Shortcuts")],
        },
    ];
    menus
        .into_iter()
        .map(|mut m| {
            if platform != Platform::Mac {
                m.items
                    .retain(|i| !matches!(i, MenuItemSpec::Predefined(p) if p.mac_only()));
            }
            m.items = tidy(m.items);
            m
        })
        .collect()
}

/// Items that are always enabled. The host is never asked about them (`ALWAYS_ENABLED`).
pub fn always_enabled(command: MenuCommand) -> bool {
    use CommandId as C;
    match command {
        MenuCommand::Quit | MenuCommand::CloseWindow => true,
        MenuCommand::Command(c) => matches!(
            c,
            C::CheckUpdates
                | C::Shortcuts
                | C::ThemeSystem
                | C::ThemeLight
                | C::ThemeDark
                | C::ToggleVimMode
        ),
    }
}

/// Items that still run while a sheet or dialog is open (`OPEN_DURING_DIALOGS`).
pub fn open_during_dialogs(command: MenuCommand) -> bool {
    use CommandId as C;
    match command {
        MenuCommand::Quit | MenuCommand::CloseWindow => true,
        MenuCommand::Command(c) => matches!(
            c,
            C::CheckUpdates | C::ThemeSystem | C::ThemeLight | C::ThemeDark | C::ToggleVimMode
        ),
    }
}

/// Whether a menu click runs its command now (`run` in the TS menu).
pub fn menu_runs(command: MenuCommand, blocked: bool) -> bool {
    !blocked || open_during_dialogs(command)
}

/// What an Undo or Redo menu click does (`editCommand`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditRoute {
    /// Send it to the focused text field's own undo stack.
    TextField,
    /// Run it on the document history.
    Document,
    /// Ignore it.
    Ignore,
}

/// The route of an Undo or Redo menu click.
pub fn edit_route(text_field_focused: bool, blocked: bool) -> EditRoute {
    if text_field_focused {
        EditRoute::TextField
    } else if blocked {
        EditRoute::Ignore
    } else {
        EditRoute::Document
    }
}

/// The enabled state the menu shows for an item, or `None` when the item is not watched.
/// Undo and Redo stay enabled while blocked so a focused text field keeps its own undo.
pub fn item_enabled(
    command: MenuCommand,
    blocked: bool,
    mut host_enabled: impl FnMut(CommandId) -> bool,
) -> Option<bool> {
    if always_enabled(command) {
        return None;
    }
    let MenuCommand::Command(id) = command else {
        return None;
    };
    let stays = matches!(id, CommandId::Undo | CommandId::Redo);
    Some((stays || !blocked) && host_enabled(id))
}

/// A change the native menu must apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuChange {
    /// The item.
    pub command: MenuCommand,
    /// The new enabled state, when it changed.
    pub enabled: Option<bool>,
    /// The new checked state, when it changed.
    pub checked: Option<bool>,
}

/// Remembers what the menu shows, so that a refresh reports only real changes (`refresh`).
#[derive(Debug, Default)]
pub struct MenuTracker {
    enabled: HashMap<MenuCommand, bool>,
    checked: HashMap<MenuCommand, bool>,
}

impl MenuTracker {
    /// A tracker that has shown nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Compares the host state with what was shown and returns the changes, in menu order.
    pub fn refresh(
        &mut self,
        menus: &[MenuSpec],
        blocked: bool,
        mut host_enabled: impl FnMut(CommandId) -> bool,
        mut host_checked: impl FnMut(CommandId) -> bool,
    ) -> Vec<MenuChange> {
        let mut changes = Vec::new();
        for item in menus.iter().flat_map(|m| m.items.iter()) {
            let (command, is_check) = match item {
                MenuItemSpec::Command { command, .. } => (*command, false),
                MenuItemSpec::Edit { command, .. } => (MenuCommand::Command(*command), false),
                MenuItemSpec::Check { command, .. } => (MenuCommand::Command(*command), true),
                _ => continue,
            };
            let mut change = MenuChange {
                command,
                enabled: None,
                checked: None,
            };
            if let Some(now) = item_enabled(command, blocked, &mut host_enabled)
                && self.enabled.insert(command, now) != Some(now)
            {
                change.enabled = Some(now);
            }
            if is_check && let MenuCommand::Command(id) = command {
                let now = host_checked(id);
                if self.checked.insert(command, now) != Some(now) {
                    change.checked = Some(now);
                }
            }
            if change.enabled.is_some() || change.checked.is_some() {
                changes.push(change);
            }
        }
        changes
    }
}
