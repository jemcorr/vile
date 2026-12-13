//! Tap dance workspace editor: four action fields, tapping term input, slot uses, and uses mini
//! board (`TapDanceEditor.svelte`).

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, Role, StatefulInteractiveElement, Styled, Subscription,
    WeakEntity, Window, div, px,
};
use vile_app_core::app::Command;
use vile_app_core::slots::SlotKind;
use vile_session::dto::OpDto;
use vile_ui::text_input::{TextInput, TextInputEvent};
use vile_ui::theme::ActiveTheme;

use super::combo::field_props_for;
use super::field::render_field;
use super::mini_board::UsesMiniBoard;
use super::slot_uses::render_slot_uses;
use crate::views::{AppState, Shell};

const ACTION_LABELS: [&str; 4] = ["Tap", "Hold", "Double tap", "Tap and hold"];

struct TermEdit {
    index: usize,
    generation: u64,
    text: String,
}

/// Stateful editor for tap-dance slots (`TapDanceEditor.svelte`).
pub struct TapDanceEditorView {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    uses_board: Entity<UsesMiniBoard>,
    term_input: Entity<TextInput>,
    term_subscriptions: Option<(Subscription, Subscription)>,
    field_focuses: [FocusHandle; 4],
    index: usize,
    synced: Option<(u64, usize, u16)>,
    pending_term: Option<u16>,
    term_edit: Option<TermEdit>,
}

impl TapDanceEditorView {
    /// Creates a tap-dance editor bound to `state` and `shell`.
    pub fn new(state: Entity<AppState>, shell: WeakEntity<Shell>, cx: &mut Context<Self>) -> Self {
        let view = state.read(cx).model.view().cloned();
        let uses_board = cx.new(|_| UsesMiniBoard::new(SlotKind::TapDance, 0, view));
        let term_input = cx.new(|cx| {
            TextInput::new("Tapping term (ms)", cx)
                .label("Tapping term (ms)")
                .form_style()
        });
        let field_focuses = [
            cx.focus_handle(),
            cx.focus_handle(),
            cx.focus_handle(),
            cx.focus_handle(),
        ];
        let mut editor = Self {
            state,
            shell,
            uses_board,
            term_input,
            term_subscriptions: None,
            field_focuses,
            index: 0,
            synced: None,
            pending_term: None,
            term_edit: None,
        };
        editor.sync_from_model(0, cx);
        editor
    }

    /// Entry focus handle inside the tap-dance editor (On tap field).
    pub fn entry_focus(&self) -> FocusHandle {
        self.field_focuses[0].clone()
    }

    pub(super) fn shows_uses_board(&self, cx: &App) -> bool {
        self.uses_board.read(cx).visible()
    }

    /// Syncs tapping term and mini board from the active slot.
    pub fn sync_from_model(&mut self, slot: usize, cx: &mut Context<Self>) {
        self.index = slot;
        let model = &self.state.read(cx).model;
        let generation = model.ui.generation;
        let view = model.view().cloned();
        let term = view
            .as_ref()
            .and_then(|v| v.tap_dances.iter().find(|t| t.index == slot))
            .map(|t| t.tapping_term)
            .unwrap_or(200);
        let key = (generation, slot, term);
        if self.synced != Some(key) {
            self.synced = Some(key);
            self.pending_term = Some(term);
            cx.notify();
        }
        self.uses_board
            .update(cx, |u, _| u.sync(SlotKind::TapDance, slot, view));
    }

    /// Applies the entered tapping term via `OpDto::SetTapDance`.
    pub fn apply_tapping_term(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_tapping_term_for(self.index, raw, window, cx);
    }

    fn apply_tapping_term_for(
        &mut self,
        index: usize,
        raw: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(term) = raw.trim().parse::<u16>() else {
            return;
        };
        let td = self
            .state
            .read(cx)
            .model
            .view()
            .and_then(|v| v.tap_dances.iter().find(|t| t.index == index).cloned());
        let Some(td) = td.filter(|td| td.tapping_term != term) else {
            return;
        };
        self.shell
            .update(cx, |s, cx| {
                s.apply_op(
                    OpDto::SetTapDance {
                        index: td.index,
                        on_tap: td.on_tap,
                        on_hold: td.on_hold,
                        on_double_tap: td.on_double_tap,
                        on_tap_hold: td.on_tap_hold,
                        tapping_term: term,
                    },
                    &format!("Set tap dance {} tapping term to {term} ms", td.index),
                    window,
                    cx,
                );
            })
            .ok();
    }

