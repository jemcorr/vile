//! Tap dance workspace editor: four action fields, tapping term input, slot uses, and uses mini
//! board (`TapDanceEditor.svelte`).

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, Styled, Subscription, WeakEntity, Window, div, px,
};
use vile_app_core::app::Command;
use vile_app_core::slots::SlotKind;
use vile_session::dto::OpDto;
use vile_ui::controls::{Button, ButtonVariant};
use vile_ui::text_input::{TextInput, TextInputEvent};
use vile_ui::theme::ActiveTheme;

use super::combo::field_props_for;
use super::field::render_field;
use super::mini_board::UsesMiniBoard;
use super::slot_uses::render_slot_uses;
use crate::views::{AppState, Shell};

const ACTION_LABELS: [&str; 4] = ["On tap", "On hold", "On double tap", "On tap & hold"];

/// Stateful editor for tap-dance slots (`TapDanceEditor.svelte`).
pub struct TapDanceEditorView {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    uses_board: Entity<UsesMiniBoard>,
    term_input: Entity<TextInput>,
    _term_sub: Subscription,
    field_focuses: [FocusHandle; 4],
    index: usize,
    synced: Option<(usize, u64, u16)>,
    pending_term: Option<String>,
}

impl TapDanceEditorView {
    /// Creates a tap-dance editor bound to `state` and `shell`.
    pub fn new(state: Entity<AppState>, shell: WeakEntity<Shell>, cx: &mut Context<Self>) -> Self {
        let view = state.read(cx).model.view().cloned();
        let uses_board = cx.new(|_| UsesMiniBoard::new(SlotKind::TapDance, 0, view));
        let term_input = cx.new(|cx| TextInput::new("Tapping term (ms)", cx));
        let _term_sub = cx.subscribe(&term_input, |_, _, e: &TextInputEvent, cx| {
            let _ = e;
            cx.notify();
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
            _term_sub,
            field_focuses,
            index: 0,
            synced: None,
            pending_term: None,
        };
        editor.sync_from_model(0, cx);
        editor
    }

    /// Entry focus handle inside the tap-dance editor (On tap field).
    pub fn entry_focus(&self) -> FocusHandle {
        self.field_focuses[0].clone()
    }

    /// Syncs tapping term and mini board from the active slot.
    pub fn sync_from_model(&mut self, slot: usize, cx: &mut Context<Self>) {
        self.index = slot;
        let view = self.state.read(cx).model.view().cloned();
        let rev = view.as_ref().map(|v| v.revision).unwrap_or(0);
        let term = view
            .as_ref()
            .and_then(|v| v.tap_dances.iter().find(|t| t.index == slot))
            .map(|t| t.tapping_term)
            .unwrap_or(200);
        let key = (slot, rev, term);
        if self.synced != Some(key) {
            self.synced = Some(key);
            self.pending_term = Some(term.to_string());
        }
        self.uses_board
            .update(cx, |u, _| u.sync(SlotKind::TapDance, slot, view));
    }

    /// Applies the entered tapping term via `OpDto::SetTapDance`.
    pub fn apply_tapping_term(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(term) = raw.trim().parse::<u16>() else {
            return;
        };
        let td = self
            .state
            .read(cx)
            .model
            .view()
            .and_then(|v| v.tap_dances.iter().find(|t| t.index == self.index).cloned());
        let Some(td) = td else {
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
}

impl Render for TapDanceEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(term) = self.pending_term.take() {
            self.term_input
                .update(cx, |ti, cx| ti.set_text(&term, window, cx));
        }
        let theme = cx.theme().clone();
        let (c, m) = (&theme.colors, &theme.metrics);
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
            grid = grid.child(render_field(props, window, cx));
        }

        let term_entity = cx.entity().downgrade();
        let term_input_for_btn = self.term_input.clone();
        let term_input_for_enter = self.term_input.clone();
        let term_row = div()
            .flex()
            .flex_row()
            .items_end()
            .gap(m.space_2)
            .on_key_down(cx.listener(move |this, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "enter" {
                    let val = term_input_for_enter.read(cx).text().to_string();
                    this.apply_tapping_term(&val, w, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(m.font_size_xs)
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(c.text_muted)
                            .child("Tapping term (ms)"),
                    )
                    .child(div().w(px(140.)).child(self.term_input.clone())),
            )
            .child(
                div()
                    .debug_selector(|| "tap-dance-apply-term".into())
                    .child(
                        Button::new("tap-dance-apply-term", "Apply term")
                            .variant(ButtonVariant::Secondary)
                            .on_click(move |_, w, cx| {
                                let val = term_input_for_btn.read(cx).text().to_string();
                                term_entity
                                    .update(cx, |this, cx| this.apply_tapping_term(&val, w, cx))
                                    .ok();
                            }),
                    ),
            );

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

        let _ = (self.term_input.focus_handle(cx), cx as &App);
        div()
            .id("tap-dance-editor")
            .debug_selector(|| "tap-dance-editor".into())
            .flex()
            .flex_col()
            .gap(m.space_4)
            .child(
                div()
                    .text_size(m.font_size_md)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(c.text)
                    .child(format!("Tap dance {index}")),
            )
            .child(grid)
            .child(term_row)
            .child(uses)
            .child(self.uses_board.clone())
    }
}
