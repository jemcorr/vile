//! Macro workspace editor: action rows, grip/button reordering, live draft blocking, byte usage
//! projection, rename, slot uses, and uses mini board (`MacroEditor.svelte`).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, Role, SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity,
    Window, div, prelude::*, px,
};
use vile_app_core::app::{Command, projected_macro_total};
use vile_app_core::slots::{SlotKind, move_action};
use vile_session::dto::{MacroActionDto, OpDto};
use vile_ui::controls::{Button, ButtonVariant, Icon, IconElement};
use vile_ui::dnd::{DragMode, DraggableExt, DropTargetExt};
use vile_ui::text_input::{TextInput, TextInputEvent};
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::combo::field_props_for;
use super::field::{FieldSize, render_field};
use super::mini_board::UsesMiniBoard;
use super::slot_uses::render_slot_uses;
use crate::views::{AppState, Shell};

const MAX_DELAY_MS: u32 = 65_024;

#[derive(Clone)]
struct MacroRowDrag {
    generation: u64,
    slot: usize,
    from: usize,
    label: String,
}

/// Stateful editor for macro slots, owning draft actions so panel switches preserve edits
/// (`MacroEditor.svelte`).
pub struct MacroEditorView {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    uses_board: Entity<UsesMiniBoard>,
    index: usize,
    draft: Vec<MacroActionDto>,
    dirty: bool,
    generation: u64,
    synced_key: Option<(usize, u64)>,
    inputs: HashMap<usize, (Entity<TextInput>, Subscription)>,
    invalid_delay_rows: HashSet<usize>,
    field_focuses: HashMap<String, FocusHandle>,
    first_focus: FocusHandle,
}

impl MacroEditorView {
    /// Creates a macro editor bound to `state` and `shell`.
    pub fn new(state: Entity<AppState>, shell: WeakEntity<Shell>, cx: &mut Context<Self>) -> Self {
        let view = state.read(cx).model.view().cloned();
        let uses_board = cx.new(|_| UsesMiniBoard::new(SlotKind::Macro, 0, view));
        let mut me = Self {
            state,
            shell,
            uses_board,
            index: 0,
            draft: Vec::new(),
            dirty: false,
            generation: 0,
            synced_key: None,
            inputs: HashMap::new(),
            invalid_delay_rows: HashSet::new(),
            field_focuses: HashMap::new(),
            first_focus: cx.focus_handle(),
        };
        me.reload_from_model(0, cx);
        me
    }

    /// Switches the edited macro slot when no unapplied draft blocks it. Returns false if blocked.
    pub fn select_slot(
        &mut self,
        next: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.dirty && next != self.index && !self.document_changed(cx) {
            self.notify_blocked(
                "Apply or revert the macro draft before switching macros.",
                window,
                cx,
            );
            return false;
        }
        self.sync_from_model(next, cx);
        true
    }

    /// Current macro slot index.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Whether the draft differs from the committed macro.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Current draft actions.
    pub fn draft_actions(&self) -> &[MacroActionDto] {
        &self.draft
    }

    /// Entry focus handle inside the macro editor.
    pub fn entry_focus(&self) -> FocusHandle {
        self.first_focus.clone()
    }

    /// Syncs committed macro data, discarding drafts on document changes.
    pub fn sync_from_model(&mut self, slot: usize, cx: &mut Context<Self>) {
        if self.document_changed(cx) {
            self.reload_from_model(slot, cx);
            return;
        }
        if self.dirty {
            let view = self.state.read(cx).model.view().cloned();
            let idx = self.index;
            self.uses_board
                .update(cx, |u, _| u.sync(SlotKind::Macro, idx, view));
            return;
        }
        let rev = self.state.read(cx).model.view().map(|v| v.revision);
        let key = rev.map(|r| (slot, r));
        if slot != self.index || key != self.synced_key {
            self.reload_from_model(slot, cx);
        }
    }

    /// Replaces the current draft actions and syncs `Command::Draft` with the model.
    pub fn set_draft(
        &mut self,
        actions: Vec<MacroActionDto>,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.document_changed(cx) {
            self.reload_from_model(0, cx);
        }
        self.draft = actions;
        self.invalid_delay_rows.clear();
        self.rebuild_inputs(cx);
        self.update_dirty_and_notify(window, cx);
    }

