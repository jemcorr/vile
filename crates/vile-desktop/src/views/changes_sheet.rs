//! The changes sheet (`ChangesSheet.svelte`) and the unsaved-changes dialog (`App.svelte`).
//!
//! Both follow model state: `sheets.review` shows the sheet, `sheets.unsaved` the dialog
//! ([`ChangesOverlay::sync`] mirrors them into the window's `OverlayStack`). The groups come from
//! the core's `change_groups`; saving, comparing and jumping are core commands, so the view never
//! writes a file itself.

use std::collections::BTreeSet;

use gpui::{
    App, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, Role, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div,
    prelude::*, px,
};
use vile_app_core::app::{AppModel, Command, Guarded};
use vile_app_core::changes::{ChangeGroup, ChangeJump, ChangeRow, change_count, change_groups};
use vile_app_core::registry::{CommandId, format_shortcut};
use vile_ui::controls::{Button, ButtonVariant};
use vile_ui::focus::focus_ring;
use vile_ui::overlay::{OverlayId, OverlaySpec, OverlayStack};
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::keycode_dialog::close_hook;
use super::{AppState, Shell};
use crate::startup::PLATFORM;

/// Chips shown per group before "Show N more".
pub const CHIP_LIMIT: usize = 18;
/// Rows shown per group before "Show N more".
pub const ROW_LIMIT: usize = 8;
/// The sheet's width (`min(560px, 100vw - 2 * space-4)`; the overlay clamps to the window).
const WIDTH: f32 = 560.0;

/// One compare choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareOption {
    /// `disk`, `git` or `device`.
    pub base: &'static str,
    /// The button text.
    pub label: &'static str,
    /// The hover text.
    pub title: String,
    /// The current base.
    pub pressed: bool,
}

/// Everything the sheet shows, from the model alone.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetState {
    /// "3 changes", "1 change" or "No changes".
    pub heading: String,
    /// The compare choices, in order.
    pub compare: Vec<CompareOption>,
    /// The error line, or "".
    pub error: String,
    /// The empty-list text, or "" when there are groups.
    pub empty: String,
    /// The change groups.
    pub groups: Vec<ChangeGroup>,
    /// The footer's consequence line and its hover text.
    pub consequence: String,
    /// The consequence's hover text.
    pub consequence_title: String,
    /// "Save to another file…" shows (a save failed outside Save As).
    pub save_elsewhere: bool,
    /// "Write to keyboard…" is disabled.
    pub write_disabled: bool,
    /// The primary button's text.
    pub primary: String,
    /// Why the primary button is disabled, or "".
    pub disabled_reason: String,
    /// The primary button's hover text while enabled.
    pub primary_title: String,
    /// Focus the primary button on open (else the sheet itself).
    pub focus_save: bool,
}

