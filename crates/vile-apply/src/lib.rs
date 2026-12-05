//! The one apply flow, shared by `vile device write-key`, `vile device
//! apply` and the desktop app.
//!
//! [`review`] reads the keyboard twice (a baseline, then a fresh read to
//! plan against), stages the target, plans, and returns the review: the
//! plan's summary, one [`Change`] per step, the writer's refusals, the
//! unlock note and the plan digest. It sends no write. A review that is
//! neither a no-op nor blocked can be approved with [`Reviewed::approve`]
//! and the digest the user saw: it refuses another digest, writes the
//! recovery journal, unlocks the keyboard when a step needs it, sends one
//! write per field through `DeviceWriter`, reads each field back, locks the
//! keyboard again, reads the whole keyboard and reconciles it with the
//! journal. It never retries.
//!
//! An approval always follows its own review in the same call chain: the
//! CLI runs both in one process with `--approve`, and the app reviews
//! again inside its approve command. So the digest always binds the fresh
//! read the writes are planned against.
//!
//! A timed-out unlock cannot be cancelled by the protocol: the keyboard
//! stays in unlock mode (locked, skipping writes and configuration reads)
//! until it is replugged.
pub mod backend;
mod describe;
mod stage;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use vile_core::{Document, Keycode, Slot};
use vile_device::unlock::{self, COUNTER_MAX, POLL_INTERVAL, TIMEOUT};
use vile_device::write::{ReadWrite, WriteRequest, WriteTransport};
use vile_device::{
    Connection, DeviceBackend, DeviceDescriptor, ReadLimits, ReadRequest, ReadTransport, Snapshot,
    TransportError, read_snapshot, select,
};
use vile_plan::{
    DeviceWriter, Field, Image, Journal, Outcome, Plan, Shape, Staged, StepTarget, Value,
    check_unlocked, execute, load, op_needs_unlock, plan, reconcile, show, write_request,
};

pub use describe::{key_label, keys_text};
pub use stage::{Section, check_test_layer, with_sections};

/// The error and its sources, as anyhow's `{:#}` prints them.
pub(crate) fn chain(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut source = e.source();
    while let Some(s) = source {
        text.push_str(": ");
        text.push_str(&s.to_string());
        source = s.source();
    }
    text
}

/// What to write.
#[derive(Debug, Clone)]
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
    /// Every field the run journaled in `dir` planned, back to the value its
    /// backup holds; other fields keep what the keyboard holds.
    Journal { dir: PathBuf },
    /// Sections of a document in memory (the app's open layout), named
    /// `label` in messages.
    Document {
        doc: Box<Document>,
        label: String,
        sections: Vec<Section>,
    },
}

/// When to unlock the keyboard for firmware and reset keycodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockMode {
    /// Never: a plan with a firmware keycode is refused.
    Never,
    /// Unlock, and refuse a plan without a firmware keycode (`--unlock`).
    Required,
    /// Unlock exactly when the plan has a firmware keycode (the app).
    Auto,
}

#[derive(Debug, Clone)]
pub struct Request {
    /// The listed interface; `None` picks the only keyboard.
    pub path: Option<String>,
    pub target: Target,
    pub unlock: UnlockMode,
}

/// What went through the writer: reads, writes, and unlock commands
/// (start, poll, lock).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub reads: usize,
    pub writes: usize,
    pub unlocks: usize,
}

impl std::fmt::Display for Counts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Counts {
            reads,
            writes,
            unlocks,
        } = *self;
        if unlocks == 0 {
            write!(
                f,
                "{} request(s) sent: {reads} read(s), {writes} write(s).",
                reads + writes
            )
        } else {
            write!(
                f,
                "{} request(s) sent: {reads} read(s), {writes} write(s), {unlocks} unlock command(s).",
                reads + writes + unlocks
            )
        }
    }
}

