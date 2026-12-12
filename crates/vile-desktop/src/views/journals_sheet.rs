//! Recovery journals cleanup sheet (`JournalsSheet.svelte`).
//!
//! Lists write journals newest first, lets the user select individual entries or finished journals
//! older than 30 days, warns when any selected journal is interrupted, and moves the selected
//! folders to the system Trash via `vile_app_core::journals`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, Role, StatefulInteractiveElement, Styled, Toggled, WeakEntity, Window,
    div, prelude::*, px,
};
use jiff::{Timestamp, tz::TimeZone};
use vile_app_core::app::Command;
use vile_app_core::journals::{JournalDto, list_journals, trash_journals};
use vile_ui::controls::{Button, ButtonVariant};
use vile_ui::jobs::spawn_job;
use vile_ui::overlay::{OverlayId, OverlaySpec, OverlayStack};
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::keycode_dialog::close_hook;
use super::{AppState, Shell};

const WIDTH: f32 = 560.0;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// Age threshold for "Select older than 30 days".
pub const OLD_DAYS: u64 = 30;

/// Tooltip on the "Interrupted" tag.
pub const INTERRUPTED_TITLE: &str =
    "This write did not finish. Its journal holds what the keyboard held before it.";

/// Footer warning shown when at least one selected journal is interrupted.
pub const INTERRUPTED_WARNING: &str =
    "Includes an interrupted write. You may need it to restore the keyboard.";

/// Storage backend for listing and trashing recovery journals.
/// Tests inject an in-memory backend so they never touch the system Trash or real app data dir.
pub trait JournalBackend: Send + Sync + 'static {
    /// Lists journal entries, newest first.
    fn list(&self) -> Result<Vec<JournalDto>, String>;
    /// Moves the named journal folders to the Trash and returns how many moved.
    fn trash(&self, names: &[String]) -> Result<usize, String>;
}

/// Real filesystem backend backed by `vile_app_core::journals`.
pub struct FsJournalBackend {
    /// Journals root directory (`<data_dir>/journals`).
    pub root: PathBuf,
}

impl JournalBackend for FsJournalBackend {
    fn list(&self) -> Result<Vec<JournalDto>, String> {
        list_journals(&self.root)
    }

    fn trash(&self, names: &[String]) -> Result<usize, String> {
        trash_journals(&self.root, names)
    }
}

/// Default journals directory under the dev app data directory.
pub fn default_journals_dir() -> PathBuf {
    crate::startup::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("journals")
}

/// Sizes in KB or MB with one decimal place (`size` in `JournalsSheet.svelte`).
pub fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

/// Singular/plural count (`count` in `JournalsSheet.svelte`).
pub fn format_count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Formats Unix milliseconds in the system time zone, including the numeric offset.
pub fn format_when(created_ms: u64) -> String {
    format_when_in_zone(created_ms, TimeZone::system())
}

fn format_when_in_zone(created_ms: u64, zone: TimeZone) -> String {
    let timestamp = i64::try_from(created_ms)
        .ok()
        .and_then(|ms| Timestamp::from_millisecond(ms).ok());
    match timestamp {
        Some(timestamp) => timestamp
            .to_zoned(zone)
            .strftime("%Y-%m-%d %H:%M:%S %:z")
            .to_string(),
        None => "Unknown date".to_string(),
    }
}

/// Finished journals strictly older than [`OLD_DAYS`] days (`selectOld` in `JournalsSheet.svelte`).
pub fn select_old(journals: &[JournalDto], now_ms: u64) -> Vec<String> {
    let cutoff = now_ms.saturating_sub(OLD_DAYS * DAY_MS);
    journals
        .iter()
        .filter(|j| j.finished && j.created_ms < cutoff)
        .map(|j| j.name.clone())
        .collect()
}

