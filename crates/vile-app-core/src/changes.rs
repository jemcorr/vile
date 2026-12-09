//! Groups the changes against the comparison point in plain language (from `changes.ts`).
//! Rust sends the facts (diff lines, baseline values); this module only words and orders them.

use std::collections::{BTreeMap, BTreeSet};

use crate::bits::{
    ALT_REPEAT_OPTION_BITS, ALT_REPEAT_OPTION_LABELS, BitName, KEY_OVERRIDE_OPTION_BITS,
    KEY_OVERRIDE_OPTION_LABELS, MOD_BITS, MOD_LABELS, has_bit, lookup,
};
pub use crate::modes::ChangeJump;
use crate::modes::Panel;
use crate::slots::{
    alt_repeat_set, alt_repeat_text, combo_set, combo_text, current_labels, flat, key_override_set,
    key_override_text, macro_set, macro_text, tap_dance_set, tap_dance_text,
};
use vile_session::dto::{
    BaselineDto, BoardKeyDto, DiffLineDto, IntentDto, KeyAtDto, KeyCellDto, KeycodeView, ViewModel,
};

/// One change row or chip: its text, its detail, its hover text and where it leads.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeRow {
    /// Stable id of the row, such as "key-0-r0c1" or "slot-combo-0".
    pub id: String,
    /// The short wording shown in the row.
    pub text: String,
    /// The second part of the wording, may be empty.
    pub detail: String,
    /// The hover text.
    pub title: String,
    /// Where the row leads when it is activated, if anywhere.
    pub jump: Option<ChangeJump>,
}

/// A group of change rows under one heading (a layer, a feature or a file part).
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeGroup {
    /// Stable id of the group, such as "layer-0" or "slot-macro".
    pub id: String,
    /// Sort key; groups are ordered by it. Layers use their number, the layer order group is -1.
    pub rank: i64,
    /// The heading.
    pub title: String,
    /// The count, such as "2 keys · 1 knob" or "1 change".
    pub count: String,
    /// Where the group leads when it is activated, if anywhere.
    pub jump: Option<ChangeJump>,
    /// Compact key changes, shown as wrapping chips.
    pub chips: Vec<ChangeRow>,
    /// Everything else, one line each.
    pub rows: Vec<ChangeRow>,
}

/// The slot families that the change view groups (`SlotSection` in `changes.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SlotSection {
    Combo,
    Macro,
    TapDance,
    KeyOverride,
    AltRepeatKey,
}

impl SlotSection {
    /// Every section in display order (`SLOT_SECTIONS` in `changes.ts`).
    pub const ALL: [SlotSection; 5] = [
        SlotSection::Combo,
        SlotSection::Macro,
        SlotSection::TapDance,
        SlotSection::KeyOverride,
        SlotSection::AltRepeatKey,
    ];

    /// The TS name of the section ("combo", "macro", "tapDance", "keyOverride", "altRepeatKey").
    pub fn id(self) -> &'static str {
        match self {
            SlotSection::Combo => "combo",
            SlotSection::Macro => "macro",
            SlotSection::TapDance => "tapDance",
            SlotSection::KeyOverride => "keyOverride",
            SlotSection::AltRepeatKey => "altRepeatKey",
        }
    }

    /// The section with this TS name, or `None` for any other string.
    pub fn from_id(id: &str) -> Option<SlotSection> {
        SlotSection::ALL.into_iter().find(|s| s.id() == id)
    }
}

/// Whether `section` names one of the slot sections (`isSlotSection` in `changes.ts`).
pub fn is_slot_section(section: &str) -> bool {
    SlotSection::from_id(section).is_some()
}

struct SlotTable {
    panel: Panel,
    title: &'static str,
    group: &'static str,
    rank: i64,
    unit: (&'static str, &'static str),
}

fn slot_table(section: SlotSection) -> SlotTable {
    match section {
        SlotSection::Combo => SlotTable {
            panel: Panel::Combos,
            title: "Combo",
            group: "Combos",
            rank: 1000,
            unit: ("combo", "combos"),
        },
        SlotSection::Macro => SlotTable {
            panel: Panel::Macros,
            title: "Macro",
            group: "Macros",
            rank: 1001,
            unit: ("macro", "macros"),
        },
        SlotSection::TapDance => SlotTable {
            panel: Panel::TapDances,
            title: "Tap dance",
            group: "Tap dances",
            rank: 1002,
            unit: ("tap dance", "tap dances"),
        },
        SlotSection::KeyOverride => SlotTable {
            panel: Panel::KeyOverrides,
            title: "Key override",
            group: "Key overrides",
            rank: 1003,
            unit: ("override", "overrides"),
        },
        SlotSection::AltRepeatKey => SlotTable {
            panel: Panel::AltRepeat,
            title: "Alt repeat",
            group: "Alt repeat",
            rank: 1004,
            unit: ("entry", "entries"),
        },
    }
}

const SECTION_NAMES: &[(&str, &str)] = &[
    ("encoder", "Knobs"),
    ("macro", "Macros"),
    ("tapDance", "Tap dances"),
    ("combo", "Combos"),
    ("keyOverride", "Key overrides"),
    ("altRepeatKey", "Alt repeat"),
    ("settings", "QMK settings"),
];

const META_LABELS: &[(&str, &str)] = &[
    ("version", "File format version"),
    ("uid", "Keyboard ID"),
    ("layout_options", "Layout options"),
    ("vial_protocol", "Vial protocol"),
    ("via_protocol", "VIA protocol"),
    ("layers", "Number of layers"),
    ("matrix", "Matrix size"),
];

