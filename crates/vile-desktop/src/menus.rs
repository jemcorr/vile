//! Key bindings and the native menu bar, built from the core registry.
//!
//! One GPUI action, [`RunCommand`], carries a registry `CommandId`. Every shortcut and every menu
//! item dispatches it, so one handler per window runs all commands and one capture guard
//! ([`modal_allows`]) can block them all while a sheet is open. Quit and Close Window have no
//! registry entry (they are menu-only in the TS app), so they keep their own actions.
//!
//! Key contexts: a shortcut of scope global has no context, board is `Board`, slots `Slots`,
//! ribbon `Ribbon`, picker `Picker` and dialog `Dialog`. A shortcut that does not work while a
//! text field has focus (`in_text` false in the registry) also needs `!TextInput`, the context
//! of `vile_ui::text_input::TextInput`.
//!
//! Shifted keys. GPUI on macOS reports `cmd-shift-=` on a US layout as the key `+` with the shift
//! flag already folded in, so the keystroke is `cmd-+`, never `cmd-shift-+` (see
//! `parse_keystroke` in `gpui_platform_macos/src/events.rs`: when the shifted character differs,
//! it replaces the key and clears `shift`). The registry's `cmd-shift-+` and `cmd-shift-_` can
//! therefore never match there. `binding_specs` adds, for every combo with shift and a single
//! punctuation key, the same combo without shift. `cmd-+` was already in the registry for zoom
//! in. `cmd-_` for zoom out is new.

use gpui::{
    App, KeyBinding, KeyBindingContextPredicate, Menu, MenuItem, OsAction, PromptButton,
    PromptLevel, SystemMenuType, Window, actions,
};
use vile_app_core::menu::{
    MenuCommand, MenuItemSpec, MenuSpec, Predefined, item_enabled, menu_bar, open_during_dialogs,
};
use vile_app_core::registry::{CommandId, Platform, SHORTCUTS, Scope, gpui_keystroke};

/// Runs a registry command. Dispatched by shortcuts and by native menu items.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = vile, no_json)]
pub struct RunCommand {
    /// The command to run.
    pub id: CommandId,
}

/// A registry command whose menu item is disabled. Nothing handles it, so the macOS menu
/// validation (GPUI's `is_action_available`) reports the item disabled. GPUI's mac menus
/// auto-enable items from that validation and ignore `MenuItem::Action::disabled`, so a disabled
/// item needs an action no one handles. It gets the same key bindings as [`RunCommand`] (bound
/// first, so `RunCommand` wins dispatch) only so the menu still shows the shortcut.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = vile, no_json)]
pub struct DisabledCommand {
    /// The command the item would run.
    pub id: CommandId,
}

actions!(
    vile_menu,
    [
        CloseWindow,
        Hide,
        HideOthers,
        ShowAll,
        Minimize,
        Zoom,
        ToggleFullscreen,
        About,
        BringAllToFront
    ]
);

/// The platform this build runs on.
pub fn current_platform() -> Platform {
    if cfg!(target_os = "macos") {
        Platform::Mac
    } else {
        Platform::Other
    }
}

/// The key context name of a scope, or `None` for global shortcuts.
pub fn context_name(scope: Scope) -> Option<&'static str> {
    match scope {
        Scope::Global => None,
        Scope::Board => Some("Board"),
        Scope::Slots => Some("Slots"),
        Scope::Ribbon => Some("Ribbon"),
        Scope::Picker => Some("Picker"),
        Scope::Dialog => Some("Dialog"),
        Scope::Vim => Some("Vim"),
    }
}

/// One planned key binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingSpec {
    /// The GPUI keystroke string.
    pub keystroke: String,
    /// What it runs.
    pub command: MenuCommand,
    /// The context predicate source, or `None` for everywhere.
    pub context: Option<String>,
}

