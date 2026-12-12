//! The native menu bar over the real model: structure, enabled and checked state through
//! `Effect::RefreshMenu`, and that every registry command can run without crashing.
//!
//! The vitest cases of `lib/native-menu.test.ts` are ported in `vile-app-core` tests/menu.rs
//! (structure, accelerators, refresh and blocked rules) and in `src/menus.rs` (GPUI bindings).

use std::path::PathBuf;

use gpui::{Entity, OwnedMenuItem, TestAppContext, VisualTestContext};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::menu::{MenuCommand, MenuItemSpec, Predefined, menu_bar};
use vile_app_core::registry::{COMMANDS, CommandId, Platform};
use vile_app_core::settings::{BoardView, Settings, ThemeMode};
use vile_desktop::effects::refresh_menus;
use vile_desktop::menus::{self, RunCommand};
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_session::Session;

fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("menus-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn mount<'a>(
    cx: &'a mut TestAppContext,
    tag: &str,
    open: bool,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let path = open.then(|| fixture_copy(tag));
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
        menus::install_handlers(cx);
    });
    let (shell, cx) = cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        if let Some(path) = &path {
            session.open_path(path).unwrap();
        }
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    });
    // As `main` does after start-up.
    shell.read_with(cx, |s, cx| refresh_menus(s.model(cx), cx));
    (shell, cx)
}

fn dispatch(shell: &Entity<Shell>, cx: &mut VisualTestContext, cmd: Command) {
    shell.update_in(cx, |s, window, cx| s.dispatch(cmd, window, cx));
    cx.run_until_parked();
}