/// Tap dance fields: the action index in `tap_dance[n][k]` and the label.
fn tap_dance_field(field: &str) -> Option<(usize, &'static str)> {
    match field {
        "tap" => Some((0, "Tap")),
        "hold" => Some((1, "Hold")),
        "double_tap" => Some((2, "Double tap")),
        "tap_hold" => Some((3, "Tap and hold")),
        _ => None,
    }
}

const LAYER_NAMES: [&str; 16] = [
    "L0", "L1", "L2", "L3", "L4", "L5", "L6", "L7", "L8", "L9", "L10", "L11", "L12", "L13", "L14",
    "L15",
];

fn layer_bits() -> Vec<BitName> {
    LAYER_NAMES
        .iter()
        .enumerate()
        .map(|(bit, &name)| BitName {
            bit: bit as u32,
            name,
        })
        .collect()
}

const KEY_UNIT: (&str, &str) = ("key", "keys");
const KNOB_UNIT: (&str, &str) = ("knob", "knobs");
const CHANGE_UNIT: (&str, &str) = ("change", "changes");
const NAME_UNIT: (&str, &str) = ("name", "names");
const SETTING_UNIT: (&str, &str) = ("setting", "settings");

fn plural(n: usize, unit: (&str, &str)) -> String {
    format!("{n} {}", if n == 1 { unit.0 } else { unit.1 })
}

/// Anything with a keycode and a keycap label: a keycode view or a board cell.
pub trait KeyLabel {
    /// The keycode number.
    fn code(&self) -> u16;
    /// The keycap label, lines separated by "\n".
    fn label(&self) -> &str;
}

impl KeyLabel for KeycodeView {
    fn code(&self) -> u16 {
        self.code
    }
    fn label(&self) -> &str {
        &self.label
    }
}

impl KeyLabel for KeyCellDto {
    fn code(&self) -> u16 {
        self.code
    }
    fn label(&self) -> &str {
        &self.label
    }
}

/// Key or keycap text on one line, without the curated picker words.
pub fn short_label<K: KeyLabel>(key: Option<&K>) -> String {
    let Some(key) = key else {
        return String::new();
    };
    match key.code() {
        0 => "No key".to_string(),
        1 => "Transparent".to_string(),
        _ => key
            .label()
            .split('\n')
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .to_string(),
    }
}

/// Parses a decimal mask as JS `Number` does for these fields; unparsable text is 0.
fn mask(text: &str) -> u32 {
    text.trim().parse::<u32>().unwrap_or(0)
}

/// "+A +B −C" for the bits that turned on, then off. Masks are decimal strings.
fn mask_delta(
    before: &str,
    after: &str,
    bits: &[BitName],
    table: &[(&'static str, &'static str)],
) -> String {
    let (a, b) = (mask(before), mask(after));
    let label = |name: &'static str| lookup(table, name).unwrap_or(name);
    let on = bits
        .iter()
        .filter(|bit| !has_bit(a, bit.bit) && has_bit(b, bit.bit))
        .map(|bit| format!("+{}", label(bit.name)));
    let off = bits
        .iter()
        .filter(|bit| has_bit(a, bit.bit) && !has_bit(b, bit.bit))
        .map(|bit| format!("−{}", label(bit.name)));
    on.chain(off).collect::<Vec<_>>().join(" ")
}

