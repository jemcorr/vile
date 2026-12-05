//! The commands that write to a keyboard: `vile device write-key` and
//! `vile device apply`. The flow lives in `vile_apply`, which the desktop
//! app shares; this module prints it.
//!
//! `write-key` writes one keycode to one key, and only on a test layer: a
//! layer whose every other layout key holds `KC_TRNS` and that no keycode,
//! dynamic entry or macro refers to, so nothing can switch to it. `apply`
//! writes the chosen sections of a `.vil` file (keymap, combos, tap dance,
//! key overrides, alt repeat keys, QMK settings), and nothing else from the
//! file.
//!
//! Both refuse an unlocked keyboard. Without `--approve` they read, plan and
//! print the review and the plan digest, and send no write. With
//! `--approve DIGEST` they read again, refuse unless the new plan has that
//! digest, write the recovery journal, send one write per field through
//! `DeviceWriter`, read each field back, read the whole keyboard and reconcile it
//! with the journal. They never retry.
//!
//! A plan that writes or overwrites a firmware or reset keycode needs
//! `apply --unlock`: after the journal, vile asks the user to hold the
//! unlock keys the keyboard names, polls until it unlocks or
//! `vile_device::unlock::TIMEOUT` passes, writes through an unlocked
//! `DeviceWriter`, and locks the keyboard again before the full read,
//! whether the writes finished or not. A timed-out unlock cannot be
//! cancelled by the protocol: the keyboard stays in unlock mode (locked,
//! skipping writes and configuration reads) until it is replugged.
use std::io::Write;
use std::path::PathBuf;

use crate::args::Section;
use anyhow::{Result, anyhow, bail};
use vile_apply::{Progress, UnlockMode};
use vile_device::DeviceBackend;
use vile_device::unlock::COUNTER_MAX;

/// What to write.
pub enum Target {
    /// One key on a test layer.
    Key {
        layer: u8,
        row: u8,
        col: u8,
        code: String,
    },
    /// Sections of a `.vil` file.
    File {
        file: PathBuf,
        sections: Vec<Section>,
    },
    /// The fields an earlier run's journal planned, back to its backup.
    Journal { from: PathBuf },
}

pub struct Request {
    pub path: Option<String>,
    pub target: Target,
    pub journal: PathBuf,
    pub approve: Option<String>,
    /// Unlock the keyboard for firmware and reset keycodes.
    pub unlock: bool,
}

impl From<Section> for vile_apply::Section {
    fn from(section: Section) -> Self {
        match section {
            Section::Keymap => vile_apply::Section::Keymap,
            Section::Combos => vile_apply::Section::Combos,
            Section::TapDance => vile_apply::Section::TapDance,
            Section::KeyOverrides => vile_apply::Section::KeyOverrides,
            Section::AltRepeatKeys => vile_apply::Section::AltRepeatKeys,
            Section::Settings => vile_apply::Section::Settings,
            Section::Encoders => vile_apply::Section::Encoders,
            Section::LayoutOptions => vile_apply::Section::LayoutOptions,
            Section::Macros => vile_apply::Section::Macros,
        }
    }
}

/// Prints one progress event. `file` names the file in the scope line;
/// `last` is the previous unlock counter.
fn progress(out: &mut dyn Write, file: &str, event: Progress, last: &mut u8) -> Result<()> {
    match event {
        Progress::Scope { chosen, skipped } => {
            let chosen: Vec<&str> = chosen.iter().map(|s| s.name()).collect();
            if skipped.is_empty() {
                writeln!(
                    out,
                    "Applying every section of {file}: {}.",
                    chosen.join(", ")
                )?;
            } else {
                writeln!(
                    out,
                    "Applying the {} of {file} only: its {} are not written.",
                    chosen.join(", "),
                    skipped.join(", ")
                )?;
            }
        }
        Progress::Journal { dir } => writeln!(out, "Journal: {}", dir.display())?,
        Progress::Hold {
            text, timeout_s, ..
        } => writeln!(
            out,
            "Hold {text} on the keyboard now, and keep holding them until vile says it is unlocked (vile gives up after {timeout_s} s)."
        )?,
        Progress::Poll { counter, max } => {
            if counter == max && *last < max {
                writeln!(out, "The keys were released: hold them again.")?;
            } else if counter < *last && counter % 10 == 0 && counter > 0 {
                writeln!(out, "Unlocking: {counter} of {max} polls left.")?;
            }
            *last = counter;
        }
        Progress::Unlocked => writeln!(out, "Unlocked. You can release the keys.")?,
        Progress::Locked { error: None } => {
            writeln!(out, "Locked again: the keyboard reports itself locked.")?
        }
        Progress::Locked { error: Some(e) } => writeln!(out, "Lock: {e}")?,
        Progress::Verified { .. } | Progress::Reading => {}
    }
    Ok(())
}