fn predicate(scope: Scope, in_text: bool) -> Option<String> {
    match (context_name(scope), in_text) {
        (None, true) => None,
        (None, false) => Some("!TextInput".into()),
        (Some(c), true) => Some(c.into()),
        (Some(c), false) => Some(format!("{c} && !TextInput")),
    }
}

fn shiftless(keystroke: &str) -> Option<String> {
    let (mods, key) = match keystroke.rsplit_once('-') {
        Some((m, "")) => {
            // The key itself is `-`: the string ends in `--` or is just `-`.
            let m = m.strip_suffix('-').unwrap_or(m);
            (m, "-")
        }
        Some((m, k)) => (m, k),
        None => return None,
    };
    let mut chars = key.chars();
    let single_punct =
        matches!((chars.next(), chars.next()), (Some(c), None) if !c.is_alphanumeric());
    let parts: Vec<&str> = mods.split('-').collect();
    if !single_punct || !parts.contains(&"shift") {
        return None;
    }
    let kept: Vec<&str> = parts.into_iter().filter(|p| *p != "shift").collect();
    Some(format!("{}-{}", kept.join("-"), key))
}

/// The bindings the registry plans for a platform, for the commands `include` accepts, plus the
/// fixed Quit and Close Window shortcuts. The displayed combo of a command comes first, which is
/// the one the macOS menu shows.
pub fn binding_specs(platform: Platform, include: impl Fn(CommandId) -> bool) -> Vec<BindingSpec> {
    let mut out: Vec<BindingSpec> = Vec::new();
    let mut push = |keystroke: String, command: MenuCommand, context: Option<String>| {
        let spec = BindingSpec {
            keystroke,
            command,
            context,
        };
        if !out.contains(&spec) {
            out.push(spec);
        }
    };
    for s in SHORTCUTS.iter().filter(|s| include(s.id)) {
        let context = if s.id == CommandId::RenameLayer {
            Some("!TextInput".into())
        } else {
            predicate(s.scope, s.in_text)
        };
        for combo in s.combos(platform) {
            let k = gpui_keystroke(combo, platform);
            let extra = shiftless(&k);
            push(k, MenuCommand::Command(s.id), context.clone());
            if let Some(e) = extra {
                push(e, MenuCommand::Command(s.id), context.clone());
            }
        }
    }
    let primary = if platform == Platform::Mac {
        "cmd"
    } else {
        "ctrl"
    };
    push(format!("{primary}-q"), MenuCommand::Quit, None);
    push(format!("{primary}-w"), MenuCommand::CloseWindow, None);
    out
}

/// GPUI key bindings from [`binding_specs`].
pub fn bindings(
    platform: Platform,
    include: impl Fn(CommandId) -> bool,
    cx: &App,
) -> Vec<KeyBinding> {
    let specs = binding_specs(platform, include);
    let shadows = specs
        .iter()
        .filter(|s| matches!(s.command, MenuCommand::Command(_)))
        .map(|s| (s.clone(), true));
    shadows
        .chain(specs.iter().map(|s| (s.clone(), false)))
        .map(|(spec, shadow)| {
            let action: Box<dyn gpui::Action> = match spec.command {
                MenuCommand::Command(id) if shadow => Box::new(DisabledCommand { id }),
                MenuCommand::Command(id) => Box::new(RunCommand { id }),
                MenuCommand::Quit => Box::new(crate::Quit),
                MenuCommand::CloseWindow => Box::new(CloseWindow),
            };
            let predicate = spec.context.as_deref().map(|source| {
                KeyBindingContextPredicate::parse(source)
                    .unwrap_or_else(|e| panic!("context {source:?}: {e}"))
                    .into()
            });
            KeyBinding::load(&spec.keystroke, action, predicate, false, None, cx)
                .unwrap_or_else(|e| panic!("keystroke {:?}: {e}", spec.keystroke))
        })
        .collect()
}

/// For the modal guard: whether `RunCommand` still runs while a sheet or dialog is open.
pub fn modal_allows(action: &RunCommand) -> bool {
    open_during_dialogs(MenuCommand::Command(action.id))
}