/// "Enabled on, Replace off" for each option bit that changed.
fn option_delta(
    before: &str,
    after: &str,
    bits: &[BitName],
    labels: &[(&'static str, &'static str)],
) -> String {
    let (a, b) = (mask(before), mask(after));
    bits.iter()
        .filter(|bit| has_bit(a, bit.bit) != has_bit(b, bit.bit))
        .map(|bit| {
            format!(
                "{} {}",
                lookup(labels, bit.name).unwrap_or(bit.name),
                if has_bit(b, bit.bit) { "on" } else { "off" }
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The diff lines with the names-file retry line of the view's pending diff, once.
fn with_retry_line(lines: &[DiffLineDto], view: &ViewModel) -> Vec<DiffLineDto> {
    let is_retry = |line: &DiffLineDto| line.section == "names" && line.index.is_none();
    let mut out = lines.to_vec();
    if lines.iter().any(is_retry) {
        return out;
    }
    if let Some(retry) = view.pending_diff.iter().find(|line| is_retry(line)) {
        out.push(retry.clone());
    }
    out
}

/// A line that only says a file part is present or absent in one of the two versions.
fn is_presence(line: &DiffLineDto) -> bool {
    let state = |text: &str| text == "present" || text == "(absent)";
    line.index.is_none() && line.field.is_none() && state(&line.old) && state(&line.new)
}

/// Slot indices that differ at the comparison point, for the slot grid markers.
pub fn changed_slots(view: Option<&ViewModel>) -> BTreeMap<SlotSection, BTreeSet<usize>> {
    let mut sets: BTreeMap<SlotSection, BTreeSet<usize>> = SlotSection::ALL
        .iter()
        .map(|&section| (section, BTreeSet::new()))
        .collect();
    let lines: &[DiffLineDto] = match view {
        Some(v) => v.diff.as_slice(),
        None => &[],
    };
    for line in lines {
        let Some(index) = line.index else {
            continue;
        };
        let section = if line.section == "names" {
            match line.field.as_deref() {
                Some("combo") => Some(SlotSection::Combo),
                Some("macro") => Some(SlotSection::Macro),
                _ => None,
            }
        } else {
            SlotSection::from_id(&line.section)
        };
        if let Some(section) = section {
            sets.entry(section).or_default().insert(index);
        }
    }
    sets
}

/// Total of the chips and rows of every group.
pub fn change_count(groups: &[ChangeGroup]) -> usize {
    groups
        .iter()
        .map(|group| group.chips.len() + group.rows.len())
        .sum()
}

/// Groups the changes of `view` (`changeGroups` in `changes.ts` with its defaults).
pub fn change_groups(view: &ViewModel) -> Vec<ChangeGroup> {
    change_groups_with(view, None, None)
}

/// Groups the changes by where they live. `lines` defaults to the story's rest (or the view's diff)
/// and `reference` to the story's reference (or the view's baseline). Each intent of the story is
/// one row or chip placed in front of the diff rows of its group.
pub fn change_groups_with(
    view: &ViewModel,
    lines: Option<&[DiffLineDto]>,
    reference: Option<&BaselineDto>,
) -> Vec<ChangeGroup> {
    let lines: &[DiffLineDto] = match lines {
        Some(lines) => lines,
        None => match &view.story {
            Some(story) => story.rest.as_slice(),
            None => view.diff.as_slice(),
        },
    };
    let reference: &BaselineDto = match reference {
        Some(reference) => reference,
        None => match &view.story {
            Some(story) => &story.reference,
            None => &view.baseline,
        },
    };
    let input = with_retry_line(lines, view);
    let keys: &[BoardKeyDto] = match &view.board {
        Some(board) => board.keys.as_slice(),
        None => &[],
    };

    let mut layer_chips: BTreeMap<usize, Vec<ChangeRow>> = BTreeMap::new();
    let mut layer_knobs: BTreeMap<usize, Vec<ChangeRow>> = BTreeMap::new();
    let mut slot_lines: BTreeMap<SlotSection, BTreeMap<usize, Vec<DiffLineDto>>> = BTreeMap::new();
    let mut names: Vec<ChangeRow> = Vec::new();
    let mut settings: Vec<ChangeRow> = Vec::new();
    let mut file: Vec<ChangeRow> = Vec::new();

    for line in &input {
        if line.section == "layout"
            && let (Some(layer), Some(key_id)) = (line.layer, line.key_id.as_deref())
        {
            let Some(index) = keys.iter().position(|key| key.id == key_id) else {
                continue;
            };
            let key = &keys[index];
            let Some(cell) = view.layers.get(layer).and_then(|cells| cells.get(index)) else {
                continue;
            };
            let old = reference.keycodes.get(&cell.path);
            let old_text = or_text(short_label(old), &line.old_description);
            let old_description =
                old.map_or(line.old_description.as_str(), |k| k.description.as_str());
            layer_chips.entry(layer).or_default().push(ChangeRow {
                id: format!("key-{layer}-{key_id}"),
                text: format!("{old_text} → {}", short_label(Some(cell))),
                detail: String::new(),
                title: format!(
                    "{}: {old_description} → {} ({} → {})",
                    key.name.as_deref().unwrap_or(&key.id),
                    cell.description,
                    line.old,
                    line.new
                ),
                jump: Some(ChangeJump::Keys {
                    layer,
                    key_ids: vec![key_id.to_string()],
                }),
            });
        } else if line.section == "encoder"
            && let (Some(layer), Some(index), Some(field)) =
                (line.layer, line.index, line.field.as_deref())
            && (field == "cw" || field == "ccw")
        {
            let cw = field == "cw";
            // Index 0 is counterclockwise (vial-qmk vial.c 133, 136).
            let path = format!("encoder_layout[{layer}][{index}][{}]", u8::from(cw));
            let text = format!(
                "Knob {} {}",
                index + 1,
                if cw { "clockwise" } else { "counterclockwise" }
            );
            let detail = format!(
                "{} → {}",
                or_text(
                    short_label(reference.keycodes.get(&path)),
                    &line.old_description
                ),
                or_text(short_label(view.keycodes.get(&path)), &line.new_description)
            );
            layer_knobs.entry(layer).or_default().push(ChangeRow {
                id: format!("knob-{layer}-{index}-{field}"),
                title: format!("{text}: {detail}"),
                text,
                detail,
                jump: Some(ChangeJump::Layer { layer }),
            });
        } else if let Some(section) = SlotSection::from_id(&line.section)
            && let Some(index) = line.index
        {
            slot_lines
                .entry(section)
                .or_default()
                .entry(index)
                .or_default()
                .push(line.clone());
        } else if line.section == "names" {
            names.push(name_row(line));
        } else if line.section == "settings"
            && let Some(field) = line.field.as_deref()
        {
            let show = |value: &str| {
                if value == "(none)" {
                    "not set".to_string()
                } else {
                    value.to_string()
                }
            };
            settings.push(row(
                format!("setting-{field}"),
                format!("QMK setting {field}"),
                format!("{} → {}", show(&line.old), show(&line.new)),
                None,
            ));
        } else if is_presence(line) {
            let section = lookup(SECTION_NAMES, &line.section).map_or(line.section.as_str(), |s| s);
            file.push(row(
                format!("presence-{}", line.section),
                format!("{section} section"),
                if line.new == "present" {
                    "Added".to_string()
                } else {
                    "Removed".to_string()
                },
                None,
            ));
        } else if line.section == "meta"
            && let Some(field) = line.field.as_deref()
        {
            file.push(row(
                format!("meta-{field}"),
                lookup(META_LABELS, field).map_or(field, |s| s).to_string(),
                format!("{} → {}", line.old, line.new),
                None,
            ));
        }
    }

    let mut intent_chips: BTreeMap<usize, Vec<ChangeRow>> = BTreeMap::new();
    let mut intent_rows: BTreeMap<usize, Vec<ChangeRow>> = BTreeMap::new();
    let mut intent_slot_rows: BTreeMap<SlotSection, Vec<ChangeRow>> = BTreeMap::new();
    if let Some(story) = &view.story {
        for (index, intent) in story.intents.iter().enumerate() {
            let Some(placed) = intent_change(view, intent, index) else {
                continue;
            };
            match placed.place {
                IntentPlace::Slot(section) => intent_slot_rows
                    .entry(section)
                    .or_default()
                    .push(placed.row),
                IntentPlace::Layer(layer) if placed.chip => {
                    intent_chips.entry(layer).or_default().push(placed.row)
                }
                IntentPlace::Layer(layer) => intent_rows.entry(layer).or_default().push(placed.row),
            }
        }
    }

    let mut groups: Vec<ChangeGroup> = Vec::new();
    let layers: BTreeSet<usize> = layer_chips
        .keys()
        .chain(layer_knobs.keys())
        .chain(intent_chips.keys())
        .chain(intent_rows.keys())
        .copied()
        .collect();
    for layer in layers {
        let chips: Vec<ChangeRow> = intent_chips
            .get(&layer)
            .into_iter()
            .flatten()
            .chain(layer_chips.get(&layer).into_iter().flatten())
            .cloned()
            .collect();
        let rows: Vec<ChangeRow> = intent_rows
            .get(&layer)
            .into_iter()
            .flatten()
            .chain(layer_knobs.get(&layer).into_iter().flatten())
            .cloned()
            .collect();
        let holds_intent = intent_chips.get(&layer).map_or(0, Vec::len)
            + intent_rows.get(&layer).map_or(0, Vec::len)
            > 0;
        let counts: Vec<String> = if holds_intent {
            vec![plural(chips.len() + rows.len(), CHANGE_UNIT)]
        } else {
            [
                (!chips.is_empty()).then(|| plural(chips.len(), KEY_UNIT)),
                (!rows.is_empty()).then(|| plural(rows.len(), KNOB_UNIT)),
            ]
            .into_iter()
            .flatten()
            .collect()
        };
        let name = view.names.layers.get(&layer).filter(|n| !n.is_empty());
        groups.push(ChangeGroup {
            id: format!("layer-{layer}"),
            rank: layer as i64,
            title: match name {
                Some(name) => format!("Layer {layer} · {name}"),
                None => format!("Layer {layer}"),
            },
            count: counts.join(" · "),
            jump: Some(ChangeJump::Layer { layer }),
            chips,
            rows,
        });
    }

    for section in SlotSection::ALL {
        let by_slot = slot_lines.get(&section);
        let mut rows = intent_slot_rows.remove(&section).unwrap_or_default();
        if by_slot.is_none() && rows.is_empty() {
            continue;
        }
        let table = slot_table(section);
        if let Some(by_slot) = by_slot {
            for (&index, slot) in by_slot {
                rows.push(slot_row(section, index, slot, view, reference));
            }
        }
        groups.push(ChangeGroup {
            id: format!("slot-{}", section.id()),
            rank: table.rank,
            title: table.group.to_string(),
            count: plural(rows.len(), table.unit),
            jump: rows.first().and_then(|row| row.jump.clone()),
            chips: Vec::new(),
            rows,
        });
    }

    if !names.is_empty() {
        groups.push(ChangeGroup {
            id: "names".to_string(),
            rank: 1005,
            title: "Names".to_string(),
            count: plural(names.len(), NAME_UNIT),
            jump: None,
            chips: Vec::new(),
            rows: names,
        });
    }
    if !settings.is_empty() {
        groups.push(ChangeGroup {
            id: "settings".to_string(),
            rank: 1006,
            title: "QMK settings".to_string(),
            count: plural(settings.len(), SETTING_UNIT),
            jump: None,
            chips: Vec::new(),
            rows: settings,
        });
    }
    if !file.is_empty() {
        groups.push(ChangeGroup {
            id: "file".to_string(),
            rank: 1007,
            title: "File".to_string(),
            count: plural(file.len(), CHANGE_UNIT),
            jump: None,
            chips: Vec::new(),
            rows: file,
        });
    }
    if let Some(IntentDto::LayersReordered { order, renumbered }) =
        view.story.as_ref().and_then(|story| {
            story
                .intents
                .iter()
                .find(|intent| matches!(intent, IntentDto::LayersReordered { .. }))
        })
    {
        groups.push(layer_order_group(view, order, *renumbered));
    }
    groups.sort_by_key(|group| group.rank);
    groups
}

/// `text`, or `fallback` when `text` is empty (the TS `text || fallback`).
fn or_text(text: String, fallback: &str) -> String {
    if text.is_empty() {
        fallback.to_string()
    } else {
        text
    }
}

/// A row whose title is "text: detail".
fn row(id: String, text: String, detail: String, jump: Option<ChangeJump>) -> ChangeRow {
    let title = format!("{text}: {detail}");
    ChangeRow {
        id,
        text,
        detail,
        title,
        jump,
    }
}

/// The layers in another order, as one row: a swap, a move, or a count of the layers that moved.
/// `order[now] = old`. Layer names come from the saved names, by the original layer number.
fn layer_order_group(view: &ViewModel, order: &[usize], renumbered: bool) -> ChangeGroup {
    let name = |layer: usize| match view
        .baseline
        .names
        .layers
        .get(&layer)
        .filter(|saved| !saved.is_empty())
    {
        Some(saved) => format!("{saved} ({layer})"),
        None => format!("layer {layer}"),
    };
    let moved: Vec<usize> = (0..order.len()).filter(|&now| order[now] != now).collect();
    let swapped = moved.len() == 2 && order[moved[0]] == moved[1] && order[moved[1]] == moved[0];
    let single = if swapped { None } else { single_move(order) };
    let text = if swapped {
        format!("Swapped {} and {}", name(moved[0]), name(moved[1]))
    } else if let Some(single) = single {
        format!("Moved {} to position {}", name(single.from), single.to)
    } else {
        format!("Reordered {} layers", moved.len())
    };
    let mut olds: Vec<usize> = moved.iter().map(|&now| order[now]).collect();
    olds.sort_unstable();
    let lines: Vec<String> = olds
        .iter()
        .map(|&old| {
            let now = order
                .iter()
                .position(|&x| x == old)
                .map_or(-1, |p| p as i64);
            format!("Layer {old} is now layer {now}.")
        })
        .collect();
    let jump = moved.first().map(|&layer| ChangeJump::Layer { layer });
    let row = ChangeRow {
        id: "layer-order-row".to_string(),
        text: text.clone(),
        detail: if renumbered {
            "Layer keys renumbered".to_string()
        } else {
            String::new()
        },
        title: format!("{text}. {}", lines.join(" ")),
        jump: jump.clone(),
    };
    ChangeGroup {
        id: "layer-order".to_string(),
        rank: -1,
        title: "Layer order".to_string(),
        count: plural(1, CHANGE_UNIT),
        jump,
        chips: Vec::new(),
        rows: vec![row],
    }
}

/// A single layer move that gives `order`: `from` (old layer) and `to` (new position).
struct LayerMove {
    from: usize,
    to: usize,
}

/// The one move that gives `order`, or `None`.
fn single_move(order: &[usize]) -> Option<LayerMove> {
    let n = order.len();
    for from in 0..n {
        for to in 0..n {
            if from == to {
                continue;
            }
            let mut moved: Vec<usize> = (0..n).filter(|&i| i != from).collect();
            moved.insert(to, from);
            if moved
                .iter()
                .enumerate()
                .all(|(now, &old)| old == order[now])
            {
                return Some(LayerMove { from, to });
            }
        }
    }
    None
}

/// Where an intent is shown: a layer (its chip or row) or a slot section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntentPlace {
    Layer(usize),
    Slot(SlotSection),
}

/// One intent as a chip or row, with where it goes.
struct Placed {
    place: IntentPlace,
    chip: bool,
    row: ChangeRow,
}

/// The slot section of a story feature name (`IntentDto.feature`), or `None`.
fn feature_section(feature: &str) -> Option<SlotSection> {
    match feature {
        "combo" => Some(SlotSection::Combo),
        "macro" => Some(SlotSection::Macro),
        "tapDance" => Some(SlotSection::TapDance),
        "keyOverride" => Some(SlotSection::KeyOverride),
        "altRepeat" => Some(SlotSection::AltRepeatKey),
        _ => None,
    }
}

/// The current cell of a key, from its board key id.
fn cell_of<'a>(view: &'a ViewModel, key: &KeyAtDto) -> Option<&'a KeyCellDto> {
    let index = view
        .board
        .as_ref()?
        .keys
        .iter()
        .position(|board| board.id == key.key_id)?;
    view.layers.get(key.layer)?.get(index)
}

/// The key's name when it has one, else its id ("r0c2").
fn key_name(view: &ViewModel, key: &KeyAtDto) -> String {
    view.board
        .as_ref()
        .and_then(|board| board.keys.iter().find(|b| b.id == key.key_id))
        .and_then(|b| b.name.as_deref())
        .filter(|name| !name.is_empty())
        .unwrap_or(&key.key_id)
        .to_string()
}

/// The current label of a key, for "W ⇄ L" style text.
fn key_label(view: &ViewModel, key: &KeyAtDto) -> String {
    or_text(short_label(cell_of(view, key)), &key.key_id)
}

/// Whether slot `index` of `section` holds anything in the view.
fn slot_is_set(view: &ViewModel, section: SlotSection, index: usize) -> bool {
    match section {
        SlotSection::Combo => view
            .combos
            .iter()
            .any(|slot| slot.index == index && combo_set(slot)),
        SlotSection::Macro => view
            .macros
            .iter()
            .any(|slot| slot.index == index && macro_set(slot)),
        SlotSection::TapDance => view
            .tap_dances
            .iter()
            .any(|slot| slot.index == index && tap_dance_set(slot)),
        SlotSection::KeyOverride => view
            .key_overrides
            .iter()
            .any(|slot| slot.index == index && key_override_set(slot)),
        SlotSection::AltRepeatKey => view
            .alt_repeat_keys
            .iter()
            .any(|slot| slot.index == index && alt_repeat_set(slot)),
    }
}

/// One intent as a chip or row. `None` for an intent the sheet cannot name.
fn intent_change(view: &ViewModel, intent: &IntentDto, index: usize) -> Option<Placed> {
    let id = format!("intent-{}-{index}", intent_kind(intent));
    match intent {
        // Shown as the layer-order group, not as a row of a layer.
        IntentDto::LayersReordered { .. } => None,
        IntentDto::LayerFilled { layer, value, keys } => {
            let detail = plural(*keys, KEY_UNIT);
            let text = match value.as_str() {
                "KC_NO" => "Cleared all keys".to_string(),
                "KC_TRNS" => "Made all keys transparent".to_string(),
                _ => format!("Set all keys to {value}"),
            };
            Some(Placed {
                place: IntentPlace::Layer(*layer),
                chip: false,
                row: row(id, text, detail, Some(ChangeJump::Layer { layer: *layer })),
            })
        }
        IntentDto::LayerCopied { from, to, keys } => {
            let name = view.names.layers.get(from).filter(|n| !n.is_empty());
            let text = match name {
                Some(name) => format!("Copied from layer {from} · {name}"),
                None => format!("Copied from layer {from}"),
            };
            Some(Placed {
                place: IntentPlace::Layer(*to),
                chip: false,
                row: row(
                    id,
                    text,
                    plural(*keys, KEY_UNIT),
                    Some(ChangeJump::Layer { layer: *to }),
                ),
            })
        }
        IntentDto::KeysSwapped { a, b } => {
            let same_layer = a.layer == b.layer;
            let text = format!(
                "{} ⇄ {}{}",
                key_label(view, a),
                key_label(view, b),
                if same_layer {
                    String::new()
                } else {
                    format!(" (layer {})", b.layer)
                }
            );
            let title = format!(
                "Swapped {} and {}{}",
                key_name(view, a),
                key_name(view, b),
                if same_layer {
                    String::new()
                } else {
                    format!(", on layers {} and {}", a.layer, b.layer)
                }
            );
            let key_ids = if same_layer {
                vec![a.key_id.clone(), b.key_id.clone()]
            } else {
                vec![a.key_id.clone()]
            };
            Some(Placed {
                place: IntentPlace::Layer(a.layer),
                chip: true,
                row: ChangeRow {
                    id,
                    text,
                    detail: String::new(),
                    title,
                    jump: Some(ChangeJump::Keys {
                        layer: a.layer,
                        key_ids,
                    }),
                },
            })
        }
        IntentDto::KeyMoved { from, to } => {
            let replaced =
                cell_of(view, to).and_then(|cell| view.baseline.keycodes.get(&cell.path));
            let replaced_text = match replaced {
                Some(key) if key.code != 0 => format!(" It replaced {}.", short_label(Some(key))),
                _ => String::new(),
            };
            let text = format!("Moved {}", key_label(view, to));
            let title = format!(
                "{text} from {} to {}. {} is now empty.{replaced_text}",
                key_name(view, from),
                key_name(view, to),
                key_name(view, from)
            );
            Some(Placed {
                place: IntentPlace::Layer(to.layer),
                chip: true,
                row: ChangeRow {
                    id,
                    text,
                    detail: String::new(),
                    title,
                    jump: Some(ChangeJump::Keys {
                        layer: to.layer,
                        key_ids: vec![to.key_id.clone()],
                    }),
                },
            })
        }
        IntentDto::KeysFilled { layer, value, keys } => {
            let n = keys.len();
            let text = match value.as_str() {
                "KC_NO" => format!("Cleared {n} keys"),
                "KC_TRNS" => format!("Made {n} keys transparent"),
                _ => format!("Set {n} keys to {value}"),
            };
            Some(Placed {
                place: IntentPlace::Layer(*layer),
                chip: false,
                row: ChangeRow {
                    id,
                    title: text.clone(),
                    text,
                    detail: String::new(),
                    jump: Some(ChangeJump::Keys {
                        layer: *layer,
                        key_ids: keys.clone(),
                    }),
                },
            })
        }
        IntentDto::SlotsSwapped {
            feature,
            a,
            b,
            renumbered,
        } => {
            let section = feature_section(feature)?;
            let table = slot_table(section);
            let word = table.title.to_lowercase();
            let mut text = format!("Swapped {word} {a} and {word} {b}");
            let mut index = *a;
            if !slot_is_set(view, section, *a) && slot_is_set(view, section, *b) {
                text = format!("Moved {word} {a} to {word} {b}");
                index = *b;
            } else if slot_is_set(view, section, *a) && !slot_is_set(view, section, *b) {
                text = format!("Moved {word} {b} to {word} {a}");
                index = *a;
            }
            let detail = if *renumbered {
                "References renumbered".to_string()
            } else {
                String::new()
            };
            let title = if detail.is_empty() {
                text.clone()
            } else {
                format!("{text}: {detail}")
            };
            Some(Placed {
                place: IntentPlace::Slot(section),
                chip: false,
                row: ChangeRow {
                    id,
                    text,
                    detail,
                    title,
                    jump: Some(ChangeJump::Slot {
                        panel: table.panel,
                        index,
                    }),
                },
            })
        }
        IntentDto::SlotCopied { feature, from, to } => {
            let section = feature_section(feature)?;
            let table = slot_table(section);
            let word = table.title.to_lowercase();
            let text = format!("Copied {word} {from} to {word} {to}");
            Some(Placed {
                place: IntentPlace::Slot(section),
                chip: false,
                row: ChangeRow {
                    id,
                    title: text.clone(),
                    text,
                    detail: String::new(),
                    jump: Some(ChangeJump::Slot {
                        panel: table.panel,
                        index: *to,
                    }),
                },
            })
        }
    }
}

/// The TS `kind` of an intent, used in row ids.
fn intent_kind(intent: &IntentDto) -> &'static str {
    match intent {
        IntentDto::LayersReordered { .. } => "layersReordered",
        IntentDto::LayerFilled { .. } => "layerFilled",
        IntentDto::LayerCopied { .. } => "layerCopied",
        IntentDto::KeysSwapped { .. } => "keysSwapped",
        IntentDto::KeyMoved { .. } => "keyMoved",
        IntentDto::KeysFilled { .. } => "keysFilled",
        IntentDto::SlotsSwapped { .. } => "slotsSwapped",
        IntentDto::SlotCopied { .. } => "slotCopied",
    }
}

