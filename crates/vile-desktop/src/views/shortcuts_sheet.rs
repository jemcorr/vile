//! The keyboard shortcuts sheet (`ShortcutsSheet.svelte`), opened with ⌘/ or Help.
//!
//! The model owns the sheet (`sheets.showing_shortcuts`; [`ShortcutsOverlay::sync`] mirrors it
//! into the window's `OverlayStack`). The rows come from the core registry (`SHORTCUTS`, then
//! `KEY_HINTS`), grouped by scope. Pressing ⌘/ again closes it (`Shell::run_command`).
//!
//! The list scrolls between a pinned header (title and filter) and pinned macOS note.

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled, Subscription,
    WeakEntity, Window, div, prelude::*, px,
};
use vile_app_core::app::Command;
use vile_app_core::registry::{
    KEY_HINTS, Platform, SHORTCUTS, Scope, VIM_HINTS, format_combo, platform_of,
};
use vile_ui::controls::{Button, ButtonVariant};
use vile_ui::overlay::{OverlayId, OverlaySpec, OverlayStack, TOP_RIGHT_RIGHT};
use vile_ui::text_input::{TextInput, TextInputEvent};
use vile_ui::theme::ActiveTheme;

use super::keycode_dialog::close_hook;
use super::{AppState, Shell};
use crate::startup::PLATFORM;

/// The sheet's width (`min(560px, 100vw - 2 * space-4)`; the overlay clamps to the window).
const WIDTH: f32 = 560.0;

/// The group headings, in order.
pub const GROUPS: [(Scope, &str); 7] = [
    (Scope::Global, "Everywhere"),
    (Scope::Board, "Board"),
    (Scope::Ribbon, "Layer tabs"),
    (Scope::Slots, "Slot lists"),
    (Scope::Picker, "Keycode picker"),
    (Scope::Dialog, "Dialogs"),
    (Scope::Vim, "Vim"),
];

/// The note shown on macOS only.
pub const MAC_NOTE: &str = "Tab reaches every button only when Keyboard navigation is on in System Settings › Keyboard. ⌃Tab and arrow keys work either way.";

/// One row of the sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The scope that decides the group.
    pub scope: Scope,
    /// The row text.
    pub label: String,
    /// One key text per combo; several show joined by " or ".
    pub keys: Vec<String>,
}

/// One group of rows under a heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The heading.
    pub heading: &'static str,
    /// The rows that pass the filter.
    pub rows: Vec<Row>,
}

/// Every row for `platform`: registry shortcuts first, then the documented keys. The vim keys
/// follow only when vim mode is on.
pub fn rows(platform: Platform, vim: bool) -> Vec<Row> {
    let mac = platform == Platform::Mac;
    let shortcuts = SHORTCUTS.iter().map(|s| Row {
        scope: s.scope,
        label: s.label.to_string(),
        keys: s
            .combos(platform)
            .iter()
            .map(|c| format_combo(c, platform))
            .collect(),
    });
    let hints = KEY_HINTS.iter().map(|h| Row {
        scope: h.scope,
        label: h.label.to_string(),
        keys: vec![(if mac { h.keys.mac } else { h.keys.other }).to_string()],
    });
    let vim_hints = VIM_HINTS.iter().filter(|_| vim).map(|h| Row {
        scope: h.scope,
        label: h.label.to_string(),
        keys: vec![(if mac { h.keys.mac } else { h.keys.other }).to_string()],
    });
    shortcuts.chain(hints).chain(vim_hints).collect()
}

/// The groups of `rows` that match `query` (label or key text, case-insensitive, trimmed).
/// Groups without rows are dropped.
pub fn groups(rows: &[Row], query: &str) -> Vec<Group> {
    let needle = query.trim().to_lowercase();
    let matches = |r: &Row| {
        needle.is_empty()
            || r.label.to_lowercase().contains(&needle)
            || r.keys.iter().any(|k| k.to_lowercase().contains(&needle))
    };
    GROUPS
        .iter()
        .map(|(scope, heading)| Group {
            heading,
            rows: rows
                .iter()
                .filter(|r| r.scope == *scope && matches(r))
                .cloned()
                .collect(),
        })
        .filter(|g| !g.rows.is_empty())
        .collect()
}

/// The sheet's content: header with a filter field, the grouped rows and the macOS note.
pub struct ShortcutsSheet {
    shell: WeakEntity<Shell>,
    input: Entity<TextInput>,
    platform: Platform,
    rows: Vec<Row>,
    query: String,
    _sub: Subscription,
}

impl ShortcutsSheet {
    /// A sheet for the current platform. `vim` lists the vim keys too.
    pub fn new(
        shell: WeakEntity<Shell>,
        vim: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new("Filter", cx).label("Filter shortcuts"));
        let sub = cx.subscribe_in(&input, window, |this, _, e: &TextInputEvent, _, cx| {
            if let TextInputEvent::Changed(text) = e {
                this.query = text.clone();
                cx.notify();
            }
        });
        let platform = platform_of(PLATFORM);
        Self {
            shell,
            input,
            platform,
            rows: rows(platform, vim),
            query: String::new(),
            _sub: sub,
        }
    }

    /// The filter field's focus handle.
    pub fn input_focus(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }

    /// The filter text.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The groups the sheet shows now.
    pub fn visible(&self) -> Vec<Group> {
        groups(&self.rows, &self.query)
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        self.shell
            .update(cx, |s, cx| s.dispatch(Command::CloseShortcuts, window, cx))
            .ok();
    }
}

