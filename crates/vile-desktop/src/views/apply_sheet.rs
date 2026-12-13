//! Write-to-keyboard review and apply sheet (`ApplySheet.svelte`).
//!
//! Rebuilt on `vile_ui` (`overlay`, `controls`, `progress`, `jobs`, `theme`, `tooltip`).
//! Uses `vile_app_core::apply_view` for progress folding, section names, refusal titles,
//! recovery steps and verdict outcomes, and dispatches `Command::ApplyCancel`,
//! `Command::ApplyDone`, `Command::ApplyPickOther` and `Command::ApplyRetry` through `Shell`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled,
    Toggled, WeakEntity, Window, div, prelude::*, px,
};
use vile_app_core::app::Command;
use vile_app_core::apply_view::{self, Run};
use vile_app_core::journals::next_journal_dir;
use vile_apply::{
    ApplyError, Change, ErrorKind, Progress, Request, Review, Section, SectionChanges, Target,
    UnlockMode, UnlockNote, Verdict,
};
use vile_core::Document;
use vile_ui::controls::{Button, ButtonVariant};
use vile_ui::jobs::{Reporter, spawn_job};
use vile_ui::overlay::{OverlayId, OverlaySpec, OverlayStack};
use vile_ui::progress::ProgressBar;
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::journals_sheet::default_journals_dir;
use super::keycode_dialog::close_hook;
use super::unlock_hold::{UnlockHoldBlock, progress_style};
use super::{AppState, Shell};
use crate::apply::{Notice, Writes};

const WIDTH: f32 = 640.0;
const CHANGE_LIMIT: usize = 40;

/// Device apply backend for [`ApplySheet`].
/// Production builds use [`WorkerApplyBackend`]; tests inject a controllable fake backend.
pub trait ApplyBackend: Send + Sync + 'static {
    /// Plans changes without writing to the keyboard.
    fn review(
        &self,
        path: &str,
        doc: Document,
        label: String,
        sections: Option<Vec<Section>>,
    ) -> Result<Review, ApplyError>;

    /// Executes an approved plan, streaming progress events into `progress`.
    #[allow(clippy::too_many_arguments)]
    fn approve(
        &self,
        path: &str,
        doc: Document,
        label: String,
        sections: Option<Vec<Section>>,
        digest: String,
        journal_dir: PathBuf,
        progress: Reporter<Progress>,
    ) -> Result<Verdict, ApplyError>;
}

/// Real device worker backend calling `vile_apply::review_on_worker` and `approve_on_worker`.
pub struct WorkerApplyBackend;

impl ApplyBackend for WorkerApplyBackend {
    fn review(
        &self,
        path: &str,
        doc: Document,
        label: String,
        sections: Option<Vec<Section>>,
    ) -> Result<Review, ApplyError> {
        let sections = sections.unwrap_or_else(|| Section::present_in(&doc));
        let request = Request {
            path: Some(path.to_string()),
            target: Target::Document {
                doc: Box::new(doc),
                label,
                sections,
            },
            unlock: UnlockMode::Auto,
        };
        vile_apply::review_on_worker(request)
    }

    fn approve(
        &self,
        path: &str,
        doc: Document,
        label: String,
        sections: Option<Vec<Section>>,
        digest: String,
        journal_dir: PathBuf,
        progress: Reporter<Progress>,
    ) -> Result<Verdict, ApplyError> {
        let sections = sections.unwrap_or_else(|| Section::present_in(&doc));
        let request = Request {
            path: Some(path.to_string()),
            target: Target::Document {
                doc: Box::new(doc),
                label,
                sections,
            },
            unlock: UnlockMode::Auto,
        };
        vile_apply::approve_on_worker(
            request,
            digest,
            journal_dir,
            Box::new(move |event| progress.report(event)),
        )
    }
}

/// Current state machine phase of the Apply sheet.
#[derive(Debug, Clone)]
pub enum ApplyPhase {
    Reviewing,
    Review(Box<Review>),
    Applying(Run),
    Done(Box<Verdict>),
    Failed(ApplyError),
}

/// Write-to-keyboard modal sheet entity.
pub struct ApplySheet {
    path: String,
    keyboard_name: String,
    doc: Document,
    label: String,
    backend: Arc<dyn ApplyBackend>,
    journals_dir: PathBuf,
    shell: WeakEntity<Shell>,
    focus: FocusHandle,
    phase: ApplyPhase,
    /// `None` means all sections of the document; `Some` lists only chosen sections.
    reviewed: Option<Vec<Section>>,
    /// Sections that carried changes in the initial full review.
    offered: Vec<SectionChanges>,
    /// Currently ticked section checkboxes.
    chosen: Vec<Section>,
    show_all: bool,
    review_seq: u64,
}

