//! The commands that write to a keyboard: `vile device write-key` and
//! `vile device apply`.
//!
//! `write-key` writes one keycode to one key, and only on a test layer: a
//! layer whose every other layout key holds `KC_TRNS` and that no keycode,
//! dynamic entry or macro refers to, so nothing can switch to it. `apply`
//! writes the keymap of a `.vil` file, any number of keys, and nothing else
//! from the file.
//!
//! Both refuse an unlocked keyboard. Without `--approve` they read, plan and
//! print the review and the plan digest, and send no write. With
//! `--approve DIGEST` they read again, refuse unless the new plan has that
//! digest, write the recovery journal, send one write per key through
//! `DeviceWriter`, read each key back, read the whole keyboard and reconcile it
//! with the journal. They never retry.
use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context as _, Result, anyhow, bail};
use vile_core::{Document, Keycode, Slot};
use vile_device::write::{WriteRequest, WriteTransport, needs_unlock};
use vile_device::{
    Connection, DeviceBackend, ReadLimits, ReadRequest, ReadTransport, Snapshot, TransportError,
    read_snapshot, select,
};
use vile_plan::{
    Approved, DeviceWriter, Image, Journal, Outcome, Plan, Staged, execute, load, plan, reconcile,
    show,
};

const KC_TRNS: u16 = 0x0001;

/// What to write.
pub enum Target {
    /// One key on a test layer.
    Key {
        layer: u8,
        row: u8,
        col: u8,
        code: String,
    },
    /// The keymap of a `.vil` file.
    Keymap(PathBuf),
}

pub struct Request {
    pub path: Option<String>,
    pub target: Target,
    pub journal: PathBuf,
    pub approve: Option<String>,
}

/// Counts what goes through the writer: reads and writes.
struct Counted<T> {
    inner: T,
    reads: usize,
    writes: usize,
}

impl<T: ReadTransport> ReadTransport for Counted<T> {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
        self.reads += 1;
        self.inner.exchange(request)
    }
}

impl<T: WriteTransport> WriteTransport for Counted<T> {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError> {
        self.writes += 1;
        self.inner.write(request)
    }
}

fn footer(out: &mut dyn Write, reads: usize, writes: usize) -> Result<()> {
    writeln!(
        out,
        "{} request(s) sent: {reads} read(s), {writes} write(s).",
        reads + writes
    )?;
    Ok(())
}

/// Refuses unless `layer` is a test layer and `(row, col)` is a key of the
/// layout on it. A key that holds a firmware or reset keycode is not
/// written over (it needs an unlocked keyboard); the rest of its layer is
/// not `KC_TRNS`, so that layer is never a test layer either.
pub fn check_test_layer(doc: &Document, layer: usize, row: usize, col: usize) -> Result<()> {
    let grid = doc
        .layout
        .get(layer)
        .ok_or_else(|| anyhow!("the keyboard has no layer {layer}"))?;
    match grid.get(row).and_then(|r| r.get(col)) {
        Some(Slot::Key(k)) if needs_unlock(k.0) => bail!(
            "needs unlock (M4): layer {layer} r{row}c{col} holds {}, a firmware or reset keycode",
            doc.catalog().wire_name(*k)
        ),
        Some(Slot::Key(_)) => {}
        _ => bail!("r{row}c{col} is not a key of the layout"),
    }
    let catalog = doc.catalog();
    for (r, keys) in grid.iter().enumerate() {
        for (c, slot) in keys.iter().enumerate() {
            if let Slot::Key(k) = slot
                && (r, c) != (row, col)
                && k.0 != KC_TRNS
            {
                bail!(
                    "layer {layer} is not a test layer: r{r}c{c} holds {}, and only KC_TRNS is allowed besides the key written",
                    catalog.wire_name(*k)
                );
            }
        }
    }
    let layer = u8::try_from(layer).map_err(|_| anyhow!("layer {layer} is above 255"))?;
    for (at, k) in doc.keycodes() {
        if k.layer_ref() == Some(layer) || k.fixed_layer_refs().contains(&layer) {
            bail!(
                "layer {layer} is not a test layer: {at} ({}) can switch to it",
                catalog.wire_name(k)
            );
        }
    }
    Ok(())
}