/// Why an apply stopped, for the refusal and recovery screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// Another program (Vial) holds the keyboard exclusively.
    ExclusiveAccess,
    /// The keyboard is unlocked (Vial leaves it so): replug it.
    Unlocked,
    /// The layout is of another keyboard (UID).
    OtherKeyboard,
    /// The layout cannot apply to this keyboard: protocol, layers, matrix,
    /// a missing section.
    Incompatible,
    /// No keyboard, several keyboards, or one that cannot be opened.
    Device,
    /// A read failed or was not a complete, consistent baseline.
    Read,
    /// The writer refuses a step, or the request is not allowed.
    Refused,
    /// The keyboard or the plan changed since the review.
    Changed,
    /// Nothing to write.
    Noop,
    /// The unlock timed out: the keyboard stays in unlock mode until it is
    /// replugged.
    UnlockTimedOut,
    /// The unlock did not complete for another reason.
    UnlockFailed,
    /// The recovery journal could not be written.
    Journal,
    /// The keyboard did not lock again after the writes.
    LockFailed,
    /// The full read after the writes does not hold the plan: reconcile
    /// with the journal, do not retry.
    NotSynchronized,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApplyError {
    pub kind: ErrorKind,
    /// The CLI's message, word for word.
    pub message: String,
    /// What was sent before the error, when the CLI prints it.
    pub counts: Option<Counts>,
    /// The journal of this run, when one was written.
    pub journal: Option<PathBuf>,
}

impl ApplyError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> ApplyError {
        ApplyError {
            kind,
            message: message.into(),
            counts: None,
            journal: None,
        }
    }

    fn with_counts(mut self, counts: Counts) -> ApplyError {
        self.counts = Some(counts);
        self
    }

    fn with_journal(mut self, journal: &Path) -> ApplyError {
        self.journal = Some(journal.to_path_buf());
        self
    }
}

/// The error of a run that stopped before its full read, with what was sent
/// and the journal. A failed lock outranks the stop: the keyboard may still
/// be unlocked.
fn stopped(e: ApplyError, lock_error: Option<&str>, counts: Counts, journal: &Path) -> ApplyError {
    let e = e.with_counts(counts).with_journal(journal);
    match lock_error {
        Some(lock) => ApplyError {
            kind: ErrorKind::LockFailed,
            message: format!(
                "{}; the keyboard did not lock again ({lock}): replug it before anything else",
                e.message
            ),
            ..e
        },
        None => e,
    }
}

impl std::fmt::Display for ApplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApplyError {}

/// A key to hold for the unlock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlockKey {
    pub row: u8,
    pub col: u8,
    /// `r0c0 (KC_TAB on layer 0)`.
    pub label: String,
}

/// What an apply reports while it runs, in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "event",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Progress {
    /// Review: the sections written, and what is not written.
    Scope {
        chosen: Vec<Section>,
        skipped: Vec<String>,
    },
    /// Approve: the journal is durable.
    Journal { dir: PathBuf },
    /// Approve: hold these keys now; vile gives up after `timeout_s`.
    Hold {
        keys: Vec<UnlockKey>,
        text: String,
        timeout_s: u64,
    },
    /// Approve: one unlock poll; `counter` polls are left of `max`, and
    /// `max` again means the keys were released.
    Poll { counter: u8, max: u8 },
    /// Approve: the keyboard is unlocked; the keys can be released.
    Unlocked,
    /// Approve: step `index` of `total` was written and read back.
    Verified {
        index: usize,
        total: usize,
        field: String,
    },
    /// Approve: the lock command after the writes, with its error.
    Locked { error: Option<String> },
    /// Approve: the full read after the writes has started.
    Reading,
}

/// One planned step as review text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub field: String,
    pub section: Option<Section>,
    pub from: String,
    pub to: String,
    /// A keycode (`from -> to`), not an entry or setting (`from  =>  to`).
    pub keycode: bool,
    /// The step writes or overwrites a firmware or reset keycode.
    pub unlock: bool,
}

impl std::fmt::Display for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.keycode {
            write!(f, "Change: {}: {} -> {}", self.field, self.from, self.to)
        } else {
            write!(f, "Change: {}: {}  =>  {}", self.field, self.from, self.to)
        }
    }
}

/// Steps per section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionChanges {
    pub section: Section,
    pub changes: usize,
}