impl ApplySheet {
    #[allow(clippy::too_many_arguments)]
    fn new(
        path: String,
        keyboard_name: String,
        doc: Document,
        label: String,
        backend: Arc<dyn ApplyBackend>,
        journals_dir: PathBuf,
        shell: WeakEntity<Shell>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut sheet = Self {
            path,
            keyboard_name,
            doc,
            label,
            backend,
            journals_dir,
            shell,
            focus: cx.focus_handle(),
            phase: ApplyPhase::Reviewing,
            reviewed: None,
            offered: Vec::new(),
            chosen: Vec::new(),
            show_all: false,
            review_seq: 0,
        };
        sheet.load(None, cx);
        sheet
    }

    /// Current phase of the sheet.
    pub fn phase(&self) -> &ApplyPhase {
        &self.phase
    }

    /// The reviewed plan, when in [`ApplyPhase::Review`].
    pub fn review(&self) -> Option<&Review> {
        match &self.phase {
            ApplyPhase::Review(r) => Some(r),
            _ => None,
        }
    }

    /// The running progress state, when in [`ApplyPhase::Applying`].
    pub fn run(&self) -> Option<&Run> {
        match &self.phase {
            ApplyPhase::Applying(run) => Some(run),
            _ => None,
        }
    }

    /// The completed verdict, when in [`ApplyPhase::Done`].
    pub fn verdict(&self) -> Option<&Verdict> {
        match &self.phase {
            ApplyPhase::Done(v) => Some(v),
            _ => None,
        }
    }

    /// The failure details, when in [`ApplyPhase::Failed`].
    pub fn error(&self) -> Option<&ApplyError> {
        match &self.phase {
            ApplyPhase::Failed(e) => Some(e),
            _ => None,
        }
    }

    /// Target device path.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Target keyboard product name.
    pub fn keyboard_name(&self) -> &str {
        &self.keyboard_name
    }

    /// Sections offered as checkboxes from the initial review.
    pub fn offered(&self) -> &[SectionChanges] {
        &self.offered
    }

    /// Currently ticked sections.
    pub fn chosen(&self) -> &[Section] {
        &self.chosen
    }

    /// Section filter passed to review/approve (`None` means all present sections).
    pub fn reviewed_sections(&self) -> Option<&[Section]> {
        self.reviewed.as_deref()
    }

    /// True while an approved write is in progress.
    pub fn writing(&self) -> bool {
        matches!(self.phase, ApplyPhase::Applying(_))
    }

    /// True when the Write primary button is enabled (`canApprove` in `ApplySheet.svelte`).
    pub fn can_approve(&self) -> bool {
        matches!(
            &self.phase,
            ApplyPhase::Review(r)
                if !r.noop && r.blocked.is_none() && r.conflicts == 0 && !r.changes.is_empty()
        ) && !self.chosen.is_empty()
    }

    /// Sets the phase directly for deterministic preview screenshots.
    pub fn set_phase_for_preview(
        &mut self,
        phase: ApplyPhase,
        offered: Vec<SectionChanges>,
        chosen: Vec<Section>,
        cx: &mut Context<Self>,
    ) {
        self.review_seq += 1;
        self.phase = phase;
        self.offered = offered;
        self.chosen = chosen;
        cx.notify();
    }

    /// Runs `backend.review` asynchronously for `sections` (`None` = all sections).
    pub fn load(&mut self, sections: Option<Vec<Section>>, cx: &mut Context<Self>) {
        self.review_seq += 1;
        let seq = self.review_seq;
        self.phase = ApplyPhase::Reviewing;
        cx.notify();

        let backend = self.backend.clone();
        let path = self.path.clone();
        let doc = self.doc.clone();
        let label = self.label.clone();
        let job_sections = sections.clone();

        spawn_job(
            cx,
            "vile-apply-review",
            move |_, _| backend.review(&path, doc, label, job_sections),
            |_, _: (), _| {},
            move |this, result, cx| {
                if this.review_seq != seq {
                    return;
                }
                match result {
                    Ok(review) => {
                        this.reviewed = sections.clone();
                        if sections.is_none() {
                            this.offered = review.sections.clone();
                            this.chosen = review.sections.iter().map(|s| s.section).collect();
                        }
                        this.phase = ApplyPhase::Review(Box::new(review));
                    }
                    Err(err) => {
                        this.phase = ApplyPhase::Failed(err);
                    }
                }
                cx.notify();
            },
        );
    }