impl Render for ShortcutsSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (c, m) = (&theme.colors, &theme.metrics);
        let max_h = (window.viewport_size().height - px(60. + 8. + 24.)).max(px(240.));
        let groups = self.visible();
        let body = if groups.is_empty() {
            div()
                .id("shortcuts-empty")
                .debug_selector(|| "shortcuts-empty".into())
                .pt(m.space_3)
                .text_color(c.text_muted)
                .child("No shortcuts match.")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .children(groups.into_iter().map(|g| {
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .mt(m.space_3)
                                .mb(m.space_1)
                                .text_size(m.font_size_sm)
                                .font_weight(FontWeight(550.))
                                .text_color(c.text_muted)
                                .child(g.heading),
                        )
                        .children(g.rows.into_iter().map(|row| {
                            let keys = row.keys.into_iter().enumerate().flat_map(|(i, key)| {
                                let mut parts = Vec::new();
                                if i > 0 {
                                    parts.push(
                                        div().text_color(c.text_muted).child(" or ").into_any(),
                                    );
                                }
                                parts.push(
                                    div()
                                        .px(m.space_2)
                                        .border_1()
                                        .border_color(c.border)
                                        .rounded(px(4.))
                                        .text_size(m.font_size_sm)
                                        .whitespace_nowrap()
                                        .child(SharedString::from(key))
                                        .into_any(),
                                );
                                parts
                            });
                            div()
                                .flex()
                                .justify_between()
                                .items_center()
                                .gap(m.space_3)
                                .py(m.space_1)
                                .border_b_1()
                                .border_color(c.border)
                                .child(div().child(SharedString::from(row.label)))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .justify_end()
                                        .items_center()
                                        .gap(m.space_1)
                                        .children(keys.collect::<Vec<_>>()),
                                )
                        }))
                }))
                .into_any_element()
        };
        div()
            .id("shortcuts-sheet")
            .debug_selector(|| "shortcuts-sheet".into())
            .role(Role::Dialog)
            .aria_label("Keyboard shortcuts")
            .w_full()
            .max_h(max_h)
            .flex()
            .flex_col()
            .overflow_hidden()
            .text_size(px(12.))
            .text_color(c.text)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(m.space_2)
                    .px(m.space_4)
                    .pt(m.space_4)
                    .pb(m.space_3)
                    .border_b_1()
                    .border_color(c.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight(550.))
                                    .child("Keyboard shortcuts"),
                            )
                            .child(
                                Button::new("shortcuts-close", "Close")
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.close(window, cx)),
                                    ),
                            ),
                    )
                    .child(self.input.clone()),
            )
            .child(
                div()
                    .id("shortcuts-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(m.space_4)
                    .pb(m.space_3)
                    .child(body),
            )
            .when(self.platform == Platform::Mac, |d| {
                d.child(
                    div()
                        .id("shortcuts-note")
                        .debug_selector(|| "shortcuts-note".into())
                        .px(m.space_4)
                        .py(m.space_3)
                        .border_t_1()
                        .border_color(c.border)
                        .text_color(c.text_muted)
                        .child(MAC_NOTE),
                )
            })
    }
}

/// The sheet overlay, following `sheets.showing_shortcuts`.
#[derive(Default)]
pub struct ShortcutsOverlay {
    open: Option<(OverlayId, Entity<ShortcutsSheet>)>,
}

impl ShortcutsOverlay {
    /// The open sheet, if any.
    pub fn sheet(&self) -> Option<&Entity<ShortcutsSheet>> {
        self.open.as_ref().map(|(_, s)| s)
    }

    /// Opens or closes the sheet to follow the model. `fallback` gets focus when it closes and
    /// the previous focus is gone.
    pub fn sync(
        &mut self,
        overlays: &OverlayStack,
        state: &Entity<AppState>,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let showing = state.read(cx).model.sheets.showing_shortcuts;
        let is_open = self
            .open
            .as_ref()
            .is_some_and(|(id, _)| overlays.contains(*id));
        if showing && !is_open {
            self.open = None;
            let shell = cx.entity().downgrade();
            let vim = state.read(cx).model.settings.vim_mode;
            let sheet = {
                let shell = shell.clone();
                cx.new(|cx| ShortcutsSheet::new(shell, vim, window, cx))
            };
            let content = {
                let sheet = sheet.clone();
                move |_: &mut Window, _: &mut App| sheet.clone().into_any_element()
            };
            let spec = OverlaySpec::sheet_top_right(content)
                .width(px(WIDTH))
                .narrow_top_right_inset(TOP_RIGHT_RIGHT)
                .close_on_scrim(true)
                .fallback_focus(fallback.clone())
                .on_close(close_hook(
                    shell,
                    |m| m.sheets.showing_shortcuts,
                    || Command::CloseShortcuts,
                ));
            let id = overlays.push(spec, window, cx);
            let focus = sheet.read(cx).input_focus(cx);
            window.focus(&focus, cx);
            self.open = Some((id, sheet));
        } else if !showing && let Some((id, _)) = self.open.take() {
            overlays.close(id, window, cx);
        }
    }
}
