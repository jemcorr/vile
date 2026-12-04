//! Planning: preflight, three-way merge, typed operations, dependency order,
//! review and approval. A plan is a value. Nothing here sends anything.
use crate::image::{Field, Image, Refusal, Value, keycodes};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use vile_core::metadata::fingerprint;
use vile_core::{Document, Keycode, KeycodeKind};
use vile_device::Snapshot;
use vile_device::protocol;

/// The plan format version.
pub const PLAN_FORMAT: u32 = 1;

/// What the user wants the keyboard to hold.
pub enum Staged<'a> {
    /// A staged document. `-1` keeps the stored value; see
    /// [`Image::with_document`].
    Document(&'a Document),
    /// A raw image, for a byte-exact restore of a snapshot. Every field is
    /// a target, including positions a `.vil` cannot address.
    Image(&'a Image),
}

/// How the user resolved one conflicting field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    /// Keep what the keyboard holds now.
    KeepDevice,
    /// Write the staged value over it.
    UseStaged,
}

/// One write the plan intends: `field` goes from `from` (the fresh read)
/// to `to`. Values are stored values, never request bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operation {
    pub field: Field,
    pub from: Value,
    pub to: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// Position in the plan, from 0.
    pub id: usize,
    pub op: Operation,
    /// Steps that must be verified first.
    pub after: Vec<usize>,
}

/// Both sides changed one field differently since the baseline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    pub field: Field,
    pub baseline: Value,
    pub staged: Value,
    pub device: Value,
}

/// A window in which a field plays content that does not match either the
/// baseline or the intended configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MixedState {
    /// The field that refers to the content.
    pub field: Field,
    /// The content's keycode, `M3` or `TD(1)` style.
    pub content: String,
    /// The step that changes the content runs before `field`'s step.
    pub content_step: usize,
    pub field_step: Option<usize>,
}

/// Why no plan was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum PlanError {
    /// The baseline or fresh read cannot be used.
    Snapshot(Refusal),
    /// The fresh read is not the keyboard the baseline came from.
    DeviceChanged(String),
    /// The staged configuration does not fit the keyboard.
    Staged(Vec<Refusal>),
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlanError::Snapshot(r) => write!(f, "{r}"),
            PlanError::DeviceChanged(why) => write!(f, "the keyboard changed: {why}"),
            PlanError::Staged(list) => {
                let parts: Vec<String> = list.iter().map(ToString::to_string).collect();
                write!(f, "{}", parts.join("; "))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub format: u32,
    /// The keyboard of the fresh read. Execution is bound to its identity
    /// (UID, protocols, definition, capacities, backend, serial); the path
    /// is shown, not bound.
    pub target: crate::image::Identity,
    /// SHA-256 of the baseline, staged and fresh images.
    pub baseline_digest: String,
    pub staged_digest: String,
    pub fresh_digest: String,
    pub steps: Vec<Step>,
    pub conflicts: Vec<Conflict>,
    /// Both sides made the same change; nothing to write.
    pub satisfied: Vec<Field>,
    /// Changed only on the keyboard since the baseline; kept.
    pub kept_device: Vec<Field>,
    /// Conflicts resolved by keeping the keyboard's value.
    pub resolved_keep: Vec<Field>,
    pub mixed_states: Vec<MixedState>,
    /// Matrix positions and encoder indices outside the layout, kept as
    /// stored because a document holds -1 there.
    pub kept_outside_layout: usize,
}

fn digest<T: Serialize>(value: &T) -> String {
    fingerprint(&serde_json::to_vec(value).expect("plan values serialize"))
}