/// The sheet's state, when the sheet is open over a document.
pub fn sheet_state(model: &AppModel) -> Option<SheetState> {
    let review = model.sheets.review.as_ref()?;
    let view = model.view()?;
    let groups = change_groups(view);
    let total = change_count(&groups);
    let keyboard_name = view
        .keyboard
        .as_ref()
        .and_then(|k| k.product.clone())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "the keyboard".into());
    let file = view
        .path
        .as_deref()
        .and_then(|p| p.rsplit(['/', '\\']).next())
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if view.keyboard.is_some() {
                keyboard_name.clone()
            } else {
                "this layout".into()
            }
        });
    let git = view.diff_base == "git";
    let device = view.diff_base == "device";
    let stale = review.revision != Some(view.revision);
    let save_as = review.save_as || view.path.is_none();
    let (busy, drafts) = (model.busy(), model.has_drafts());
    let primary = if review.revision.is_none() {
        "Refresh review"
    } else if stale {
        "Review current changes"
    } else if save_as {
        "Save as…"
    } else {
        "Save"
    };
    let disabled_reason = if busy {
        "An operation is in progress"
    } else if drafts && !stale {
        "Apply or revert the macro draft first"
    } else if !stale && !save_as && !view.dirty {
        "No unsaved changes"
    } else {
        ""
    };
    let consequence = if drafts {
        "Apply or revert the macro draft to save.".to_string()
    } else if save_as {
        "Writes a new file. Saving does not change the keyboard.".to_string()
    } else if !view.dirty {
        format!("{file} is up to date.")
    } else {
        format!("Writes {file}. Saving does not change the keyboard.")
    };
    let mut compare = vec![CompareOption {
        base: "disk",
        label: "Last save",
        title: format!("Compare with {file} as last saved"),
        pressed: !git && !device,
    }];
    if view.path.is_some() {
        compare.push(CompareOption {
            base: "git",
            label: "Last commit",
            title: format!(
                "Compare with {file} in the last Git commit. Names are always compared with the last save."
            ),
            pressed: git,
        });
    }
    if view.keyboard.is_some() {
        compare.push(CompareOption {
            base: "device",
            label: "Keyboard",
            title: format!(
                "Compare with {keyboard_name} as last read. Names are always compared with the last save."
            ),
            pressed: device,
        });
    }
    let empty = if !groups.is_empty() {
        String::new()
    } else if device {
        format!("Everything matches {keyboard_name} as last read.")
    } else if git {
        "Everything matches the last commit.".into()
    } else {
        "Everything matches the last save.".into()
    };
    let shortcut = format_shortcut(CommandId::Save, PLATFORM);
    Some(SheetState {
        heading: match total {
            0 => "No changes".into(),
            1 => "1 change".into(),
            n => format!("{n} changes"),
        },
        compare,
        error: review.error.clone(),
        empty,
        groups,
        consequence,
        consequence_title: format!(
            "Saving never writes to the keyboard; Write to keyboard… does, after its own review. Names are saved next to the layout in {file}.vile.json."
        ),
        save_elsewhere: !review.error.is_empty() && !review.save_as,
        write_disabled: busy || drafts,
        primary_title: format!("{primary} · {shortcut}"),
        primary: primary.into(),
        disabled_reason: disabled_reason.into(),
        focus_save: review.focus_save,
    })
}

/// The hover text of a group heading that jumps.
pub fn group_link_title(group: &ChangeGroup) -> String {
    match &group.jump {
        Some(ChangeJump::Slot { .. }) => format!("Open {}", group.title),
        _ => format!(
            "Show {}",
            group
                .title
                .split(" · ")
                .next()
                .unwrap_or_default()
                .to_lowercase()
        ),
    }
}

/// The chips, rows and hidden count of a group, collapsed unless `expanded`.
pub fn shown(group: &ChangeGroup, expanded: bool) -> (&[ChangeRow], &[ChangeRow], usize) {
    if expanded {
        return (&group.chips, &group.rows, 0);
    }
    let chips = &group.chips[..group.chips.len().min(CHIP_LIMIT)];
    let rows = &group.rows[..group.rows.len().min(ROW_LIMIT)];
    let hidden =
        group.chips.len().saturating_sub(CHIP_LIMIT) + group.rows.len().saturating_sub(ROW_LIMIT);
    (chips, rows, hidden)
}

/// The sheet's content.
pub struct ChangesSheet {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    /// Groups the user expanded ("Show N more").
    pub expanded: BTreeSet<String>,
    /// The primary (save) button's focus.
    pub save_focus: FocusHandle,
    /// The sheet's own focus (taken when opened from the count).
    pub sheet_focus: FocusHandle,
}

impl ChangesSheet {
    fn new(state: Entity<AppState>, shell: WeakEntity<Shell>, cx: &mut Context<Self>) -> Self {
        Self {
            state,
            shell,
            expanded: BTreeSet::new(),
            save_focus: cx.focus_handle(),
            sheet_focus: cx.focus_handle(),
        }
    }