/// The unlock a plan needs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlockNote {
    /// The fields of the steps that need it, each once.
    pub steps: Vec<String>,
    pub keys: Vec<UnlockKey>,
    /// The keys as one phrase: `r0c0 (...) and r0c1 (...)`.
    pub keys_text: String,
    /// About how long the keys must be held.
    pub seconds: f32,
    /// When vile gives up.
    pub timeout_s: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub device: DeviceDescriptor,
    /// The plan's own summary (`Plan::review`).
    pub summary: String,
    pub changes: Vec<Change>,
    pub sections: Vec<SectionChanges>,
    /// The keyboard already holds the target.
    pub noop: bool,
    /// Fields the keyboard and the layout changed differently between the
    /// two reads: the plan cannot be approved until they are decided.
    pub conflicts: usize,
    /// Why this plan cannot be approved, when it cannot.
    pub blocked: Option<ApplyError>,
    pub unlock: Option<UnlockNote>,
    pub digest: String,
    /// Requests sent by the review.
    pub counts: Counts,
}

/// How a planned field reads after the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldResult {
    pub field: String,
    /// `verified`, `unchanged`, `divergent: VALUE` or `unknown("REASON")`.
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    pub fields: Vec<FieldResult>,
    /// Fields outside the plan that changed: another writer?
    pub unplanned: Vec<String>,
    pub outcome: Outcome,
    /// The `Write: ...` line, and for a stopped run whose full read holds
    /// the plan, the line after it.
    pub write: Vec<String>,
    /// vile unlocked the keyboard and sent the lock command.
    pub relocked: bool,
    /// The lock command failed.
    pub lock_error: Option<String>,
    /// Every planned field holds its intended value and nothing else moved.
    pub synchronized: bool,
    pub journal: PathBuf,
    pub counts: Counts,
}

impl Verdict {
    /// The final line, or the error the CLI exits with.
    pub fn result(&self) -> Result<String, ApplyError> {
        let journal = self.journal.display();
        if let Some(e) = &self.lock_error {
            return Err(ApplyError::new(
                ErrorKind::LockFailed,
                format!(
                    "the keyboard did not lock again ({e}); replug it before anything else. Keep {journal}: it holds what the keyboard held before this write"
                ),
            )
            .with_journal(&self.journal));
        }
        if self.synchronized {
            Ok("Synchronized: the keyboard holds the intended value.".into())
        } else {
            Err(ApplyError::new(
                ErrorKind::NotSynchronized,
                format!(
                    "not synchronized; do not retry. Keep {journal}: it holds what the keyboard held before this write"
                ),
            )
            .with_journal(&self.journal))
        }
    }
}

/// Why a layout options write stopped, when the keyboard kept only the
/// low bytes of the value: the firmware stores
/// `VIA_EEPROM_LAYOUT_OPTIONS_SIZE` bytes (1 unless the keymap sets it), and
/// the protocol does not report that size, so vile learns it only from the
/// read-back. Some definitions use more bits than their firmware stores.
fn options_truncated(
    field: Field,
    from: &Value,
    to: &Value,
    stop: &vile_plan::Stop,
) -> Option<String> {
    let (Field::LayoutOptions, Value::Options(to)) = (field, to) else {
        return None;
    };
    let got = match stop {
        vile_plan::Stop::EchoWithoutWrite => match from {
            Value::Options(v) => *v,
            _ => return None,
        },
        vile_plan::Stop::Divergent(Value::Options(v)) => *v,
        _ => return None,
    };
    let bytes = (1..4u32).find(|n| to & ((1u32 << (8 * n)) - 1) == got && to >> (8 * n) != 0)?;
    Some(format!(
        "The keyboard stored only the low {bytes} byte(s) of the layout options (0x{got:x} of 0x{to:x}): its firmware cannot keep options above bit {}. Keeping them needs firmware built with a larger VIA_EEPROM_LAYOUT_OPTIONS_SIZE.",
        8 * bytes - 1
    ))
}

/// Counts what goes through the writer.
struct Counted<T> {
    inner: T,
    counts: Counts,
}

impl<T: ReadTransport> ReadTransport for Counted<T> {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
        self.counts.reads += 1;
        self.inner.exchange(request)
    }
}

impl<T: WriteTransport> WriteTransport for Counted<T> {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError> {
        if request.unlock().is_some() {
            self.counts.unlocks += 1;
        } else {
            self.counts.writes += 1;
        }
        self.inner.write(request)
    }

    fn wait(&mut self, duration: std::time::Duration) {
        self.inner.wait(duration)
    }
}

type Io = Counted<Box<dyn ReadWrite>>;