/// `doc` with the keymap of `file`: every layout key of the keyboard takes
/// the file's value; positions outside the layout keep the keyboard's. The
/// file must be from this keyboard (its UID), use the keyboard's Vial and
/// VIA protocols (keycode numbering depends on them), and have its layer
/// count and matrix.
pub fn with_keymap_of(doc: &Document, file: &std::path::Path) -> Result<Document> {
    let (theirs, _) =
        Document::load(file).map_err(|e| anyhow!("cannot load {}: {e:?}", file.display()))?;
    if theirs.uid != doc.uid {
        bail!(
            "{} is from keyboard UID {}, not this keyboard (UID {}); nothing was written",
            file.display(),
            theirs.uid,
            doc.uid
        );
    }
    if (theirs.vial_protocol, theirs.via_protocol) != (doc.vial_protocol, doc.via_protocol) {
        bail!(
            "{} uses Vial protocol {} and VIA protocol {}, the keyboard {} and {}; keycode numbers differ between versions, so nothing was written",
            file.display(),
            theirs.vial_protocol,
            theirs.via_protocol,
            doc.vial_protocol,
            doc.via_protocol
        );
    }
    if theirs.layout.len() != doc.layout.len() {
        bail!(
            "{} has {} layers and the keyboard {}; nothing was written",
            file.display(),
            theirs.layout.len(),
            doc.layout.len()
        );
    }
    let mut staged = doc.clone();
    for (l, (mine, other)) in staged.layout.iter_mut().zip(&theirs.layout).enumerate() {
        if mine.len() != other.len() || mine.iter().zip(other).any(|(a, b)| a.len() != b.len()) {
            bail!(
                "layer {l} of {} has another matrix than the keyboard; nothing was written",
                file.display()
            );
        }
        for (row, other_row) in mine.iter_mut().zip(other) {
            for (slot, other_slot) in row.iter_mut().zip(other_row) {
                if let (Slot::Key(_), Slot::Key(k)) = (&*slot, other_slot) {
                    *slot = Slot::Key(*k);
                }
            }
        }
    }
    Ok(staged)
}

fn read(io: &mut dyn ReadTransport, connection: &Connection) -> Result<Snapshot> {
    let snapshot = read_snapshot(io, connection.clone(), ReadLimits::default())
        .map_err(|e| anyhow!("reading the keyboard failed: {e}"))?;
    if !snapshot.is_baseline() {
        bail!("the read is not a complete, consistent baseline; nothing was written");
    }
    check_locked(&snapshot)?;
    Ok(snapshot)
}

/// Refuses an unlocked keyboard. Vial leaves the keyboard unlocked after it
/// writes a firmware or reset keycode, until it is replugged; vile writes
/// only to a locked keyboard until it has an unlock flow (M4).
pub fn check_locked(snapshot: &Snapshot) -> Result<()> {
    match snapshot.capabilities.unlock.present() {
        Some(status) if !status.unlocked => Ok(()),
        Some(_) => bail!(
            "the keyboard is unlocked (Vial leaves it unlocked); replug it to relock it, then run again. Nothing was written"
        ),
        None => bail!("the keyboard did not report its lock state; nothing was written"),
    }
}