/// The row for a name line. A line without an index is the names-file retry.
fn name_row(line: &DiffLineDto) -> ChangeRow {
    let Some(index) = line.index else {
        let detail = "Not saved yet. Saving retries it.";
        return ChangeRow {
            id: "names-file".to_string(),
            text: "Names file".to_string(),
            detail: detail.to_string(),
            title: format!("Names file: {detail}"),
            jump: None,
        };
    };
    let field = line.field.as_deref().unwrap_or("");
    let mut chars = field.chars();
    let capitalized = match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    };
    let text = format!("{capitalized} {index}");
    let detail = if line.old.is_empty() {
        format!("Named “{}”", line.new)
    } else if line.new.is_empty() {
        format!("Name removed (was “{}”)", line.old)
    } else {
        format!("“{}” → “{}”", line.old, line.new)
    };
    let jump = match field {
        "layer" => Some(ChangeJump::Layer { layer: index }),
        "macro" => Some(ChangeJump::Slot {
            panel: Panel::Macros,
            index,
        }),
        "combo" => Some(ChangeJump::Slot {
            panel: Panel::Combos,
            index,
        }),
        _ => None,
    };
    ChangeRow {
        id: format!("name-{field}-{index}"),
        text,
        title: format!(
            "{detail}. Names are saved next to the layout and compared with the last save."
        ),
        detail,
        jump,
    }
}