fn read(io: &mut Io, connection: &Connection) -> Result<Snapshot, ApplyError> {
    let snapshot = read_snapshot(io, connection.clone(), ReadLimits::default()).map_err(|e| {
        ApplyError::new(ErrorKind::Read, format!("reading the keyboard failed: {e}"))
    })?;
    if !snapshot.is_baseline() {
        return Err(ApplyError::new(
            ErrorKind::Read,
            "the read is not a complete, consistent baseline; nothing was written",
        ));
    }
    check_locked(&snapshot)?;
    Ok(snapshot)
}

/// Refuses an unlocked keyboard. Vial leaves the keyboard unlocked after it
/// writes a firmware or reset keycode, until it is replugged; vile uses
/// only an unlock it made itself.
pub fn check_locked(snapshot: &Snapshot) -> Result<(), ApplyError> {
    match snapshot.capabilities.unlock.present() {
        Some(status) if !status.unlocked => Ok(()),
        Some(_) => Err(ApplyError::new(
            ErrorKind::Unlocked,
            "the keyboard is unlocked (Vial leaves it unlocked); replug it to relock it, then run again. Nothing was written",
        )),
        None => Err(ApplyError::new(
            ErrorKind::Refused,
            "the keyboard did not report its lock state; nothing was written",
        )),
    }
}

/// An open error that says another program holds the keyboard.
fn open_error(message: String) -> ApplyError {
    let kind = if message.contains("holds the keyboard exclusively") {
        ErrorKind::ExclusiveAccess
    } else {
        ErrorKind::Device
    };
    ApplyError::new(kind, message)
}

/// The keyboard's document as read, from an exported snapshot.
fn document_of(snapshot: &Snapshot) -> Result<Document, ApplyError> {
    let exported = snapshot
        .export()
        .map_err(|e| ApplyError::new(ErrorKind::Read, e.to_string()))?;
    Ok(Document::from_vil_bytes(&exported)
        .map_err(|e| ApplyError::new(ErrorKind::Read, format!("{e:?}")))?
        .0)
}

fn sorted(sections: &[Section]) -> Vec<Section> {
    let mut sections = sections.to_vec();
    sections.sort();
    sections.dedup();
    sections
}

fn scope(sections: &[Section]) -> Progress {
    let skipped: Vec<String> = Section::ALL
        .iter()
        .filter(|s| !sections.contains(s))
        .map(|s| s.name().to_string())
        .collect();
    Progress::Scope {
        chosen: sections.to_vec(),
        skipped,
    }
}

fn plan_error(e: vile_plan::PlanError) -> ApplyError {
    let kind = match e {
        vile_plan::PlanError::Snapshot(_) => ErrorKind::Read,
        vile_plan::PlanError::DeviceChanged(_) => ErrorKind::Changed,
        vile_plan::PlanError::Staged(_) => ErrorKind::Incompatible,
    };
    ApplyError::new(kind, format!("no plan: {e}"))
}

/// The keyboard's document, a fresh read and the plan for a file, document
/// or key target.
fn staged_plan(
    io: &mut Io,
    connection: &Connection,
    req: &Request,
    progress: &mut dyn FnMut(Progress),
) -> Result<(Document, Snapshot, Plan), ApplyError> {
    let baseline = read(io, connection)?;
    let doc = document_of(&baseline)?;
    let staged = match &req.target {
        Target::Key {
            layer,
            row,
            col,
            code,
        } => {
            let (l, r, c) = (usize::from(*layer), usize::from(*row), usize::from(*col));
            check_test_layer(&doc, l, r, c)?;
            let code: Keycode = doc
                .catalog()
                .parse(code)
                .map_err(|e| ApplyError::new(ErrorKind::Refused, format!("{code}: {e:?}")))?;
            let mut staged = doc.clone();
            staged.layout[l][r][c] = Slot::Key(code);
            staged
        }
        Target::File { file, sections } => {
            let sections = sorted(sections);
            let (theirs, _) = Document::load(file).map_err(|e| {
                ApplyError::new(
                    ErrorKind::Incompatible,
                    format!("cannot load {}: {e:?}", file.display()),
                )
            })?;
            let staged = with_sections(&doc, &theirs, &file.display().to_string(), &sections)?;
            progress(scope(&sections));
            staged
        }
        Target::Journal { .. } => unreachable!("planned by restore_plan"),
        Target::Document {
            doc: theirs,
            label,
            sections,
        } => {
            let sections = sorted(sections);
            let staged = with_sections(&doc, theirs, label, &sections)?;
            progress(scope(&sections));
            staged
        }
    };
    let fresh = read(io, connection)?;
    let planned = plan(
        &baseline,
        Staged::Document(&staged),
        &fresh,
        &BTreeMap::new(),
    )
    .map_err(plan_error)?;
    Ok((doc, fresh, planned))
}