/// Toast text after moving `moved` journals to the Trash.
pub fn trash_report(moved: usize) -> String {
    format!(
        "Moved {moved} {} to the Trash",
        if moved == 1 { "journal" } else { "journals" }
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Loading,
    Ready,
    Failed(String),
}

/// The journals clean-up sheet entity.
pub struct JournalsSheet {
    backend: Arc<dyn JournalBackend>,
    shell: WeakEntity<Shell>,
    focus: FocusHandle,
    phase: Phase,
    journals: Vec<JournalDto>,
    selected: Vec<String>,
    busy: bool,
    now_ms: Option<u64>,
}

impl JournalsSheet {
    fn new(
        backend: Arc<dyn JournalBackend>,
        shell: WeakEntity<Shell>,
        now_ms: Option<u64>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut sheet = Self {
            backend,
            shell,
            focus: cx.focus_handle(),
            phase: Phase::Loading,
            journals: Vec::new(),
            selected: Vec::new(),
            busy: false,
            now_ms,
        };
        sheet.load(cx);
        sheet
    }

    /// The listed journals.
    pub fn journals(&self) -> &[JournalDto] {
        &self.journals
    }

    /// Selected journal names.
    pub fn selected(&self) -> &[String] {
        &self.selected
    }

    /// True while loading journals.
    pub fn is_loading(&self) -> bool {
        self.phase == Phase::Loading
    }

    /// True while moving selected journals to the Trash.
    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// The list error message, when loading failed.
    pub fn load_error(&self) -> Option<&str> {
        match &self.phase {
            Phase::Failed(err) => Some(err.as_str()),
            _ => None,
        }
    }

    /// Whether Move to Trash is enabled.
    pub fn can_trash(&self) -> bool {
        !self.busy && self.chosen().next().is_some()
    }

    /// Whether any selected journal is interrupted.
    pub fn has_interrupted_selected(&self) -> bool {
        self.chosen().any(|j| !j.finished)
    }

    /// Footer consequence text (`"N selected · X KB"`).
    pub fn consequence_text(&self) -> String {
        let count = self.chosen().count();
        let bytes: u64 = self.chosen().map(|j| j.bytes).sum();
        format!("{count} selected · {}", format_size(bytes))
    }

    fn chosen(&self) -> impl Iterator<Item = &JournalDto> {
        self.journals
            .iter()
            .filter(|j| self.selected.iter().any(|n| n == &j.name))
    }

    fn apply_list(&mut self, result: Result<Vec<JournalDto>, String>) {
        match result {
            Ok(list) => {
                self.journals = list;
                self.selected
                    .retain(|name| self.journals.iter().any(|j| &j.name == name));
                self.phase = Phase::Ready;
            }
            Err(err) => {
                self.phase = Phase::Failed(err);
            }
        }
    }

    /// Reloads the journal list asynchronously on a worker thread.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Loading;
        cx.notify();
        let backend = self.backend.clone();
        spawn_job(
            cx,
            "vile-list-journals",
            move |_, _| backend.list(),
            |_, _: (), _| {},
            |this, result, cx| {
                this.apply_list(result);
                cx.notify();
            },
        );
    }

    fn toggle(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(pos) = self.selected.iter().position(|n| n == name) {
            self.selected.remove(pos);
        } else {
            self.selected.push(name.to_string());
        }
        cx.notify();
    }

    fn select_old_clicked(&mut self, cx: &mut Context<Self>) {
        let now = self.now_ms.unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0)
        });
        self.selected = select_old(&self.journals, now);
        cx.notify();
    }

    fn select_none_clicked(&mut self, cx: &mut Context<Self>) {
        self.selected.clear();
        cx.notify();
    }

    fn move_to_trash(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let names: Vec<String> = self.chosen().map(|j| j.name.clone()).collect();
        if names.is_empty() {
            return;
        }
        self.busy = true;
        cx.notify();
        let backend = self.backend.clone();
        spawn_job(
            cx,
            "vile-trash-journals",
            move |_, _| {
                let moved = backend.trash(&names);
                let reloaded = backend.list();
                (moved, reloaded)
            },
            |_, _: (), _| {},
            |this, (moved, reloaded), cx| {
                this.busy = false;
                this.apply_list(reloaded);
                let (msg, is_error) = match moved {
                    Ok(n) => (trash_report(n), false),
                    Err(e) => (e, true),
                };
                if let Some(shell) = this.shell.upgrade() {
                    shell.update(cx, |s, cx| {
                        s.later(cx, move |m| m.notify(msg, is_error, None, "", false));
                    });
                }
                cx.notify();
            },
        );
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        self.shell
            .update(cx, |s, cx| s.dispatch(Command::CloseJournals, window, cx))
            .ok();
    }

    fn render_body(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let c = &cx.theme().colors;
        let m = &cx.theme().metrics;

        match &self.phase {
            Phase::Loading => div()
                .id("journals-loading")
                .debug_selector(|| "journals-loading".into())
                .role(Role::Status)
                .text_color(c.text_muted)
                .child("Loading journals…")
                .into_any_element(),
            Phase::Failed(err) => div()
                .id("journals-error")
                .debug_selector(|| "journals-error".into())
                .role(Role::Alert)
                .text_color(c.danger)
                .child(err.clone())
                .into_any_element(),
            Phase::Ready if self.journals.is_empty() => div()
                .id("journals-empty")
                .debug_selector(|| "journals-empty".into())
                .role(Role::Status)
                .text_color(c.text_muted)
                .child("No journals.")
                .into_any_element(),
            Phase::Ready => {
                let bulk = div()
                    .flex()
                    .flex_row()
                    .gap(m.space_2)
                    .mb(m.space_2)
                    .child(
                        div().debug_selector(|| "journals-select-old".into()).child(
                            Button::new(
                                "journals-select-old",
                                format!("Select older than {OLD_DAYS} days"),
                            )
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| this.select_old_clicked(cx))),
                        ),
                    )
                    .child(
                        div()
                            .debug_selector(|| "journals-select-none".into())
                            .child(
                                Button::new("journals-select-none", "Select none")
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.select_none_clicked(cx)),
                                    ),
                            ),
                    );

                let mut rows = div().flex().flex_col();
                for (i, j) in self.journals.iter().enumerate() {
                    let is_checked = self.selected.iter().any(|n| n == &j.name);
                    let name = j.name.clone();
                    let when = format_when(j.created_ms);
                    let checkbox = div()
                        .w(px(14.))
                        .h(px(14.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.))
                        .border_1()
                        .border_color(if is_checked {
                            c.accent
                        } else {
                            c.border_strong
                        })
                        .bg(if is_checked { c.accent } else { c.control })
                        .text_size(px(10.))
                        .text_color(c.accent_text)
                        .when(is_checked, |d| d.child("✓"));

                    let mut row = div()
                        .id(("journal-row", i))
                        .debug_selector(move || format!("journal-row-{i}"))
                        .role(Role::CheckBox)
                        .aria_label(format!("{when} {}", j.product))
                        .aria_toggled(if is_checked {
                            Toggled::True
                        } else {
                            Toggled::False
                        })
                        .focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(m.space_2)
                        .py(m.space_2)
                        .border_b_1()
                        .border_color(c.border)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle(&name, cx);
                        }))
                        .child(checkbox)
                        .child(div().font_weight(FontWeight(550.)).child(when))
                        .child(div().flex_1().child(j.product.clone()))
                        .child(
                            div()
                                .text_color(c.text_muted)
                                .child(format_count(j.steps, "change", "changes")),
                        )
                        .child(div().text_color(c.text_muted).child(format_size(j.bytes)));

                    if !j.finished {
                        row = row.child(
                            div()
                                .id(("journal-interrupted", i))
                                .debug_selector(move || format!("journal-interrupted-{i}"))
                                .px(m.space_2)
                                .rounded(px(9.))
                                .border_1()
                                .border_color(c.border_strong)
                                .text_size(m.font_size_sm)
                                .text_color(c.danger)
                                .tooltip(Tooltip::text(INTERRUPTED_TITLE))
                                .child("Interrupted"),
                        );
                    }
                    if !j.readable {
                        row = row.child(
                            div()
                                .id(("journal-unreadable", i))
                                .debug_selector(move || format!("journal-unreadable-{i}"))
                                .px(m.space_2)
                                .rounded(px(9.))
                                .border_1()
                                .border_color(c.border_strong)
                                .text_size(m.font_size_sm)
                                .text_color(c.text_muted)
                                .child("Unreadable"),
                        );
                    }
                    rows = rows.child(row);
                }

                div()
                    .flex()
                    .flex_col()
                    .child(bulk)
                    .child(rows)
                    .into_any_element()
            }
        }
    }
}