pub fn run(backend: &mut dyn DeviceBackend, req: &Request, out: &mut dyn Write) -> Result<()> {
    writeln!(
        out,
        "Close Vial and any other keyboard tool before writing."
    )?;
    if req.journal.exists() {
        bail!(
            "{} exists; choose a new journal directory",
            req.journal.display()
        );
    }
    if let Target::Journal { from } = &req.target {
        writeln!(
            out,
            "Restoring the fields the journal {} planned to its backup: every other field keeps what the keyboard holds.",
            from.display()
        )?;
    }
    let (target, file) = match &req.target {
        Target::Key {
            layer,
            row,
            col,
            code,
        } => (
            vile_apply::Target::Key {
                layer: *layer,
                row: *row,
                col: *col,
                code: code.clone(),
            },
            String::new(),
        ),
        Target::File { file, sections } => (
            vile_apply::Target::File {
                file: file.clone(),
                sections: sections.iter().map(|&s| s.into()).collect(),
            },
            file.display().to_string(),
        ),
        Target::Journal { from } => (
            vile_apply::Target::Journal { dir: from.clone() },
            from.display().to_string(),
        ),
    };
    let request = vile_apply::Request {
        path: req.path.clone(),
        target,
        unlock: if req.unlock {
            UnlockMode::Required
        } else {
            UnlockMode::Never
        },
    };
    let mut last = COUNTER_MAX;
    let reviewed = vile_apply::review(backend, &request, &mut |event| {
        let _ = progress(out, &file, event, &mut last);
    })
    .map_err(|e| anyhow!(e.message))?;
    let review = reviewed.review();
    writeln!(out, "{}", review.summary)?;
    for change in &review.changes {
        writeln!(out, "{change}")?;
    }
    if review.noop {
        writeln!(out, "Nothing to write: the keyboard already holds it.")?;
        writeln!(out, "{}", review.counts)?;
        return Ok(());
    }
    if let Some(blocked) = &review.blocked {
        bail!("{}", blocked.message);
    }
    if let Some(unlock) = &review.unlock {
        writeln!(
            out,
            "Unlock: {} field(s) write the macro buffer or write or overwrite a firmware or reset keycode ({}), which vile does only on a keyboard it unlocked. With --approve, vile asks you to hold {} until the keyboard unlocks (about {} s), writes, then locks it again.",
            unlock.steps.len(),
            unlock.steps.join(", "),
            unlock.keys_text,
            unlock.seconds
        )?;
    }
    let digest = review.digest.clone();
    writeln!(out, "Plan digest: {digest}")?;
    let Some(approval) = &req.approve else {
        writeln!(
            out,
            "Review the plan above. To write it, run the same command with --approve {digest}"
        )?;
        writeln!(out, "{}", review.counts)?;
        return Ok(());
    };

    let approved = reviewed.approve(approval, &req.journal, &mut |event| {
        let _ = progress(out, &file, event, &mut last);
    });
    let verdict = match approved {
        Ok(verdict) => verdict,
        Err(e) => {
            if let Some(counts) = e.counts {
                writeln!(out, "{counts}")?;
            }
            bail!("{}", e.message);
        }
    };
    for field in &verdict.fields {
        writeln!(out, "{}: {}", field.field, field.state)?;
    }
    for field in &verdict.unplanned {
        writeln!(out, "{field}: changed outside the plan (another writer?)")?;
    }
    for line in &verdict.write {
        writeln!(out, "{line}")?;
    }
    writeln!(out, "{}", verdict.counts)?;
    match verdict.result() {
        Ok(line) => {
            writeln!(out, "{line}")?;
            Ok(())
        }
        Err(e) => bail!(
            "{}. To write back what the keyboard held before: vile device restore --from {}",
            e.message,
            verdict.journal.display()
        ),
    }
}
