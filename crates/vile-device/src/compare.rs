//! Compares a snapshot with a `.vil` file through vile-core's diff and intent
//! engines. Changes read as "file -> device".
use crate::domains::{Domain, DomainStatus};
use crate::snapshot::Snapshot;
use serde::Serialize;
use std::collections::BTreeMap;
use vile_core::diff::{DiffSection, diff};
use vile_core::geometry::from_vial_definition;
use vile_core::intent::{Intent, explain};
use vile_core::metadata::Names;
use vile_core::{Board, Document, KeyRef};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DomainComparison {
    Equal,
    Different {
        changes: Vec<String>,
    },
    /// The keyboard does not have the feature; the file has this many entries.
    UnsupportedByDevice {
        file_entries: usize,
    },
    /// The keyboard has the feature; the file has no such section.
    AbsentInFile,
    Unreadable {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CapacityMismatch {
    pub what: String,
    pub file: usize,
    pub device: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Comparison {
    pub domains: BTreeMap<Domain, DomainComparison>,
    /// Differences in version, UID, protocols, layer count or matrix.
    pub meta: Vec<String>,
    pub capacity: Vec<CapacityMismatch>,
    /// Keymap and slot changes explained as moves, swaps, copies or fills.
    pub intents: Vec<String>,
}

impl Comparison {
    /// Every domain is equal or unsupported with nothing in the file, and
    /// nothing else differs.
    pub fn equal(&self) -> bool {
        self.meta.is_empty()
            && self.capacity.is_empty()
            && self.domains.values().all(|d| {
                matches!(
                    d,
                    DomainComparison::Equal
                        | DomainComparison::UnsupportedByDevice { file_entries: 0 }
                )
            })
    }
}

fn section(domain: Domain) -> DiffSection {
    match domain {
        Domain::Keymap => DiffSection::Layout,
        Domain::Encoders => DiffSection::Encoder,
        Domain::LayoutOptions => DiffSection::Meta,
        Domain::Macros => DiffSection::Macro,
        Domain::TapDance => DiffSection::TapDance,
        Domain::Combo => DiffSection::Combo,
        Domain::KeyOverride => DiffSection::KeyOverride,
        Domain::AltRepeatKey => DiffSection::AltRepeatKey,
        Domain::Settings => DiffSection::Settings,
    }
}

/// Entries in the file's section, or None when the file has no section.
fn file_entries(file: &Document, domain: Domain) -> Option<usize> {
    match domain {
        Domain::Keymap => Some(file.layout.len()),
        Domain::Encoders => file
            .encoder_layout
            .as_ref()
            .map(|layers| layers.iter().map(Vec::len).sum()),
        Domain::LayoutOptions => Some(usize::from(file.layout_options != -1)),
        Domain::Macros => Some(file.macros.iter().filter(|m| !m.actions.is_empty()).count()),
        Domain::TapDance => file.tap_dance.as_ref().map(Vec::len),
        Domain::Combo => file.combo.as_ref().map(Vec::len),
        Domain::KeyOverride => file.key_override.as_ref().map(Vec::len),
        Domain::AltRepeatKey => file.alt_repeat_key.as_ref().map(Vec::len),
        Domain::Settings => file.settings.as_ref().map(Vec::len),
    }
}

pub fn compare(snapshot: &Snapshot, file: &Document) -> Comparison {
    let device = &snapshot.decoded.document;
    let board = from_vial_definition(&snapshot.definition, file).ok();
    let entries = diff(file, device, board.as_ref());
    let mut domains = BTreeMap::new();
    for domain in Domain::ALL {
        let status = &snapshot.decoded.status[&domain];
        let comparison = if snapshot.changed_between_passes.contains(&domain) {
            DomainComparison::Unreadable {
                reason: "the keyboard changed between the two passes".into(),
            }
        } else {
            match status {
                DomainStatus::Unreadable(reason) | DomainStatus::Undecodable(reason) => {
                    DomainComparison::Unreadable {
                        reason: reason.clone(),
                    }
                }
                DomainStatus::Unsupported => DomainComparison::UnsupportedByDevice {
                    file_entries: file_entries(file, domain).unwrap_or(0),
                },
                DomainStatus::Decoded if file_entries(file, domain).is_none() => {
                    DomainComparison::AbsentInFile
                }
                DomainStatus::Decoded => {
                    let changes: Vec<String> = entries
                        .iter()
                        .filter(|e| e.section == section(domain))
                        .filter(|e| {
                            (e.field.as_deref() == Some("layout_options"))
                                == (domain == Domain::LayoutOptions)
                        })
                        .map(|e| e.line.clone())
                        .collect();
                    if changes.is_empty() {
                        DomainComparison::Equal
                    } else {
                        DomainComparison::Different { changes }
                    }
                }
            }
        };
        domains.insert(domain, comparison);
    }
    let meta = entries
        .iter()
        .filter(|e| e.section == DiffSection::Meta)
        .filter(|e| e.field.as_deref() != Some("layout_options"))
        .map(|e| e.line.clone())
        .collect();
    Comparison {
        capacity: capacity(snapshot, file),
        intents: intents(snapshot, file, board.as_ref()),
        domains,
        meta,
    }
}

fn capacity(snapshot: &Snapshot, file: &Document) -> Vec<CapacityMismatch> {
    let device = &snapshot.decoded.document;
    let status = &snapshot.decoded.status;
    let mut out = Vec::new();
    let mut check = |what: &str, domain: Domain, file: Option<usize>, device: usize| {
        if status[&domain] != DomainStatus::Decoded {
            return;
        }
        if let Some(file) = file.filter(|n| *n != device) {
            out.push(CapacityMismatch {
                what: what.into(),
                file,
                device,
            });
        }
    };
    check(
        "layers",
        Domain::Keymap,
        Some(file.layer_count()),
        device.layer_count(),
    );
    let per_layer = |doc: &Document| {
        doc.encoder_layout
            .as_ref()
            .and_then(|l| l.first())
            .map(Vec::len)
    };
    check(
        "encoders",
        Domain::Encoders,
        per_layer(file),
        per_layer(device).unwrap_or(0),
    );
    check(
        "macros",
        Domain::Macros,
        Some(file.macros.len()),
        device.macros.len(),
    );
    check(
        "tap dances",
        Domain::TapDance,
        file.tap_dance.as_deref().map(<[_]>::len),
        device.tap_dance.as_deref().map_or(0, <[_]>::len),
    );
    check(
        "combos",
        Domain::Combo,
        file.combo.as_deref().map(<[_]>::len),
        device.combo.as_deref().map_or(0, <[_]>::len),
    );
    check(
        "key overrides",
        Domain::KeyOverride,
        file.key_override.as_deref().map(<[_]>::len),
        device.key_override.as_deref().map_or(0, <[_]>::len),
    );
    check(
        "alt repeat keys",
        Domain::AltRepeatKey,
        file.alt_repeat_key.as_deref().map(<[_]>::len),
        device.alt_repeat_key.as_deref().map_or(0, <[_]>::len),
    );
    if let (Some(file), Some(device)) = (&file.settings, &device.settings)
        && status[&Domain::Settings] == DomainStatus::Decoded
    {
        let missing = file
            .iter()
            .filter(|s| !device.iter().any(|d| d.qsid == s.qsid))
            .count();
        if missing > 0 {
            out.push(CapacityMismatch {
                what: "settings the keyboard does not report".into(),
                file: missing,
                device: 0,
            });
        }
    }
    out
}

fn intents(snapshot: &Snapshot, file: &Document, board: Option<&Board>) -> Vec<String> {
    if !snapshot.decoded.complete() || !snapshot.consistent {
        return Vec::new();
    }
    let names = Names::default();
    let catalog = snapshot.decoded.document.catalog();
    let story = explain(file, &names, &snapshot.decoded.document, &names, board);
    let key = |k: &KeyRef| {
        let id = board
            .and_then(|b| b.key_at(k.pos.row, k.pos.col))
            .map_or_else(
                || format!("{},{}", k.pos.row, k.pos.col),
                |key| key.id.clone(),
            );
        format!("L{} {id}", k.layer)
    };
    story
        .intents
        .iter()
        .map(|intent| match intent {
            Intent::LayersReordered { order, .. } => format!("layers reordered: {order:?}"),
            Intent::LayerFilled { layer, value, keys } => {
                format!(
                    "layer {layer} filled with {} ({keys} keys)",
                    catalog.wire_name(*value)
                )
            }
            Intent::LayerCopied { from, to, keys } => {
                format!("layer {from} copied to layer {to} ({keys} keys)")
            }
            Intent::KeysSwapped { a, b } => format!("{} and {} swapped", key(a), key(b)),
            Intent::KeyMoved { from, to } => format!("{} moved to {}", key(from), key(to)),
            Intent::KeysFilled {
                layer,
                value,
                positions,
            } => format!(
                "{} keys on layer {layer} set to {}",
                positions.len(),
                catalog.wire_name(*value)
            ),
            Intent::SlotsSwapped { kind, a, b, .. } => format!("{kind:?} {a} and {b} swapped"),
            Intent::SlotCopied { kind, from, to } => format!("{kind:?} {from} copied to {to}"),
        })
        .collect()
}