    /// Ticks or unticks a section; when at least one remains ticked, reviews again.
    pub fn toggle_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if let Some(pos) = self.chosen.iter().position(|s| *s == section) {
            self.chosen.remove(pos);
        } else {
            self.chosen.push(section);
        }
        if self.chosen.is_empty() {
            cx.notify();
            return;
        }
        let next = if self.chosen.len() == self.offered.len() {
            None
        } else {
            Some(
                self.offered
                    .iter()
                    .map(|s| s.section)
                    .filter(|s| self.chosen.contains(s))
                    .collect(),
            )
        };
        self.load(next, cx);
    }

    /// Executes the reviewed plan on the worker backend while holding [`Writes`].
    pub fn approve(&mut self, cx: &mut Context<Self>) {
        if !self.can_approve() {
            return;
        }
        let ApplyPhase::Review(review) = &self.phase else {
            return;
        };
        let digest = review.digest.clone();
        let total = review.changes.len();
        let reviewed = self.reviewed.clone();
        let journal_dir = next_journal_dir(&self.journals_dir);
        let backend = self.backend.clone();
        let path = self.path.clone();
        let doc = self.doc.clone();
        let label = self.label.clone();

        // Writes are non-cancellable by design: hold the write guard token until `approve`
        // completes, ignoring any `CancelToken`.
        let write_token = cx.default_global::<Writes>().0.begin();
        self.phase = ApplyPhase::Applying(Run::new(total));
        cx.notify();

        spawn_job(
            cx,
            "vile-apply-approve",
            move |reporter, _cancel| {
                let _token = write_token;
                backend.approve(&path, doc, label, reviewed, digest, journal_dir, reporter)
            },
            |this, event, cx| {
                if let ApplyPhase::Applying(run) = &mut this.phase {
                    let hold = matches!(event, Progress::Hold { .. });
                    run.fold(event);
                    if hold {
                        this.tick_while_holding(cx);
                    }
                    cx.notify();
                }
            },
            |this, result, cx| {
                cx.set_global(Notice::default());
                this.phase = match result {
                    Ok(verdict) => ApplyPhase::Done(Box::new(verdict)),
                    Err(err) => ApplyPhase::Failed(err),
                };
                cx.notify();
            },
        );
    }

    /// Re-renders every 250 ms while unlock keys are held so the seconds countdown stays live.
    fn tick_while_holding(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let holding = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        matches!(&this.phase, ApplyPhase::Applying(run) if !run.unlocked)
                    })
                    .unwrap_or(false);
                if !holding {
                    break;
                }
            }
        })
        .detach();
    }

    fn dispatch(&self, cmd: Command, window: &mut Window, cx: &mut App) {
        self.shell
            .update(cx, |s, cx| s.dispatch(cmd, window, cx))
            .ok();
    }

    /// Closes the sheet if no write is running.
    pub fn cancel(&self, window: &mut Window, cx: &mut App) {
        if !self.writing() {
            self.dispatch(Command::ApplyCancel, window, cx);
        }
    }

    /// Completes the apply flow and re-reads the keyboard via [`Command::ApplyDone`].
    pub fn done(&self, window: &mut Window, cx: &mut App) {
        self.dispatch(Command::ApplyDone, window, cx);
    }

    /// Closes the apply sheet and opens the keyboard picker via [`Command::ApplyPickOther`].
    pub fn pick_other(&self, window: &mut Window, cx: &mut App) {
        self.dispatch(Command::ApplyPickOther, window, cx);
    }

    /// Closes and re-reviews after a replug/retryable error via [`Command::ApplyRetry`].
    pub fn retry(&self, window: &mut Window, cx: &mut App) {
        self.dispatch(Command::ApplyRetry, window, cx);
    }
}

impl Focusable for ApplySheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn failure_box(kind: ErrorKind, message: &str, with_step: bool, cx: &App) -> gpui::AnyElement {
    let c = &cx.theme().colors;
    let m = &cx.theme().metrics;
    let step = apply_view::recovery_step(kind);
    let mut box_el = div()
        .id("apply-failure-box")
        .role(Role::Alert)
        .flex()
        .flex_col()
        .gap(m.space_1)
        .min_w_0()
        .w_full()
        .p(m.space_3)
        .rounded(m.radius_control)
        .border_1()
        .border_color(c.danger)
        .child(
            div()
                .min_w_0()
                .w_full()
                .font_weight(FontWeight(550.))
                .text_color(c.text)
                .child(apply_view::refusal_title(kind)),
        )
        .child(
            div()
                .min_w_0()
                .w_full()
                .font_family("Menlo")
                .text_size(m.font_size_sm)
                .text_color(c.text)
                .child(message.to_string()),
        );
    if with_step && !step.is_empty() {
        box_el = box_el.child(div().min_w_0().w_full().text_color(c.text).child(step));
    }
    box_el.into_any_element()
}