/// Plans the writes that take the keyboard from `fresh` to `staged`,
/// merging against `baseline`, the read the user edited against.
///
/// Per field: unchanged in `staged` keeps the keyboard's value; changed only
/// in `staged` is written; equal on both sides is satisfied; changed
/// differently on both sides is a conflict, unless `resolutions` decides it.
pub fn plan(
    baseline: &Snapshot,
    staged: Staged<'_>,
    fresh: &Snapshot,
    resolutions: &BTreeMap<Field, Resolution>,
) -> Result<Plan, PlanError> {
    let base = Image::from_snapshot(baseline).map_err(PlanError::Snapshot)?;
    let now = Image::from_snapshot(fresh).map_err(PlanError::Snapshot)?;
    same_keyboard(&base, &now)?;
    let (want, outside) = match staged {
        Staged::Document(doc) => {
            let image = base.with_document(doc).map_err(PlanError::Staged)?;
            (image, outside_layout(&base))
        }
        Staged::Image(image) => {
            if image.shape != base.shape
                || image.identity.definition_digest != base.identity.definition_digest
                || image.identity.uid != base.identity.uid
            {
                return Err(PlanError::Staged(vec![Refusal::new(
                    "image",
                    "the image is of another keyboard shape or definition",
                )]));
            }
            if image.values.keys().ne(base.values.keys()) {
                return Err(PlanError::Staged(vec![Refusal::new(
                    "image",
                    "the image does not hold the same fields as the keyboard",
                )]));
            }
            (image.clone(), 0)
        }
    };

    let mut ops = Vec::new();
    let mut conflicts = Vec::new();
    let mut satisfied = Vec::new();
    let mut kept_device = Vec::new();
    let mut resolved_keep = Vec::new();
    for (field, staged_value) in &want.values {
        let b = &base.values[field];
        let Some(d) = now.values.get(field) else {
            return Err(PlanError::DeviceChanged(format!(
                "{} is no longer readable",
                field.name()
            )));
        };
        let device_changed = d != b;
        if staged_value == b {
            if device_changed {
                kept_device.push(*field);
            }
            continue;
        }
        if staged_value == d {
            if device_changed {
                satisfied.push(*field);
            }
            continue;
        }
        if device_changed {
            match resolutions.get(field) {
                Some(Resolution::KeepDevice) => {
                    resolved_keep.push(*field);
                    continue;
                }
                Some(Resolution::UseStaged) => {}
                None => {
                    conflicts.push(Conflict {
                        field: *field,
                        baseline: b.clone(),
                        staged: staged_value.clone(),
                        device: d.clone(),
                    });
                    continue;
                }
            }
        }
        ops.push(Operation {
            field: *field,
            from: d.clone(),
            to: staged_value.clone(),
        });
    }
    let (steps, mixed_states) = expand_macros(order(ops));
    Ok(Plan {
        format: PLAN_FORMAT,
        target: now.identity.clone(),
        baseline_digest: base.digest(),
        staged_digest: want.digest(),
        fresh_digest: now.digest(),
        steps,
        conflicts,
        satisfied,
        kept_device,
        resolved_keep,
        mixed_states,
        kept_outside_layout: outside,
    })
}

fn same_keyboard(base: &Image, now: &Image) -> Result<(), PlanError> {
    let (a, b) = (&base.identity, &now.identity);
    let differs = |what: &str, x: &dyn std::fmt::Debug, y: &dyn std::fmt::Debug| {
        Err(PlanError::DeviceChanged(format!(
            "{what} was {x:?}, is {y:?}"
        )))
    };
    if a.uid != b.uid {
        return differs("UID", &a.uid, &b.uid);
    }
    if (a.vial_protocol, a.via_protocol) != (b.vial_protocol, b.via_protocol) {
        return differs(
            "protocols",
            &(a.vial_protocol, a.via_protocol),
            &(b.vial_protocol, b.via_protocol),
        );
    }
    if a.definition_digest != b.definition_digest {
        return differs("definition", &a.definition_digest, &b.definition_digest);
    }
    if a.capabilities_digest != b.capabilities_digest || base.shape != now.shape {
        return Err(PlanError::DeviceChanged("capacities differ".into()));
    }
    // The HID path is not identity: macOS gives the keyboard a new one on
    // every replug. The backend and the serial are.
    if (&a.backend, &a.serial) != (&b.backend, &b.serial) {
        return differs(
            "connection",
            &(&a.backend, &a.serial),
            &(&b.backend, &b.serial),
        );
    }
    Ok(())
}

fn outside_layout(image: &Image) -> usize {
    image
        .values
        .keys()
        .filter(|f| match **f {
            Field::Key { row, col, .. } => !image
                .shape
                .keys
                .contains(&(usize::from(row), usize::from(col))),
            Field::Encoder { index, .. } => {
                !image.shape.encoder_indices.contains(&usize::from(index))
            }
            _ => false,
        })
        .count()
}

/// Content a keycode plays: a macro index or a tap dance index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Content {
    Macro(u8),
    TapDance(u8),
}

impl Content {
    fn of(code: u16) -> Option<Content> {
        match Keycode(code).kind() {
            KeycodeKind::Macro { index } => Some(Content::Macro(index)),
            KeycodeKind::TapDance { index } => Some(Content::TapDance(index)),
            _ => None,
        }
    }

    fn name(self) -> String {
        match self {
            Content::Macro(n) => format!("M{n}"),
            Content::TapDance(n) => format!("TD({n})"),
        }
    }
}