/// The comparison of one slot: whether each side holds it, and the text of each side.
struct SlotState {
    cur_set: bool,
    base_set: bool,
    cur_text: String,
    base_text: String,
}

fn slot_state(
    section: SlotSection,
    index: usize,
    view: &ViewModel,
    reference: &BaselineDto,
) -> SlotState {
    let cur_label = current_labels(Some(view));
    let ref_label = |path: &str| {
        reference
            .keycodes
            .get(path)
            .map(|k| k.label.clone())
            .or_else(|| view.keycodes.get(path).map(|k| k.label.clone()))
    };
    match section {
        SlotSection::Combo => {
            let cur = view.combos.iter().find(|s| s.index == index);
            let base = reference.combos.iter().find(|s| s.index == index);
            SlotState {
                cur_set: cur.is_some_and(combo_set),
                base_set: base.is_some_and(combo_set),
                cur_text: cur.map_or_else(String::new, |c| flat(&combo_text(c, &cur_label, None))),
                base_text: base
                    .map_or_else(String::new, |b| flat(&combo_text(b, &ref_label, None))),
            }
        }
        SlotSection::Macro => {
            let cur = view.macros.iter().find(|s| s.index == index);
            let base = reference.macros.iter().find(|s| s.index == index);
            SlotState {
                cur_set: cur.is_some_and(macro_set),
                base_set: base.is_some_and(macro_set),
                cur_text: cur.map_or_else(String::new, |m| flat(&macro_text(m, &cur_label, None))),
                base_text: base
                    .map_or_else(String::new, |m| flat(&macro_text(m, &ref_label, None))),
            }
        }
        SlotSection::TapDance => {
            let cur = view.tap_dances.iter().find(|s| s.index == index);
            let base = reference.tap_dances.iter().find(|s| s.index == index);
            SlotState {
                cur_set: cur.is_some_and(tap_dance_set),
                base_set: base.is_some_and(tap_dance_set),
                cur_text: cur
                    .map_or_else(String::new, |t| flat(&tap_dance_text(t, &cur_label, false))),
                base_text: base
                    .map_or_else(String::new, |t| flat(&tap_dance_text(t, &ref_label, false))),
            }
        }
        SlotSection::KeyOverride => {
            let cur = view.key_overrides.iter().find(|s| s.index == index);
            let base = reference.key_overrides.iter().find(|s| s.index == index);
            SlotState {
                cur_set: cur.is_some_and(key_override_set),
                base_set: base.is_some_and(key_override_set),
                cur_text: cur.map_or_else(String::new, |k| flat(&key_override_text(k, &cur_label))),
                base_text: base
                    .map_or_else(String::new, |k| flat(&key_override_text(k, &ref_label))),
            }
        }
        SlotSection::AltRepeatKey => {
            let cur = view.alt_repeat_keys.iter().find(|s| s.index == index);
            let base = reference.alt_repeat_keys.iter().find(|s| s.index == index);
            SlotState {
                cur_set: cur.is_some_and(alt_repeat_set),
                base_set: base.is_some_and(alt_repeat_set),
                cur_text: cur.map_or_else(String::new, |a| flat(&alt_repeat_text(a, &cur_label))),
                base_text: base.map_or_else(String::new, |a| flat(&alt_repeat_text(a, &ref_label))),
            }
        }
    }
}