    /// Appends a new action with its default value.
    pub fn add_action(&mut self, kind: &str, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if self.document_changed(cx) || !self.invalid_delay_rows.is_empty() {
            return;
        }
        let action = match kind {
            "text" => MacroActionDto {
                kind: "text".into(),
                keys: Vec::new(),
                text: String::new(),
                delay: 0,
            },
            "delay" => MacroActionDto {
                kind: "delay".into(),
                keys: Vec::new(),
                text: String::new(),
                delay: 1,
            },
            k => MacroActionDto {
                kind: k.into(),
                keys: vec!["KC_NO".into()],
                text: String::new(),
                delay: 0,
            },
        };
        self.draft.push(action);
        self.finish_action_edit(window, cx);
    }

    /// Removes action row `row`.
    pub fn remove_row(&mut self, row: usize, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if self.document_changed(cx) || !self.invalid_delay_rows.is_empty() {
            return;
        }
        if row < self.draft.len() {
            self.draft.remove(row);
            self.finish_action_edit(window, cx);
        }
    }

    /// Reorders action row `from` to `to` using [`move_action`].
    pub fn move_row(
        &mut self,
        from: isize,
        to: isize,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.document_changed(cx) || !self.invalid_delay_rows.is_empty() {
            return;
        }
        let moved = move_action(&self.draft, from, to);
        if moved != self.draft {
            self.draft = moved;
            self.finish_action_edit(window, cx);
        }
    }

    fn finish_action_edit(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        match window {
            Some(window) if !self.dirty => self.commit_immediate(window, cx),
            window => {
                self.rebuild_inputs(cx);
                self.update_dirty_and_notify(window, cx);
            }
        }
    }