fn action_for(command: MenuCommand, disabled: bool) -> Box<dyn gpui::Action> {
    match command {
        MenuCommand::Command(id) if disabled => Box::new(DisabledCommand { id }),
        MenuCommand::Command(id) => Box::new(RunCommand { id }),
        MenuCommand::Quit => Box::new(crate::Quit),
        MenuCommand::CloseWindow => Box::new(CloseWindow),
    }
}

fn action_item(
    label: &'static str,
    command: MenuCommand,
    os_action: Option<OsAction>,
    checked: bool,
    disabled: bool,
) -> MenuItem {
    MenuItem::Action {
        name: label.into(),
        action: action_for(command, disabled),
        os_action,
        checked,
        disabled,
    }
}

/// Translate a system item and supply the label that Tauri gets from the platform.
fn predefined(p: Predefined) -> MenuItem {
    use vile_ui::text_input as ti;
    match p {
        Predefined::About => MenuItem::action("About vile", About),
        Predefined::BringAllToFront => MenuItem::action("Bring All to Front", BringAllToFront),
        Predefined::Services => MenuItem::os_submenu("Services", SystemMenuType::Services),
        Predefined::Hide => MenuItem::action("Hide vile", Hide),
        Predefined::HideOthers => MenuItem::action("Hide Others", HideOthers),
        Predefined::ShowAll => MenuItem::action("Show All", ShowAll),
        Predefined::Cut => MenuItem::os_action("Cut", ti::Cut, OsAction::Cut),
        Predefined::Copy => MenuItem::os_action("Copy", ti::Copy, OsAction::Copy),
        Predefined::Paste => MenuItem::os_action("Paste", ti::Paste, OsAction::Paste),
        Predefined::SelectAll => {
            MenuItem::os_action("Select All", ti::SelectAll, OsAction::SelectAll)
        }
        Predefined::Minimize => MenuItem::action("Minimize", Minimize),
        Predefined::Maximize => MenuItem::action("Zoom", Zoom),
        Predefined::Fullscreen => MenuItem::action("Enter Full Screen", ToggleFullscreen),
    }
}

/// The GPUI menu bar from `menu_bar(platform)`. `enabled` and `checked` answer for registry
/// commands (wire them to the app model's `menu_enabled` and `menu_checked`); `blocked` is
/// the model's `menu_blocked`. Items without an `enabled` question (Quit, Close Window, update
/// check, shortcuts sheet, themes) stay enabled. Call it again after `Effect::RefreshMenu`.
pub fn build_menus(
    platform: Platform,
    enabled: impl Fn(CommandId) -> bool,
    checked: impl Fn(CommandId) -> bool,
    blocked: bool,
) -> Vec<Menu> {
    build_from(&menu_bar(platform), &enabled, &checked, blocked)
}

fn build_from(
    specs: &[MenuSpec],
    enabled: &dyn Fn(CommandId) -> bool,
    checked: &dyn Fn(CommandId) -> bool,
    blocked: bool,
) -> Vec<Menu> {
    let disabled = |command: MenuCommand| !item_enabled(command, blocked, enabled).unwrap_or(true);
    specs
        .iter()
        .map(|menu| {
            let items = menu.items.iter().map(|item| match item {
                MenuItemSpec::Separator => MenuItem::separator(),
                MenuItemSpec::Predefined(p) => predefined(*p),
                MenuItemSpec::Command { command, label, .. } => {
                    action_item(label, *command, None, false, disabled(*command))
                }
                MenuItemSpec::Edit { command, label, .. } => {
                    let os = match command {
                        CommandId::Undo => Some(OsAction::Undo),
                        CommandId::Redo => Some(OsAction::Redo),
                        _ => None,
                    };
                    let c = MenuCommand::Command(*command);
                    action_item(label, c, os, false, disabled(c))
                }
                MenuItemSpec::Check { command, label, .. } => {
                    let c = MenuCommand::Command(*command);
                    action_item(label, c, None, checked(*command), disabled(c))
                }
            });
            Menu::new(menu.text).items(items)
        })
        .collect()
}