/// `(checked, disabled)` of a menu item in the menu bar the app last set.
fn state(cx: &mut VisualTestContext, menu: &str, label: &str) -> (bool, bool) {
    let menus = cx.update(|_, cx| cx.get_menus()).expect("menus");
    let m = menus.iter().find(|m| m.name == menu).expect(menu);
    m.items
        .iter()
        .find_map(|i| match i {
            OwnedMenuItem::Action {
                name,
                checked,
                disabled,
                ..
            } if name == label => Some((*checked, *disabled)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no item {label} in {menu}"))
}

/// The labels of a menu with `-` for a separator.
fn labels(items: &[OwnedMenuItem]) -> Vec<String> {
    items
        .iter()
        .map(|i| match i {
            OwnedMenuItem::Separator => "-".into(),
            OwnedMenuItem::Action { name, .. } => name.clone(),
            OwnedMenuItem::Submenu(m) => m.name.to_string(),
            OwnedMenuItem::SystemMenu(m) => m.name.to_string(),
        })
        .collect()
}

/// Every menu item for the platform appears in the baseline order with its label and separators.
#[gpui::test]
fn the_menu_bar_has_the_svelte_labels_order_and_separators(cx: &mut TestAppContext) {
    let (_shell, cx) = mount(cx, "structure", true);
    let built = cx.update(|_, cx| cx.get_menus()).unwrap();
    let platform = menus::current_platform();
    let spec = menu_bar(platform);
    assert_eq!(built.len(), spec.len());
    for (menu, want) in built.iter().zip(&spec) {
        assert_eq!(menu.name, want.text);
        let mut expect: Vec<String> = Vec::new();
        for item in &want.items {
            let label = match item {
                MenuItemSpec::Separator => "-".to_string(),
                MenuItemSpec::Predefined(Predefined::About) => "About vile".into(),
                MenuItemSpec::Predefined(Predefined::BringAllToFront) => {
                    "Bring All to Front".into()
                }
                MenuItemSpec::Predefined(Predefined::Services) => "Services".into(),
                MenuItemSpec::Predefined(Predefined::Hide) => "Hide vile".into(),
                MenuItemSpec::Predefined(Predefined::HideOthers) => "Hide Others".into(),
                MenuItemSpec::Predefined(Predefined::ShowAll) => "Show All".into(),
                MenuItemSpec::Predefined(Predefined::Cut) => "Cut".into(),
                MenuItemSpec::Predefined(Predefined::Copy) => "Copy".into(),
                MenuItemSpec::Predefined(Predefined::Paste) => "Paste".into(),
                MenuItemSpec::Predefined(Predefined::SelectAll) => "Select All".into(),
                MenuItemSpec::Predefined(Predefined::Minimize) => "Minimize".into(),
                MenuItemSpec::Predefined(Predefined::Maximize) => "Zoom".into(),
                MenuItemSpec::Predefined(Predefined::Fullscreen) => "Enter Full Screen".into(),
                MenuItemSpec::Command { label, .. }
                | MenuItemSpec::Edit { label, .. }
                | MenuItemSpec::Check { label, .. } => label.to_string(),
            };
            expect.push(label);
        }
        assert_eq!(labels(&menu.items), expect, "{}", menu.name);
    }
    assert_eq!(
        labels(&built.iter().find(|m| m.name == "File").unwrap().items)[..4],
        [
            "Open…",
            "Open from Keyboard…",
            "Compare with Keyboard…",
            "Write to Keyboard…"
        ]
    );
}

#[gpui::test]
fn about_shows_the_running_version_on_the_main_window(cx: &mut TestAppContext) {
    let (_, window_cx) = mount(cx, "about", false);
    let main = window_cx.update(|window, _| {
        window.activate_window();
        window.window_handle()
    });
    window_cx.run_until_parked();
    cx.update(|cx| {
        assert!(cx.is_action_available(&menus::About));
        cx.dispatch_action(&menus::About);
    });
    assert_eq!(
        cx.pending_prompt(),
        Some((
            "vile".into(),
            concat!("Version ", env!("CARGO_PKG_VERSION")).into()
        ))
    );
    cx.simulate_prompt_answer("OK");
    cx.update(|cx| {
        main.update(cx, |_, window, _| window.remove_window())
            .unwrap();
    });
    cx.update(|cx| assert!(!cx.is_action_available(&menus::About)));
}

#[gpui::test]
fn bring_all_to_front_activates_the_main_window_without_a_key_window(cx: &mut TestAppContext) {
    let (_, window_cx) = mount(cx, "front", false);
    let main = window_cx.update(|window, _| window.window_handle());
    window_cx.deactivate_window();
    cx.update(|cx| {
        assert!(cx.active_window().is_none());
        cx.dispatch_action(&menus::BringAllToFront);
    });
    assert_eq!(cx.read(|cx| cx.active_window()), Some(main));
}

/// The command items of the menu are the registry commands, each once, as the TS menu lists them.
#[gpui::test]
fn every_menu_command_is_a_registry_command(cx: &mut TestAppContext) {
    let (_shell, cx) = mount(cx, "ids", true);
    let built = cx.update(|_, cx| cx.get_menus()).unwrap();
    let mut seen = Vec::new();
    for item in built.iter().flat_map(|m| m.items.iter()) {
        if let OwnedMenuItem::Action { action, .. } = item {
            let any = action.as_any();
            if let Some(r) = any.downcast_ref::<RunCommand>() {
                seen.push(r.id);
            } else if let Some(d) = any.downcast_ref::<menus::DisabledCommand>() {
                seen.push(d.id);
            }
        }
    }
    let mut unique = seen.clone();
    unique.sort_by_key(|id| id.id());
    unique.dedup();
    assert_eq!(unique.len(), seen.len(), "a command is listed twice");
    for spec in menu_bar(Platform::Mac)
        .iter()
        .flat_map(|m| m.items.iter())
        .filter_map(|i| match i {
            MenuItemSpec::Command {
                command: MenuCommand::Command(id),
                ..
            }
            | MenuItemSpec::Edit { command: id, .. }
            | MenuItemSpec::Check { command: id, .. } => Some(*id),
            _ => None,
        })
    {
        assert!(seen.contains(&spec), "{spec:?} is missing from the menu");
    }
}

/// `Effect::RefreshMenu` rebuilds the bar: enabled state follows the document, a sheet blocks the
/// menu, and the view and theme check marks follow the settings.
#[gpui::test]
fn the_menu_follows_the_model(cx: &mut TestAppContext) {
    let (shell2, cx) = mount(cx, "follow-doc", true);
    assert_eq!(state(cx, "File", "Save"), (false, false));
    assert_eq!(state(cx, "View", "Keyboard Layout"), (true, false));
    assert_eq!(state(cx, "View", "Matrix"), (false, false));
    dispatch(&shell2, cx, Command::Run(CommandId::ViewMatrix));
    assert_eq!(
        shell2.read_with(cx, |s, cx| s.model(cx).settings.board_view),
        BoardView::Matrix
    );
    assert_eq!(state(cx, "View", "Keyboard Layout"), (false, false));
    assert_eq!(state(cx, "View", "Matrix"), (true, false));

    dispatch(&shell2, cx, Command::Run(CommandId::ThemeLight));
    assert_eq!(
        shell2.read_with(cx, |s, cx| s.model(cx).settings.theme),
        ThemeMode::Light
    );

    // A sheet blocks the menu except a few items; closing it restores them.
    dispatch(&shell2, cx, Command::Menu(CommandId::Shortcuts));
    assert_eq!(state(cx, "File", "Save"), (false, true));
    dispatch(&shell2, cx, Command::CloseShortcuts);
    assert_eq!(state(cx, "File", "Save"), (false, false));
}

/// With no layout open the document items are disabled and Open stays enabled.
#[gpui::test]
fn without_a_layout_only_the_open_items_are_enabled(cx: &mut TestAppContext) {
    let (_shell, cx) = mount(cx, "follow-none", false);
    assert_eq!(state(cx, "File", "Save"), (false, true));
    assert_eq!(state(cx, "File", "Open…"), (false, false));
    assert_eq!(state(cx, "View", "Matrix"), (false, true));
}

/// Commands without a view yet (feature workspaces P5, keyboard picker and write P4, journals P4,
/// PNG export P6, updates P6) are skipped in the next test only when they reach a real device.
const DEVICE: &[CommandId] = &[
    CommandId::OpenKeyboard,
    CommandId::CompareKeyboard,
    CommandId::WriteKeyboard,
    CommandId::DiffDevice,
];

/// Every registry command, as a menu click or shortcut sends it, runs without a crash with and
/// without a layout, and Escape always gets the window back to a state with no modal open (a
/// command whose sheet has no view yet must not trap the window).
#[gpui::test]
fn every_command_runs_without_crashing_and_escape_leaves_no_modal(cx: &mut TestAppContext) {
    for open in [false, true] {
        let (shell, cx) = mount(cx, "all", open);
        for c in COMMANDS.iter().filter(|c| !DEVICE.contains(&c.id)) {
            let action = RunCommand { id: c.id };
            cx.update(|window, cx| window.dispatch_action(Box::new(action), cx));
            cx.run_until_parked();
            for _ in 0..4 {
                cx.simulate_keystrokes("escape");
                cx.run_until_parked();
            }
            let modal = shell.read_with(cx, |s, cx| s.modal_open(cx));
            assert!(!modal, "{:?} (layout open: {open}) left a modal", c.id);
        }
    }
}

#[test]
fn every_registry_command_has_binding_menu_palette_or_exclusion() {
    let bound: std::collections::HashSet<CommandId> = menus::binding_specs(Platform::Mac, |_| true)
        .into_iter()
        .filter_map(|s| match s.command {
            MenuCommand::Command(id) => Some(id),
            _ => None,
        })
        .collect();
    let in_menu: std::collections::HashSet<CommandId> = menu_bar(Platform::Mac)
        .into_iter()
        .flat_map(|m| m.items)
        .filter_map(|item| match item {
            MenuItemSpec::Command {
                command: MenuCommand::Command(id),
                ..
            }
            | MenuItemSpec::Edit { command: id, .. }
            | MenuItemSpec::Check { command: id, .. } => Some(id),
            _ => None,
        })
        .collect();
    let in_palette: std::collections::HashSet<CommandId> = COMMANDS.iter().map(|c| c.id).collect();
    let excluded: &[CommandId] = &[];

    let uncovered: Vec<CommandId> = CommandId::ALL
        .iter()
        .copied()
        .filter(|id| {
            !bound.contains(id)
                && !in_menu.contains(id)
                && !in_palette.contains(id)
                && !excluded.contains(id)
        })
        .collect();
    assert!(
        uncovered.is_empty(),
        "commands missing binding, menu item, palette entry, or exclusion: {uncovered:?}"
    );
}

#[gpui::test]
fn updater_palette_reasons_follow_live_global_state(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "updater-palette", true);

    cx.update(|_, cx| {
        let model = shell.read(cx).model(cx);
        assert_eq!(
            vile_desktop::views::palette::live_update_reason(model, CommandId::RestartToUpdate, cx),
            "No update is ready"
        );
        assert_eq!(
            vile_desktop::views::palette::live_update_reason(model, CommandId::AutoUpdatesOff, cx),
            "Automatic update checks are already off"
        );
        assert_eq!(
            vile_desktop::views::palette::live_update_reason(model, CommandId::AutoUpdatesOn, cx),
            ""
        );
    });

    shell.update_in(cx, |s, window, cx| {
        s.dispatch(Command::Run(CommandId::AutoUpdatesOn), window, cx);
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        {
            let model = shell.read(cx).model(cx);
            assert!(model.settings.auto_updates);
            assert_eq!(
                vile_desktop::views::palette::live_update_reason(
                    model,
                    CommandId::AutoUpdatesOn,
                    cx
                ),
                "Automatic update checks are already on"
            );
            assert_eq!(
                vile_desktop::views::palette::live_update_reason(
                    model,
                    CommandId::AutoUpdatesOff,
                    cx
                ),
                ""
            );
        }

        cx.default_global::<vile_desktop::updater::UpdaterGlobal>()
            .ready = Some(vile_desktop::updater::StagedUpdate {
            version: "0.9.0".into(),
            staging_dir: std::env::temp_dir(),
            payload_path: std::env::temp_dir(),
        });
        let model = shell.read(cx).model(cx);
        assert_eq!(
            vile_desktop::views::palette::live_update_reason(model, CommandId::RestartToUpdate, cx),
            ""
        );
    });
}