fn unlock_callout(u: &UnlockNote, cx: &App) -> gpui::AnyElement {
    let c = &cx.theme().colors;
    let m = &cx.theme().metrics;
    let seconds = if (u.seconds.fract()).abs() < 0.05 {
        format!("{}", u.seconds.round() as u32)
    } else {
        format!("{:.1}", u.seconds)
    };
    div()
        .id("apply-unlock-callout")
        .debug_selector(|| "apply-unlock-callout".into())
        .role(Role::Note)
        .flex()
        .flex_col()
        .gap(m.space_1)
        .min_w_0()
        .w_full()
        .p(m.space_3)
        .rounded(m.radius_control)
        .border_1()
        .border_color(c.border_strong)
        .bg(c.surface)
        .child(
            div()
                .font_weight(FontWeight(550.))
                .text_color(c.text)
                .child("Needs the unlock keys."),
        )
        .child(
            div()
                .min_w_0()
                .w_full()
                .text_color(c.text)
                .child(format!(
                    "{} change(s) write the macro buffer or a firmware or reset keycode ({}). After you approve, hold {} for about {} s; vile writes, then locks the keyboard again. Holding a key may type its character.",
                    u.steps.len(),
                    u.steps.join(", "),
                    u.keys_text,
                    seconds,
                )),
        )
        .into_any_element()
}

fn change_row(i: usize, c: &Change, app: &App) -> gpui::AnyElement {
    let colors = &app.theme().colors;
    let m = &app.theme().metrics;
    div()
        .id(("apply-change-row", i))
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(m.space_2)
        .min_w_0()
        .w_full()
        .child(div().text_color(colors.text_muted).child(c.field.clone()))
        .child(div().text_color(colors.text).child(c.from.clone()))
        .child(div().text_color(colors.text_muted).child("→"))
        .child(
            div()
                .text_color(if c.unlock { colors.danger } else { colors.text })
                .child(c.to.clone()),
        )
        .into_any_element()
}

fn step_row(done: bool, alert: bool, body: impl IntoElement, cx: &App) -> gpui::AnyElement {
    let c = &cx.theme().colors;
    let m = &cx.theme().metrics;
    let color = if alert {
        c.danger
    } else if done {
        c.text_muted
    } else {
        c.text
    };
    div()
        .flex()
        .flex_row()
        .items_start()
        .gap(m.space_1)
        .min_w_0()
        .w_full()
        .text_color(color)
        .child(if done { "✓ " } else { "• " })
        .child(div().flex_1().min_w_0().child(body))
        .into_any_element()
}