    fn finish_term_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.term_edit.take() else {
            return;
        };
        // GPUI reports focus loss during drawing. Defer the operation until the editor and
        // workspace are available for updates.
        cx.defer_in(window, move |this, window, cx| {
            if this.state.read(cx).model.ui.generation != edit.generation {
                return;
            }
            this.apply_tapping_term_for(edit.index, &edit.text, window, cx);
            if this.index == edit.index && this.term_edit.is_none() {
                let term = this.state.read(cx).model.view().and_then(|view| {
                    view.tap_dances
                        .iter()
                        .find(|t| t.index == edit.index)
                        .map(|t| t.tapping_term)
                });
                this.pending_term = term;
                cx.notify();
            }
        });
    }
}

impl Render for TapDanceEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.term_subscriptions.is_none() {
            let focus = self.term_input.focus_handle(cx);
            let blur = cx.on_blur(&focus, window, Self::finish_term_edit);
            let input =
                cx.subscribe_in(
                    &self.term_input,
                    window,
                    |this, _, event, window, cx| match event {
                        TextInputEvent::Changed(text) => {
                            this.term_edit = this.synced.map(|(generation, index, _)| TermEdit {
                                index,
                                generation,
                                text: text.clone(),
                            });
                        }
                        TextInputEvent::Submitted(_) => this.finish_term_edit(window, cx),
                        TextInputEvent::Cancelled => {}
                    },
                );
            self.term_subscriptions = Some((blur, input));
        }
        let generation = self.state.read(cx).model.ui.generation;
        if self
            .term_edit
            .as_ref()
            .is_some_and(|edit| edit.generation != generation)
        {
            self.term_edit = None;
        }
        if self
            .term_edit
            .as_ref()
            .is_some_and(|edit| edit.index != self.index)
        {
            self.finish_term_edit(window, cx);
        }
        if let Some(term) = self.pending_term.take()
            && self.term_edit.is_none()
        {
            self.term_input
                .update(cx, |ti, cx| ti.set_text(&term.to_string(), window, cx));
        }
        let theme = cx.theme().clone();
        let (c, m) = (&theme.colors, &theme.metrics);
        // The web title and usage margins collapse unless a preview makes the article flex.
        let title_margin = if self.shows_uses_board(cx) {
            m.space_4
        } else {
            m.space_4 - m.space_2
        };
        let index = self.index;
        let model = &self.state.read(cx).model;
        let view = model.view();

        let mut grid = div().flex().flex_row().flex_wrap().gap(m.space_3);
        for (slot, label) in ACTION_LABELS.iter().enumerate() {
            let path = format!("tap_dance[{index}][{slot}]");
            let props = field_props_for(
                format!("tap-dance-{index}-{slot}"),
                path,
                Some((*label).into()),
                format!("Tap dance {index} {label}"),
                view,
                model,
                &self.shell,
                self.field_focuses[slot].clone(),
            );
            grid = grid.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .w(px(60.))
                    .flex_none()
                    .child(render_field(props, window, cx)),
            );
        }

        let term_row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(m.space_2)
            .mt(m.space_4)
            .text_size(m.font_size_md)
            .line_height(px(16.8))
            .text_color(c.text_muted)
            .child("Tapping term")
            .child(
                div()
                    .debug_selector(|| "tap-dance-term-input".into())
                    .w(px(78.))
                    .flex_none()
                    .child(self.term_input.clone()),
            )
            .child("ms");

        let jump_sh = self.shell.clone();
        let uses = render_slot_uses(
            view,
            SlotKind::TapDance,
            index,
            Rc::new(move |jump, w, cx| {
                jump_sh
                    .update(cx, |s, cx| s.dispatch(Command::Jump(jump), w, cx))
                    .ok();
            }),
            cx,
        );

        div()
            .id("tap-dance-editor")
            .debug_selector(|| "tap-dance-editor".into())
            .flex()
            .flex_col()
            .flex_grow(1.)
            .flex_shrink_0()
            .child(
                div()
                    .id("tap-dance-heading")
                    .debug_selector(|| "tap-dance-heading".into())
                    .role(Role::Heading)
                    .mb(title_margin)
                    .text_size(px(16.))
                    .line_height(px(22.4))
                    .font_weight(FontWeight(550.))
                    .text_color(c.text)
                    .child(format!("Tap dance {index}")),
            )
            .child(div().child(uses).child(grid))
            .child(term_row)
            .child(self.uses_board.clone())
    }
}
