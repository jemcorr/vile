//! Write-to-keyboard review sheet, ported from `app/src/components/ApplySheet.svelte`
//! and `app/src/lib/apply.ts`.
//!
//! SAFETY: the spike only talks to simulated keyboards. `install_simulator` must
//! run before any device job; it hard-codes the simulator backend, so no code
//! path here can reach real HID.
//!
//! Plumbing (this part): device thread setup, async review/approve, progress
//! streaming from the device thread into the view. Rendering lives in
//! `render_*` methods below.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{App, Context, EventEmitter, FocusHandle, Focusable, Global, SharedString, Window};
use vile_app_core::guards::{WRITE_RUNNING_TEXT, WriteGuard};
use vile_apply::{
    ApplyError, ErrorKind, Progress, Request, Review, Section, SectionChanges, Target, UnlockKey,
    UnlockMode, Verdict,
};
use vile_core::Document;

/// The fixture the simulated Corne holds: an older revision of the open
/// layout, so a review has real changes.
pub const SIM_LAYOUT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/corne_v32.vil"
);

/// Gives the device thread the simulator, never real HID. Call once at
/// startup, before any device job.
pub fn install_simulator() {
    let spec = format!("corne-owner={SIM_LAYOUT}");
    vile_device::worker::install(Box::new(move || vile_apply::backend::sim(&spec)))
        .expect("simulator installs before the device thread starts");
}

/// The app-wide count of keyboard writes in progress.
#[derive(Clone, Default)]
pub struct Writes(pub WriteGuard);

impl Global for Writes {}

/// The latest refusal to show in the board's status line.
#[derive(Default)]
pub struct Notice(pub Option<SharedString>);

impl Global for Notice {}

/// Longest the app waits for a write when macOS terminates it anyway (Dock
/// Quit, logout). Covers the 30 s unlock hold (`vile_device::unlock::TIMEOUT`)
/// plus the writes and read-back that follow it.
pub const TERMINATE_WAIT: Duration = Duration::from_secs(90);

/// False while a keyboard write runs; then it also posts the refusal text.
pub fn quit_or_restart_allowed(cx: &mut App) -> bool {
    if cx.default_global::<Writes>().0.busy() {
        cx.set_global(Notice(Some(WRITE_RUNNING_TEXT.into())));
        cx.refresh_windows();
        false
    } else {
        true
    }
}