impl Focusable for JournalsSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for JournalsSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.render_body(cx);
        let consequence = self.consequence_text();
        let has_interrupted = self.has_interrupted_selected();
        let can_trash = self.can_trash();
        let c = &cx.theme().colors;
        let m = &cx.theme().metrics;

        div()
            .id("journals-sheet")
            .debug_selector(|| "journals-sheet".into())
            .role(Role::Dialog)
            .aria_label("Journals")
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .max_h_full()
            .text_color(c.text)
            .text_size(m.font_size_md)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(m.space_1)
                    .px(m.space_4)
                    .pt(m.space_4)
                    .pb(m.space_3)
                    .border_b_1()
                    .border_color(c.border)
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight(550.))
                            .child("Journals"),
                    )
                    .child(
                        div()
                            .text_color(c.text_muted)
                            .child("Each write to a keyboard keeps a journal of what the keyboard held before it. Cleaning up moves them to the Trash."),
                    ),
            )
            .child(
                div()
                    .id("journals-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(m.space_4)
                    .py(m.space_3)
                    .child(body),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(m.space_2)
                    .px(m.space_4)
                    .py(m.space_3)
                    .border_t_1()
                    .border_color(c.border)
                    .when(has_interrupted, |d| {
                        d.child(
                            div()
                                .id("journals-interrupted-warning")
                                .debug_selector(|| "journals-interrupted-warning".into())
                                .text_color(c.danger)
                                .child(INTERRUPTED_WARNING),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(m.space_3)
                            .child(div().text_color(c.text_muted).child(consequence))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(m.space_2)
                                    .child(
                                        div()
                                            .debug_selector(|| "journals-cancel".into())
                                            .child(
                                                Button::new("journals-cancel", "Cancel")
                                                    .variant(ButtonVariant::Ghost)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.close(window, cx)
                                                    })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .debug_selector(|| "journals-trash".into())
                                            .child(
                                                Button::new("journals-trash", "Move to Trash")
                                                    .variant(ButtonVariant::Primary)
                                                    .disabled_when(
                                                        !can_trash,
                                                        if self.busy {
                                                            "Moving journals…"
                                                        } else {
                                                            "Select a journal to move to the Trash"
                                                        },
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.move_to_trash(cx)
                                                    })),
                                            ),
                                    ),
                            ),
                    ),
            )
    }
}