/// The plan that writes back, from the journal in `dir`, every field its
/// run planned, against a consistent read that need not decode (a macro
/// buffer cut off mid-write does not). The document for review text is
/// the journal's `backup.vil`, else the read's.
fn restore_plan(
    io: &mut Io,
    connection: &Connection,
    dir: &Path,
) -> Result<(Document, Snapshot, Plan), ApplyError> {
    let record = load(dir).map_err(|e| {
        ApplyError::new(
            ErrorKind::Journal,
            format!(
                "cannot read the journal in {}: {}",
                dir.display(),
                chain(&e)
            ),
        )
    })?;
    let fresh = read_snapshot(io, connection.clone(), ReadLimits::default()).map_err(|e| {
        ApplyError::new(ErrorKind::Read, format!("reading the keyboard failed: {e}"))
    })?;
    if !fresh.consistent {
        return Err(ApplyError::new(
            ErrorKind::Read,
            "the keyboard changed between the two passes of the read; nothing was written",
        ));
    }
    check_locked(&fresh)?;
    let doc = match Document::load(&dir.join("backup.vil")) {
        Ok((doc, _)) => doc,
        Err(_) => document_of(&fresh)?,
    };
    let planned = vile_plan::restore(&record, &fresh).map_err(plan_error)?;
    Ok((doc, fresh, planned))
}

/// A review that can be approved: the open writer, both reads and the plan.
pub struct Reviewed {
    review: Review,
    io: Io,
    connection: Connection,
    doc: Document,
    fresh: Snapshot,
    planned: Plan,
    shape: Option<Shape>,
    unlock: bool,
}