    /// Applies the draft via `OpDto::SetMacro`. Returns true if committed cleanly.
    pub fn apply_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.document_changed(cx) {
            self.reload_from_model(0, cx);
            return false;
        }
        if !self.dirty || self.has_invalid_delay() || !self.commit(window, cx) {
            cx.notify();
            return false;
        }
        self.push_draft_cmd(false, Some(window), cx);
        self.reload_from_model(self.index, cx);
        true
    }

    /// Adds a placeholder `KC_NO` key to a tap/down/up action when no draft blocks it.
    pub fn add_key(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.dirty || self.document_changed(cx) {
            return;
        }
        let Some(action) = self.draft.get_mut(row) else {
            return;
        };
        if matches!(action.kind.as_str(), "text" | "delay") {
            return;
        }
        action.keys.push("KC_NO".into());
        self.commit_immediate(window, cx);
    }

    /// Removes key `key_ix` from a tap/down/up action when no draft blocks it.
    pub fn remove_key(
        &mut self,
        row: usize,
        key_ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dirty || self.document_changed(cx) {
            return;
        }
        let Some(action) = self.draft.get_mut(row) else {
            return;
        };
        if key_ix < action.keys.len() {
            action.keys.remove(key_ix);
            self.commit_immediate(window, cx);
        }
    }

    fn commit_immediate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        self.reload_from_model(self.index, cx);
    }

    fn commit(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (_, _, over) = self.usage_stats(cx);
        if over {
            self.notify_blocked("Macro exceeds available EEPROM byte capacity.", window, cx);
            return false;
        }
        let idx = self.index;
        let actions = self.draft.clone();
        self.shell
            .update(cx, |s, cx| {
                s.apply_op(
                    OpDto::SetMacro {
                        index: idx,
                        actions,
                    },
                    &format!("Updated macro {idx}"),
                    window,
                    cx,
                )
            })
            .unwrap_or(false)
    }

    /// Discards the draft and restores committed actions.
    pub fn revert_draft(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if self.document_changed(cx) {
            self.reload_from_model(0, cx);
            return;
        }
        self.reload_from_model(self.index, cx);
        self.push_draft_cmd(false, window, cx);
    }

    /// Returns `(committed_bytes, projected_total_bytes, over_capacity)`.
    pub fn usage_stats(&self, cx: &App) -> (usize, i64, bool) {
        let model = &self.state.read(cx).model;
        let Some(view) = model.view() else {
            return (0, 0, false);
        };
        let committed_actions = view
            .macros
            .iter()
            .find(|m| m.index == self.index)
            .map(|m| m.actions.as_slice())
            .unwrap_or(&[]);
        let committed_bytes = model
            .session()
            .macro_usage(committed_actions)
            .map(|u| u.bytes)
            .unwrap_or(0);
        let draft_bytes = model
            .session()
            .macro_usage(&self.draft)
            .map(|u| u.bytes)
            .unwrap_or(0);
        let projected = projected_macro_total(view.macro_bytes, committed_bytes, draft_bytes);
        let over = view
            .macro_capacity
            .is_some_and(|cap| projected > cap as i64);
        (draft_bytes, projected, over)
    }

    fn reload_from_model(&mut self, slot: usize, cx: &mut Context<Self>) {
        let model = &self.state.read(cx).model;
        let generation = model.ui.generation;
        let view = model.view().cloned();
        if generation != self.generation || slot != self.index {
            self.field_focuses.clear();
        }
        self.generation = generation;
        self.index = slot;
        self.synced_key = view.as_ref().map(|v| (slot, v.revision));
        self.uses_board
            .update(cx, |u, _| u.sync(SlotKind::Macro, slot, view.clone()));
        let actions = view
            .and_then(|v| v.macros.iter().find(|m| m.index == slot).cloned())
            .map(|m| m.actions)
            .unwrap_or_default();
        self.draft = actions;
        self.dirty = false;
        self.invalid_delay_rows.clear();
        self.rebuild_inputs(cx);
        cx.notify();
    }

    fn document_changed(&self, cx: &App) -> bool {
        self.generation != self.state.read(cx).model.ui.generation
    }

    fn has_invalid_delay(&self) -> bool {
        !self.invalid_delay_rows.is_empty()
            || self
                .draft
                .iter()
                .any(|action| action.kind == "delay" && action.delay > MAX_DELAY_MS)
    }

    fn committed_actions(&self, cx: &App) -> Vec<MacroActionDto> {
        self.state
            .read(cx)
            .model
            .view()
            .and_then(|v| v.macros.iter().find(|m| m.index == self.index))
            .map(|m| m.actions.clone())
            .unwrap_or_default()
    }

    fn update_dirty_and_notify(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let dirty = !self.invalid_delay_rows.is_empty() || self.draft != self.committed_actions(cx);
        if dirty != self.dirty {
            self.dirty = dirty;
            self.push_draft_cmd(dirty, window, cx);
        }
        cx.notify();
    }

    fn push_draft_cmd(&self, on: bool, window: Option<&mut Window>, cx: &mut App) {
        let cmd = Command::Draft {
            editor: "macros".into(),
            on,
            macro_index: on.then_some(self.index),
        };
        if let Some(window) = window {
            self.shell
                .update(cx, |s, cx| s.dispatch(cmd, window, cx))
                .ok();
        } else {
            self.state.update(cx, |st, cx| {
                let _ = st.model.dispatch(cmd);
                cx.notify();
            });
        }
    }

    fn notify_blocked(&self, msg: &'static str, window: &mut Window, cx: &mut App) {
        self.shell
            .update(cx, |s, cx| {
                let fx = s
                    .state
                    .update(cx, |st, _| st.model.notify(msg, false, None, "", false));
                s.run_effects(fx, window, cx);
                s.sync_toast(window, cx);
            })
            .ok();
    }

    fn rebuild_inputs(&mut self, cx: &mut Context<Self>) {
        self.inputs.clear();
        for (row, action) in self.draft.iter().enumerate() {
            if !matches!(action.kind.as_str(), "text" | "delay") {
                continue;
            }
            let (initial, placeholder) = if action.kind == "text" {
                (action.text.clone(), "Text to type")
            } else {
                (action.delay.to_string(), "Delay (ms)")
            };
            let input = cx.new(|cx| {
                TextInput::new(placeholder, cx)
                    .initial_text(&initial)
                    .label(placeholder)
                    .form_style()
            });
            let kind = action.kind.clone();
            let sub = cx.subscribe(&input, move |this, input, e: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(text) = e
                    && !this.document_changed(cx)
                    && this
                        .inputs
                        .get(&row)
                        .is_some_and(|(active, _)| *active == input)
                    && let Some(slot_action) = this.draft.get_mut(row)
                {
                    if kind == "text" {
                        slot_action.text = text.clone();
                    } else if let Ok(delay) = text.trim().parse::<u32>()
                        && delay <= MAX_DELAY_MS
                    {
                        slot_action.delay = delay;
                        this.invalid_delay_rows.remove(&row);
                    } else {
                        this.invalid_delay_rows.insert(row);
                    }
                    this.update_dirty_and_notify(None, cx);
                }
            });
            self.inputs.insert(row, (input, sub));
        }
    }

    fn ensure_key_field_handles(&mut self, cx: &mut Context<Self>) {
        let index = self.index;
        for (row, action) in self.draft.iter().enumerate() {
            if !matches!(action.kind.as_str(), "text" | "delay") {
                for k in 0..action.keys.len() {
                    let path = format!("macro[{index}][{row}][{}]", k + 1);
                    self.field_focuses
                        .entry(path)
                        .or_insert_with(|| cx.focus_handle());
                }
            }
        }
    }

    pub(super) fn shows_uses_board(&self, cx: &App) -> bool {
        self.uses_board.read(cx).visible()
    }
}

