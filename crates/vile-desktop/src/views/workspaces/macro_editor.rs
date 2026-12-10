//! Macro workspace editor: action rows, grip/button reordering, live draft blocking, byte usage
//! projection, rename, slot uses, and uses mini board (`MacroEditor.svelte`).

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, WeakEntity, Window, div, prelude::*, px,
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
use super::field::render_field;
use super::mini_board::UsesMiniBoard;
use super::slot_uses::render_slot_uses;
use crate::views::{AppState, Shell};

#[derive(Clone)]
struct MacroRowDrag {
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
    synced_key: Option<(usize, u64)>,
    inputs: HashMap<usize, (Entity<TextInput>, Subscription)>,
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
            synced_key: None,
            inputs: HashMap::new(),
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
        if self.dirty && next != self.index {
            self.notify_blocked(
                "Apply or revert the macro draft before switching macros.",
                window,
                cx,
            );
            return false;
        }
        self.index = next;
        self.synced_key = None;
        self.reload_from_model(next, cx);
        cx.notify();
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

    /// Syncs committed macro data when no draft is active.
    pub fn sync_from_model(&mut self, slot: usize, cx: &mut Context<Self>) {
        if self.dirty {
            let view = self.state.read(cx).model.view().cloned();
            let idx = self.index;
            self.uses_board
                .update(cx, |u, _| u.sync(SlotKind::Macro, idx, view));
            return;
        }
        let rev = self.state.read(cx).model.view().map(|v| v.revision);
        let key = rev.map(|r| (slot, r));
        if key != self.synced_key {
            self.index = slot;
            self.synced_key = key;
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
        self.draft = actions;
        self.rebuild_inputs(cx);
        self.update_dirty_and_notify(window, cx);
    }

    /// Appends a new action row to the draft.
    pub fn add_action(&mut self, kind: &str, window: Option<&mut Window>, cx: &mut Context<Self>) {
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
                delay: 100,
            },
            k => MacroActionDto {
                kind: k.into(),
                keys: vec!["KC_A".into()],
                text: String::new(),
                delay: 0,
            },
        };
        self.draft.push(action);
        self.rebuild_inputs(cx);
        self.update_dirty_and_notify(window, cx);
    }

    /// Removes action row `row` from the draft.
    pub fn remove_row(&mut self, row: usize, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if row < self.draft.len() {
            self.draft.remove(row);
            self.rebuild_inputs(cx);
            self.update_dirty_and_notify(window, cx);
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
        let moved = move_action(&self.draft, from, to);
        if moved != self.draft {
            self.draft = moved;
            self.rebuild_inputs(cx);
            self.update_dirty_and_notify(window, cx);
        }
    }

    /// Applies the draft via `OpDto::SetMacro`. Returns true if committed cleanly.
    pub fn apply_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (_, _, over) = self.usage_stats(cx);
        if over {
            self.notify_blocked("Macro exceeds available EEPROM byte capacity.", window, cx);
            return false;
        }
        let idx = self.index;
        let actions = self.draft.clone();
        // Clear draft flag immediately before running apply_op? Wait: apply doesn't fail on drafts,
        // `save` and `undo` do. Still commit cleanly and clear draft on success:
        let ok = self
            .shell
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
            .unwrap_or(false);
        if ok {
            self.dirty = false;
            self.synced_key = None;
            self.push_draft_cmd(false, Some(window), cx);
            self.reload_from_model(idx, cx);
            cx.notify();
        }
        ok
    }

    /// Discards the draft and restores committed actions.
    pub fn revert_draft(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.dirty = false;
        let idx = self.index;
        self.synced_key = None;
        self.reload_from_model(idx, cx);
        self.push_draft_cmd(false, window, cx);
        cx.notify();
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
        let view = self.state.read(cx).model.view().cloned();
        self.uses_board
            .update(cx, |u, _| u.sync(SlotKind::Macro, slot, view.clone()));
        let actions = view
            .and_then(|v| v.macros.iter().find(|m| m.index == slot).cloned())
            .map(|m| m.actions)
            .unwrap_or_default();
        self.draft = actions;
        self.dirty = false;
        self.rebuild_inputs(cx);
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
        let dirty = self.draft != self.committed_actions(cx);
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
            self.state.update(cx, |st, _| {
                let _ = st.model.dispatch(cmd);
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
            let initial = match action.kind.as_str() {
                "text" => action.text.clone(),
                "delay" => action.delay.to_string(),
                _ => action.keys.join(" "),
            };
            let placeholder = match action.kind.as_str() {
                "text" => "Text to type",
                "delay" => "Delay (ms)",
                _ => "Keycodes (e.g. KC_LCTL KC_C)",
            };
            let input = cx.new(|cx| TextInput::new(placeholder, cx).initial_text(&initial));
            let kind = action.kind.clone();
            let sub = cx.subscribe(&input, move |this, _, e: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(text) = e
                    && let Some(slot_action) = this.draft.get_mut(row)
                {
                    match kind.as_str() {
                        "text" => slot_action.text = text.clone(),
                        "delay" => {
                            slot_action.delay = text.trim().parse::<u32>().unwrap_or(0);
                        }
                        _ => {
                            slot_action.keys = text
                                .split(|c: char| c.is_whitespace() || c == ',')
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .collect();
                        }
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
        let dirty = self.dirty;
        let name = view
            .and_then(|v| v.names.macros.get(&index))
            .filter(|n| !n.is_empty())
            .cloned();
        let cap = view.and_then(|v| v.macro_capacity);
        let usage_label = match cap {
            Some(cap) => format!("{projected_total} / {cap} B ({draft_bytes} B in this macro)"),
            None => format!("{projected_total} B total ({draft_bytes} B in this macro)"),
        };

        let heading = match &name {
            Some(n) => format!("Macro {index} · {n}"),
            None => format!("Macro {index}"),
        };

        let rename_btn = {
            let sh = self.shell.clone();
            Button::new(
                "macro-rename",
                if name.is_some() {
                    "Rename macro"
                } else {
                    "Name macro"
                },
            )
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

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(m.space_3)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(m.space_2)
                    .child(
                        div()
                            .text_size(m.font_size_md)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(c.text)
                            .child(heading),
                    )
                    .when(dirty, |d| {
                        d.child(
                            div()
                                .id("macro-draft-badge")
                                .debug_selector(|| "macro-draft-badge".into())
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .bg(c.warning)
                                .text_size(m.font_size_xxs)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(c.accent_text)
                                .child("Draft"),
                        )
                    }),
            )
            .child(
                div()
                    .debug_selector(|| "macro-rename".into())
                    .child(rename_btn),
            );

        let usage_bar = div()
            .id("macro-usage")
            .debug_selector(|| "macro-usage".into())
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px(m.space_3)
            .py(m.space_2)
            .rounded(m.radius_control)
            .border_1()
            .border_color(if over_cap { c.danger } else { c.border })
            .bg(c.surface_sunken)
            .child(
                div()
                    .text_size(m.font_size_xs)
                    .text_color(if over_cap { c.danger } else { c.text_muted })
                    .child(usage_label),
            )
            .when(over_cap, |d| {
                d.child(
                    div()
                        .id("macro-over-cap")
                        .debug_selector(|| "macro-over-cap".into())
                        .text_size(m.font_size_xs)
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(c.danger)
                        .child("Exceeds capacity"),
                )
            });

        let mut rows_col = div().flex().flex_col().gap(m.space_2);
        let len = self.draft.len();
        if len == 0 {
            rows_col = rows_col.child(
                div()
                    .id("macro-empty-note")
                    .p(m.space_3)
                    .rounded(m.radius_control)
                    .border_1()
                    .border_color(c.border)
                    .text_size(m.font_size_sm)
                    .text_color(c.text_muted)
                    .child("No actions yet. Add a text, key, or delay action below."),
            );
        } else {
            let entity = cx.entity().downgrade();
            for (row, action) in self.draft.iter().enumerate() {
                let kind_label: String = match action.kind.as_str() {
                    "text" => "Text".into(),
                    "tap" => "Tap".into(),
                    "down" => "Down".into(),
                    "up" => "Up".into(),
                    "delay" => "Delay".into(),
                    k => k.to_string(),
                };
                let input = self.inputs.get(&row).map(|(e, _)| e.clone());
                let field_chips: Vec<AnyElement> =
                    if !dirty && !matches!(action.kind.as_str(), "text" | "delay") {
                        (0..action.keys.len())
                            .filter_map(|k| {
                                let path = format!("macro[{index}][{row}][{}]", k + 1);
                                let handle = self.field_focuses.get(&path)?.clone();
                                let props = field_props_for(
                                    format!("macro-field-{index}-{row}-{k}"),
                                    path,
                                    None,
                                    format!("Macro {index} action {} key {}", row + 1, k + 1),
                                    view,
                                    model,
                                    &self.shell,
                                    handle,
                                );
                                Some(render_field(props, window, cx))
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };

                let drag_payload = MacroRowDrag {
                    from: row,
                    label: format!("{} · {}", row + 1, kind_label),
                };
                let ent_drop = entity.clone();
                let up_ent = entity.clone();
                let dn_ent = entity.clone();
                let rm_ent = entity.clone();
                let row_div = div()
                    .id(("macro-action-row", row))
                    .debug_selector(move || format!("macro-row-{row}"))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(m.space_2)
                    .p(m.space_2)
                    .rounded(m.radius_control)
                    .border_1()
                    .border_color(c.border)
                    .bg(c.surface_sunken)
                    .child(
                        div()
                            .id(("macro-grip", row))
                            .cursor_grab()
                            .p(px(2.))
                            .child(
                                IconElement::new(Icon::Grip)
                                    .size(px(14.))
                                    .color(c.text_muted),
                            )
                            .draggable(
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
                            ),
                    )
                    .child(
                        div()
                            .w(px(48.))
                            .flex_none()
                            .text_size(m.font_size_xs)
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(c.text_muted)
                            .child(kind_label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .children(input)
                            .when(!field_chips.is_empty(), |d| {
                                d.child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .gap(px(4.))
                                        .children(field_chips),
                                )
                            }),
                    )
                    .child(
                        Button::new(("macro-up", row), "↑")
                            .variant(ButtonVariant::Ghost)
                            .disabled_when(row == 0, "Already first")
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
                            .variant(ButtonVariant::Ghost)
                            .disabled_when(row + 1 >= len, "Already last")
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
                        Button::new(("macro-remove", row), "×")
                            .variant(ButtonVariant::Ghost)
                            .tooltip("Remove action")
                            .on_click(move |_, w, cx| {
                                rm_ent
                                    .update(cx, |this, cx| this.remove_row(row, Some(w), cx))
                                    .ok();
                            }),
                    )
                    .drop_target::<MacroRowDrag>(
                        move |d| d.from != row,
                        move |drag, _mode: DragMode, w, cx| {
                            ent_drop
                                .update(cx, |this, cx| {
                                    this.move_row(drag.from as isize, row as isize, Some(w), cx);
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
            .gap(m.space_2);
        let first_h = self.first_focus.clone();
        for (ix, (kind, label)) in [
            ("text", "+ Text"),
            ("tap", "+ Tap"),
            ("down", "+ Down"),
            ("up", "+ Up"),
            ("delay", "+ Delay"),
        ]
        .into_iter()
        .enumerate()
        {
            let ent = cx.entity().downgrade();
            let mut btn = Button::new(("macro-add", ix), label)
                .variant(ButtonVariant::Secondary)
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
            .items_center()
            .gap(m.space_2)
            .child(
                div().debug_selector(|| "macro-apply-draft".into()).child(
                    Button::new("macro-apply-draft", "Apply draft")
                        .variant(ButtonVariant::Primary)
                        .disabled_when(
                            !dirty || over_cap,
                            if over_cap {
                                "Macro exceeds capacity"
                            } else {
                                "No unapplied changes"
                            },
                        )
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
                        .variant(ButtonVariant::Ghost)
                        .disabled_when(!dirty, "No unapplied changes")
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

        let _ = Tooltip::text("");
        div()
            .id("macro-editor")
            .debug_selector(|| "macro-editor".into())
            .flex()
            .flex_col()
            .gap(m.space_3)
            .child(header)
            .child(usage_bar)
            .child(rows_col)
            .child(add_bar)
            .child(actions_bar)
            .child(uses)
            .child(self.uses_board.clone())
    }
}