impl ApplySheet {
    fn render_sections(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = &cx.theme().colors;
        let m = &cx.theme().metrics;
        let rows: Vec<_> = self
            .offered
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let section = s.section;
                let checked = self.chosen.contains(&section);
                let checkbox = div()
                    .w(px(14.))
                    .h(px(14.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if checked { c.accent } else { c.border_strong })
                    .bg(if checked { c.accent } else { c.control })
                    .text_size(px(10.))
                    .text_color(c.accent_text)
                    .when(checked, |d| d.child("✓"));

                div()
                    .id(("apply-section", i))
                    .debug_selector(move || format!("apply-section-{i}"))
                    .role(Role::CheckBox)
                    .aria_label(apply_view::section_name(section))
                    .aria_toggled(if checked {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(m.space_1)
                    .child(checkbox)
                    .child(
                        div()
                            .text_color(c.text)
                            .child(apply_view::section_name(section)),
                    )
                    .child(
                        div()
                            .text_color(c.text_muted)
                            .child(format!("· {}", s.changes)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_section(section, cx);
                    }))
            })
            .collect();

        div()
            .id("apply-sections")
            .flex()
            .flex_col()
            .gap(m.space_2)
            .min_w_0()
            .w_full()
            .px(m.space_3)
            .py(m.space_2)
            .rounded(m.radius_control)
            .border_1()
            .border_color(c.border)
            .child(
                div()
                    .text_size(m.font_size_sm)
                    .text_color(c.text_muted)
                    .child("Sections"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_x(m.space_4)
                    .gap_y(m.space_2)
                    .children(rows),
            )
            .into_any_element()
    }

    fn render_changes(&self, r: &Review, cx: &mut Context<Self>) -> AnyElement {
        let c = &cx.theme().colors;
        let m = &cx.theme().metrics;
        let shown = if self.show_all {
            usize::MAX
        } else {
            CHANGE_LIMIT
        };
        let mut list = div()
            .id("apply-changes")
            .debug_selector(|| "apply-changes".into())
            .aria_label("Planned changes")
            .min_w_0()
            .w_full()
            .flex()
            .flex_col()
            .gap(m.space_2);
        let mut index = 0usize;
        for group in apply_view::changes_by_section(&r.changes) {
            let total = group.changes.len();
            list = list.child(
                div()
                    .flex()
                    .flex_row()
                    .items_baseline()
                    .gap(m.space_2)
                    .text_size(px(13.))
                    .font_weight(FontWeight(550.))
                    .text_color(c.text)
                    .child(group.section.map_or("Other", apply_view::section_name))
                    .child(
                        div()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(c.text_muted)
                            .child(format!("· {total}")),
                    ),
            );
            let base = index;
            index += total;
            let mut rows = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w_0()
                .w_full()
                .font_family("Menlo")
                .text_size(m.font_size_sm);
            for (j, ch) in group.changes.into_iter().take(shown).enumerate() {
                rows = rows.child(change_row(base + j, ch, cx));
            }
            list = list.child(rows);
        }
        if !self.show_all && r.changes.len() > CHANGE_LIMIT {
            let n = r.changes.len();
            list = list.child(
                div().debug_selector(|| "apply-show-all".into()).child(
                    Button::new("apply-show-all", format!("Show all {n}"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_all = true;
                            cx.notify();
                        })),
                ),
            );
        }
        list.into_any_element()
    }

    fn render_review(&self, r: &Review, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors.clone();
        let m = cx.theme().metrics.clone();
        let can = self.can_approve();
        let disabled_reason = if self.chosen.is_empty() && !self.offered.is_empty() {
            "Choose at least one section"
        } else if r.blocked.is_some() {
            "vile cannot write this plan"
        } else if r.conflicts > 0 {
            "Review again before writing"
        } else if r.noop || r.changes.is_empty() {
            "Nothing to write"
        } else {
            ""
        };
        let mut col = div()
            .id("apply-review-body")
            .debug_selector(|| "apply-review-body".into())
            .flex()
            .flex_col()
            .gap(m.space_3)
            .min_w_0()
            .w_full()
            .child(
                div()
                    .min_w_0()
                    .w_full()
                    .text_color(c.text_muted)
                    .child("vile writes each change, reads it back, then reads the whole keyboard. Nothing is written until you approve. Close Vial first."),
            );

        if self.offered.len() > 1 {
            col = col.child(self.render_sections(cx));
        }

        if !self.offered.is_empty() && self.chosen.is_empty() {
            col = col.child(
                div()
                    .id("apply-no-sections")
                    .debug_selector(|| "apply-no-sections".into())
                    .role(Role::Alert)
                    .text_color(c.danger)
                    .child("Choose at least one section."),
            );
        } else if r.noop {
            col = col.child(
                div()
                    .id("apply-noop")
                    .debug_selector(|| "apply-noop".into())
                    .role(Role::Status)
                    .text_color(c.text)
                    .child("The keyboard already holds this layout. Nothing to write."),
            );
        } else {
            col = col.child(self.render_changes(r, cx));
        }

        if r.conflicts > 0 {
            col = col.child(
                div()
                    .id("apply-conflicts")
                    .debug_selector(|| "apply-conflicts".into())
                    .role(Role::Alert)
                    .min_w_0()
                    .w_full()
                    .text_color(c.danger)
                    .child(format!(
                        "{} field(s) changed on the keyboard while vile read it. Review again.",
                        r.conflicts
                    )),
            );
        }

        if let Some(u) = &r.unlock {
            col = col.child(unlock_callout(u, cx));
        }
        if let Some(b) = &r.blocked {
            col = col.child(
                div()
                    .id("apply-blocked")
                    .debug_selector(|| "apply-blocked".into())
                    .min_w_0()
                    .w_full()
                    .child(failure_box(b.kind, &b.message, false, cx)),
            );
        }

        let digest_prefix: String = r.digest.chars().take(12).collect();
        let product = r
            .device
            .product
            .as_deref()
            .filter(|p| !p.is_empty())
            .unwrap_or("keyboard");
        let meta = format!("Plan {digest_prefix} · {product} at {}", r.device.path);
        col = col.child(
            div()
                .id("apply-digest")
                .debug_selector(|| "apply-digest".into())
                .min_w_0()
                .w_full()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(m.font_size_sm)
                .text_color(c.text_muted)
                .tooltip(Tooltip::text(SharedString::from(r.digest.clone())))
                .child(meta),
        );

        let n = r.changes.len();
        let write_label = format!("Write {n} change{}", if n == 1 { "" } else { "s" });
        let actions = div()
            .flex()
            .flex_row()
            .justify_end()
            .gap(m.space_2)
            .child(
                div().debug_selector(|| "apply-cancel".into()).child(
                    Button::new("apply-cancel", "Cancel")
                        .variant(ButtonVariant::Secondary)
                        .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
                ),
            )
            .child(
                div().debug_selector(|| "apply-approve".into()).child(
                    Button::new("apply-approve", write_label)
                        .variant(ButtonVariant::Primary)
                        .disabled_when(!can, disabled_reason)
                        .on_click(cx.listener(|this, _, _, cx| this.approve(cx))),
                ),
            );
        col.child(actions).into_any_element()
    }