/// Overlay controller mirroring `model.sheets.cleaning_journals`.
#[derive(Default)]
pub struct JournalsOverlay {
    open: Option<(OverlayId, Entity<JournalsSheet>)>,
    /// Override for tests; defaults to [`FsJournalBackend`] on [`default_journals_dir`].
    pub backend: Option<Arc<dyn JournalBackend>>,
    /// Optional fixed clock (Unix ms) for deterministic tests.
    pub now_ms: Option<u64>,
}

impl JournalsOverlay {
    /// The open journals sheet entity, if any.
    pub fn sheet(&self) -> Option<&Entity<JournalsSheet>> {
        self.open.as_ref().map(|(_, s)| s)
    }

    /// Opens or closes the journals sheet to match `model.sheets.cleaning_journals`.
    pub fn sync(
        &mut self,
        overlays: &OverlayStack,
        state: &Entity<AppState>,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let showing = state.read(cx).model.sheets.cleaning_journals;
        let is_open = self
            .open
            .as_ref()
            .is_some_and(|(id, _)| overlays.contains(*id));
        if showing && !is_open {
            self.open = None;
            let shell = cx.entity().downgrade();
            let backend = self.backend.clone().unwrap_or_else(|| {
                Arc::new(FsJournalBackend {
                    root: default_journals_dir(),
                })
            });
            let now_ms = self.now_ms;
            let sheet = cx.new(|cx| JournalsSheet::new(backend, shell.clone(), now_ms, cx));
            let content = {
                let sheet = sheet.clone();
                move |_: &mut Window, _: &mut App| sheet.clone().into_any_element()
            };
            let spec = OverlaySpec::sheet_top_right(content)
                .width(px(WIDTH))
                .close_on_scrim(true)
                .fallback_focus(fallback.clone())
                .on_close(close_hook(
                    shell,
                    |m| m.sheets.cleaning_journals,
                    || Command::CloseJournals,
                ));
            let id = overlays.push(spec, window, cx);
            let focus = sheet.read(cx).focus.clone();
            window.focus(&focus, cx);
            self.open = Some((id, sheet));
        } else if !showing && let Some((id, _)) = self.open.take() {
            overlays.close(id, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes_and_counts() {
        assert_eq!(format_size(300 * 1024), "300.0 KB");
        assert_eq!(format_size(3 * 1024 * 1024), "3.0 MB");
        assert_eq!(format_count(1, "change", "changes"), "1 change");
        assert_eq!(format_count(2, "change", "changes"), "2 changes");
        assert_eq!(trash_report(1), "Moved 1 journal to the Trash");
        assert_eq!(trash_report(3), "Moved 3 journals to the Trash");
    }

    #[test]
    fn formats_timestamp_in_local_zone() {
        let offset = jiff::tz::Offset::from_seconds(-3 * 3600 - 30 * 60).unwrap();
        let zone = TimeZone::fixed(offset);
        assert_eq!(
            format_when_in_zone(12_345, zone),
            "1969-12-31 20:30:12 -03:30"
        );
    }

    #[test]
    fn handles_out_of_range_timestamps() {
        assert_eq!(format_when(u64::MAX), "Unknown date");
        assert_eq!(format_when(i64::MAX as u64), "Unknown date");
    }
}
