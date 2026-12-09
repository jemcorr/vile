//! Apply sheet texts and the progress fold, from `app/src/lib/apply.ts`, the
//! outcome and count texts of `app/src/components/ApplySheet.svelte`, and the
//! pure parts of the desktop sheet's fold.

use std::path::PathBuf;
use std::time::Instant;

use vile_apply::{ApplyError, Change, Counts, ErrorKind, Progress, Section, UnlockKey, Verdict};
use vile_session::DeviceDto;

pub use crate::guards::WRITE_RUNNING_TEXT;

/// The sheet's name for a section (`SECTION_NAMES` in `apply.ts`).
pub fn section_name(section: Section) -> &'static str {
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

/// The listed keyboard to use: the one at `path`, else the only one with `uid`
/// (macOS gives a replugged keyboard a new path). `None` when neither is listed.
pub fn find_keyboard<'a>(
    devices: &'a [DeviceDto],
    path: &str,
    uid: Option<&str>,
) -> Option<&'a DeviceDto> {
    if let Some(at_path) = devices.iter().find(|d| d.path == path) {
        return Some(at_path);
    }
    let uid = uid?;
    let mut same = devices.iter().filter(|d| d.uid.as_deref() == Some(uid));
    let first = same.next()?;
    match same.next() {
        None => Some(first),
        Some(_) => None,
    }
}

/// A rejection as an `ApplyError`: a typed rejection is kept as it is, and
/// any other text is a device error. (The string branch of `errorText` is the
/// identity, so the text is used as it is.)
pub fn as_apply_error(rejection: Result<ApplyError, String>) -> ApplyError {
    match rejection {
        Ok(error) => error,
        Err(message) => ApplyError::new(ErrorKind::Device, message),
    }
}

/// The heading of a refusal or failure.
pub fn refusal_title(kind: ErrorKind) -> &'static str {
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

/// What to do next, in one sentence; empty when the message says it.
pub fn recovery_step(kind: ErrorKind) -> &'static str {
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
pub fn can_review_again(kind: ErrorKind) -> bool {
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

/// The sheet's count line, as `ApplySheet.svelte` writes it.
pub fn counts_text(counts: Counts) -> String {
    let unlocks = if counts.unlocks > 0 {
        format!(", {} unlock commands", counts.unlocks)
    } else {
        String::new()
    };
    format!(
        "{} reads, {} writes{}",
        counts.reads, counts.writes, unlocks
    )
}

/// The Done phase's outcome, as the `outcome` derived of `ApplySheet.svelte`
/// builds it. `None` when the write is synchronized and locked again.
pub fn verdict_outcome(verdict: &Verdict) -> Option<ApplyError> {
    let journal = verdict.journal.display();
    if let Some(lock) = &verdict.lock_error {
        return Some(ApplyError {
            kind: ErrorKind::LockFailed,
            message: format!(
                "the keyboard did not lock again ({lock}); replug it before anything else. Keep {journal}: it holds what the keyboard held before this write"
            ),
            counts: Some(verdict.counts),
            journal: Some(verdict.journal.clone()),
        });
    }
    if !verdict.synchronized {
        return Some(ApplyError {
            kind: ErrorKind::NotSynchronized,
            message: format!(
                "not synchronized; do not retry. Keep {journal}: it holds what the keyboard held before this write"
            ),
            counts: Some(verdict.counts),
            journal: Some(verdict.journal.clone()),
        });
    }
    None
}

/// The unlock hold: keys to press, the instruction text, and the timeout in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Hold {
    pub keys: Vec<UnlockKey>,
    pub text: String,
    pub timeout_s: u64,
}

/// The run as the sheet shows it, folded from `Progress` events.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run {
    pub journal: Option<PathBuf>,
    pub hold: Option<Hold>,
    /// When the Hold event arrived, for the "gives up in N s" countdown.
    pub hold_started: Option<Instant>,
    /// Polls left; equals `max` before the count starts and after a release.
    pub counter: u8,
    pub max: u8,
    /// The keys were let go before the keyboard unlocked.
    pub released: bool,
    pub unlocked: bool,
    /// Fields written and read back, in order.
    pub verified: Vec<String>,
    /// Planned steps, from the review; Verified events refine it.
    pub total: usize,
    /// The lock command after the writes, with its error (`None` inside: locked).
    pub locked: Option<Option<String>>,
    pub reading: bool,
}

impl Run {
    /// A run that has not started, with `total` planned steps.
    pub fn new(total: usize) -> Run {
        Run {
            total,
            ..Run::default()
        }
    }

    /// Folds one progress event into the run (`foldProgress` in `apply.ts`).
    pub fn fold(&mut self, event: Progress) {
        match event {
            Progress::Scope { .. } => {}
            Progress::Journal { dir } => self.journal = Some(dir),
            Progress::Hold {
                keys,
                text,
                timeout_s,
            } => {
                self.hold = Some(Hold {
                    keys,
                    text,
                    timeout_s,
                });
                self.hold_started = Some(Instant::now());
            }
            Progress::Poll { counter, max } => {
                self.released = counter == max && self.max > 0 && self.counter < max;
                self.counter = counter;
                self.max = max;
            }
            Progress::Unlocked => {
                self.unlocked = true;
                self.released = false;
            }
            Progress::Verified { total, field, .. } => {
                self.verified.push(field);
                self.total = total;
            }
            Progress::Locked { error } => self.locked = Some(error),
            Progress::Reading => self.reading = true,
        }
    }
}

/// Unlock progress from 0 to 1.
pub fn unlock_fraction(run: &Run) -> f64 {
    if run.unlocked {
        return 1.0;
    }
    if run.max == 0 {
        return 0.0;
    }
    (f64::from(run.max) - f64::from(run.counter)) / f64::from(run.max)
}

/// Changes of one section, or of no section (`None`).
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeGroup<'a> {
    pub section: Option<Section>,
    pub changes: Vec<&'a Change>,
}

/// Changes grouped by section, in the order the review lists sections.
pub fn changes_by_section(changes: &[Change]) -> Vec<ChangeGroup<'_>> {
    let mut groups: Vec<ChangeGroup<'_>> = Vec::new();
    for change in changes {
        match groups.iter().position(|g| g.section == change.section) {
            Some(i) => groups[i].changes.push(change),
            None => groups.push(ChangeGroup {
                section: change.section,
                changes: vec![change],
            }),
        }
    }
    groups
}