    fn run(&self, cmd: Command) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let shell = self.shell.clone();
        move |_, window, cx| {
            let cmd = cmd.clone();
            shell.update(cx, |s, cx| s.dispatch(cmd, window, cx)).ok();
        }
    }

    fn row(&self, row: &ChangeRow, chip: bool, cx: &App) -> gpui::AnyElement {
        let c = &cx.theme().colors;
        let id = SharedString::from(format!("change-{}", row.id));
        let selector = id.to_string();
        let mut el = div()
            .id(id)
            .debug_selector(move || selector.clone())
            .flex()
            .gap(px(8.))
            .px(px(8.))
            .rounded(px(6.))
            .tooltip(Tooltip::text(SharedString::from(row.title.clone())))
            .child(div().flex_none().child(row.text.clone()));
        if chip {
            el = el
                .min_h(px(24.))
                .items_center()
                .border_1()
                .border_color(c.border)
                .bg(c.surface);
        } else {
            el = el.min_h(px(28.)).py(px(4.)).items_baseline();
            if !row.detail.is_empty() {
                el = el.child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_color(c.text_muted)
                        .child(row.detail.clone()),
                );
            }
        }
        if let Some(jump) = row.jump.clone() {
            let shell = self.shell.clone();
            let focus_el = el
                .role(Role::Button)
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .hover(|s| s.bg(c.control_hover))
                .on_click(self.run(Command::Jump(jump.clone())))
                .on_key_down(move |e, window, cx| {
                    let m = e.keystroke.modifiers;
                    if !m.modified() && matches!(e.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        let jump = jump.clone();
                        shell
                            .update(cx, |s, cx| s.dispatch(Command::Jump(jump), window, cx))
                            .ok();
                    }
                });
            el = if chip {
                focus_el.focus_visible(|s| s.border_color(c.focus_ring))
            } else {
                focus_ring(focus_el, c.focus_ring)
            };
        }
        el.into_any_element()
    }

    fn group(&self, group: &ChangeGroup, cx: &mut Context<Self>) -> gpui::AnyElement {
        let c = cx.theme().colors.clone();
        let (chips, rows, hidden) = shown(group, self.expanded.contains(&group.id));
        let gid = group.id.clone();
        let title = match &group.jump {
            Some(jump) => {
                let jump_key = jump.clone();
                let shell = self.shell.clone();
                focus_ring(
                    div()
                        .id(SharedString::from(format!("group-{gid}")))
                        .debug_selector({
                            let gid = gid.clone();
                            move || format!("group-{gid}")
                        })
                        .role(Role::Button)
                        .focusable()
                        .tab_stop(true)
                        .rounded(px(4.))
                        .px(px(2.))
                        .cursor_pointer()
                        .hover(|s| s.text_color(c.focus_ring))
                        .tooltip(Tooltip::text(SharedString::from(group_link_title(group))))
                        .on_click(self.run(Command::Jump(jump.clone())))
                        .on_key_down(move |e, window, cx| {
                            let m = e.keystroke.modifiers;
                            if !m.modified()
                                && matches!(e.keystroke.key.as_str(), "enter" | "space")
                            {
                                cx.stop_propagation();
                                let jump = jump_key.clone();
                                shell
                                    .update(cx, |s, cx| s.dispatch(Command::Jump(jump), window, cx))
                                    .ok();
                            }
                        }),
                    c.focus_ring,
                )
                .child(group.title.clone())
                .into_any_element()
            }
            None => div().child(group.title.clone()).into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .py(px(12.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .mb(px(8.))
                    .font_weight(FontWeight(550.))
                    .child(title)
                    .child(
                        div()
                            .text_color(c.text_muted)
                            .text_size(px(11.))
                            .font_weight(FontWeight::NORMAL)
                            .child(group.count.clone()),
                    ),
            )
            .when(!chips.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .children(chips.iter().map(|r| self.row(r, true, cx))),
                )
            })
            .when(!rows.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .children(rows.iter().map(|r| self.row(r, false, cx))),
                )
            })
            .when(hidden > 0, |d| {
                d.child(
                    div().mt(px(8.)).child(
                        Button::new(
                            SharedString::from(format!("more-{gid}")),
                            format!("Show {hidden} more"),
                        )
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.expanded.insert(gid.clone());
                            cx.notify();
                        })),
                    ),
                )
            })
            .into_any_element()
    }
}