/// Blocks the main thread until no write runs, at most `limit`. For the
/// terminate path only, where GPUI cannot cancel. Returns true if idle.
pub fn wait_for_writes(guard: &WriteGuard, limit: Duration) -> bool {
    let start = Instant::now();
    while guard.busy() {
        if start.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// Journals go to a throwaway folder, never the real app's data dir.
fn journal_root() -> PathBuf {
    std::env::temp_dir().join("vile-gpui-spike-journals")
}

/// What the sheet shows while an approved write runs, folded from
/// `Progress` events (the same fold as `apply.ts`).
#[derive(Default)]
pub struct Run {
    pub journal: Option<PathBuf>,
    /// Keys to hold, the instruction text, and the timeout.
    pub hold: Option<(Vec<UnlockKey>, String, u64)>,
    /// When the Hold event arrived, for the "gives up in N s" countdown.
    pub hold_started: Option<Instant>,
    /// Latest unlock poll: (counter, max).
    pub poll: Option<(u8, u8)>,
    /// The keys were released before the unlock finished (poll counter back at max).
    pub released: bool,
    pub unlocked: bool,
    /// Steps written and read back: (index, total, field).
    pub verified: Vec<(usize, usize, String)>,
    /// The lock command after the writes, with its error.
    pub locked: Option<Option<String>>,
    pub reading: bool,
    /// Planned steps, from the review; Verified events refine it.
    pub planned: usize,
}

impl Run {
    fn fold(&mut self, event: Progress) {
        match event {
            Progress::Scope { .. } => {}
            Progress::Journal { dir } => self.journal = Some(dir),
            Progress::Hold {
                keys,
                text,
                timeout_s,
            } => {
                self.hold = Some((keys, text, timeout_s));
                self.hold_started = Some(Instant::now());
            }
            Progress::Poll { counter, max } => {
                if self.poll.is_some_and(|(c, _)| c < max) && counter == max {
                    self.released = true;
                }
                self.poll = Some((counter, max));
            }
            Progress::Unlocked => {
                self.unlocked = true;
                self.released = false;
            }
            Progress::Verified {
                index,
                total,
                field,
            } => self.verified.push((index, total, field)),
            Progress::Locked { error } => self.locked = Some(error),
            Progress::Reading => self.reading = true,
        }
    }
}

pub enum Phase {
    Reviewing,
    Review(Box<Review>),
    Applying(Run),
    Done(Box<Verdict>),
    Failed(ApplyError),
}

/// Emitted when the sheet should close.
pub struct Closed;

pub struct ApplySheet {
    pub phase: Phase,
    doc: Document,
    label: String,
    /// The listed keyboard's path, once found.
    pub path: Option<String>,
    pub keyboard_name: String,
    /// Sections the first review planned (with change counts), and the ones chosen.
    pub offered: Vec<SectionChanges>,
    pub chosen: Vec<Section>,
    pub show_all: bool,
    pub focus: FocusHandle,
}

impl EventEmitter<Closed> for ApplySheet {}

impl Focusable for ApplySheet {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ApplySheet {
    pub fn new(doc: Document, label: String, cx: &mut Context<Self>) -> Self {
        let mut sheet = Self {
            phase: Phase::Reviewing,
            doc,
            label,
            path: None,
            keyboard_name: "keyboard".into(),
            chosen: Vec::new(),
            offered: Vec::new(),
            show_all: false,
            focus: cx.focus_handle(),
        };
        sheet.review(cx);
        sheet
    }

    fn request(&self, path: String) -> Request {
        Request {
            path: Some(path),
            target: Target::Document {
                doc: Box::new(self.doc.clone()),
                label: self.label.clone(),
                sections: self.chosen.clone(),
            },
            unlock: UnlockMode::Auto,
        }
    }

    /// Lists keyboards, takes the first readable one, and reviews: reads
    /// twice and plans. Sends no write.
    pub fn review(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Reviewing;
        cx.notify();
        let known_path = self.path.clone();
        let doc = self.doc.clone();
        let label = self.label.clone();
        let chosen = if self.offered.is_empty() {
            Section::present_in(&self.doc)
        } else {
            self.chosen.clone()
        };
        let job = cx.background_executor().spawn(async move {
            let path = match known_path {
                Some(path) => (path, None),
                None => {
                    let devices = vile_device::worker::list()
                        .map_err(|e| ApplyError::new(ErrorKind::Device, e))?;
                    let device = devices
                        .into_iter()
                        .find(|d| d.error.is_none())
                        .ok_or_else(|| ApplyError::new(ErrorKind::Device, "No keyboard found"))?;
                    let name = device.product.clone();
                    (device.path, name)
                }
            };
            let request = Request {
                path: Some(path.0.clone()),
                target: Target::Document {
                    doc: Box::new(doc),
                    label,
                    sections: chosen,
                },
                unlock: UnlockMode::Auto,
            };
            vile_apply::review_on_worker(request).map(|review| (path, review))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            this.update(cx, |this, cx| {
                this.phase = match result {
                    Ok(((path, name), review)) => {
                        this.path = Some(path);
                        if let Some(name) = name {
                            this.keyboard_name = name;
                        }
                        if this.offered.is_empty() {
                            this.offered = review.sections.clone();
                            this.chosen = review.sections.iter().map(|s| s.section).collect();
                        }
                        Phase::Review(Box::new(review))
                    }
                    Err(e) => Phase::Failed(e),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Approves the reviewed plan: writes, reads each step back, journals,
    /// then reads the whole keyboard. Progress events update the view live.
    pub fn approve(&mut self, cx: &mut Context<Self>) {
        let (Phase::Review(review), Some(path)) = (&self.phase, self.path.clone()) else {
            return;
        };
        let _ = review;
        if !self.can_approve() {
            return;
        }
        let Phase::Review(review) = &self.phase else {
            return;
        };
        let digest = review.digest.clone();
        let mut request = self.request(path);
        if self.chosen.len() == self.offered.len() {
            // Every offered section ticked is the first review's plan.
            if let Target::Document { sections, .. } = &mut request.target {
                *sections = Section::present_in(&self.doc);
            }
        }
        let journal = journal_root().join(format!(
            "{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ));
        let planned = review.changes.len();
        self.phase = Phase::Applying(Run {
            planned,
            ..Run::default()
        });
        cx.notify();
        let (tx, mut rx) = mpsc::unbounded::<Progress>();
        // Held until the worker returns, success or failure: quit, close and
        // restart refuse meanwhile.
        let token = cx.default_global::<Writes>().0.begin();
        let job = cx.background_executor().spawn(async move {
            let _token = token;
            let progress = Box::new(move |event: Progress| {
                let _ = tx.unbounded_send(event);
            });
            vile_apply::approve_on_worker(request, digest, journal, progress)
        });
        cx.spawn(async move |this, cx| {
            while let Some(event) = rx.next().await {
                let alive = this
                    .update(cx, |this, cx| {
                        if let Phase::Applying(run) = &mut this.phase {
                            let hold = matches!(event, Progress::Hold { .. });
                            run.fold(event);
                            if hold {
                                this.tick_while_holding(cx);
                            }
                        }
                        cx.notify();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
            let verdict = job.await;
            this.update(cx, |this, cx| {
                cx.set_global(Notice::default());
                this.phase = match verdict {
                    Ok(v) => Phase::Done(Box::new(v)),
                    Err(e) => Phase::Failed(e),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// True while a write runs: closing must wait (`WRITE_RUNNING_TEXT`).
    pub fn writing(&self) -> bool {
        matches!(self.phase, Phase::Applying(_))
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if !self.writing() {
            cx.emit(Closed);
        }
    }

    /// Re-renders every 250 ms while the unlock keys must be held, for the
    /// countdown. Stops once unlocked or the write ends.
    fn tick_while_holding(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let holding = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        matches!(&this.phase, Phase::Applying(run) if !run.unlocked)
                    })
                    .unwrap_or(false);
                if !holding {
                    break;
                }
            }
        })
        .detach();
    }

    /// Ticks or unticks a section; with at least one ticked, reviews again.
    pub fn toggle_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if let Some(i) = self.chosen.iter().position(|s| *s == section) {
            self.chosen.remove(i);
        } else {
            self.chosen.push(section);
        }
        if self.chosen.is_empty() {
            cx.notify();
        } else {
            self.review(cx);
        }
    }

    /// True when the Write button is enabled (`canApprove` in the Svelte sheet).
    pub fn can_approve(&self) -> bool {
        matches!(&self.phase, Phase::Review(r)
            if !r.noop && r.blocked.is_none() && r.conflicts == 0 && !r.changes.is_empty())
            && !self.chosen.is_empty()
    }
}

impl gpui::Render for ApplySheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        use gpui::{FontWeight, Role, div, prelude::*, px, rgb};
        let content = match &self.phase {
            Phase::Reviewing => reviewing_view(),
            Phase::Review(r) => self.review_view(r, cx),
            Phase::Applying(run) => applying_view(run),
            Phase::Done(v) => done_view(v, cx),
            Phase::Failed(e) => self.failed_view(e, cx),
        };
        let heading = div()
            .id(("role", 0usize))
            .role(Role::Heading)
            .text_lg()
            .font_weight(FontWeight::BOLD)
            .child(format!("Write to {}", self.keyboard_name));
        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(PANEL))
            .text_color(rgb(TEXT))
            .text_sm()
            .max_h(px(640.))
            .child(heading)
            .child(content);
        self.wrap(body, cx)
    }
}

// Rendering helpers: texts and layout from `ApplySheet.svelte` and `apply.ts`.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Div, FontWeight, Role, Stateful, Toggled, div, px, relative, rgb,
};
use vile_apply::{Change, Counts};

const LIMIT: usize = 40;
const PANEL: u32 = 0x181825;
const BORDER: u32 = 0x45475a;
const TEXT: u32 = 0xcdd6f4;
const MUTED: u32 = 0x6c7086;
const ALERT: u32 = 0xf38ba8;
const SUCCESS: u32 = 0xa6e3a1;
const ACCENT: u32 = 0x89b4fa;
const BUTTON: u32 = 0x313244;
const ON_PRIMARY: u32 = 0x1e1e2e;

fn section_name(section: Section) -> &'static str {
    match section {
        Section::Keymap => "Keymap",
        Section::Combos => "Combos",
        Section::TapDance => "Tap dance",
        Section::KeyOverrides => "Key overrides",
        Section::AltRepeatKeys => "Alt repeat keys",
        Section::Settings => "QMK settings",
        Section::Encoders => "Encoders",
        Section::LayoutOptions => "Layout options",
        Section::Macros => "Macros",
    }
}

fn refusal_title(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::ExclusiveAccess => "Another program holds the keyboard",
        ErrorKind::Unlocked => "The keyboard is unlocked",
        ErrorKind::OtherKeyboard => "This layout is for another keyboard",
        ErrorKind::Incompatible => "This layout does not fit the keyboard",
        ErrorKind::Device => "The keyboard is not available",
        ErrorKind::Read => "Reading the keyboard failed",
        ErrorKind::Refused => "vile cannot write this plan",
        ErrorKind::Changed => "The keyboard or the layout changed since the review",
        ErrorKind::Noop => "Nothing to write",
        ErrorKind::UnlockTimedOut => "The unlock timed out",
        ErrorKind::UnlockFailed => "The unlock did not complete",
        ErrorKind::Journal => "The recovery journal could not be written",
        ErrorKind::LockFailed => "The keyboard did not lock again",
        ErrorKind::NotSynchronized => "The keyboard does not hold the plan",
    }
}

fn recovery_step(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::ExclusiveAccess => "Quit Vial and any other keyboard tool, then review again.",
        ErrorKind::Unlocked => {
            "Vial leaves the keyboard unlocked after it writes a firmware key. Unplug it, plug it back in, then review again."
        }
        ErrorKind::OtherKeyboard => "Choose the keyboard this layout was read from.",
        ErrorKind::Changed => "Review again: vile plans against what the keyboard holds now.",
        ErrorKind::UnlockTimedOut => {
            "Unplug the keyboard and plug it back in before anything else: until then it skips every write and configuration read. Then review again."
        }
        ErrorKind::UnlockFailed => "Unplug the keyboard and plug it back in, then review again.",
        ErrorKind::LockFailed => {
            "Unplug the keyboard and plug it back in before anything else. Keep the journal."
        }
        ErrorKind::NotSynchronized => {
            "Do not retry. Compare with the keyboard to see what it holds; the journal keeps the backup it held before."
        }
        ErrorKind::Incompatible
        | ErrorKind::Device
        | ErrorKind::Read
        | ErrorKind::Refused
        | ErrorKind::Noop
        | ErrorKind::Journal => "",
    }
}

/// True when reviewing again is the way forward.
fn can_review_again(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::ExclusiveAccess
            | ErrorKind::Unlocked
            | ErrorKind::Changed
            | ErrorKind::Device
            | ErrorKind::Read
            | ErrorKind::UnlockTimedOut
            | ErrorKind::UnlockFailed
    )
}

fn counts_text(c: Counts) -> String {
    let unlocks = if c.unlocks > 0 {
        format!(", {} unlock commands", c.unlocks)
    } else {
        String::new()
    };
    format!("{} reads, {} writes{}", c.reads, c.writes, unlocks)
}

/// The Done phase's outcome, built as `apply.ts` / the Svelte `outcome` derived does.
fn verdict_outcome(v: &Verdict) -> Option<ApplyError> {
    let journal = v.journal.display();
    if let Some(lock) = &v.lock_error {
        return Some(ApplyError {
            kind: ErrorKind::LockFailed,
            message: format!(
                "the keyboard did not lock again ({lock}); replug it before anything else. Keep {journal}: it holds what the keyboard held before this write"
            ),
            counts: Some(v.counts),
            journal: Some(v.journal.clone()),
        });
    }
    if !v.synchronized {
        return Some(ApplyError {
            kind: ErrorKind::NotSynchronized,
            message: format!(
                "not synchronized; do not retry. Keep {journal}: it holds what the keyboard held before this write"
            ),
            counts: Some(v.counts),
            journal: Some(v.journal.clone()),
        });
    }
    None
}

/// The step total: the last verified entry's total, 0 before any.
fn run_total(run: &Run) -> usize {
    run.verified
        .last()
        .map_or(run.planned, |(_, total, _)| *total)
}

fn unlock_fraction(run: &Run) -> f32 {
    if run.unlocked {
        return 1.0;
    }
    let (counter, max) = run.poll.unwrap_or((0, 0));
    if max == 0 {
        0.0
    } else {
        max.saturating_sub(counter) as f32 / max as f32
    }
}

fn seconds_left(run: &Run) -> u64 {
    match (&run.hold, run.hold_started) {
        (Some((_, _, timeout_s)), Some(started)) if !run.unlocked => {
            let left = *timeout_s as f64 - started.elapsed().as_secs_f64();
            left.ceil().max(0.0) as u64
        }
        _ => 0,
    }
}

/// Changes grouped by section, in the order the review lists them.
fn group_changes(changes: &[Change]) -> Vec<(Option<Section>, Vec<&Change>)> {
    let mut groups: Vec<(Option<Section>, Vec<&Change>)> = Vec::new();
    for c in changes {
        match groups.iter().position(|(s, _)| *s == c.section) {
            Some(i) => groups[i].1.push(c),
            None => groups.push((c.section, vec![c])),
        }
    }
    groups
}

/// A click handler that runs only when `enabled`.
fn on_press<F>(
    button: Stateful<Div>,
    enabled: bool,
    cx: &mut Context<ApplySheet>,
    action: F,
) -> Stateful<Div>
where
    F: Fn(&mut ApplySheet, &mut Context<ApplySheet>) + 'static,
{
    if !enabled {
        return button;
    }
    button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| action(this, cx)))
}

fn button(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    primary: bool,
    enabled: bool,
) -> Stateful<Div> {
    let label: gpui::SharedString = label.into();
    let base = div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .px_3()
        .py_1()
        .rounded_md()
        .bg(rgb(if primary { ACCENT } else { BUTTON }))
        .when(primary, |d| d.text_color(rgb(ON_PRIMARY)));
    let base = if enabled {
        base.cursor_pointer()
    } else {
        base.opacity(0.4)
    };
    base.child(label)
}

fn progress(id: &'static str, label: &'static str, fraction: f32) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::ProgressIndicator)
        .aria_label(label)
        .h(px(6.))
        .w_full()
        .rounded_full()
        .bg(rgb(BUTTON))
        .child(
            div()
                .h_full()
                .rounded_full()
                .bg(rgb(ACCENT))
                .w(relative(fraction.clamp(0.0, 1.0))),
        )
}

/// A refusal or failure box. `with_step` adds the recovery sentence.
fn failure_box(kind: ErrorKind, message: String, with_step: bool) -> Stateful<Div> {
    let mut block = div()
        .id(("role", 1usize))
        .role(Role::Alert)
        .flex()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded_md()
        .border_1()
        .border_color(rgb(ALERT))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .child(refusal_title(kind)),
        )
        .child(div().font_family("Menlo").text_xs().child(message));
    let step = recovery_step(kind);
    if with_step && !step.is_empty() {
        block = block.child(step);
    }
    block
}

fn unlock_callout(u: &vile_apply::UnlockNote) -> Stateful<Div> {
    div()
        .id(("role", 2usize)).role(Role::Note)
        .flex()
        .flex_col()
        .gap_1()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(rgb(ACCENT))
        .child(div().font_weight(FontWeight::BOLD).child("Needs the unlock keys."))
        .child(format!(
            "{} change(s) write the macro buffer or a firmware or reset keycode ({}). After you approve, hold {} for about {} s; vile writes, then locks the keyboard again. Holding a key may type its character.",
            u.steps.len(),
            u.steps.join(", "),
            u.keys_text,
            u.seconds
        ))
}

fn change_row(i: usize, c: &Change) -> Stateful<Div> {
    div()
        .id(("change", i))
        .flex()
        .flex_wrap()
        .gap_2()
        .when(c.unlock, |d| d.text_color(rgb(ACCENT)))
        .child(div().text_color(rgb(MUTED)).child(c.field.clone()))
        .child(div().child(c.from.clone()))
        .child(div().text_color(rgb(MUTED)).child("→"))
        .child(div().child(c.to.clone()))
}

fn step_row(done: bool, alert: bool, body: impl IntoElement) -> Div {
    let color = if alert {
        ALERT
    } else if done {
        MUTED
    } else {
        TEXT
    };
    div()
        .flex()
        .gap_1()
        .text_color(rgb(color))
        .child(if done { "✓ " } else { "• " })
        .child(div().flex_1().child(body))
}

fn hold_block(run: &Run, keys: &[UnlockKey], text: &str) -> AnyElement {
    let keys_text = keys
        .iter()
        .map(|k| format!("r{}c{}", k.row, k.col))
        .collect::<Vec<_>>()
        .join(" + ");
    let (counter, max) = run.poll.unwrap_or((0, 0));
    let polls = if max > 0 {
        format!("{counter} of {max} polls left")
    } else {
        "Waiting for the keys".to_string()
    };
    let mut block = div()
        .id(("role", 3usize))
        .role(Role::Alert)
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .child(format!("Hold {keys_text} now")),
        )
        .child(div().text_color(rgb(MUTED)).child(format!(
            "{text}. Keep holding until vile says it is unlocked."
        )));
    if run.released {
        block = block.child(
            div()
                .text_color(rgb(ALERT))
                .child("The keys were released: hold them again."),
        );
    }
    block
        .child(progress(
            "unlock-progress",
            "Unlock progress",
            unlock_fraction(run),
        ))
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(format!("{polls} · gives up in {} s", seconds_left(run))),
        )
        .into_any_element()
}

