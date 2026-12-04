//! The recovery journal: one directory per Apply, in private application
//! data.
//!
//! - `plan.json`: the approved plan, the image the keyboard held before
//!   (the backup) and the intended image. Written and synced before the
//!   first step.
//! - `backup.vil`: the same backup as Vial exports it, when the read can be
//!   exported. Vial can load it without vile.
//! - `events.jsonl`: one synced JSON line per intent and outcome, appended
//!   in order. A last line without a newline is torn: it is reported and not
//!   trusted.
//!
//! The journal holds macro content, because a restore needs it. It is not a
//! log: nothing here prints it.
use crate::image::Image;
use crate::plan::{Approved, Plan};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use vile_device::Snapshot;

/// The journal format version.
pub const JOURNAL_FORMAT: u32 = 1;

const PLAN: &str = "plan.json";
const BACKUP: &str = "backup.vil";
const EVENTS: &str = "events.jsonl";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub format: u32,
    pub plan_digest: String,
    pub plan: Plan,
    /// The keyboard before the first step: the fresh read the plan used.
    pub before: Image,
    /// `before` with every step applied.
    pub intended: Image,
    pub created_unix_ms: u64,
}

/// One journal line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The step is about to be sent. Written before the send.
    Intent { step: usize },
    /// The send failed; the step may or may not have taken effect.
    SendFailed { step: usize, reason: String },
    /// The send succeeded and the read-back holds the new value.
    Verified { step: usize },
    /// The send succeeded but the read-back holds the old value
    /// (echo without write).
    Unchanged { step: usize },
    /// The read-back holds a third value.
    Divergent { step: usize },
    /// The read-back failed.
    ReadFailed { step: usize, reason: String },
    /// Execution stopped; nothing more was sent.
    Stopped { reason: String },
    /// Every step was verified.
    Finished,
}

/// An open journal, ready for events. It exists only after `plan.json` is
/// durable, so holding one proves the backup was written.
#[derive(Debug)]
pub struct Journal {
    dir: PathBuf,
    header: Header,
    events: File,
    written: usize,
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}
#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

/// `before` with every step of `plan` applied.
fn intended(before: &Image, plan: &Plan) -> Image {
    let mut intended = before.clone();
    for step in &plan.steps {
        intended.values.insert(step.op.field, step.op.to.clone());
    }
    intended
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Journal {
    /// Creates the journal for `approved` in the new directory `dir` and
    /// makes the backup durable. `fresh` must be the read the plan was made
    /// from. Refused when `dir` already holds a journal.
    pub fn create(dir: &Path, approved: &Approved, fresh: &Snapshot) -> io::Result<Journal> {
        let plan = approved.plan();
        // A consistent read, decodable or not: a restore plan may start from
        // a macro buffer cut off mid-write. The digest binds it to the plan.
        let before = Image::from_consistent_read(fresh).map_err(|r| invalid(r.to_string()))?;
        if before.digest() != plan.fresh_digest {
            return Err(invalid("the read is not the one the plan was made from"));
        }
        let intended = intended(&before, plan);
        std::fs::create_dir_all(dir)?;
        if dir.join(PLAN).exists() || dir.join(EVENTS).exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} already holds a journal", dir.display()),
            ));
        }
        let header = Header {
            format: JOURNAL_FORMAT,
            plan_digest: approved.digest().to_string(),
            plan: plan.clone(),
            before,
            intended,
            created_unix_ms: now_ms(),
        };
        if let Ok(vil) = fresh.export() {
            vile_core::io::write_atomic(&dir.join(BACKUP), &vil)?;
        }
        let bytes = serde_json::to_vec_pretty(&header).map_err(io::Error::other)?;
        vile_core::io::write_atomic(&dir.join(PLAN), &bytes)?;
        let events = OpenOptions::new()
            .create_new(true)
            .append(true)
            .open(dir.join(EVENTS))?;
        events.sync_all()?;
        sync_dir(dir)?;
        Ok(Journal {
            dir: dir.to_path_buf(),
            header,
            events,
            written: 0,
        })
    }

    /// Appends one event and syncs it before returning.
    pub fn append(&mut self, event: &Event) -> io::Result<()> {
        let mut line = serde_json::to_vec(event).map_err(io::Error::other)?;
        line.push(b'\n');
        self.events.write_all(&line)?;
        self.events.sync_data()?;
        self.written += 1;
        Ok(())
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Events appended through this handle.
    pub fn written(&self) -> usize {
        self.written
    }
}

/// A journal read back from disk, for example after a restart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub header: Header,
    pub events: Vec<Event>,
    /// Bytes after the last newline: a line cut off mid-write.
    pub torn: Option<usize>,
}

impl Record {
    /// Steps with an intent and no outcome: they may have been sent.
    pub fn in_flight(&self) -> Vec<usize> {
        let mut open = Vec::new();
        for event in &self.events {
            match event {
                Event::Intent { step } => open.push(*step),
                Event::SendFailed { step, .. }
                | Event::Verified { step }
                | Event::Unchanged { step }
                | Event::Divergent { step }
                | Event::ReadFailed { step, .. } => open.retain(|s| s != step),
                Event::Stopped { .. } | Event::Finished => {}
            }
        }
        open
    }

    /// True when the journal ends with `Finished`.
    pub fn finished(&self) -> bool {
        self.events.last() == Some(&Event::Finished)
    }
}

/// Reads a journal. A complete line that does not parse, a plan whose digest
/// does not match the header, or a backup that is not the plan's fresh read
/// is an error; a torn last line is not.
pub fn load(dir: &Path) -> io::Result<Record> {
    let header: Header =
        serde_json::from_slice(&std::fs::read(dir.join(PLAN))?).map_err(io::Error::other)?;
    if header.format != JOURNAL_FORMAT {
        return Err(invalid(format!(
            "journal format {} is not {JOURNAL_FORMAT}",
            header.format
        )));
    }
    if header.plan.digest() != header.plan_digest {
        return Err(invalid("the journal's plan does not match its digest"));
    }
    if header.before.digest() != header.plan.fresh_digest
        || header.intended != intended(&header.before, &header.plan)
    {
        return Err(invalid("the journal's backup does not match its plan"));
    }
    let bytes = std::fs::read(dir.join(EVENTS))?;
    let (complete, torn) = match bytes.iter().rposition(|b| *b == b'\n') {
        Some(end) => (&bytes[..=end], bytes.len() - end - 1),
        None => (&bytes[..0], bytes.len()),
    };
    let mut events = Vec::new();
    for (n, line) in complete.split(|b| *b == b'\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        events.push(
            serde_json::from_slice(line)
                .map_err(|e| invalid(format!("journal line {}: {e}", n + 1)))?,
        );
    }
    Ok(Record {
        header,
        events,
        torn: (torn > 0).then_some(torn),
    })
}