/// Reads, stages and plans `req` on the keyboard it names, and reviews the
/// plan. Sends no write. `progress` receives [`Progress::Scope`] for a
/// file or document target, after the baseline read.
pub fn review(
    backend: &mut dyn DeviceBackend,
    req: &Request,
    progress: &mut dyn FnMut(Progress),
) -> Result<Reviewed, ApplyError> {
    let devices = backend
        .list()
        .map_err(|e| ApplyError::new(ErrorKind::Device, e))?;
    let device = select(&devices, req.path.as_deref())
        .map_err(|e| ApplyError::new(ErrorKind::Device, e))?
        .clone();
    let connection = device.connection(backend.name());
    let mut io = Counted {
        inner: backend.open_writer(&device.path).map_err(open_error)?,
        counts: Counts::default(),
    };

    // Baseline, then the document the user wants, then a fresh read to
    // plan against.
    let (doc, fresh, planned) = match &req.target {
        Target::Journal { dir } => restore_plan(&mut io, &connection, dir)?,
        _ => staged_plan(&mut io, &connection, req, progress)?,
    };
    let digest = planned.digest();
    let catalog = doc.catalog();
    let changes: Vec<Change> = planned
        .steps
        .iter()
        .map(|step| {
            let field = step.op.field;
            let (from, to) = describe::change(&catalog, &step.op);
            Change {
                field: field.name(),
                section: Section::of(field.domain()),
                from,
                to,
                keycode: matches!(step.op.to, Value::Keycode(_)),
                unlock: op_needs_unlock(&step.op),
            }
        })
        .collect();
    let mut sections: Vec<SectionChanges> = Vec::new();
    for section in changes.iter().filter_map(|c| c.section) {
        match sections.iter_mut().find(|s| s.section == section) {
            Some(s) => s.changes += 1,
            None => sections.push(SectionChanges {
                section,
                changes: 1,
            }),
        }
    }
    sections.sort_by_key(|s| s.section);
    let mut review = Review {
        device,
        summary: planned.review(),
        changes,
        sections,
        noop: planned.is_noop(),
        conflicts: planned.conflicts.len(),
        blocked: None,
        unlock: None,
        digest,
        counts: io.counts,
    };
    if review.noop {
        return Ok(Reviewed {
            review,
            io,
            connection,
            doc,
            fresh,
            planned,
            shape: None,
            unlock: false,
        });
    }
    let shape = Image::from_consistent_read(&fresh)
        .map_err(|e| ApplyError::new(ErrorKind::Read, e.to_string()))?
        .shape;
    // The writer's refusals, before anything is approved, journaled or sent.
    // With an unlock, steps that need it are checked for everything else.
    // One name per field: the macro buffer is several steps.
    let mut gated: Vec<String> = Vec::new();
    for step in planned.steps.iter().filter(|s| op_needs_unlock(&s.op)) {
        let name = step.op.field.name();
        if !gated.contains(&name) {
            gated.push(name);
        }
    }
    let unlock = match req.unlock {
        UnlockMode::Never => false,
        UnlockMode::Required => true,
        UnlockMode::Auto => !gated.is_empty(),
    };
    let refusals: Vec<String> = planned
        .steps
        .iter()
        .filter_map(|s| {
            if unlock {
                check_unlocked(&s.op, &shape).err()
            } else {
                write_request(&s.op, &shape).err()
            }
        })
        .map(|r| r.to_string())
        .collect();
    if !refusals.is_empty() {
        review.blocked = Some(ApplyError::new(
            ErrorKind::Refused,
            format!("this plan cannot be written: {}", refusals.join("; ")),
        ));
    } else if req.unlock == UnlockMode::Required && gated.is_empty() {
        review.blocked = Some(ApplyError::new(
            ErrorKind::Refused,
            "--unlock is for plans with a firmware or reset keycode or a macro buffer write, and this plan has neither; run again without it. Nothing was written",
        ));
    } else if !gated.is_empty() {
        let status = unlock::status(&mut io)
            .map_err(|e| ApplyError::new(ErrorKind::Read, format!("unlock status: {e}")))?;
        let keys = status
            .keys
            .iter()
            .map(|&(row, col)| UnlockKey {
                row,
                col,
                label: key_label(&doc, (row, col)),
            })
            .collect();
        review.unlock = Some(UnlockNote {
            steps: gated,
            keys,
            keys_text: keys_text(&doc, &status.keys),
            seconds: (POLL_INTERVAL * u32::from(COUNTER_MAX))
                .as_secs_f32()
                .ceil(),
            timeout_s: TIMEOUT.as_secs(),
        });
    }
    review.counts = io.counts;
    Ok(Reviewed {
        review,
        io,
        connection,
        doc,
        fresh,
        planned,
        shape: Some(shape),
        unlock,
    })
}

/// Reports each step that reads back with its new value.
struct Observed<'a, T> {
    inner: T,
    progress: &'a mut dyn FnMut(Progress),
    to: Option<Value>,
    index: usize,
    total: usize,
}

impl<T: StepTarget> StepTarget for Observed<'_, T> {
    fn apply(&mut self, op: &vile_plan::Operation) -> Result<(), String> {
        self.to = Some(op.to.clone());
        self.inner.apply(op)
    }

    fn read(&mut self, field: Field) -> Result<Value, String> {
        let value = self.inner.read(field);
        if let Ok(v) = &value
            && self.to.as_ref() == Some(v)
        {
            (self.progress)(Progress::Verified {
                index: self.index,
                total: self.total,
                field: field.name(),
            });
        }
        self.index += 1;
        value
    }
}

impl Reviewed {
    pub fn review(&self) -> &Review {
        &self.review
    }

    pub fn into_review(self) -> Review {
        self.review
    }