/// Registers the app-level handlers of the system items and Close Window.
pub fn install_handlers(cx: &mut App) {
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| with_active_window(cx, |w| w.minimize_window()));
    cx.on_action(|_: &Zoom, cx| with_active_window(cx, |w| w.zoom_window()));
    cx.on_action(|_: &ToggleFullscreen, cx| with_active_window(cx, |w| w.toggle_fullscreen()));
    cx.on_action(|_: &BringAllToFront, cx| {
        // The app has one main window. It may have lost key status while minimized or hidden.
        cx.defer(|cx| {
            let window = cx.active_window().or_else(|| cx.windows().first().copied());
            if let Some(window) = window {
                cx.activate(true);
                window.update(cx, |_, w, _| w.activate_window()).ok();
            }
        });
    });
    // A menu item or shortcut that no window handles (no main window, or focus outside the
    // shell's dispatch path) reaches the shell here. Its presence also makes GPUI's menu
    // validation report every `RunCommand` item enabled; disabled items use `DisabledCommand`.
    cx.on_action(|a: &RunCommand, cx| crate::views::shell::run_global(a, cx));
    cx.on_action(|_: &CloseWindow, cx| {
        if !crate::apply::quit_or_restart_allowed(cx) {
            return;
        }
        if crate::views::shell::request_close_active(false, cx) {
            return;
        }
        with_active_window(cx, |w| w.remove_window());
    });
}

pub(crate) fn show_about(window: &mut Window, cx: &mut App) {
    drop(window.prompt(
        PromptLevel::Info,
        "vile",
        Some(concat!("Version ", env!("CARGO_PKG_VERSION"))),
        &[PromptButton::ok("OK")],
        cx,
    ));
}

