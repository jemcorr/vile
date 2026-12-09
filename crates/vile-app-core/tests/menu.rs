//! Ports of `native-menu.test.ts`. The Tauri mock objects become plain data and function calls.

use vile_app_core::menu::*;
use vile_app_core::registry::{CommandId, Platform};

fn cid(id: &str) -> CommandId {
    CommandId::from_id(id).unwrap_or_else(|| panic!("no command {id}"))
}

fn mc(id: &str) -> MenuCommand {
    match id {
        "quit" => MenuCommand::Quit,
        "closeWindow" => MenuCommand::CloseWindow,
        other => MenuCommand::Command(cid(other)),
    }
}

/// The accelerator of the item with this id, searched in every menu.
fn accelerator(id: &str) -> Option<String> {
    let want = mc(id);
    for item in menu_bar(Platform::Mac).iter().flat_map(|m| m.items.iter()) {
        match item {
            MenuItemSpec::Command {
                command,
                accelerator,
                ..
            } if *command == want => return accelerator.clone(),
            MenuItemSpec::Edit {
                command,
                accelerator,
                ..
            }
            | MenuItemSpec::Check {
                command,
                accelerator,
                ..
            } if MenuCommand::Command(*command) == want => return accelerator.clone(),
            _ => {}
        }
    }
    panic!("No menu item {id}");
}

fn all_ids() -> Vec<&'static str> {
    menu_bar(Platform::Mac)
        .iter()
        .flat_map(|m| m.items.iter())
        .filter_map(|i| match i {
            MenuItemSpec::Command { command, .. } => Some(command.id()),
            MenuItemSpec::Edit { command, .. } | MenuItemSpec::Check { command, .. } => {
                Some(command.id())
            }
            _ => None,
        })
        .collect()
}

/// Refreshes with a host that answers from the given closures.
fn refresh(
    tracker: &mut MenuTracker,
    blocked: bool,
    enabled: impl FnMut(CommandId) -> bool,
    checked: impl FnMut(CommandId) -> bool,
) -> Vec<MenuChange> {
    tracker.refresh(&menu_bar(Platform::Mac), blocked, enabled, checked)
}

fn change_for(changes: &[MenuChange], id: &str) -> Option<MenuChange> {
    changes.iter().copied().find(|c| c.command == mc(id))
}

/// vitest: lib/native-menu.test.ts "native menu structure > builds the seven submenus in order with their texts"
#[test]
fn builds_the_seven_menus_in_order() {
    for platform in [Platform::Mac, Platform::Other] {
        let texts: Vec<_> = menu_bar(platform).iter().map(|m| m.text).collect();
        assert_eq!(
            texts,
            ["vile", "File", "Edit", "View", "Go", "Window", "Help"]
        );
    }
}

/// vitest: lib/native-menu.test.ts "native menu structure > gives the registry accelerators and the fixed quit and close accelerators"
#[test]
fn registry_and_fixed_accelerators() {
    assert_eq!(accelerator("save").as_deref(), Some("CmdOrCtrl+S"));
    assert_eq!(accelerator("saveAs").as_deref(), Some("CmdOrCtrl+Shift+S"));
    assert_eq!(accelerator("nextRegion").as_deref(), Some("Ctrl+Tab"));
    assert_eq!(accelerator("workspace1").as_deref(), Some("CmdOrCtrl+1"));
    assert_eq!(accelerator("shortcuts").as_deref(), Some("CmdOrCtrl+/"));
    assert_eq!(accelerator("quit").as_deref(), Some("CmdOrCtrl+Q"));
    assert_eq!(accelerator("closeWindow").as_deref(), Some("CmdOrCtrl+W"));
}

/// vitest: lib/native-menu.test.ts "native menu structure > gives the Window and Help submenus their NSApp calls"
#[test]
fn window_and_help_roles() {
    let bar = menu_bar(Platform::Mac);
    let role = |text: &str| bar.iter().find(|m| m.text == text).and_then(|m| m.role);
    assert_eq!(role("Window"), Some(MenuRole::Window));
    assert_eq!(role("Help"), Some(MenuRole::Help));
    assert_eq!(role("File"), None);
}

// vitest-skip: lib/native-menu.test.ts "native menu actions > runs the host for an item's id" Tauri `action` callback; the GPUI menu dispatches a `RunCommand` action carrying the id, tested in vile-desktop menus.rs
// vitest-skip: lib/native-menu.test.ts "native menu actions > ignores a menu action for a shortcut the page handled within 300 ms" the 300 ms dedupe existed because Tauri fired both the webview key and the menu accelerator; GPUI dispatches each shortcut once

/// vitest: lib/native-menu.test.ts "native menu actions > sends Undo to document.execCommand when a text field has focus"
#[test]
fn undo_goes_to_a_focused_text_field() {
    assert_eq!(edit_route(true, false), EditRoute::TextField);
    assert_eq!(edit_route(true, true), EditRoute::TextField);
    assert_eq!(edit_route(false, false), EditRoute::Document);
}