fn approve_own(p: Plan) -> Result<Approved> {
    let digest = p.digest();
    p.approve(&digest).map_err(|e| anyhow!(e))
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
    let devices = backend.list().map_err(|e| anyhow!(e))?;
    let device = select(&devices, req.path.as_deref())
        .map_err(|e| anyhow!(e))?
        .clone();
    let connection = device.connection(backend.name());
    let mut io = Counted {
        inner: backend.open_writer(&device.path).map_err(|e| anyhow!(e))?,
        reads: 0,
        writes: 0,
    };

    // Baseline, then the document the user wants, then a fresh read to
    // plan against.
    let baseline = read(&mut io, &connection)?;
    let exported = baseline.export().map_err(|e| anyhow!(e))?;
    let doc = Document::from_vil_bytes(&exported)
        .map_err(|e| anyhow!("{e:?}"))?
        .0;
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
                .map_err(|e| anyhow!("{code}: {e:?}"))?;
            let mut staged = doc.clone();
            staged.layout[l][r][c] = Slot::Key(code);
            staged
        }
        Target::Keymap(file) => {
            let staged = with_keymap_of(&doc, file)?;
            writeln!(
                out,
                "Applying the keymap of {} only: its encoders, macros, tap dance, combos, key overrides, alt repeat keys, settings and layout options are not written.",
                file.display()
            )?;
            staged
        }
    };
    let fresh = read(&mut io, &connection)?;
    let planned = plan(
        &baseline,
        Staged::Document(&staged),
        &fresh,
        &BTreeMap::new(),
    )
    .map_err(|e| anyhow!("no plan: {e}"))?;
    let digest = planned.digest();
    writeln!(out, "{}", planned.review())?;
    let catalog = doc.catalog();
    for step in &planned.steps {
        if let (vile_plan::Value::Keycode(from), vile_plan::Value::Keycode(to)) =
            (&step.op.from, &step.op.to)
        {
            writeln!(
                out,
                "Change: {}: {} -> {}",
                step.op.field.name(),
                catalog.wire_name(Keycode(*from)),
                catalog.wire_name(Keycode(*to))
            )?;
        }
    }
    if planned.is_noop() {
        writeln!(out, "Nothing to write: the keyboard already holds it.")?;
        footer(out, io.reads, io.writes)?;
        return Ok(());
    }
    let shape = Image::from_snapshot(&fresh)
        .map_err(|e| anyhow!("{e}"))?
        .shape;
    // The writer's refusals, before anything is approved, journaled or sent.
    let check = approve_own(planned.clone())?;
    if let Err(refusals) = DeviceWriter::new(&mut io, &check, &shape) {
        let list: Vec<String> = refusals.iter().map(ToString::to_string).collect();
        bail!("this plan cannot be written: {}", list.join("; "));
    }
    writeln!(out, "Plan digest: {digest}")?;
    let Some(approval) = &req.approve else {
        writeln!(
            out,
            "Review the plan above. To write it, run the same command with --approve {digest}"
        )?;
        footer(out, io.reads, io.writes)?;
        return Ok(());
    };
    let approved = planned.approve(approval).map_err(|e| {
        anyhow!("{e}; the keyboard or the plan changed since the review, so nothing was written")
    })?;

    let mut writer = DeviceWriter::new(&mut io, &approved, &shape)
        .map_err(|_| anyhow!("the plan cannot be written"))?;
    let mut journal = Journal::create(&req.journal, &approved, &fresh)
        .with_context(|| format!("cannot create the journal in {}", req.journal.display()))?;
    writeln!(out, "Journal: {}", req.journal.display())?;
    let outcome = execute(&approved, &mut journal, &mut writer).context("journal write failed")?;
    drop(writer);

    // A whole read after the write, reconciled with the journal.
    let after = read_snapshot(&mut io, connection.clone(), ReadLimits::default())
        .map_err(|e| e.to_string())
        .and_then(|s| Image::from_consistent_read(&s).map_err(|e| e.to_string()));
    let record = load(&req.journal).context("cannot reload the journal")?;
    let rec = reconcile(&record, after.as_ref().map_err(Clone::clone));
    for (field, state) in &rec.planned {
        let state = match state {
            vile_plan::FieldState::Divergent(v) => format!("divergent: {}", show(*field, v)),
            other => format!("{other:?}").to_lowercase(),
        };
        writeln!(out, "{}: {state}", field.name())?;
    }
    for field in &rec.unplanned_changes {
        writeln!(
            out,
            "{}: changed outside the plan (another writer?)",
            field.name()
        )?;
    }
    // The verdict comes only after the whole-keyboard reconciliation, so a
    // "verified" line never precedes a failure.
    match (&outcome, rec.synchronized) {
        (Outcome::Finished, true) => writeln!(
            out,
            "Write: verified by read-back and by a full read of the keyboard."
        )?,
        (Outcome::Finished, false) => writeln!(
            out,
            "Write: every key read back as written, but the full read of the keyboard does not match the plan."
        )?,
        (Outcome::Stopped { step, stop }, synchronized) => {
            writeln!(out, "Write: stopped at step {}: {stop:?}", step + 1)?;
            if synchronized {
                writeln!(
                    out,
                    "The run stopped, but the full read after it shows every planned value."
                )?;
            }
        }
    }
    footer(out, io.reads, io.writes)?;
    if rec.synchronized {
        writeln!(out, "Synchronized: the keyboard holds the intended value.")?;
        Ok(())
    } else {
        bail!(
            "not synchronized; do not retry. Keep {} and follow the runbook's recovery steps",
            req.journal.display()
        )
    }
}