impl Render for ChangesSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(s) = sheet_state(&self.state.read(cx).model) else {
            return div().into_any_element();
        };
        let c = cx.theme().colors.clone();
        let compare = s.compare.iter().map(|o| {
            Button::new(SharedString::from(format!("compare-{}", o.base)), o.label)
                .compact()
                .pressed(o.pressed)
                .variant(if o.pressed {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                })
                .tooltip(o.title.clone())
                .on_click(self.run(Command::CompareWith(o.base.to_string())))
        });
        let groups: Vec<_> = s.groups.iter().map(|g| self.group(g, cx)).collect();
        let shortcut = format_shortcut(CommandId::Save, PLATFORM);
        let primary = Button::new("review-save", s.primary.clone())
            .variant(ButtonVariant::Primary)
            .track_focus(&self.save_focus)
            .key_hint(div().opacity(0.65).child(shortcut))
            .disabled_when(!s.disabled_reason.is_empty(), s.disabled_reason.clone())
            .tooltip(s.primary_title.clone())
            .on_click(self.run(Command::ConfirmSave));
        let shell = self.shell.clone();
        let write = Button::new("review-write", "Write to keyboard…")
            .variant(ButtonVariant::Ghost)
            .disabled_when(s.write_disabled, "An operation is in progress")
            .on_click(move |_, window, cx| {
                shell
                    .update(cx, |sh, cx| {
                        sh.dispatch(Command::CloseReview, window, cx);
                        sh.dispatch(Command::Run(CommandId::WriteKeyboard), window, cx);
                    })
                    .ok();
            });
        div()
            .id("changes-sheet")
            .debug_selector(|| "changes-sheet".into())
            .track_focus(&self.sheet_focus)
            .role(Role::Dialog)
            .aria_label("Review changes before save")
            .flex()
            .flex_col()
            .max_h_full()
            .text_size(px(12.))
            .text_color(c.text)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .pt(px(16.))
                    .pb(px(12.))
                    .border_b_1()
                    .border_color(c.border)
                    .child(
                        div()
                            .id("changes-heading")
                            .debug_selector(|| "changes-heading".into())
                            .text_size(px(15.))
                            .font_weight(FontWeight(550.))
                            .child(s.heading.clone()),
                    )
                    .child(
                        div()
                            .id("compare")
                            .role(Role::Group)
                            .aria_label("Compared with")
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .p(px(4.))
                            .bg(c.surface_sunken)
                            .border_1()
                            .border_color(c.border)
                            .rounded(px(9.))
                            .child(
                                div()
                                    .px(px(8.))
                                    .text_size(px(11.))
                                    .text_color(c.text_muted)
                                    .child("Compared with"),
                            )
                            .children(compare),
                    ),
            )
            .when(!s.error.is_empty(), |d| {
                d.child(
                    div()
                        .id("changes-error")
                        .debug_selector(|| "changes-error".into())
                        .role(Role::Alert)
                        .mx(px(16.))
                        .mt(px(12.))
                        .text_color(c.danger)
                        .child(s.error.clone()),
                )
            })
            .child(
                div()
                    .id("changes-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(16.))
                    .when(!s.empty.is_empty(), |d| {
                        d.child(
                            div()
                                .py(px(16.))
                                .text_size(px(13.))
                                .text_color(c.text_muted)
                                .child(s.empty.clone()),
                        )
                    })
                    .children(groups),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(12.))
                    .border_t_1()
                    .border_color(c.border)
                    .child(
                        div()
                            .id("changes-consequence")
                            .text_color(c.text_muted)
                            .tooltip(Tooltip::text(SharedString::from(
                                s.consequence_title.clone(),
                            )))
                            .child(s.consequence.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_end()
                            .gap(px(8.))
                            .ml_auto()
                            .when(s.save_elsewhere, |d| {
                                d.child(tagged(
                                    "review-save-as",
                                    Button::new("review-save-as", "Save to another file…")
                                        .variant(ButtonVariant::Ghost)
                                        .on_click(self.run(Command::ReviewSaveAs)),
                                ))
                            })
                            .child(tagged(
                                "review-cancel",
                                Button::new("review-cancel", "Cancel")
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(self.run(Command::CloseReview)),
                            ))
                            .child(tagged("review-write", write))
                            .child(tagged("review-save", primary)),
                    ),
            )
            .into_any_element()
    }
}

