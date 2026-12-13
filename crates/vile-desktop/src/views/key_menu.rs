//! The key context menu (`menu` of kind `keys` in `App.svelte`), mirrored from
//! `sheets.menu == Some(MenuKind::Keys)` into the window's `OverlayStack`.

use gpui::{
    Context, Entity, FocusHandle, IntoElement, ParentElement, Pixels, Point, SharedString, Styled,
    Window, div, point, px,
};
use vile_app_core::app::{Command, MenuKind};
use vile_app_core::registry::{COMMANDS, CommandId, shortcut_label};
use vile_ui::overlay::{ContextMenu, MenuItem, OverlayId, OverlaySpec, OverlayStack};
use vile_ui::theme::ActiveTheme;

use super::keycode_dialog::close_hook;
use super::{AppState, Shell};
use crate::startup::PLATFORM;

/// The key menu's commands in registry order: label (`canvasMenuLabels`) and whether a divider
/// precedes the item (`data-menu-divider`).
const MENU: [(CommandId, &str, bool); 7] = [
    (CommandId::ClearKeys, "Clear keys", false),
    (CommandId::TransparentKeys, "Make transparent", false),
    (CommandId::CopyKeys, "Copy", true),
    (CommandId::CutKeys, "Cut", false),
    (CommandId::PasteKeys, "Paste", false),
    (CommandId::SwapKeys, "Swap with…", true),
    (CommandId::EditKey, "Type keycode…", false),
];

/// The key menu overlay.
#[derive(Default)]
pub struct KeyMenu {
    /// Where the next menu opens (window px); set just before `Command::MenuKey`.
    pub at: Option<Point<Pixels>>,
    menu: Option<OverlayId>,
}

impl KeyMenu {
    /// Opens or closes the menu to follow `sheets.menu`.
    pub fn sync(
        &mut self,
        overlays: &OverlayStack,
        state: &Entity<AppState>,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let want = state.read(cx).model.sheets.menu == Some(MenuKind::Keys);
        let open = self.menu.is_some_and(|id| overlays.contains(id));
        if want && !open {
            self.open(overlays, state, fallback, window, cx);
        } else if !want && let Some(id) = self.menu.take() {
            overlays.close(id, window, cx);
        }
    }

    fn open(
        &mut self,
        overlays: &OverlayStack,
        state: &Entity<AppState>,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let shell = cx.entity().downgrade();
        let muted = cx.theme().colors.text_muted;
        let mut menu = ContextMenu::new();
        for entry in COMMANDS {
            let Some((_, label, divider)) = MENU.iter().find(|(id, _, _)| *id == entry.id) else {
                continue;
            };
            if *divider {
                menu = menu.separator();
            }
            let id = entry.id;
            let sh = shell.clone();
            let mut item = MenuItem::new(*label, move |window, cx| {
                sh.update(cx, |s, cx| s.dispatch(Command::Run(id), window, cx))
                    .ok();
            });
            let keys = shortcut_label(id, PLATFORM);
            if !keys.is_empty() {
                item = item.hint(move || {
                    div()
                        .text_color(muted)
                        .child(SharedString::from(keys.clone()))
                        .into_any_element()
                });
            }
            let reason = state.read(cx).model.reason(id);
            if !reason.is_empty() {
                item = item.disabled(reason);
            }
            menu = menu.item(item);
        }
        let sh = shell.clone();
        menu = menu.separator().item(
            MenuItem::new("Cancel", move |window, cx| {
                sh.update(cx, |s, cx| s.dispatch(Command::CloseMenu, window, cx))
                    .ok();
            })
            .hint(move || div().text_color(muted).child("Esc").into_any_element()),
        );
        let at = self.at.take().unwrap_or(point(px(8.), px(8.)));
        let spec = OverlaySpec::context_menu(at, menu)
            .fallback_focus(fallback.clone())
            .on_close(close_hook(
                shell,
                |m| m.sheets.menu == Some(MenuKind::Keys),
                || Command::CloseMenu,
            ));
        self.menu = Some(overlays.push(spec, window, cx));
    }
}