/// The content each operation changes.
fn changed_content(op: &Operation) -> Vec<Content> {
    match (op.field, &op.from, &op.to) {
        (Field::TapDance { index }, _, _) => vec![Content::TapDance(index)],
        (Field::Macros, Value::Bytes(a), Value::Bytes(b)) => {
            let n = 256;
            let (a, b) = (protocol::split_macros(a, n), protocol::split_macros(b, n));
            (0..n)
                .filter(|&i| a[i] != b[i])
                .map(|i| Content::Macro(i as u8))
                .collect()
        }
        _ => Vec::new(),
    }
}

fn references(field: Field, value: &Value) -> BTreeSet<Content> {
    keycodes(field, value)
        .into_iter()
        .filter_map(Content::of)
        .collect()
}

/// Rank for a stable order: content first, then values that refer to it.
fn rank(field: Field) -> u8 {
    match field {
        Field::Macros => 0,
        Field::TapDance { .. } => 1,
        Field::Setting { .. } => 2,
        Field::LayoutOptions => 3,
        Field::Combo { .. } => 4,
        Field::KeyOverride { .. } => 5,
        Field::AltRepeatKey { .. } => 6,
        Field::Encoder { .. } => 7,
        Field::Key { .. } => 8,
    }
}

/// Orders operations. Hard rule: content an operation newly refers to is
/// written first. Soft rule: an operation that stops referring to changed
/// content runs before that content changes. When the soft rule cannot hold
/// (a reference cycle), the plan keeps the hard rule and lists the window as
/// a mixed state.
fn order(mut ops: Vec<Operation>) -> (Vec<Step>, Vec<MixedState>) {
    ops.sort_by_key(|op| (rank(op.field), op.field));
    let n = ops.len();
    let mut writer: BTreeMap<Content, usize> = BTreeMap::new();
    for (i, op) in ops.iter().enumerate() {
        for c in changed_content(op) {
            writer.insert(c, i);
        }
    }
    // hard[i]: nodes that must precede i. soft[i]: nodes that should.
    let mut hard: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    let mut soft: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    let mut reason: BTreeMap<(usize, usize), Content> = BTreeMap::new();
    for (i, op) in ops.iter().enumerate() {
        let new = references(op.field, &op.to);
        let old = references(op.field, &op.from);
        for c in &new {
            if let Some(&w) = writer.get(c)
                && w != i
            {
                hard[i].insert(w);
                reason.insert((i, w), *c);
            }
        }
        for c in old.difference(&new) {
            if let Some(&w) = writer.get(c)
                && w != i
            {
                soft[w].insert(i);
                reason.insert((i, w), *c);
            }
        }
    }
    let mut done = vec![false; n];
    let mut order = Vec::with_capacity(n);
    let mut mixed = Vec::new();
    while order.len() < n {
        let ready = |i: usize, with_soft: bool| {
            !done[i]
                && hard[i].iter().all(|&p| done[p])
                && (!with_soft || soft[i].iter().all(|&p| done[p]))
        };
        let pick = (0..n)
            .find(|&i| ready(i, true))
            .or_else(|| (0..n).find(|&i| ready(i, false)))
            // A cycle of hard rules: content refers to other changing
            // content both ways. Take the first and report it.
            .unwrap_or_else(|| (0..n).find(|&i| !done[i]).expect("a node is left"));
        for &p in &soft[pick] {
            if !done[p] {
                mixed.push((p, pick, reason[&(p, pick)]));
            }
        }
        for &p in &hard[pick] {
            if !done[p] {
                mixed.push((pick, p, reason[&(pick, p)]));
            }
        }
        done[pick] = true;
        order.push(pick);
    }
    let position: BTreeMap<usize, usize> =
        order.iter().enumerate().map(|(pos, &i)| (i, pos)).collect();
    let steps = order
        .iter()
        .enumerate()
        .map(|(pos, &i)| {
            let mut after: Vec<usize> = hard[i]
                .iter()
                .map(|p| position[p])
                .filter(|p| *p < pos)
                .collect();
            after.sort_unstable();
            Step {
                id: pos,
                op: ops[i].clone(),
                after,
            }
        })
        .collect();
    let mixed_states = mixed
        .into_iter()
        .map(|(field_node, content_node, content)| MixedState {
            field: ops[field_node].field,
            content: content.name(),
            content_step: position[&content_node],
            field_step: Some(position[&field_node]),
        })
        .collect();
    (steps, mixed_states)
}