    fn render_applying(&self, run: &Run, cx: &App) -> AnyElement {
        let c = &cx.theme().colors;
        let m = &cx.theme().metrics;
        let total = run.total;
        let verified = run.verified.len();
        let style = progress_style(cx);

        let mut steps = div()
            .flex()
            .flex_col()
            .gap(m.space_2)
            .min_w_0()
            .w_full()
            .pl(m.space_4);

        let journal_text = match &run.journal {
            Some(dir) => format!("Journal saved: {}", dir.display()),
            None => "Saving the journal…".to_string(),
        };
        steps = steps.child(step_row(run.journal.is_some(), false, journal_text, cx));

        if let Some(hold) = &run.hold {
            if run.unlocked {
                steps = steps.child(step_row(
                    true,
                    false,
                    "Unlocked. You can release the keys.",
                    cx,
                ));
            } else {
                steps = steps.child(step_row(
                    false,
                    false,
                    UnlockHoldBlock::from_run(run, hold),
                    cx,
                ));
            }
        }

        if run.hold.is_none() || run.unlocked {
            let done = total > 0 && verified == total;
            let bar = ProgressBar::new(verified as f32 / total.max(1) as f32)
                .label("Write progress")
                .style(style);
            let body = div()
                .flex()
                .flex_col()
                .gap(m.space_1)
                .min_w_0()
                .w_full()
                .child(format!(
                    "Writing: {verified} of {total} read back as written"
                ))
                .child(bar);
            steps = steps.child(step_row(done, false, body, cx));
        }

        if let Some(locked) = &run.locked {
            steps = match locked {
                Some(err) => steps.child(step_row(false, true, format!("Lock: {err}"), cx)),
                None => steps.child(step_row(
                    true,
                    false,
                    "Locked again: the keyboard reports itself locked.",
                    cx,
                )),
            };
        }

        if run.reading {
            steps = steps.child(step_row(false, false, "Reading the whole keyboard…", cx));
        }

        div()
            .id("apply-applying")
            .debug_selector(|| "apply-applying".into())
            .flex()
            .flex_col()
            .gap(m.space_3)
            .min_w_0()
            .w_full()
            .child(steps)
            .child(
                div()
                    .min_w_0()
                    .w_full()
                    .text_size(m.font_size_sm)
                    .text_color(c.text_muted)
                    .child("Don't unplug the keyboard or close vile until this finishes."),
            )
            .into_any_element()
    }

