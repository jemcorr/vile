//! The command palette: a `vile_ui::palette` provider over the core registry.
//!
//! Texts are copied from `Palette.svelte`. Running an item first closes palette mode in the
//! model (the Escape ladder's `DismissTransient` step, as the Svelte palette's `onrun` sets
//! `ui.mode = "normal"`), then dispatches `Command::Run` or `Command::RunArg`.

use gpui::{App, Entity, SharedString, WeakEntity, Window};
use vile_app_core::app::{AppModel, Command, KeyTarget};
use vile_app_core::registry::{
    COMMANDS, CommandArg, CommandId, KeyLike, filter_commands, parse_layer_arg,
};
use vile_app_core::update::{UpdaterStatus, update_command_reason};
use vile_ui::palette::{ArgSpec, PaletteItem, PaletteProvider, PaletteTexts};

use super::toolbar::hint_keys;
use super::{AppState, Shell};

/// The registry-backed provider.
pub struct Provider {
    /// The model, read on every query.
    pub state: Entity<AppState>,
    /// Runs the chosen command.
    pub shell: WeakEntity<Shell>,
}

/// The Escape key the model reads to leave palette mode.
pub fn escape() -> Command {
    Command::Key {
        key: KeyLike {
            key: "Escape".into(),
            ctrl_key: false,
            meta_key: false,
            shift_key: false,
            alt_key: false,
        },
        target: KeyTarget::Dialog,
    }
}

/// Why an update command cannot run for idle defaults (used by static palette/menu tests).
pub fn update_reason(id: CommandId) -> &'static str {
    update_command_reason(id, UpdaterStatus::default())
}

/// Live reason an update command cannot run, combining [`crate::updater::UpdaterGlobal`],
/// [`AppModel::settings`], and active write status.
pub fn live_update_reason(model: &AppModel, id: CommandId, cx: &App) -> &'static str {
    let status = crate::updater::current_status(model.settings.auto_updates, model.writing(), cx);
    update_command_reason(id, status)
}

/// The palette texts from `Palette.svelte`.
pub fn texts() -> PaletteTexts {
    PaletteTexts {
        label: "command palette".into(),
        input_label: "command".into(),
        placeholder: "Type a command".into(),
        empty: SharedString::default(),
        footer: "All shortcuts ·".into(),
        footer_keys: Some(hint_keys(CommandId::Shortcuts)),
    }
}

impl PaletteProvider for Provider {
    fn items(&self, query: &str, cx: &App) -> Vec<PaletteItem> {
        let model = &self.state.read(cx).model;
        let layers = model.view().map_or(0, |v| v.layer_count);
        filter_commands(query, COMMANDS)
            .into_iter()
            .map(|c| {
                let mut item = PaletteItem::new(c.id.id(), c.title);
                let keys = hint_keys(c.id);
                if !keys.is_empty() {
                    item = item.hint(keys);
                }
                let reason = Some(live_update_reason(model, c.id, cx))
                    .filter(|r| !r.is_empty())
                    .unwrap_or_else(|| model.reason(c.id));
                if !reason.is_empty() {
                    item = item.disabled(reason);
                }
                if c.arg == CommandArg::Layer {
                    let last = layers.saturating_sub(1);
                    item = item.needs_arg(ArgSpec::new(
                        c.title,
                        format!("Layer number (0 to {last})"),
                        move |text| {
                            parse_layer_arg(text, layers)
                                .map(|n| n.to_string())
                                .ok_or_else(|| {
                                    format!("enter a layer number from 0 to {last}").into()
                                })
                        },
                    ));
                }
                item
            })
            .collect()
    }

    fn run(&mut self, id: &SharedString, arg: Option<String>, window: &mut Window, cx: &mut App) {
        let Some(id) = CommandId::from_id(id) else {
            return;
        };
        let cmd = match arg.and_then(|a| a.parse::<usize>().ok()) {
            Some(n) => Command::RunArg(id, n),
            None => Command::Run(id),
        };
        self.shell
            .update(cx, |s, cx| {
                s.dispatch(escape(), window, cx);
                s.dispatch(cmd, window, cx);
            })
            .ok();
    }
}