fn reviewing_view() -> AnyElement {
    div()
        .id(("role", 4usize))
        .role(Role::Status)
        .text_color(rgb(MUTED))
        .child("Reading the keyboard and planning… Nothing is written yet.")
        .into_any_element()
}

fn applying_view(run: &Run) -> AnyElement {
    let total = run_total(run);
    let verified = run.verified.len();
    let mut steps = div().flex().flex_col().gap_2().pl_4();
    let journal_text = match &run.journal {
        Some(dir) => format!("Journal saved: {}", dir.display()),
        None => "Saving the journal…".to_string(),
    };
    steps = steps.child(step_row(run.journal.is_some(), false, journal_text));
    if let Some((keys, text, _)) = &run.hold {
        if run.unlocked {
            steps = steps.child(step_row(true, false, "Unlocked. You can release the keys."));
        } else {
            steps = steps.child(step_row(false, false, hold_block(run, keys, text)));
        }
    }
    if run.hold.is_none() || run.unlocked {
        let done = total > 0 && verified == total;
        let bar = progress(
            "write-progress",
            "Write progress",
            verified as f32 / total.max(1) as f32,
        );
        let body = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(format!(
                "Writing: {verified} of {total} read back as written"
            ))
            .child(bar);
        steps = steps.child(step_row(done, false, body));
    }
    if let Some(locked) = &run.locked {
        steps = match locked {
            Some(err) => steps.child(step_row(false, true, format!("Lock: {err}"))),
            None => steps.child(step_row(
                true,
                false,
                "Locked again: the keyboard reports itself locked.",
            )),
        };
    }
    if run.reading {
        steps = steps.child(step_row(false, false, "Reading the whole keyboard…"));
    }
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(steps)
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child("Don't unplug the keyboard or close vile until this finishes."),
        )
        .into_any_element()
}

