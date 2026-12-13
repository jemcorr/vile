//! The type-a-keycode dialog (`Type a keycode` in `App.svelte`, field and completions from
//! `KeycodeInput.svelte`).
//!
//! The model owns the mode: `Mode::Insert` shows the dialog ([`KeycodeOverlay::sync`] mirrors it
//! into the window's `OverlayStack`). The text, hits and highlight are the core's
//! `KeycodeInput`; this view runs its searches and resolves against the session, which are
//! synchronous here, so Enter never waits for a search.

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Subscription, TextRun, WeakEntity, Window, div, prelude::*,
    px,
};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::modes::Mode;
use vile_app_core::picker::{COMPLETION_LIMIT, KeycodeInput, Submit};
use vile_ui::controls::Button;
use vile_ui::overlay::{OverlayId, OverlaySpec, OverlayStack};
use vile_ui::text_input::{TextInput, TextInputEvent};
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::{AppState, Shell, palette};

/// Maximum width of the field and its list. The dialog can shrink to fit the window.
const WIDTH: f32 = 560.0;
/// Height of the list (`min(40vh, 264px)`).
const LIST_HEIGHT: f32 = 264.0;

/// The dialog's content: title, completions, field, error and the Cancel button.
pub struct KeycodeDialog {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    input: Entity<TextInput>,
    scroll: ScrollHandle,
    /// The text, hits, highlight and error (the core's state machine).
    pub core: KeycodeInput,
    _sub: Subscription,
}

impl KeycodeDialog {
    /// A dialog over `state`; the field starts with the single inspected key's wire, else empty.
    pub fn new(
        state: Entity<AppState>,
        shell: WeakEntity<Shell>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial = {
            let m = &state.read(cx).model;
            let wires: Vec<String> = m
                .view()
                .map(|v| {
                    m.selected_paths()
                        .iter()
                        .filter_map(|p| v.keycodes.get(p))
                        .map(|k| k.wire.clone())
                        .collect()
                })
                .unwrap_or_default();
            match wires.as_slice() {
                [one] => one.clone(),
                _ => String::new(),
            }
        };
        let input = cx.new(|cx| {
            TextInput::new("", cx)
                .initial_text(&initial)
                .select_all_on_focus(true)
                .label("keycode")
        });
        let sub = cx.subscribe_in(&input, window, |this, _, e: &TextInputEvent, window, cx| {
            match e {
                TextInputEvent::Changed(text) => {
                    this.core.text = text.clone();
                    this.search(cx);
                }
                TextInputEvent::Submitted(_) => this.submit(window, cx),
                TextInputEvent::Cancelled => this.cancel(window, cx),
            }
            cx.notify();
        });
        let mut dialog = Self {
            state,
            shell,
            input,
            scroll: ScrollHandle::new(),
            core: KeycodeInput::new(&initial),
            _sub: sub,
        };
        dialog.search(cx);
        dialog
    }

    /// The field's focus handle.
    pub fn input_focus(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }

    /// Sets the field to `text` and searches, as if it was typed (screenshots).
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.core.text = text.to_string();
        self.sync_text(window, cx);
        cx.notify();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.core.begin_search();
        let hits = self
            .state
            .read(cx)
            .model
            .session()
            .search_keycodes(self.core.search_query(), COMPLETION_LIMIT);
        self.core.set_hits(hits);
        self.scroll.scroll_to_item(0);
    }

    /// The field shows the core's text again (after a completion).
    fn sync_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.core.text.clone();
        self.input.update(cx, |i, cx| i.set_text(&text, window, cx));
        window.focus(&self.input.focus_handle(cx), cx);
        self.search(cx);
    }

    fn dispatch(&self, cmd: Command, window: &mut Window, cx: &mut App) {
        self.shell
            .update(cx, |s, cx| s.dispatch(cmd, window, cx))
            .ok();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dispatch(palette::escape(), window, cx);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        let outcome = {
            let session = state.read(cx).model.session();
            self.core.submit(&mut |text| session.resolve_keycode(text))
        };
        match outcome {
            Submit::Wire(wire) => self.dispatch(Command::SubmitKeycode(wire), window, cx),
            Submit::Completed => self.sync_text(window, cx),
            Submit::Error(_) | Submit::Nothing => {}
        }
    }

    fn click_hit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(hit) = self.core.hits.get(index).cloned() {
            self.core.complete(&hit);
            self.sync_text(window, cx);
            cx.notify();
        }
    }

    fn key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        if m.control || m.alt || m.platform || m.function {
            return;
        }
        match e.keystroke.key.as_str() {
            "down" => self.core.arrow_down(),
            "up" => self.core.arrow_up(),
            "tab" if !m.shift && self.input.read(cx).focus_handle(cx).is_focused(window) => {
                if self.core.tab() {
                    self.sync_text(window, cx);
                }
            }
            _ => return,
        }
        self.scroll.scroll_to_item(self.core.active);
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for KeycodeDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let c = &theme.colors;
        let list_height = (window.viewport_size().height * 0.4).min(px(LIST_HEIGHT));
        let rows = self.core.rows();
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let mut mono = style.font();
        mono.family = SharedString::from("Menlo");
        let code_w = rows
            .iter()
            .map(|r| {
                let run = TextRun {
                    len: r.name.len(),
                    font: mono.clone(),
                    color: c.text,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                window
                    .text_system()
                    .shape_line(SharedString::from(r.name.clone()), font_size, &[run], None)
                    .width
                    + px(6.)
            })
            .fold(px(0.), |a, b| a.max(b))
            .min(px(WIDTH - 96.));
        let list = rows.into_iter().enumerate().map(|(i, row)| {
            div()
                .id(("keycode-hit", i))
                .debug_selector(move || format!("keycode-hit-{i}"))
                .flex()
                .gap(px(12.))
                .px(px(6.))
                .py(px(2.))
                .cursor_pointer()
                .when(row.active, |d| d.bg(c.selection))
                .tooltip(Tooltip::text(SharedString::from(row.title.clone())))
                .on_click(cx.listener(move |this, _, window, cx| this.click_hit(i, window, cx)))
                .child(
                    div()
                        .w(code_w)
                        .flex_none()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .font_family("Menlo")
                        .child(row.name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_color(c.text_muted)
                        .child(row.label.clone()),
                )
        });
        let error = self.core.error.clone();
        div()
            .id("keycode-dialog")
            .debug_selector(|| "keycode-dialog".into())
            .role(Role::Dialog)
            .aria_label("Type keycode")
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(24.))
            .text_color(c.text)
            .on_key_down(cx.listener(Self::key_down))
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight(550.))
                    .child("Type a keycode"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .w(px(WIDTH))
                    .max_w_full()
                    .child(
                        div()
                            .id("keycode-hits")
                            .debug_selector(|| "keycode-hits".into())
                            .h(list_height)
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(list),
                    )
                    .child(self.input.clone())
                    .when(!error.is_empty(), |d| {
                        d.child(
                            div()
                                .id("keycode-error")
                                .debug_selector(|| "keycode-error".into())
                                .role(Role::Alert)
                                .text_color(c.danger)
                                .child(SharedString::from(error)),
                        )
                    }),
            )
            .child(
                div()
                    .id("keycode-cancel-row")
                    .debug_selector(|| "keycode-cancel".into())
                    .flex()
                    .child(
                        Button::new("keycode-cancel", "Cancel")
                            .key_hint(div().text_color(c.text_muted).child("Esc"))
                            .w_full()
                            .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
                    ),
            )
    }
}

/// The dialog overlay, following `Mode::Insert`.
#[derive(Default)]
pub struct KeycodeOverlay {
    open: Option<(OverlayId, Entity<KeycodeDialog>)>,
}

impl KeycodeOverlay {
    /// The open dialog, if any.
    pub fn dialog(&self) -> Option<&Entity<KeycodeDialog>> {
        self.open.as_ref().map(|(_, d)| d)
    }

    /// Opens or closes the dialog to follow `ui.mode`. `fallback` gets focus when it closes and the
    /// previous focus is gone.
    pub fn sync(
        &mut self,
        overlays: &OverlayStack,
        state: &Entity<AppState>,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let insert = state.read(cx).model.ui.mode == Mode::Insert;
        let is_open = self
            .open
            .as_ref()
            .is_some_and(|(id, _)| overlays.contains(*id));
        if insert && !is_open {
            self.open = None;
            let shell = cx.entity().downgrade();
            let dialog = {
                let (state, shell) = (state.clone(), shell.clone());
                cx.new(|cx| KeycodeDialog::new(state, shell, window, cx))
            };
            let content = {
                let dialog = dialog.clone();
                move |_: &mut Window, _: &mut App| dialog.clone().into_any_element()
            };
            let spec = OverlaySpec::dialog(content)
                .width(px(WIDTH + 50.))
                .viewport_margin(px(12.))
                .max_height_fraction(0.8)
                .dialog_chrome(px(12.), 1. / 3.)
                .fallback_focus(fallback.clone())
                .on_close(close_hook(
                    shell,
                    |m| m.ui.mode == Mode::Insert,
                    palette::escape,
                ));
            let id = overlays.push(spec, window, cx);
            let focus = dialog.read(cx).input_focus(cx);
            window.focus(&focus, cx);
            self.open = Some((id, dialog));
        } else if !insert && let Some((id, _)) = self.open.take() {
            overlays.close(id, window, cx);
        }
    }
}

/// An overlay close hook that tells the model, unless the model already moved on. It runs after
/// the current update, so closing from inside the shell's own update does not re-enter it.
pub(super) fn close_hook(
    shell: WeakEntity<Shell>,
    still_open: fn(&AppModel) -> bool,
    cmd: fn() -> Command,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        let shell = shell.clone();
        let handle = window.window_handle();
        cx.defer(move |cx| {
            handle
                .update(cx, |_, window, cx| {
                    shell
                        .update(cx, |s, cx| {
                            if still_open(&s.state.read(cx).model) {
                                s.dispatch(cmd(), window, cx);
                            }
                        })
                        .ok();
                })
                .ok();
        });
    }
}