/// The unsaved dialog's texts: heading, body, and the discard button for `action`.
pub fn unsaved_texts(action: Guarded, drafts: bool) -> (&'static str, &'static str, &'static str) {
    (
        "Keep the pending changes?",
        if drafts {
            "A macro draft also needs to be applied or reverted before saving."
        } else {
            "The current layout has unsaved changes."
        },
        match action {
            Guarded::Open | Guarded::OpenKeyboard => "Discard and open",
            Guarded::Restart => "Discard and restart",
            Guarded::Close => "Discard and close",
        },
    )
}

/// The unsaved-changes dialog's content.
pub struct UnsavedDialog {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    /// The first enabled button's focus.
    pub focus: FocusHandle,
}

impl Render for UnsavedDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.state.read(cx).model;
        let Some(action) = m.sheets.unsaved else {
            return div().into_any_element();
        };
        let drafts = m.has_drafts();
        let (heading, body, discard) = unsaved_texts(action, drafts);
        let c = cx.theme().colors.clone();
        let run = |cmd: Command| {
            let shell = self.shell.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                let cmd = cmd.clone();
                shell.update(cx, |s, cx| s.dispatch(cmd, window, cx)).ok();
            }
        };
        let mut save = Button::new("unsaved-save", "Review and save")
            .disabled_when(drafts, "Apply or revert the macro draft first")
            .on_click(run(Command::UnsavedSave));
        let mut discard =
            Button::new("unsaved-discard", discard).on_click(run(Command::UnsavedDiscard));
        if drafts {
            discard = discard.track_focus(&self.focus);
        } else {
            save = save.track_focus(&self.focus);
        }
        div()
            .id("unsaved-dialog")
            .debug_selector(|| "unsaved-dialog".into())
            .role(Role::Dialog)
            .aria_label("Unsaved changes")
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(24.))
            .text_color(c.text)
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight(550.))
                    .child(heading),
            )
            .child(div().child(body))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(tagged("unsaved-save", save))
                    .child(tagged("unsaved-discard", discard))
                    .child(tagged(
                        "unsaved-cancel",
                        Button::new("unsaved-cancel", "Cancel")
                            .on_click(run(Command::UnsavedCancel)),
                    )),
            )
            .into_any_element()
    }
}

/// Wraps `el` so tests and screenshots find it by `selector`.
fn tagged(selector: &'static str, el: impl IntoElement) -> gpui::Div {
    div().debug_selector(move || selector.into()).child(el)
}

/// The changes sheet and unsaved dialog overlays, following `sheets.review` and `sheets.unsaved`.
#[derive(Default)]
pub struct ChangesOverlay {
    sheet: Option<(OverlayId, Entity<ChangesSheet>)>,
    unsaved: Option<(OverlayId, Entity<UnsavedDialog>)>,
}

impl ChangesOverlay {
    /// The open changes sheet, if any.
    pub fn sheet(&self) -> Option<&Entity<ChangesSheet>> {
        self.sheet.as_ref().map(|(_, s)| s)
    }