impl Render for MacroEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_key_field_handles(cx);
        let theme = cx.theme().clone();
        let (c, m) = (&theme.colors, &theme.metrics);
        let (draft_bytes, projected_total, over_cap) = self.usage_stats(cx);

        let model = &self.state.read(cx).model;
        let view = model.view();
        let index = self.index;
        let generation = self.generation;
        let dirty = self.dirty;
        let name = view
            .and_then(|v| v.names.macros.get(&index))
            .filter(|n| !n.is_empty())
            .cloned();
        let cap = view.and_then(|v| v.macro_capacity);
        let action_bytes: Vec<usize> = model
            .session()
            .macro_usage(&self.draft)
            .map(|u| u.action_bytes)
            .unwrap_or_default();
        let cap_text = cap
            .map(|c| format!("{c} byte capacity"))
            .unwrap_or_else(|| "capacity unknown".into());
        let proj = if dirty { " projected" } else { "" };
        let total_line = format!("{projected_total} bytes total{proj} · {cap_text}");
        let slot_line = format!("{draft_bytes} bytes in this slot{proj}");

        let rename_btn = {
            let sh = self.shell.clone();
            Button::new("macro-rename", "Rename")
                .variant(ButtonVariant::Ghost)
                .on_click(move |_, window, cx| {
                    sh.update(cx, |s, cx| {
                        s.dispatch(
                            Command::OpenRename {
                                kind: "macro",
                                index,
                            },
                            window,
                            cx,
                        );
                    })
                    .ok();
                })
        };

        let title_block = div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                div()
                    .text_size(m.font_size_xl)
                    .line_height(px(22.4))
                    .font_weight(gpui::FontWeight(550.))
                    .text_color(c.text)
                    .child(format!("Macro {index}")),
            )
            .when_some(name, |d, n| {
                d.child(
                    div()
                        .text_size(m.font_size_base)
                        .line_height(px(18.2))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(c.text_muted)
                        .child(n),
                )
            });

        let header = div()
            .flex()
            .flex_row()
            .items_start()
            .justify_between()
            .gap(m.space_4)
            .child(title_block)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_none()
                    .items_center()
                    .gap(m.space_3)
                    .child(
                        div()
                            .debug_selector(|| "macro-rename".into())
                            .child(rename_btn),
                    )
                    .when(dirty, |d| {
                        d.child(
                            div()
                                .id("macro-draft-badge")
                                .debug_selector(|| "macro-draft-badge".into())
                                .text_size(m.font_size_sm)
                                .line_height(px(15.4))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(c.warning)
                                .child("Draft"),
                        )
                    }),
            );

        let usage_bar = div()
            .id("macro-usage")
            .debug_selector(|| "macro-usage".into())
            .flex()
            .flex_col()
            .gap(m.space_2)
            .mb(m.space_4)
            .line_height(px(16.8))
            .text_size(m.font_size_md)
            .text_color(c.text_muted)
            .child(div().child(total_line))
            .when(over_cap, |d| {
                d.child(
                    div()
                        .id("macro-over-cap")
                        .debug_selector(|| "macro-over-cap".into())
                        .role(Role::Alert)
                        .mb(px(4.))
                        .text_color(c.warning)
                        .child("Macro memory exceeded. No actions will be truncated."),
                )
            })
            .when(self.has_invalid_delay(), |d| {
                d.child(
                    div()
                        .id("macro-delay-error")
                        .debug_selector(|| "macro-delay-error".into())
                        .role(Role::Alert)
                        .text_color(c.warning)
                        .child(format!(
                            "Delay must be an integer from 0 to {MAX_DELAY_MS} ms"
                        )),
                )
            })
            .child(div().child(slot_line));

        let mut rows_col = div().flex().flex_col().gap(m.space_2);
        let len = self.draft.len();
        if len != 0 {
            let entity = cx.entity().downgrade();
            for (row, action) in self.draft.iter().enumerate() {
                let kind_label = action.kind.clone();
                let row_bytes = action_bytes.get(row).copied().unwrap_or(0);
                let input = self.inputs.get(&row).map(|(e, _)| e.clone());
                let body_el: AnyElement = if matches!(action.kind.as_str(), "text" | "delay") {
                    let field_label = if action.kind == "text" {
                        "Text"
                    } else {
                        "Delay"
                    };
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(m.space_2)
                        .child(
                            div()
                                .text_size(m.font_size_md)
                                .text_color(c.text)
                                .child(field_label),
                        )
                        .when_some(input, |d, inp| {
                            d.child(
                                div()
                                    .debug_selector(move || format!("macro-input-{row}"))
                                    .flex_1()
                                    .min_w_0()
                                    .child(inp),
                            )
                        })
                        .when(action.kind == "delay", |d| {
                            d.child(
                                div()
                                    .text_size(m.font_size_md)
                                    .text_color(c.text)
                                    .child("ms"),
                            )
                        })
                        .into_any_element()
                } else {
                    let mut keys_row = div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_start()
                        .gap(m.space_3)
                        .my(m.space_2);
                    for k in 0..action.keys.len() {
                        let path = format!("macro[{index}][{row}][{}]", k + 1);
                        let Some(handle) = self.field_focuses.get(&path).cloned() else {
                            continue;
                        };
                        let mut props = field_props_for(
                            format!("macro-field-{index}-{row}-{k}"),
                            path,
                            Some(format!("Key {}", k + 1)),
                            format!("Macro {index} action {} key {}", row + 1, k + 1),
                            view,
                            model,
                            &self.shell,
                            handle,
                        );
                        props.size = FieldSize::Sm;
                        let key_field = render_field(props, window, cx);
                        let rm_key_ent = entity.clone();
                        let remove_badge = div()
                            .id(("macro-key-rm", row * 128 + k))
                            .role(Role::Button)
                            .aria_label(format!("Remove key {}", k + 1))
                            .tooltip(Tooltip::text("Remove key from action"))
                            .absolute()
                            .top(px(-6.))
                            .right(px(-6.))
                            .size(px(18.))
                            .rounded_full()
                            .border_1()
                            .border_color(c.text_muted)
                            .bg(c.surface_raised)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .text_color(c.text)
                            .when(!dirty, |d| {
                                d.cursor_pointer()
                                    .focusable()
                                    .tab_stop(true)
                                    .focus_visible(|s| s.border_color(c.focus_ring))
                                    .hover(|s| s.bg(c.control_hover))
                                    .on_click(move |_, w, cx| {
                                        cx.stop_propagation();
                                        rm_key_ent
                                            .update(cx, |this, cx| this.remove_key(row, k, w, cx))
                                            .ok();
                                    })
                            })
                            .when(dirty, |d| d.opacity(0.36))
                            .child("−");
                        keys_row =
                            keys_row.child(div().relative().child(key_field).child(remove_badge));
                    }
                    let add_key_ent = entity.clone();
                    let add_tile = div()
                        .id(("macro-key-add", row))
                        .role(Role::Button)
                        .aria_label("Add key")
                        .tooltip(Tooltip::text("Add key"))
                        .size(px(46.))
                        .rounded(px(7.))
                        .map(|mut tile| {
                            let width = Some(px(1.5).into());
                            let edges = &mut tile.style().border_widths;
                            edges.top = width;
                            edges.right = width;
                            edges.bottom = width;
                            edges.left = width;
                            tile
                        })
                        .border_dashed()
                        .border_color(c.key_border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(20.))
                        .line_height(px(20.))
                        .text_color(c.text_muted)
                        .when(!dirty, |d| {
                            d.cursor_pointer()
                                .focusable()
                                .tab_stop(true)
                                .focus_visible(|s| s.border_color(c.focus_ring))
                                .hover(|s| s.border_color(c.accent).text_color(c.text))
                                .on_click(move |_, w, cx| {
                                    cx.stop_propagation();
                                    add_key_ent
                                        .update(cx, |this, cx| this.add_key(row, w, cx))
                                        .ok();
                                })
                        })
                        .when(dirty, |d| d.opacity(0.36))
                        .child("+");
                    keys_row.child(add_tile).into_any_element()
                };

                let drag_payload = MacroRowDrag {
                    generation,
                    slot: index,
                    from: row,
                    label: format!("{} · {}", row + 1, kind_label),
                };
                let ent_drop = entity.clone();
                let up_ent = entity.clone();
                let dn_ent = entity.clone();
                let rm_ent = entity.clone();
                let action_head = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(m.space_2)
                    .child(
                        div()
                            .id(("macro-grip", row))
                            .w(px(20.))
                            .h(m.control_height)
                            .flex_none()
                            .rounded(m.radius_control)
                            .border_1()
                            .border_color(c.border_strong)
                            .bg(c.control)
                            .tooltip(Tooltip::text("Drag to reorder action"))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                IconElement::new(Icon::Grip)
                                    .size(px(14.))
                                    .color(c.text_muted),
                            )
                            .when(!dirty, |d| {
                                d.cursor_grab().hover(|s| s.bg(c.control_hover)).draggable(
                                    drag_payload,
                                    |d| {
                                        div()
                                            .px(px(8.))
                                            .py(px(4.))
                                            .rounded(px(6.))
                                            .child(d.label.clone())
                                            .into_any_element()
                                    },
                                    |_| SharedString::from("Reorder"),
                                )
                            })
                            .when(dirty, |d| d.opacity(0.36)),
                    )
                    .child(
                        div()
                            .min_w(px(17.))
                            .text_size(m.font_size_xs)
                            .text_color(c.text_muted)
                            .child(format!("{}", row + 1)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(m.space_2)
                            .child(
                                div()
                                    .text_size(m.font_size_base)
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(c.text)
                                    .child(kind_label),
                            )
                            .child(
                                div()
                                    .text_size(m.font_size_xs)
                                    .text_color(c.text_muted)
                                    .child(format!("{row_bytes} bytes")),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new(("macro-up", row), "↑")
                            .variant(ButtonVariant::Secondary)
                            .aria_label(format!("Move action {} up", row + 1))
                            .disabled_when(dirty, "Apply or revert the draft first")
                            .disabled_when(!dirty && row == 0, "Already first")
                            .tooltip("Move action up")
                            .on_click(move |_, w, cx| {
                                up_ent
                                    .update(cx, |this, cx| {
                                        this.move_row(row as isize, row as isize - 1, Some(w), cx);
                                    })
                                    .ok();
                            }),
                    )
                    .child(
                        Button::new(("macro-down", row), "↓")
                            .variant(ButtonVariant::Secondary)
                            .aria_label(format!("Move action {} down", row + 1))
                            .disabled_when(dirty, "Apply or revert the draft first")
                            .disabled_when(!dirty && row + 1 >= len, "Already last")
                            .tooltip("Move action down")
                            .on_click(move |_, w, cx| {
                                dn_ent
                                    .update(cx, |this, cx| {
                                        this.move_row(row as isize, row as isize + 1, Some(w), cx);
                                    })
                                    .ok();
                            }),
                    )
                    .child(
                        Button::new(("macro-remove", row), "Delete")
                            .variant(ButtonVariant::Secondary)
                            .disabled_when(dirty, "Apply or revert the draft first")
                            .tooltip("Delete action")
                            .on_click(move |_, w, cx| {
                                rm_ent
                                    .update(cx, |this, cx| this.remove_row(row, Some(w), cx))
                                    .ok();
                            }),
                    );

                let row_div = div()
                    .id(("macro-action-row", row))
                    .debug_selector(move || format!("macro-row-{row}"))
                    .flex()
                    .flex_col()
                    .gap(m.space_2)
                    .p(m.space_3)
                    .rounded(px(8.))
                    .border_1()
                    .border_color(c.border_strong)
                    .bg(c.surface_sunken)
                    .child(action_head)
                    .child(body_el)
                    .drop_target::<MacroRowDrag>(
                        move |d| {
                            !dirty && d.generation == generation && d.slot == index && d.from != row
                        },
                        move |drag, _mode: DragMode, w, cx| {
                            ent_drop
                                .update(cx, |this, cx| {
                                    if !this.dirty
                                        && drag.generation == this.generation
                                        && drag.slot == this.index
                                    {
                                        this.move_row(
                                            drag.from as isize,
                                            row as isize,
                                            Some(w),
                                            cx,
                                        );
                                    }
                                })
                                .ok();
                        },
                        gpui::StyleRefinement::default()
                            .border_2()
                            .border_color(c.accent),
                    );
                rows_col = rows_col.child(row_div);
            }
        }

        let mut add_bar = div()
            .id("macro-add-bar")
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(m.space_2)
            .mt(m.space_2);
        let first_h = self.first_focus.clone();
        for (ix, (kind, label)) in [
            ("tap", "+ tap"),
            ("down", "+ down"),
            ("up", "+ up"),
            ("text", "+ text"),
            ("delay", "+ delay"),
        ]
        .into_iter()
        .enumerate()
        {
            let ent = cx.entity().downgrade();
            let mut btn = Button::new(("macro-add", ix), label)
                .variant(ButtonVariant::Secondary)
                .disabled_when(dirty, "Apply or revert the draft first")
                .on_click(move |_, w, cx| {
                    ent.update(cx, |this, cx| this.add_action(kind, Some(w), cx))
                        .ok();
                });
            if ix == 0 {
                btn = btn.track_focus(&first_h);
            }
            add_bar = add_bar.child(btn);
        }

        let ent_apply = cx.entity().downgrade();
        let ent_revert = cx.entity().downgrade();
        let actions_bar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(m.space_2)
            .mt(m.space_2)
            .child(
                div().debug_selector(|| "macro-apply-draft".into()).child(
                    Button::new("macro-apply-draft", "Apply draft")
                        .variant(ButtonVariant::Secondary)
                        .disabled_when(over_cap, "Macro exceeds capacity")
                        .on_click(move |_, w, cx| {
                            ent_apply
                                .update(cx, |this, cx| {
                                    this.apply_draft(w, cx);
                                })
                                .ok();
                        }),
                ),
            )
            .child(
                div().debug_selector(|| "macro-revert-draft".into()).child(
                    Button::new("macro-revert-draft", "Revert draft")
                        .variant(ButtonVariant::Secondary)
                        .on_click(move |_, w, cx| {
                            ent_revert
                                .update(cx, |this, cx| this.revert_draft(Some(w), cx))
                                .ok();
                        }),
                ),
            );

        let jump_sh = self.shell.clone();
        let uses = render_slot_uses(
            view,
            SlotKind::Macro,
            index,
            Rc::new(move |jump, w, cx| {
                jump_sh
                    .update(cx, |s, cx| s.dispatch(Command::Jump(jump), w, cx))
                    .ok();
            }),
            cx,
        );

        div()
            .id("macro-editor")
            .debug_selector(|| "macro-editor".into())
            .flex()
            .flex_col()
            .flex_grow(1.)
            .flex_shrink_0()
            .child(header.mb(m.space_4))
            .child(uses)
            .child(usage_bar)
            .when(len != 0, |d| d.child(rows_col))
            .child(add_bar)
            .when(dirty, |d| d.child(actions_bar))
            .child(self.uses_board.clone())
    }
}