/// vitest: lib/native-menu.test.ts "native menu refresh > sets enabled only for items whose value changed"
#[test]
fn enabled_is_reported_only_when_it_changes() {
    let mut t = MenuTracker::new();
    let mut undo_enabled = true;
    let first = refresh(
        &mut t,
        false,
        |id| id != CommandId::Undo || undo_enabled,
        |_| false,
    );
    assert_eq!(change_for(&first, "undo").unwrap().enabled, Some(true));

    let second = refresh(
        &mut t,
        false,
        |id| id != CommandId::Undo || undo_enabled,
        |_| false,
    );
    assert!(second.is_empty());

    undo_enabled = false;
    let third = refresh(
        &mut t,
        false,
        |id| id != CommandId::Undo || undo_enabled,
        |_| false,
    );
    assert_eq!(third.len(), 1);
    assert_eq!(change_for(&third, "undo").unwrap().enabled, Some(false));
}

/// vitest: lib/native-menu.test.ts "native menu refresh > sets checked on the view and theme check items"
#[test]
fn checked_is_set_on_check_items() {
    let mut t = MenuTracker::new();
    let changes = refresh(&mut t, false, |_| true, |id| id == CommandId::ViewMatrix);
    assert_eq!(
        change_for(&changes, "viewMatrix").unwrap().checked,
        Some(true)
    );
    assert_eq!(
        change_for(&changes, "viewKeyboard").unwrap().checked,
        Some(false)
    );
    assert_eq!(
        change_for(&changes, "themeDark").unwrap().checked,
        Some(false)
    );
}

/// vitest: lib/native-menu.test.ts "native menu refresh > does not ask the host for the always-enabled items"
#[test]
fn always_enabled_items_are_not_asked() {
    let mut t = MenuTracker::new();
    let mut asked = Vec::new();
    refresh(
        &mut t,
        false,
        |id| {
            asked.push(id);
            true
        },
        |_| false,
    );
    for id in [
        "checkUpdates",
        "shortcuts",
        "themeSystem",
        "themeLight",
        "themeDark",
    ] {
        assert!(!asked.contains(&cid(id)), "asked for {id}");
    }
    assert!(always_enabled(MenuCommand::Quit));
    assert!(always_enabled(MenuCommand::CloseWindow));
    assert!(!asked.is_empty());
}

/// vitest: lib/native-menu.test.ts "native menu while a dialog is open > runs only quit, close window, update checks and themes"
#[test]
fn a_dialog_lets_only_a_few_items_run() {
    for id in [
        "open",
        "writeKeyboard",
        "cleanJournals",
        "palette",
        "shortcuts",
        "workspace1",
    ] {
        assert!(!menu_runs(mc(id), true), "{id} ran while blocked");
    }
    for id in [
        "quit",
        "closeWindow",
        "themeDark",
        "themeSystem",
        "themeLight",
        "checkUpdates",
    ] {
        assert!(menu_runs(mc(id), true), "{id} did not run while blocked");
    }
    for id in all_ids() {
        assert!(menu_runs(mc(id), false), "{id} did not run");
    }
}

/// vitest: lib/native-menu.test.ts "native menu while a dialog is open > does not send Undo to the host outside a text field"
#[test]
fn undo_is_ignored_outside_a_text_field_while_blocked() {
    assert_eq!(edit_route(false, true), EditRoute::Ignore);
}

/// vitest: lib/native-menu.test.ts "native menu while a dialog is open > disables the blocked items and leaves Undo and Redo to the host"
#[test]
fn blocked_items_are_disabled_but_undo_and_redo_stay() {
    let mut t = MenuTracker::new();
    let changes = refresh(&mut t, true, |_| true, |_| false);
    assert_eq!(change_for(&changes, "save").unwrap().enabled, Some(false));
    assert_eq!(change_for(&changes, "open").unwrap().enabled, Some(false));
    assert_eq!(change_for(&changes, "undo").unwrap().enabled, Some(true));
    assert_eq!(change_for(&changes, "redo").unwrap().enabled, Some(true));
}

/// Rule test: other platforms drop the macOS-only system items and keep the commands.
#[test]
fn other_platforms_drop_mac_only_items() {
    let other = menu_bar(Platform::Other);
    for item in other.iter().flat_map(|m| m.items.iter()) {
        if let MenuItemSpec::Predefined(p) = item {
            assert!(!p.mac_only(), "{p:?}");
        }
    }
    let ids = |p| {
        menu_bar(p)
            .iter()
            .flat_map(|m| m.items.iter())
            .filter(|i| !matches!(i, MenuItemSpec::Predefined(_) | MenuItemSpec::Separator))
            .count()
    };
    assert_eq!(ids(Platform::Mac), ids(Platform::Other));
    for m in &other {
        assert_ne!(m.items.first(), Some(&MenuItemSpec::Separator));
        assert_ne!(m.items.last(), Some(&MenuItemSpec::Separator));
    }
}