fn done_view(v: &Verdict, cx: &mut Context<ApplySheet>) -> AnyElement {
    let outcome = verdict_outcome(v);
    let mut col = div().flex().flex_col().gap_3();
    col = match &outcome {
        Some(o) => col.child(failure_box(o.kind, o.message.clone(), true)),
        None => col.child(
            div()
                .id(("role", 5usize))
                .role(Role::Status)
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(SUCCESS))
                .child("Synchronized: the keyboard holds the intended value."),
        ),
    };
    for line in &v.write {
        col = col.child(div().child(line.clone()));
    }
    if outcome.is_some() {
        let mut results = div()
            .flex()
            .flex_col()
            .gap_0p5()
            .font_family("Menlo")
            .text_xs();
        for f in &v.fields {
            results = results.child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().text_color(rgb(MUTED)).child(f.field.clone()))
                    .child(f.state.clone()),
            );
        }
        for f in &v.unplanned {
            results = results.child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().text_color(rgb(MUTED)).child(f.clone()))
                    .child("changed outside the plan (another writer?)"),
            );
        }
        col = col.child(results);
    }
    col = col.child(div().text_xs().text_color(rgb(MUTED)).child(format!(
        "{} · Journal: {}",
        counts_text(v.counts),
        v.journal.display()
    )));
    let label = if outcome.is_some() {
        "Compare with keyboard"
    } else {
        "Done"
    };
    let actions = div().flex().justify_end().gap_2().child(on_press(
        button("done", label, true, true),
        true,
        cx,
        |this, cx| this.close(cx),
    ));
    col.child(actions).into_any_element()
}