/// One row for a feature slot, with every field change of that slot in its detail.
fn slot_row(
    section: SlotSection,
    index: usize,
    lines: &[DiffLineDto],
    view: &ViewModel,
    reference: &BaselineDto,
) -> ChangeRow {
    let table = slot_table(section);
    let jump = ChangeJump::Slot {
        panel: table.panel,
        index,
    };
    let mut text = format!("{} {index}", table.title);
    let name = match section {
        SlotSection::Combo => view.names.combos.get(&index),
        SlotSection::Macro => view.names.macros.get(&index),
        _ => None,
    }
    .filter(|n| !n.is_empty());
    if let Some(name) = name {
        text.push_str(" · ");
        text.push_str(name);
    }
    let state = slot_state(section, index, view, reference);
    let detail = if state.cur_set && !state.base_set {
        format!("New: {}", state.cur_text)
    } else if !state.cur_set && state.base_set {
        format!("Removed: {}", state.base_text)
    } else if matches!(section, SlotSection::Combo | SlotSection::Macro) {
        if (!state.cur_set && !state.base_set) || state.cur_text == state.base_text {
            "Changed".to_string()
        } else {
            format!("{} · was {}", state.cur_text, state.base_text)
        }
    } else {
        lines
            .iter()
            .map(|line| slot_field_phrase(section, index, line, view, reference))
            .collect::<Vec<_>>()
            .join(" · ")
    };
    ChangeRow {
        id: format!("slot-{}-{index}", section.id()),
        title: format!("{text}: {detail}"),
        text,
        detail,
        jump: Some(jump),
    }
}