    /// The open unsaved dialog, if any.
    pub fn unsaved(&self) -> Option<&Entity<UnsavedDialog>> {
        self.unsaved.as_ref().map(|(_, s)| s)
    }

    /// Focuses the sheet's save button (`FocusTarget::ReviewPrimary`), or the sheet itself when
    /// primary Save is disabled.
    pub fn focus_save(&self, window: &mut Window, cx: &mut App) {
        if let Some((_, sheet)) = &self.sheet {
            let disabled = {
                let state = &sheet.read(cx).state;
                sheet_state(&state.read(cx).model).is_none_or(|s| !s.disabled_reason.is_empty())
            };
            let focus = if disabled {
                sheet.read(cx).sheet_focus.clone()
            } else {
                sheet.read(cx).save_focus.clone()
            };
            window.focus(&focus, cx);
        }
    }

    /// Opens or closes both overlays to follow the model. `fallback` gets focus when one closes
    /// and the previous focus is gone.
    pub fn sync(
        &mut self,
        overlays: &OverlayStack,
        state: &Entity<AppState>,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let (review, focus_save, unsaved) = {
            let m = &state.read(cx).model;
            (
                m.sheets.review.is_some() && m.view().is_some(),
                m.sheets.review.as_ref().is_some_and(|r| r.focus_save),
                m.sheets.unsaved.is_some(),
            )
        };
        let shell = cx.entity().downgrade();
        let sheet_open = self
            .sheet
            .as_ref()
            .is_some_and(|(id, _)| overlays.contains(*id));
        if review && !sheet_open {
            let sheet = {
                let (state, shell) = (state.clone(), shell.clone());
                cx.new(|cx| ChangesSheet::new(state, shell, cx))
            };
            let content = {
                let sheet = sheet.clone();
                move |_: &mut Window, _: &mut App| sheet.clone().into_any_element()
            };
            let spec = OverlaySpec::sheet_top_right(content)
                .width(px(WIDTH))
                .close_on_scrim(true)
                .fallback_focus(fallback.clone())
                .on_close(close_hook(
                    shell.clone(),
                    |m| m.sheets.review.is_some(),
                    || Command::CloseReview,
                ));
            let id = overlays.push(spec, window, cx);
            let primary_disabled =
                sheet_state(&state.read(cx).model).is_none_or(|s| !s.disabled_reason.is_empty());
            let focus = if focus_save && !primary_disabled {
                sheet.read(cx).save_focus.clone()
            } else {
                sheet.read(cx).sheet_focus.clone()
            };
            window.focus(&focus, cx);
            self.sheet = Some((id, sheet));
        } else if !review && let Some((id, _)) = self.sheet.take() {
            overlays.close(id, window, cx);
        }
        let unsaved_open = self
            .unsaved
            .as_ref()
            .is_some_and(|(id, _)| overlays.contains(*id));
        if unsaved && !unsaved_open {
            let dialog = {
                let (state, shell) = (state.clone(), shell.clone());
                cx.new(|cx| UnsavedDialog {
                    state,
                    shell,
                    focus: cx.focus_handle(),
                })
            };
            let content = {
                let dialog = dialog.clone();
                move |_: &mut Window, _: &mut App| dialog.clone().into_any_element()
            };
            let spec = OverlaySpec::dialog(content)
                .fallback_focus(fallback.clone())
                .on_close(close_hook(
                    shell,
                    |m| m.sheets.unsaved.is_some(),
                    || Command::UnsavedCancel,
                ));
            let id = overlays.push(spec, window, cx);
            let focus = dialog.read(cx).focus.clone();
            window.focus(&focus, cx);
            self.unsaved = Some((id, dialog));
        } else if !unsaved && let Some((id, _)) = self.unsaved.take() {
            overlays.close(id, window, cx);
        }
    }
}