    /// Writes the reviewed plan if `digest` is still its digest, with the
    /// journal in the new directory `journal`. Returns the verdict after
    /// the full read; call [`Verdict::result`] for the final line.
    pub fn approve(
        self,
        digest: &str,
        journal_dir: &Path,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Verdict, ApplyError> {
        let Reviewed {
            review,
            mut io,
            connection,
            doc,
            fresh,
            planned,
            shape,
            unlock: relock,
        } = self;
        if let Some(blocked) = review.blocked {
            return Err(blocked);
        }
        let Some(shape) = shape.filter(|_| !review.noop) else {
            return Err(ApplyError::new(
                ErrorKind::Noop,
                "Nothing to write: the keyboard already holds it.",
            ));
        };
        let approved = planned.approve(digest).map_err(|e| {
            ApplyError::new(
                ErrorKind::Changed,
                format!(
                    "{e}; the keyboard or the plan changed since the review, so nothing was written"
                ),
            )
        })?;
        let mut journal = Journal::create(journal_dir, &approved, &fresh).map_err(|e| {
            ApplyError::new(
                ErrorKind::Journal,
                format!(
                    "cannot create the journal in {}: {}",
                    journal_dir.display(),
                    chain(&e)
                ),
            )
        })?;
        progress(Progress::Journal {
            dir: journal_dir.to_path_buf(),
        });
        let proof = if relock {
            let unlocked = unlock::unlock(&mut io, TIMEOUT, &mut |event| match event {
                unlock::Event::Hold(keys) => progress(Progress::Hold {
                    keys: keys
                        .iter()
                        .map(|&(row, col)| UnlockKey {
                            row,
                            col,
                            label: key_label(&doc, (row, col)),
                        })
                        .collect(),
                    text: keys_text(&doc, &keys),
                    timeout_s: TIMEOUT.as_secs(),
                }),
                unlock::Event::Poll(p) => progress(Progress::Poll {
                    counter: p.counter,
                    max: COUNTER_MAX,
                }),
            });
            match unlocked {
                Ok(proof) => {
                    // No `?` from here to the lock: the keyboard is unlocked.
                    progress(Progress::Unlocked);
                    Some(proof)
                }
                Err(e) => {
                    // The firmware may have unlocked before the error (a lost
                    // reply to the last poll): lock whatever happened.
                    let locked = unlock::lock(&mut io);
                    let kind = match e {
                        unlock::UnlockError::TimedOut { .. } => ErrorKind::UnlockTimedOut,
                        unlock::UnlockError::AlreadyUnlocked => ErrorKind::Unlocked,
                        _ => ErrorKind::UnlockFailed,
                    };
                    let message = match locked {
                        Ok(()) => format!(
                            "the unlock did not complete: {e}. The keyboard reports itself locked. Nothing was written"
                        ),
                        Err(unlock::UnlockError::LockSkipped) => format!(
                            "the unlock did not complete: {e}. An unlock is still in progress on the keyboard, so it skips the lock command; replug it. Nothing was written"
                        ),
                        Err(l) => format!(
                            "the unlock did not complete: {e}. The lock failed too ({l}); replug the keyboard before anything else. Nothing was written"
                        ),
                    };
                    return Err(ApplyError::new(kind, message)
                        .with_counts(io.counts)
                        .with_journal(journal_dir));
                }
            }
        } else {
            None
        };
        let writer = match proof {
            Some(proof) => DeviceWriter::unlocked(&mut io, &approved, &shape, proof),
            None => DeviceWriter::new(&mut io, &approved, &shape),
        };
        // Built from the same checks as the review, so it is not refused; a
        // refusal still locks the keyboard again below.
        let total = approved.plan().steps.len();
        let outcome = match writer {
            Ok(writer) => {
                let mut observed = Observed {
                    inner: writer,
                    progress: &mut *progress,
                    to: None,
                    index: 0,
                    total,
                };
                execute(&approved, &mut journal, &mut observed).map_err(|e| {
                    ApplyError::new(
                        ErrorKind::Journal,
                        format!("journal write failed: {}", chain(&e)),
                    )
                })
            }
            Err(refusals) => Err(ApplyError::new(
                ErrorKind::Refused,
                format!(
                    "the plan cannot be written: {}",
                    refusals
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("; ")
                ),
            )),
        };
        // Lock again whatever happened, before the full read.
        let lock_error = if relock {
            let error = unlock::lock(&mut io).err().map(|e| e.to_string());
            progress(Progress::Locked {
                error: error.clone(),
            });
            error
        } else {
            None
        };
        let outcome =
            outcome.map_err(|e| stopped(e, lock_error.as_deref(), io.counts, journal_dir))?;

        // A whole read after the write, reconciled with the journal.
        progress(Progress::Reading);
        let after = read_snapshot(&mut io, connection, ReadLimits::default())
            .map_err(|e| e.to_string())
            .and_then(|s| Image::from_consistent_read(&s).map_err(|e| e.to_string()));
        let record = load(journal_dir).map_err(|e| {
            ApplyError::new(
                ErrorKind::Journal,
                format!("cannot reload the journal: {}", chain(&e)),
            )
            .with_journal(journal_dir)
        })?;
        let rec = reconcile(&record, after.as_ref().map_err(Clone::clone));
        let fields = rec
            .planned
            .iter()
            .map(|(field, state)| FieldResult {
                field: field.name(),
                state: match state {
                    vile_plan::FieldState::Divergent(v) => {
                        format!("divergent: {}", show(*field, v))
                    }
                    other => format!("{other:?}").to_lowercase(),
                },
            })
            .collect();
        // The verdict comes only after the whole-keyboard reconciliation, so
        // a "verified" line never precedes a failure.
        let write = match (&outcome, rec.synchronized) {
            (Outcome::Finished, true) => {
                vec!["Write: verified by read-back and by a full read of the keyboard.".into()]
            }
            (Outcome::Finished, false) => vec![
                "Write: every key read back as written, but the full read of the keyboard does not match the plan.".into(),
            ],
            (Outcome::Stopped { step, stop }, synchronized) => {
                let mut lines = vec![format!("Write: stopped at step {}: {stop:?}", step + 1)];
                if let Some(line) = record
                    .header
                    .plan
                    .steps
                    .get(*step)
                    .and_then(|s| options_truncated(s.op.field, &s.op.from, &s.op.to, stop))
                {
                    lines.push(line);
                }
                if synchronized {
                    lines.push(
                        "The run stopped, but the full read after it shows every planned value."
                            .into(),
                    );
                }
                lines
            }
        };
        let mut write = write;
        if let Some(buffer @ vile_plan::MacroBuffer::Interrupted { .. }) = &rec.macro_buffer {
            write.push(format!("Macros: {}.", buffer.describe()));
        }
        Ok(Verdict {
            fields,
            unplanned: rec.unplanned_changes.iter().map(|f| f.name()).collect(),
            outcome,
            write,
            relocked: relock,
            lock_error,
            synchronized: rec.synchronized,
            journal: journal_dir.to_path_buf(),
            counts: io.counts,
        })
    }
}

/// [`review`] on the device thread, for the app. The open writer is
/// dropped there.
pub fn review_on_worker(req: Request) -> Result<Review, ApplyError> {
    vile_device::worker::job(move |backend| {
        Ok(review(backend, &req, &mut |_| {}).map(Reviewed::into_review))
    })
    .map_err(|e| ApplyError::new(ErrorKind::Device, e))?
}

/// [`review`] then [`Reviewed::approve`] on the device thread, for the app.
/// `progress` runs on the device thread.
pub fn approve_on_worker(
    req: Request,
    digest: String,
    journal_dir: PathBuf,
    mut progress: Box<dyn FnMut(Progress) + Send>,
) -> Result<Verdict, ApplyError> {
    vile_device::worker::job(move |backend| {
        Ok(review(backend, &req, &mut *progress)
            .and_then(|reviewed| reviewed.approve(&digest, &journal_dir, &mut *progress)))
    })
    .map_err(|e| ApplyError::new(ErrorKind::Device, e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts() -> Counts {
        Counts {
            reads: 3,
            writes: 2,
            unlocks: 1,
        }
    }

    #[test]
    fn a_stopped_run_keeps_what_was_sent_and_the_journal() {
        let e = stopped(
            ApplyError::new(ErrorKind::Journal, "journal write failed: disk full"),
            None,
            counts(),
            Path::new("/j"),
        );
        assert_eq!(e.kind, ErrorKind::Journal);
        assert_eq!(e.counts, Some(counts()));
        assert_eq!(e.journal.as_deref(), Some(Path::new("/j")));
    }

    #[test]
    fn a_failed_lock_outranks_the_stop() {
        let e = stopped(
            ApplyError::new(ErrorKind::Journal, "journal write failed: disk full"),
            Some("no reply"),
            counts(),
            Path::new("/j"),
        );
        assert_eq!(e.kind, ErrorKind::LockFailed);
        assert!(
            e.message.starts_with(
                "journal write failed: disk full; the keyboard did not lock again (no reply)"
            ),
            "{}",
            e.message
        );
        assert_eq!(e.counts, Some(counts()));
    }
}