fn with_active_window(cx: &mut App, f: impl FnOnce(&mut gpui::Window)) {
    if let Some(window) = cx.active_window() {
        window.update(cx, |_, w, _| f(w)).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;
    use gpui::{
        Context, InteractiveElement, IntoElement, ParentElement, Render, TestAppContext, Window,
        div,
    };
    use vile_app_core::registry::find_shortcut;

    fn has_shortcut(id: CommandId) -> bool {
        find_shortcut(id).is_some_and(|s| !s.mac.is_empty() || !s.other.is_empty())
    }

    struct Probe {
        ran: Vec<CommandId>,
        focus: gpui::FocusHandle,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context("Board")
                .track_focus(&self.focus)
                .on_action(cx.listener(|this, a: &RunCommand, _, _| this.ran.push(a.id)))
                .child("probe")
        }
    }

    #[gpui::test]
    fn macos_zoom_keystrokes_run_the_zoom_commands(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let b = bindings(Platform::Mac, |_| true, cx);
            cx.bind_keys(b);
        });
        let (probe, cx) = cx.add_window_view(|_, cx| Probe {
            ran: Vec::new(),
            focus: cx.focus_handle(),
        });
        probe.update_in(cx, |p, window, cx| window.focus(&p.focus.clone(), cx));
        // GPUI on macOS reports cmd-shift-= on a US layout as `cmd-+`, and cmd-shift-minus as `cmd-_`.
        cx.simulate_keystrokes("cmd-= cmd-+ cmd-- cmd-_");
        assert_eq!(
            probe.read_with(cx, |p, _| p.ran.clone()),
            [
                CommandId::ZoomIn,
                CommandId::ZoomIn,
                CommandId::ZoomOut,
                CommandId::ZoomOut
            ]
        );
    }

    /// Menu commands that intentionally have no shortcut: the registry (as in the TS app) gives
    /// them none, and they are reached from the menu or the palette only.
    const UNBOUND: &[CommandId] = &[
        CommandId::CheckUpdates,
        CommandId::CompareKeyboard,
        CommandId::WriteKeyboard,
        CommandId::ExportPng,
        CommandId::CleanJournals,
        CommandId::ViewKeyboard,
        CommandId::ViewMatrix,
        CommandId::ThemeSystem,
        CommandId::ThemeLight,
        CommandId::ThemeDark,
        CommandId::ToggleInspector,
        CommandId::ToggleVimMode,
        CommandId::GoToLayer,
    ];

    fn menu_commands() -> Vec<CommandId> {
        let mut ids = Vec::new();
        for item in menu_bar(Platform::Mac).iter().flat_map(|m| m.items.iter()) {
            match item {
                MenuItemSpec::Command {
                    command: MenuCommand::Command(id),
                    ..
                }
                | MenuItemSpec::Edit { command: id, .. }
                | MenuItemSpec::Check { command: id, .. } => ids.push(*id),
                _ => {}
            }
        }
        ids
    }

    #[test]
    fn every_binding_string_parses() {
        for p in [Platform::Mac, Platform::Other] {
            for spec in binding_specs(p, |_| true) {
                Keystroke::parse_with_os(&spec.keystroke, gpui::OperatingSystem::Mac)
                    .unwrap_or_else(|e| panic!("{p:?} {:?}: {e}", spec.keystroke));
                if let Some(c) = &spec.context {
                    KeyBindingContextPredicate::parse(c)
                        .unwrap_or_else(|e| panic!("context {c:?}: {e}"));
                }
            }
        }
    }

    #[test]
    fn no_mac_binding_is_letter_only() {
        for spec in binding_specs(Platform::Mac, |_| true) {
            let k = Keystroke::parse_with_os(&spec.keystroke, gpui::OperatingSystem::Mac).unwrap();
            let m = k.modifiers;
            let bare = !(m.control || m.alt || m.platform || m.function);
            let letter = k.key.chars().count() == 1 && k.key.chars().all(char::is_alphanumeric);
            assert!(
                !(bare && letter),
                "{:?} would steal typing in a text field",
                spec.keystroke
            );
        }
    }

    #[test]
    fn every_menu_command_has_a_shortcut_or_is_unbound() {
        let missing: Vec<_> = menu_commands()
            .into_iter()
            .filter(|id| !UNBOUND.contains(id) && !has_shortcut(*id))
            .collect();
        assert!(
            missing.is_empty(),
            "no shortcut and not listed: {missing:?}"
        );
        for id in UNBOUND {
            assert!(!has_shortcut(*id), "{id:?} is listed but has a shortcut");
        }
    }

    #[test]
    fn zoom_has_the_shiftless_forms_gpui_reports_on_macos() {
        let specs = binding_specs(Platform::Mac, |_| true);
        let has = |k: &str, id| {
            specs
                .iter()
                .any(|s| s.keystroke == k && s.command == MenuCommand::Command(id))
        };
        assert!(has("cmd-=", CommandId::ZoomIn));
        assert!(has("cmd-+", CommandId::ZoomIn));
        assert!(has("cmd--", CommandId::ZoomOut));
        assert!(has("cmd-_", CommandId::ZoomOut));
    }

    #[test]
    fn shiftless_handles_edge_cases() {
        assert_eq!(shiftless("cmd-shift-+").as_deref(), Some("cmd-+"));
        assert_eq!(shiftless("cmd-shift--").as_deref(), Some("cmd--"));
        assert_eq!(shiftless("cmd-shift-s"), None);
        assert_eq!(shiftless("cmd--"), None);
        assert_eq!(shiftless("shift-tab"), None);
    }

    #[test]
    fn scoped_and_text_unsafe_shortcuts_get_contexts() {
        let specs = binding_specs(Platform::Mac, |_| true);
        let ctx = |id| {
            specs
                .iter()
                .find(|s| s.command == MenuCommand::Command(id))
                .and_then(|s| s.context.clone())
        };
        assert_eq!(ctx(CommandId::Undo).as_deref(), Some("!TextInput"));
        assert_eq!(ctx(CommandId::RenameLayer).as_deref(), Some("!TextInput"));
        assert_eq!(ctx(CommandId::Palette), None);
        assert_eq!(
            ctx(CommandId::ClearKeys).as_deref(),
            Some("Board && !TextInput")
        );
    }

    #[test]
    fn menus_follow_the_host_state() {
        let menus = build_menus(
            Platform::Mac,
            |id| id != CommandId::Save,
            |id| id == CommandId::ViewMatrix,
            false,
        );
        let names: Vec<_> = menus.iter().map(|m| m.name.to_string()).collect();
        assert_eq!(
            names,
            ["vile", "File", "Edit", "View", "Go", "Window", "Help"]
        );
        let find = |menu: &str, label: &str| -> (bool, bool) {
            let m = menus.iter().find(|m| m.name == menu).unwrap();
            m.items
                .iter()
                .find_map(|i| match i {
                    MenuItem::Action {
                        name,
                        checked,
                        disabled,
                        ..
                    } if name == label => Some((*checked, *disabled)),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no item {label}"))
        };
        assert_eq!(find("File", "Save"), (false, true));
        assert_eq!(find("File", "Open…"), (false, false));
        assert_eq!(find("View", "Matrix"), (true, false));
        assert_eq!(find("View", "Keyboard Layout"), (false, false));
        assert_eq!(find("vile", "Quit vile"), (false, false));
    }

    #[test]
    fn a_blocked_model_disables_all_but_the_open_during_dialogs_items() {
        let menus = build_menus(Platform::Mac, |_| true, |_| false, true);
        let mut checked_any = false;
        for item in menus.iter().flat_map(|m| m.items.iter()) {
            let MenuItem::Action {
                name,
                action,
                disabled,
                ..
            } = item
            else {
                continue;
            };
            let any = action.as_any();
            let id = match (
                any.downcast_ref::<RunCommand>(),
                any.downcast_ref::<DisabledCommand>(),
            ) {
                (Some(r), None) => {
                    assert!(!disabled, "{name}");
                    r.id
                }
                (None, Some(d)) => {
                    assert!(disabled, "{name}");
                    d.id
                }
                _ => {
                    assert!(!disabled, "{name} must stay enabled");
                    continue;
                }
            };
            let stays_enabled = modal_allows(&RunCommand { id })
                || matches!(id, CommandId::Undo | CommandId::Redo | CommandId::Shortcuts);
            assert_eq!(*disabled, !stays_enabled, "{name}");
            checked_any = true;
        }
        assert!(checked_any);
    }

    /// macOS asks GPUI's `is_action_available` whether a menu item is enabled and ignores
    /// `MenuItem::Action::disabled`: the app must answer the same as the model, with or without
    /// a window.
    #[gpui::test]
    fn menu_validation_follows_the_model(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.bind_keys(bindings(Platform::Mac, |_| true, cx));
            install_handlers(cx);
            let menus = build_menus(
                Platform::Mac,
                |id| !matches!(id, CommandId::Save | CommandId::Undo),
                |_| false,
                false,
            );
            let mut seen = 0;
            for item in menus.iter().flat_map(|m| m.items.iter()) {
                if let MenuItem::Action {
                    name,
                    action,
                    disabled,
                    ..
                } = item
                    && (action.as_any().is::<RunCommand>()
                        || action.as_any().is::<DisabledCommand>())
                {
                    assert_eq!(cx.is_action_available(action.as_ref()), !disabled, "{name}");
                    seen += 1;
                }
            }
            assert!(seen > 20);
            let open = RunCommand {
                id: CommandId::Open,
            };
            assert!(cx.is_action_available(&open));
            let save = DisabledCommand {
                id: CommandId::Save,
            };
            assert!(!cx.is_action_available(&save));
            // The disabled item still shows its shortcut.
            assert!(
                cx.key_bindings()
                    .borrow()
                    .bindings_for_action(&save)
                    .next()
                    .is_some()
            );
        });
    }
}