    fn render_done(&self, v: &Verdict, cx: &mut Context<Self>) -> AnyElement {
        let c = &cx.theme().colors;
        let m = &cx.theme().metrics;
        let outcome = apply_view::verdict_outcome(v);

        let mut col = div()
            .id("apply-done")
            .debug_selector(|| "apply-done".into())
            .flex()
            .flex_col()
            .gap(m.space_3)
            .min_w_0()
            .w_full();

        col = match &outcome {
            Some(o) => col.child(
                div()
                    .id("apply-outcome-failure")
                    .debug_selector(|| "apply-outcome-failure".into())
                    .min_w_0()
                    .w_full()
                    .child(failure_box(o.kind, &o.message, true, cx)),
            ),
            None => col.child(
                div()
                    .id("apply-synchronized")
                    .debug_selector(|| "apply-synchronized".into())
                    .role(Role::Status)
                    .min_w_0()
                    .w_full()
                    .font_weight(FontWeight(550.))
                    .text_color(c.success)
                    .child("Synchronized: the keyboard holds the intended value."),
            ),
        };

        for line in &v.write {
            col = col.child(
                div()
                    .min_w_0()
                    .w_full()
                    .text_color(c.text)
                    .child(line.clone()),
            );
        }

        if outcome.is_some() {
            let mut results = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w_0()
                .w_full()
                .font_family("Menlo")
                .text_size(m.font_size_sm);
            for f in &v.fields {
                results = results.child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(m.space_2)
                        .min_w_0()
                        .w_full()
                        .child(div().text_color(c.text_muted).child(f.field.clone()))
                        .child(div().text_color(c.text).child(f.state.clone())),
                );
            }
            for f in &v.unplanned {
                results = results.child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(m.space_2)
                        .min_w_0()
                        .w_full()
                        .child(div().text_color(c.text_muted).child(f.clone()))
                        .child(
                            div()
                                .text_color(c.danger)
                                .child("changed outside the plan (another writer?)"),
                        ),
                );
            }
            col = col.child(results);
        }

        col = col.child(
            div()
                .min_w_0()
                .w_full()
                .text_size(m.font_size_sm)
                .text_color(c.text_muted)
                .child(format!(
                    "{} · Journal: {}",
                    apply_view::counts_text(v.counts),
                    v.journal.display()
                )),
        );

        let primary_label = if outcome.is_some() {
            "Compare with keyboard"
        } else {
            "Done"
        };
        let actions = div().flex().flex_row().justify_end().gap(m.space_2).child(
            div().debug_selector(|| "apply-done-button".into()).child(
                Button::new("apply-done-button", primary_label)
                    .variant(ButtonVariant::Primary)
                    .on_click(cx.listener(|this, _, window, cx| this.done(window, cx))),
            ),
        );
        col.child(actions).into_any_element()
    }

    fn render_failed(&self, e: &ApplyError, cx: &mut Context<Self>) -> AnyElement {
        let c = &cx.theme().colors;
        let m = &cx.theme().metrics;
        let mut col = div()
            .id("apply-failed")
            .debug_selector(|| "apply-failed".into())
            .flex()
            .flex_col()
            .gap(m.space_3)
            .min_w_0()
            .w_full()
            .child(failure_box(e.kind, &e.message, true, cx));

        if let Some(counts) = e.counts {
            col = col.child(
                div()
                    .min_w_0()
                    .w_full()
                    .text_size(m.font_size_sm)
                    .text_color(c.text_muted)
                    .child(format!(
                        "Sent before this: {}.",
                        apply_view::counts_text(counts)
                    )),
            );
        }
        if let Some(j) = &e.journal {
            col = col.child(
                div()
                    .min_w_0()
                    .w_full()
                    .text_size(m.font_size_sm)
                    .text_color(c.text_muted)
                    .child(format!("Journal: {}", j.display())),
            );
        }

        let mut actions = div().flex().flex_row().justify_end().gap(m.space_2).child(
            div().debug_selector(|| "apply-failed-close".into()).child(
                Button::new("apply-failed-close", "Close")
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
            ),
        );
        if e.kind == ErrorKind::OtherKeyboard {
            actions = actions.child(
                div().debug_selector(|| "apply-pick-other".into()).child(
                    Button::new("apply-pick-other", "Choose keyboard")
                        .variant(ButtonVariant::Primary)
                        .on_click(cx.listener(|this, _, window, cx| this.pick_other(window, cx))),
                ),
            );
        } else if apply_view::can_review_again(e.kind) {
            actions = actions.child(
                div().debug_selector(|| "apply-retry".into()).child(
                    Button::new("apply-retry", "Review again")
                        .variant(ButtonVariant::Primary)
                        .on_click(cx.listener(|this, _, window, cx| this.retry(window, cx))),
                ),
            );
        }
        col.child(actions).into_any_element()
    }
}