impl ApplySheet {
    fn sections_box(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<Stateful<Div>> = self
            .offered
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let section = s.section;
                let checked = self.chosen.contains(&section);
                div()
                    .id(("section", i))
                    .role(Role::CheckBox)
                    .aria_label(section_name(section))
                    .aria_toggled(if checked {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .flex()
                    .gap_1()
                    .cursor_pointer()
                    .child(if checked { "[x]" } else { "[ ]" })
                    .child(section_name(section))
                    .child(
                        div()
                            .text_color(rgb(MUTED))
                            .child(format!("· {}", s.changes)),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_section(section, cx)
                    }))
            })
            .collect();
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .child(div().text_xs().text_color(rgb(MUTED)).child("Sections"))
            .children(rows)
            .into_any_element()
    }

    fn changes_list(&self, r: &Review, cx: &mut Context<Self>) -> AnyElement {
        let shown = if self.show_all { usize::MAX } else { LIMIT };
        let mut list = div()
            .id("changes")
            .max_h(px(320.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2();
        let mut index = 0usize;
        for (section, changes) in group_changes(&r.changes) {
            let total = changes.len();
            list = list.child(
                div()
                    .flex()
                    .gap_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(section.map_or("Other", section_name))
                    .child(div().text_color(rgb(MUTED)).child(format!("· {total}"))),
            );
            let base = index;
            index += total;
            let mut rows = div()
                .flex()
                .flex_col()
                .gap_0p5()
                .font_family("Menlo")
                .text_xs();
            for (j, c) in changes.into_iter().take(shown).enumerate() {
                rows = rows.child(change_row(base + j, c));
            }
            list = list.child(rows);
        }
        if !self.show_all && r.changes.len() > LIMIT {
            let n = r.changes.len();
            let link = div()
                .id("show-all")
                .role(Role::Button)
                .aria_label(format!("Show all {n}"))
                .text_xs()
                .text_color(rgb(MUTED))
                .underline()
                .cursor_pointer()
                .child(format!("Show all {n}"));
            list = list.child(on_press(link, true, cx, |this, cx| {
                this.show_all = true;
                cx.notify();
            }));
        }
        list.into_any_element()
    }

    fn review_view(&self, r: &Review, cx: &mut Context<Self>) -> AnyElement {
        let can = self.can_approve();
        let mut col = div().flex().flex_col().gap_3().child(
            div()
                .text_color(rgb(MUTED))
                .child("vile writes each change, reads it back, then reads the whole keyboard. Nothing is written until you approve. Close Vial first."),
        );
        if self.offered.len() > 1 {
            col = col.child(self.sections_box(cx));
        }
        if !self.offered.is_empty() && self.chosen.is_empty() {
            col = col.child(
                div()
                    .id(("role", 6usize))
                    .role(Role::Alert)
                    .text_color(rgb(ALERT))
                    .child("Choose at least one section."),
            );
        } else if r.noop {
            col = col.child(
                div()
                    .id(("role", 7usize))
                    .role(Role::Status)
                    .child("The keyboard already holds this layout. Nothing to write."),
            );
        } else {
            col = col.child(self.changes_list(r, cx));
        }
        if r.conflicts > 0 {
            col = col.child(
                div()
                    .id(("role", 8usize))
                    .role(Role::Alert)
                    .text_color(rgb(ALERT))
                    .child(format!(
                        "{} field(s) changed on the keyboard while vile read it. Review again.",
                        r.conflicts
                    )),
            );
        }
        if let Some(u) = &r.unlock {
            col = col.child(unlock_callout(u));
        }
        if let Some(b) = &r.blocked {
            col = col.child(failure_box(b.kind, b.message.clone(), false));
        }
        let digest: String = r.digest.chars().take(12).collect();
        let product = r
            .device
            .product
            .as_deref()
            .filter(|p| !p.is_empty())
            .unwrap_or("keyboard");
        col = col.child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(format!("Plan {digest} · {product} at {}", r.device.path)),
        );
        let n = r.changes.len();
        let label = format!("Write {n} change{}", if n == 1 { "" } else { "s" });
        let actions = div()
            .flex()
            .justify_end()
            .gap_2()
            .child(on_press(
                button("cancel", "Cancel", false, true),
                true,
                cx,
                |this, cx| this.close(cx),
            ))
            .child(on_press(
                button("approve", label, true, can),
                can,
                cx,
                |this, cx| this.approve(cx),
            ));
        col.child(actions).into_any_element()
    }

    fn failed_view(&self, e: &ApplyError, cx: &mut Context<Self>) -> AnyElement {
        let mut col =
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(failure_box(e.kind, e.message.clone(), true));
        if let Some(c) = e.counts {
            col = col.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(format!("Sent before this: {}.", counts_text(c))),
            );
        }
        if let Some(j) = &e.journal {
            col = col.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(format!("Journal: {}", j.display())),
            );
        }
        let mut actions = div().flex().justify_end().gap_2().child(on_press(
            button("close", "Close", false, true),
            true,
            cx,
            |this, cx| this.close(cx),
        ));
        if e.kind == ErrorKind::OtherKeyboard {
            actions = actions.child(on_press(
                button("choose-keyboard", "Choose keyboard", true, true),
                true,
                cx,
                |this, cx| this.close(cx),
            ));
        } else if can_review_again(e.kind) {
            actions = actions.child(on_press(
                button("review-again", "Review again", true, true),
                true,
                cx,
                |this, cx| this.review(cx),
            ));
        }
        col.child(actions).into_any_element()
    }
}

impl ApplySheet {
    /// Key handling shared by every phase: ⌘Enter approves, Esc closes.
    pub fn wrap(
        &self,
        body: impl gpui::IntoElement,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        use gpui::{InteractiveElement, ParentElement, Styled, div, px};
        div()
            .id("apply-sheet")
            .key_context("ApplySheet")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &crate::Approve, _, cx| this.approve(cx)))
            .on_action(cx.listener(|this, _: &crate::Close, _, cx| this.close(cx)))
            .w(px(560.))
            .child(body)
    }
}