/// Replaces the one macro buffer step with its chunk steps
/// ([`crate::macros::chunk_steps`]), each after the one before it. A step
/// that depended on the buffer depends on its last chunk step, which
/// enables the macros again; mixed states point at it too.
fn expand_macros((steps, mixed): (Vec<Step>, Vec<MixedState>)) -> (Vec<Step>, Vec<MixedState>) {
    // (first, last) new id of each old step.
    let mut ids: Vec<(usize, usize)> = Vec::with_capacity(steps.len());
    let mut out: Vec<Step> = Vec::new();
    for step in steps {
        let mapped: Vec<usize> = step.after.iter().map(|a| ids[*a].1).collect();
        let first = out.len();
        match (&step.op.field, &step.op.from, &step.op.to) {
            (Field::Macros, Value::Bytes(from), Value::Bytes(to)) => {
                for (k, (a, b)) in crate::macros::chunk_steps(from, to).into_iter().enumerate() {
                    let id = out.len();
                    out.push(Step {
                        id,
                        op: Operation {
                            field: Field::Macros,
                            from: Value::Bytes(a),
                            to: Value::Bytes(b),
                        },
                        after: if k == 0 { mapped.clone() } else { vec![id - 1] },
                    });
                }
            }
            _ => out.push(Step {
                id: first,
                op: step.op,
                after: mapped,
            }),
        }
        ids.push((first, out.len().saturating_sub(1).max(first)));
    }
    let mixed = mixed
        .into_iter()
        .map(|m| MixedState {
            content_step: ids[m.content_step].1,
            field_step: m.field_step.map(|f| ids[f].0),
            ..m
        })
        .collect();
    (out, mixed)
}

/// The first and last step of the macro buffer rewrite, if the plan has one.
pub fn macro_span(steps: &[Step]) -> Option<(usize, usize)> {
    let mut ids = steps
        .iter()
        .filter(|s| s.op.field == Field::Macros)
        .map(|s| s.id);
    let first = ids.next()?;
    Some((first, ids.next_back().unwrap_or(first)))
}

/// Plans the restore of every field `record`'s run planned to the value
/// its backup holds, against `fresh`, a consistent read of the same
/// keyboard. Fields outside that run keep what `fresh` holds: a restore
/// does not roll back another writer. `fresh` need not decode, so a macro
/// buffer cut off mid-write can be restored byte for byte; the restored
/// buffer is the backup's bytes, whatever they decode to.
pub fn restore(record: &crate::journal::Record, fresh: &Snapshot) -> Result<Plan, PlanError> {
    let before = &record.header.before;
    let now = Image::from_consistent_read(fresh).map_err(PlanError::Snapshot)?;
    same_keyboard(before, &now)?;
    let mut want = now.clone();
    let mut fields: Vec<Field> = record
        .header
        .plan
        .steps
        .iter()
        .map(|s| s.op.field)
        .collect();
    fields.sort();
    fields.dedup();
    let mut ops = Vec::new();
    for field in fields {
        let (Some(backup), Some(held)) = (before.values.get(&field), now.values.get(&field)) else {
            return Err(PlanError::DeviceChanged(format!(
                "{} is not in both the backup and the read",
                field.name()
            )));
        };
        want.values.insert(field, backup.clone());
        if backup != held {
            ops.push(Operation {
                field,
                from: held.clone(),
                to: backup.clone(),
            });
        }
    }
    let (steps, mixed_states) = expand_macros(order(ops));
    Ok(Plan {
        format: PLAN_FORMAT,
        target: now.identity.clone(),
        baseline_digest: before.digest(),
        staged_digest: want.digest(),
        fresh_digest: now.digest(),
        steps,
        conflicts: Vec::new(),
        satisfied: Vec::new(),
        kept_device: Vec::new(),
        resolved_keep: Vec::new(),
        mixed_states,
        kept_outside_layout: 0,
    })
}

/// Proof that a plan was reviewed and approved. Only [`Plan::approve`]
/// makes one.
#[derive(Debug, Clone)]
pub struct Approved {
    plan: Plan,
    digest: String,
}

impl Approved {
    pub fn plan(&self) -> &Plan {
        &self.plan
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}

impl Plan {
    /// SHA-256 of the plan without the HID path, so a replug between the
    /// review and the approval does not change it. The review shows it;
    /// approval must quote it.
    pub fn digest(&self) -> String {
        let mut plan = self.clone();
        plan.target.path = None;
        digest(&plan)
    }

