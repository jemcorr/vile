//! Running an approved plan one step at a time, and classifying what the
//! keyboard holds afterwards.
//!
//! [`StepTarget`] is the seam a device writer implements. Its one device
//! implementation is [`crate::DeviceWriter`], over transports the caller owns;
//! the real HID transport has no write method.
use crate::image::{Field, Image, Value};
use crate::journal::{Event, Journal, Record};
use crate::plan::Approved;
use serde::Serialize;
use std::io;

/// Applies typed operations and reads fields back. An `Err` from `apply`
/// means the outcome is unknown: the operation may or may not have taken
/// effect. Implementations must not retry.
pub trait StepTarget {
    fn apply(&mut self, op: &crate::plan::Operation) -> Result<(), String>;
    fn read(&mut self, field: Field) -> Result<Value, String>;
}

/// Why execution stopped at a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Stop {
    /// The send failed: the step's effect is unknown.
    SendFailed(String),
    /// The send succeeded but the field still holds its old value.
    EchoWithoutWrite,
    /// The field holds neither the old nor the new value.
    Divergent(Value),
    /// The read-back failed: the step's effect is unknown.
    ReadFailed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Outcome {
    /// Every step was sent and read back with its new value.
    Finished,
    /// Execution stopped at `step`; later steps were not sent.
    Stopped { step: usize, stop: Stop },
}

/// Runs `approved` against `target`, recording each intent before its send
/// and each outcome after its read-back. Stops at the first ambiguity. A
/// journal that already holds events is refused: an old run is reconciled,
/// never resumed or replayed.
pub fn execute(
    approved: &Approved,
    journal: &mut Journal,
    target: &mut dyn StepTarget,
) -> io::Result<Outcome> {
    if journal.header().plan_digest != approved.digest() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the journal belongs to another plan",
        ));
    }
    if journal.written() > 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the journal already ran; reconcile it and plan again",
        ));
    }
    for step in &approved.plan().steps {
        let id = step.id;
        journal.append(&Event::Intent { step: id })?;
        if let Err(reason) = target.apply(&step.op) {
            journal.append(&Event::SendFailed {
                step: id,
                reason: reason.clone(),
            })?;
            return stop(journal, id, Stop::SendFailed(reason));
        }
        let stop_with = match target.read(step.op.field) {
            Err(reason) => {
                journal.append(&Event::ReadFailed {
                    step: id,
                    reason: reason.clone(),
                })?;
                Stop::ReadFailed(reason)
            }
            Ok(value) if value == step.op.to => {
                journal.append(&Event::Verified { step: id })?;
                continue;
            }
            Ok(value) if value == step.op.from => {
                journal.append(&Event::Unchanged { step: id })?;
                Stop::EchoWithoutWrite
            }
            Ok(value) => {
                journal.append(&Event::Divergent { step: id })?;
                Stop::Divergent(value)
            }
        };
        return stop(journal, id, stop_with);
    }
    journal.append(&Event::Finished)?;
    Ok(Outcome::Finished)
}

fn stop(journal: &mut Journal, step: usize, stop: Stop) -> io::Result<Outcome> {
    journal.append(&Event::Stopped {
        reason: format!("step {}: {stop:?}", step + 1),
    })?;
    Ok(Outcome::Stopped { step, stop })
}

/// What a planned field holds after a run, compared with the plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum FieldState {
    /// The value before the run.
    Unchanged,
    /// The intended value.
    Verified,
    /// Neither: another writer, or a partial write.
    Divergent(Value),
    /// Not known: the keyboard could not be read, or is another keyboard.
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reconciliation {
    /// Every planned field once, in the order of its first step, classified
    /// against its value before the first step and after the last.
    pub planned: Vec<(Field, FieldState)>,
    /// How far a planned macro buffer rewrite got, when the read holds it.
    pub macro_buffer: Option<crate::macros::MacroBuffer>,
    /// Fields outside the plan that differ from the backup, or that only one
    /// of the two reads holds: another writer.
    pub unplanned_changes: Vec<Field>,
    /// Steps that had an intent and no outcome in the journal.
    pub in_flight: Vec<usize>,
    /// The journal's last line was cut off.
    pub torn: bool,
    /// Every planned field holds its intended value and nothing else moved.
    pub synchronized: bool,
}

/// Classifies every planned field of `record` against a fresh read. Pass
/// `Err` with the reason when no baseline read could be made. This never
/// sends anything and never replays a step; restoring is a new plan.
pub fn reconcile(record: &Record, fresh: Result<&Image, String>) -> Reconciliation {
    let header = &record.header;
    let steps = &header.plan.steps;
    // Each field from its first step's old value to its last step's new one:
    // the macro buffer takes several steps.
    let mut spans: Vec<(Field, &Value, &Value)> = Vec::new();
    for s in steps {
        match spans.iter_mut().find(|(f, _, _)| *f == s.op.field) {
            Some(span) => span.2 = &s.op.to,
            None => spans.push((s.op.field, &s.op.from, &s.op.to)),
        }
    }
    let unknown = |reason: String| Reconciliation {
        planned: spans
            .iter()
            .map(|(f, _, _)| (*f, FieldState::Unknown(reason.clone())))
            .collect(),
        macro_buffer: None,
        unplanned_changes: Vec::new(),
        in_flight: record.in_flight(),
        torn: record.torn.is_some(),
        synchronized: false,
    };
    let image = match fresh {
        Err(reason) => return unknown(reason),
        Ok(image) => image,
    };
    let (a, b) = (&header.before.identity, &image.identity);
    if a.uid != b.uid
        || a.definition_digest != b.definition_digest
        || a.capabilities_digest != b.capabilities_digest
        || (&a.backend, &a.path, &a.serial) != (&b.backend, &b.path, &b.serial)
        || header.before.shape != image.shape
    {
        return unknown("the read is of another keyboard or connection".into());
    }
    let planned: Vec<(Field, FieldState)> = spans
        .iter()
        .map(|(field, from, to)| {
            let state = match image.values.get(field) {
                None => FieldState::Unknown("not in the read".into()),
                Some(v) if v == *to => FieldState::Verified,
                Some(v) if v == *from => FieldState::Unchanged,
                Some(v) => FieldState::Divergent(v.clone()),
            };
            (*field, state)
        })
        .collect();
    let macro_buffer =
        spans
            .iter()
            .find(|(f, _, _)| *f == Field::Macros)
            .and_then(
                |(_, from, to)| match (from, to, image.values.get(&Field::Macros)) {
                    (Value::Bytes(a), Value::Bytes(b), Some(Value::Bytes(now))) => {
                        Some(crate::macros::classify(a, b, now))
                    }
                    _ => None,
                },
            );
    let in_plan: std::collections::BTreeSet<Field> = steps.iter().map(|s| s.op.field).collect();
    let fields: std::collections::BTreeSet<Field> = header
        .before
        .values
        .keys()
        .chain(image.values.keys())
        .copied()
        .collect();
    let unplanned_changes: Vec<Field> = fields
        .into_iter()
        .filter(|f| !in_plan.contains(f) && image.values.get(f) != header.before.values.get(f))
        .collect();
    let synchronized =
        unplanned_changes.is_empty() && planned.iter().all(|(_, s)| *s == FieldState::Verified);
    Reconciliation {
        planned,
        macro_buffer,
        unplanned_changes,
        in_flight: record.in_flight(),
        torn: record.torn.is_some(),
        synchronized,
    }
}