/// The words for one field line of a feature slot.
fn slot_field_phrase(
    section: SlotSection,
    index: usize,
    line: &DiffLineDto,
    view: &ViewModel,
    reference: &BaselineDto,
) -> String {
    let field = line.field.as_deref().unwrap_or("");
    let pair = |path: &str, label: &str| {
        format!(
            "{label}: {} → {}",
            or_text(
                short_label(reference.keycodes.get(path)),
                &line.old_description
            ),
            or_text(short_label(view.keycodes.get(path)), &line.new_description)
        )
    };
    match section {
        SlotSection::TapDance => {
            if field == "term" {
                return format!("Tapping term: {} → {} ms", line.old, line.new);
            }
            match tap_dance_field(field) {
                Some((k, label)) => pair(&format!("tap_dance[{index}][{k}]"), label),
                None => field.to_string(),
            }
        }
        SlotSection::KeyOverride => {
            let path = |name: &str| format!("key_override[{index}].{name}");
            match field {
                "trigger" => pair(&path("trigger"), "Trigger"),
                "replacement" => pair(&path("replacement"), "Replacement"),
                "layers" => format!(
                    "Layers: {}",
                    mask_delta(&line.old, &line.new, &layer_bits(), &[])
                ),
                "trigger_mods" => format!(
                    "Trigger mods: {}",
                    mask_delta(&line.old, &line.new, MOD_BITS, MOD_LABELS)
                ),
                "negative_mod_mask" => format!(
                    "Negative mods: {}",
                    mask_delta(&line.old, &line.new, MOD_BITS, MOD_LABELS)
                ),
                "suppressed_mods" => format!(
                    "Suppressed mods: {}",
                    mask_delta(&line.old, &line.new, MOD_BITS, MOD_LABELS)
                ),
                "options" => option_delta(
                    &line.old,
                    &line.new,
                    KEY_OVERRIDE_OPTION_BITS,
                    KEY_OVERRIDE_OPTION_LABELS,
                ),
                _ => field.to_string(),
            }
        }
        SlotSection::AltRepeatKey => match field {
            "keycode" => pair(&format!("alt_repeat_key[{index}].keycode"), "Key"),
            "alt_keycode" => pair(&format!("alt_repeat_key[{index}].alt_keycode"), "Alternate"),
            "allowed_mods" => format!(
                "Allowed mods: {}",
                mask_delta(&line.old, &line.new, MOD_BITS, MOD_LABELS)
            ),
            "options" => option_delta(
                &line.old,
                &line.new,
                ALT_REPEAT_OPTION_BITS,
                ALT_REPEAT_OPTION_LABELS,
            ),
            _ => field.to_string(),
        },
        SlotSection::Combo | SlotSection::Macro => line.line.clone(),
    }
}

/// The wording of a failed comparison with the last Git commit.
pub fn compare_error_text(raw: &str, file: &str) -> String {
    let prefix = "Can't compare with the last commit: ";
    let lower = raw.to_ascii_lowercase();
    if lower.contains("not a git repository") {
        return format!("{prefix}{file} is not in a Git repository.");
    }
    if lower.contains("does not exist in")
        || lower.contains("exists on disk, but not in")
        || lower.contains("invalid object name")
        || lower.contains("bad revision")
        || lower.contains("unknown revision")
    {
        return format!("{prefix}{file} has no commit yet.");
    }
    if lower.contains("git is not installed") {
        return format!("{prefix}Git is not installed.");
    }
    format!("{prefix}{raw}")
}