    /// True when there is nothing to write and nothing to resolve.
    pub fn is_noop(&self) -> bool {
        self.steps.is_empty() && self.conflicts.is_empty()
    }

    /// Approves the plan whose review showed `digest`. Refused while a
    /// conflict is open or when the digest names another plan.
    pub fn approve(self, digest: &str) -> Result<Approved, String> {
        if !self.conflicts.is_empty() {
            return Err(format!(
                "{} conflicting fields need a decision first",
                self.conflicts.len()
            ));
        }
        let own = self.digest();
        if own != digest {
            return Err("the approval names another plan".into());
        }
        Ok(Approved {
            plan: self,
            digest: own,
        })
    }

    /// The review text: the exact keyboard, every change with its old and
    /// new value, conflicts, kept fields and mixed states. Macro bytes are
    /// summarised by macro index, never printed.
    pub fn review(&self) -> String {
        let t = &self.target;
        let mut out = String::new();
        let mut line = |s: String| {
            out.push_str(&s);
            out.push('\n');
        };
        line(format!(
            "Keyboard: {} ({}) path {} serial {}",
            t.product.as_deref().unwrap_or("unnamed"),
            t.backend,
            t.path.as_deref().unwrap_or("-"),
            t.serial.as_deref().unwrap_or("-"),
        ));
        line(format!(
            "UID {} · Vial {} · VIA {} · definition {}",
            t.uid,
            t.vial_protocol,
            t.via_protocol.map_or("-".into(), |v| v.to_string()),
            t.definition_digest
        ));
        line(format!("Plan {}", self.digest()));
        line(format!("{} writes:", self.steps.len()));
        for step in &self.steps {
            let change = match (step.op.field, &step.op.from, &step.op.to) {
                (Field::Macros, Value::Bytes(a), Value::Bytes(b)) => {
                    crate::macros::step(a, b, a.len())
                        .map_or_else(|e| format!("not writable: {e}"), |s| s.describe())
                }
                (field, from, to) => format!("{} -> {}", show(field, from), show(field, to)),
            };
            line(format!(
                "  {}. {}: {}{}",
                step.id + 1,
                step.op.field.name(),
                change,
                if step.after.is_empty() {
                    String::new()
                } else {
                    format!(
                        " (after {})",
                        step.after
                            .iter()
                            .map(|a| (a + 1).to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            ));
        }
        for c in &self.conflicts {
            line(format!(
                "Conflict {}: baseline {}, staged {}, keyboard {}",
                c.field.name(),
                show(c.field, &c.baseline),
                show(c.field, &c.staged),
                show(c.field, &c.device)
            ));
        }
        for f in &self.kept_device {
            line(format!("Kept, changed on the keyboard: {}", f.name()));
        }
        for f in &self.resolved_keep {
            line(format!("Kept by decision: {}", f.name()));
        }
        for f in &self.satisfied {
            line(format!("Already on the keyboard: {}", f.name()));
        }
        for m in &self.mixed_states {
            line(format!(
                "Mixed state: {} may play the new {} between steps {} and {}",
                m.field.name(),
                m.content,
                m.content_step + 1,
                m.field_step
                    .map_or("the end".into(), |s| (s + 1).to_string())
            ));
        }
        if let Some((first, last)) = macro_span(&self.steps) {
            line(format!(
                "Macro buffer: steps {}-{} rewrite it; no macro plays from step {} until step {} reads back. A stop in between leaves macros off until the buffer is restored from the journal",
                first + 1,
                last + 1,
                first + 1,
                last + 1
            ));
        }
        if self
            .steps
            .iter()
            .any(|s| s.op.field == Field::LayoutOptions)
        {
            line(
                "Layout options: the firmware stores the value one byte at a time (via.c 171-180); a stop during the write can leave a mix of old and new bytes".into(),
            );
        }
        if self.kept_outside_layout > 0 {
            line(format!(
                "{} positions outside the layout keep their stored values (-1 in the file)",
                self.kept_outside_layout
            ));
        }
        out
    }
}

/// A value for review text. Keycodes by name, macro buffers by changed
/// macro count only.
pub fn show(field: Field, value: &Value) -> String {
    match (field, value) {
        (_, Value::Keycode(code)) => format!("0x{code:04x}"),
        (_, Value::Options(v)) => format!("0x{v:08x}"),
        (Field::Macros, Value::Bytes(b)) => format!("{} macro bytes", b.len()),
        (_, Value::Bytes(b)) => b.iter().map(|x| format!("{x:02x}")).collect(),
    }
}