impl Render for ApplySheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.phase {
            ApplyPhase::Reviewing => div()
                .id("apply-reviewing")
                .debug_selector(|| "apply-reviewing".into())
                .role(Role::Status)
                .text_color(cx.theme().colors.text_muted)
                .child("Reading the keyboard and planning… Nothing is written yet.")
                .into_any_element(),
            ApplyPhase::Review(r) => self.render_review(r, cx),
            ApplyPhase::Applying(run) => self.render_applying(run, cx),
            ApplyPhase::Done(v) => self.render_done(v, cx),
            ApplyPhase::Failed(e) => self.render_failed(e, cx),
        };
        let c = &cx.theme().colors;
        let m = &cx.theme().metrics;

        div()
            .id("apply-sheet")
            .debug_selector(|| "apply-sheet".into())
            .key_context("ApplySheet")
            .role(Role::Dialog)
            .aria_label(format!("Write to {}", self.keyboard_name))
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &crate::Approve, _, cx| this.approve(cx)))
            .on_action(cx.listener(|this, _: &crate::Close, window, cx| this.cancel(window, cx)))
            .flex()
            .flex_col()
            .gap(m.space_3)
            .min_w_0()
            .w_full()
            .p(m.space_5)
            .text_color(c.text)
            .text_size(m.font_size_md)
            .child(
                div()
                    .id("apply-heading")
                    .role(Role::Heading)
                    .min_w_0()
                    .w_full()
                    .text_size(px(19.))
                    .font_weight(FontWeight(550.))
                    .child(format!("Write to {}", self.keyboard_name)),
            )
            .child(content)
    }
}

/// Overlay controller mirroring `model.sheets.applying`.
#[derive(Default)]
pub struct ApplyOverlay {
    open: Option<(OverlayId, Entity<ApplySheet>)>,
    /// Override for tests and screenshots; defaults to [`WorkerApplyBackend`].
    pub backend: Option<Arc<dyn ApplyBackend>>,
    /// Override journals directory for tests; defaults to [`default_journals_dir`].
    pub journals_dir: Option<PathBuf>,
}

impl ApplyOverlay {
    /// The currently open Apply sheet entity, if any.
    pub fn sheet(&self) -> Option<&Entity<ApplySheet>> {
        self.open.as_ref().map(|(_, s)| s)
    }

    /// Opens or closes the Apply sheet overlay to match `model.sheets.applying`.
    pub fn sync(
        &mut self,
        overlays: &OverlayStack,
        state: &Entity<AppState>,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let applying = state.read(cx).model.sheets.applying.clone();
        let is_open = self
            .open
            .as_ref()
            .is_some_and(|(id, _)| overlays.contains(*id));

        if let Some(target) = applying {
            if !is_open {
                self.open = None;
                let doc = {
                    let model = &state.read(cx).model;
                    match model.session().document() {
                        Ok(doc) => doc.clone(),
                        Err(err) => {
                            cx.set_global(Notice(Some(err.into())));
                            let shell = cx.entity().downgrade();
                            window.defer(cx, move |window, cx| {
                                shell
                                    .update(cx, |s, cx| {
                                        s.dispatch(Command::ApplyCancel, window, cx)
                                    })
                                    .ok();
                            });
                            return;
                        }
                    }
                };
                let label = state
                    .read(cx)
                    .model
                    .view()
                    .and_then(|v| v.path.as_deref())
                    .and_then(|p| std::path::Path::new(p).file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "the open layout".into());
                let backend: Arc<dyn ApplyBackend> = self
                    .backend
                    .clone()
                    .unwrap_or_else(|| Arc::new(WorkerApplyBackend));
                let journals_dir = self
                    .journals_dir
                    .clone()
                    .unwrap_or_else(default_journals_dir);
                let shell = cx.entity().downgrade();
                let sheet = cx.new(|cx| {
                    ApplySheet::new(
                        target.path,
                        target.name,
                        doc,
                        label,
                        backend,
                        journals_dir,
                        shell.clone(),
                        cx,
                    )
                });
                let content = {
                    let sheet = sheet.clone();
                    move |_: &mut Window, _: &mut App| sheet.clone().into_any_element()
                };
                let guard_sheet = sheet.clone();
                let spec = OverlaySpec::sheet(content)
                    .width(px(WIDTH))
                    .viewport_margin(px(12.))
                    .max_height_fraction(0.86)
                    .panel_radius(px(14.))
                    .close_on_scrim(false)
                    .can_close(move |cx| !guard_sheet.read(cx).writing())
                    .fallback_focus(fallback.clone())
                    .on_close(close_hook(
                        shell,
                        |m| m.sheets.applying.is_some(),
                        || Command::ApplyCancel,
                    ));
                let id = overlays.push(spec, window, cx);
                let focus = sheet.read(cx).focus.clone();
                window.focus(&focus, cx);
                self.open = Some((id, sheet));
            }
        } else if let Some((id, _)) = self.open.take() {
            overlays.close(id, window, cx);
        }
    }
}
