//! Combo, macro, tap-dance, key-override and alt-repeat slot texts, feature jumps, combo
//! overlays and the mini board (from `slots.ts`, `combos.ts`, `miniboard.ts` and `macros.ts`).

use crate::bits::{ALT_REPEAT_OPTION_BITS, KEY_OVERRIDE_OPTION_BITS, MOD_BITS, has_bit};
use crate::geometry::{Point, rotate};
use crate::modes::{ChangeJump, Panel};
use vile_session::dto::{
    AltRepeatDto, BoardKeyDto, ComboDto, KeyCellDto, KeyOverrideDto, MacroActionDto, MacroDto,
    PlaceDto, SlotUseDto, TapDanceDto, ViewModel,
};

/// The keycap label at a keycode path ("combo[0][1]"), or `None` when there is none.
pub type LabelOf<'a> = dyn Fn(&str) -> Option<String> + 'a;

/// The kinds of feature slot. `id()` is the TS name used in texts and wire fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotKind {
    Combo,
    Macro,
    TapDance,
    KeyOverride,
    AltRepeat,
}

impl SlotKind {
    /// The TS name of the kind ("combo", "macro", "tapDance", "keyOverride", "altRepeat").
    pub fn id(self) -> &'static str {
        match self {
            SlotKind::Combo => "combo",
            SlotKind::Macro => "macro",
            SlotKind::TapDance => "tapDance",
            SlotKind::KeyOverride => "keyOverride",
            SlotKind::AltRepeat => "altRepeat",
        }
    }

    /// The kind with this TS name, or `None` for any other string.
    pub fn from_id(id: &str) -> Option<SlotKind> {
        match id {
            "combo" => Some(SlotKind::Combo),
            "macro" => Some(SlotKind::Macro),
            "tapDance" => Some(SlotKind::TapDance),
            "keyOverride" => Some(SlotKind::KeyOverride),
            "altRepeat" => Some(SlotKind::AltRepeat),
            _ => None,
        }
    }
}

/// Labels at the current document: the keycap label at `path`, if the view has one.
pub fn current_labels(view: Option<&ViewModel>) -> impl Fn(&str) -> Option<String> + '_ {
    move |path| {
        view.and_then(|v| v.keycodes.get(path))
            .map(|k| k.label.clone())
    }
}

/// Labels at the comparison point: the baseline label where the baseline has the path, else the
/// current one.
pub fn baseline_labels(view: Option<&ViewModel>) -> impl Fn(&str) -> Option<String> + '_ {
    move |path| {
        view.and_then(|v| {
            v.baseline
                .keycodes
                .get(path)
                .map(|k| k.label.clone())
                .or_else(|| v.keycodes.get(path).map(|k| k.label.clone()))
        })
    }
}

/// Replaces line breaks with spaces. Keycap labels hold "\n" between lines; text outside a
/// keycap uses one line.
pub fn flat(text: &str) -> String {
    text.replace('\n', " ")
}

/// The TS `label || key` fallback: an empty or missing label falls back to the wire name.
fn or_else_key(label: Option<String>, key: &str) -> String {
    match label {
        Some(l) if !l.is_empty() => l,
        _ => key.to_string(),
    }
}

/// The TS `a || b` fallback for two strings: `b` when `a` is empty.
fn or_str<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.is_empty() { b } else { a }
}

/// The TS `text || "…"` placeholder for a missing trigger or output.
fn or_dots(text: String) -> String {
    if text.is_empty() {
        "…".to_string()
    } else {
        text
    }
}

/// Whether a combo has at least one trigger or an output.
pub fn combo_set(combo: &ComboDto) -> bool {
    combo.keys.iter().any(|key| key != "KC_NO") || combo.output != "KC_NO"
}

/// "triggers → output", or the combo name when it has one (`name` ignored when empty). Empty for
/// an empty slot.
pub fn combo_text(combo: &ComboDto, label: &LabelOf<'_>, name: Option<&str>) -> String {
    if !combo_set(combo) {
        return String::new();
    }
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        return name.to_string();
    }
    let triggers: Vec<String> = combo
        .keys
        .iter()
        .enumerate()
        .filter(|(_, key)| key.as_str() != "KC_NO")
        .map(|(i, key)| or_else_key(label(&format!("combo[{}][{i}]", combo.index)), key))
        .filter(|text| !text.is_empty())
        .collect();
    let output = if combo.output == "KC_NO" {
        ""
    } else {
        or_str(&combo.output_label, &combo.output)
    };
    format!(
        "{} → {}",
        or_dots(triggers.join(" + ")),
        or_dots(output.to_string())
    )
}

/// Whether a macro has at least one action.
pub fn macro_set(mac: &MacroDto) -> bool {
    !mac.actions.is_empty()
}

/// The first four actions joined with spaces, or the macro name when it has one (`name` ignored
/// when empty). Empty for an empty macro.
pub fn macro_text(mac: &MacroDto, label: &LabelOf<'_>, name: Option<&str>) -> String {
    if !macro_set(mac) {
        return String::new();
    }
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        return name.to_string();
    }
    macro_parts(mac, label, 4).join(" ")
}

/// Display parts of the first `limit` actions. The slot grid shows the first four.
pub fn macro_parts(mac: &MacroDto, label: &LabelOf<'_>, limit: usize) -> Vec<String> {
    if !macro_set(mac) {
        return Vec::new();
    }
    mac.actions
        .iter()
        .take(limit)
        .enumerate()
        .flat_map(|(i, action)| macro_part(mac.index, action, i, label))
        .collect()
}

fn macro_part(index: usize, action: &MacroActionDto, i: usize, label: &LabelOf<'_>) -> Vec<String> {
    match action.kind.as_str() {
        "text" => vec![format!("\"{}\"", action.text)],
        "delay" => vec![format!("{} ms", action.delay)],
        kind => {
            let prefix = match kind {
                "down" => "↓",
                "up" => "↑",
                _ => "",
            };
            action
                .keys
                .iter()
                .enumerate()
                .filter(|(_, key)| key.as_str() != "KC_NO")
                .map(|(k, key)| or_else_key(label(&format!("macro[{index}][{i}][{}]", k + 1)), key))
                .filter(|text| !text.is_empty())
                .map(|text| format!("{prefix}{text}"))
                .collect()
        }
    }
}

/// Whether a tap dance has at least one of its four actions set.
pub fn tap_dance_set(td: &TapDanceDto) -> bool {
    [&td.on_tap, &td.on_hold, &td.on_double_tap, &td.on_tap_hold]
        .iter()
        .any(|key| key.as_str() != "KC_NO")
}

/// "Tap x · Hold y" for the four actions that are set. `bare` drops the action names: "x · y".
pub fn tap_dance_text(td: &TapDanceDto, label: &LabelOf<'_>, bare: bool) -> String {
    const NAMES: [&str; 4] = ["Tap", "Hold", "Double tap", "Tap and hold"];
    [&td.on_tap, &td.on_hold, &td.on_double_tap, &td.on_tap_hold]
        .iter()
        .enumerate()
        .filter(|(_, key)| key.as_str() != "KC_NO")
        .map(|(i, key)| {
            let text = or_else_key(label(&format!("tap_dance[{}][{i}]", td.index)), key);
            if bare {
                text
            } else {
                format!("{} {text}", NAMES[i])
            }
        })
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A slot that a macro or tap dance keycode plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotRef {
    /// `SlotKind::Macro` or `SlotKind::TapDance`.
    pub feature: SlotKind,
    /// The slot number (the keycode offset).
    pub index: usize,
}

/// The slot a macro (0x7700 + n) or tap dance (0x5700 + n) keycode plays, else `None`.
pub fn slot_of_code(code: u16) -> Option<SlotRef> {
    match code {
        0x7700..=0x77ff => Some(SlotRef {
            feature: SlotKind::Macro,
            index: usize::from(code - 0x7700),
        }),
        0x5700..=0x57ff => Some(SlotRef {
            feature: SlotKind::TapDance,
            index: usize::from(code - 0x5700),
        }),
        _ => None,
    }
}

/// What a macro or tap dance key plays. All three texts are empty for an empty slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotDetail {
    /// `SlotKind::Macro` or `SlotKind::TapDance`.
    pub feature: SlotKind,
    /// The slot number.
    pub index: usize,
    /// The macro name, else a compact summary, on one line and uncut.
    pub short: String,
    /// Every action, on one line.
    pub full: String,
    /// The board hover line: "name: full" for a named macro, else `full`.
    pub hover: String,
}

/// The detail of the slot `code` plays, or `None` for other keycodes, slots the document lacks,
/// and a missing view.
pub fn slot_detail(view: Option<&ViewModel>, code: u16) -> Option<SlotDetail> {
    let slot = slot_of_code(code)?;
    let view = view?;
    let label = current_labels(Some(view));
    match slot.feature {
        SlotKind::Macro => {
            let mac = view.macros.iter().find(|m| m.index == slot.index)?;
            let name = view.names.macros.get(&slot.index).map(String::as_str);
            let full = flat(&macro_parts(mac, &label, mac.actions.len()).join(" "));
            let short = flat(&macro_text(mac, &label, name));
            let hover = match name {
                Some(name) if !name.is_empty() && !full.is_empty() => format!("{name}: {full}"),
                _ => full.clone(),
            };
            Some(SlotDetail {
                feature: slot.feature,
                index: slot.index,
                short,
                full,
                hover,
            })
        }
        _ => {
            let td = view.tap_dances.iter().find(|t| t.index == slot.index)?;
            let full = flat(&tap_dance_text(td, &label, false));
            Some(SlotDetail {
                feature: slot.feature,
                index: slot.index,
                short: flat(&tap_dance_text(td, &label, true)),
                hover: full.clone(),
                full,
            })
        }
    }
}

/// `text` cut to at most `max` characters (code points), ending in "…" when cut.
pub fn fit_caption(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let kept: String = chars[..max.saturating_sub(1)].iter().collect();
    format!("{}…", kept.trim_end())
}

/// Whether a key override has a trigger or a replacement.
pub fn key_override_set(ko: &KeyOverrideDto) -> bool {
    ko.trigger != "KC_NO" || ko.replacement != "KC_NO"
}

/// "Mods+trigger → replacement". Trigger modifiers use their wire names.
pub fn key_override_text(ko: &KeyOverrideDto, label: &LabelOf<'_>) -> String {
    if !key_override_set(ko) {
        return String::new();
    }
    let mods = MOD_BITS
        .iter()
        .filter(|bit| has_bit(u32::from(ko.trigger_mods), bit.bit))
        .map(|bit| bit.name)
        .collect::<Vec<_>>()
        .join("+");
    let trigger = if ko.trigger == "KC_NO" {
        String::new()
    } else {
        or_else_key(
            label(&format!("key_override[{}].trigger", ko.index)),
            &ko.trigger,
        )
    };
    let replacement = if ko.replacement == "KC_NO" {
        String::new()
    } else {
        or_else_key(
            label(&format!("key_override[{}].replacement", ko.index)),
            &ko.replacement,
        )
    };
    let left = [mods, trigger]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("+");
    format!("{} → {}", or_dots(left), or_dots(replacement))
}

/// Whether an alt repeat entry has a key, an alternate, a modifier mask or options.
pub fn alt_repeat_set(ar: &AltRepeatDto) -> bool {
    ar.keycode != "KC_NO" || ar.alt_keycode != "KC_NO" || ar.allowed_mods != 0 || ar.options != 0
}

/// "key → alternate".
pub fn alt_repeat_text(ar: &AltRepeatDto, label: &LabelOf<'_>) -> String {
    if !alt_repeat_set(ar) {
        return String::new();
    }
    let key = if ar.keycode == "KC_NO" {
        String::new()
    } else {
        or_else_key(
            label(&format!("alt_repeat_key[{}].keycode", ar.index)),
            &ar.keycode,
        )
    };
    let alt = if ar.alt_keycode == "KC_NO" {
        String::new()
    } else {
        or_else_key(
            label(&format!("alt_repeat_key[{}].alt_keycode", ar.index)),
            &ar.alt_keycode,
        )
    };
    format!("{} → {}", or_dots(key), or_dots(alt))
}

/// The panel that edits each family, for jumps (`PANEL_OF` in `slots.ts`).
pub fn panel_of(kind: SlotKind) -> Panel {
    match kind {
        SlotKind::Combo => Panel::Combos,
        SlotKind::Macro => Panel::Macros,
        SlotKind::TapDance => Panel::TapDances,
        SlotKind::KeyOverride => Panel::KeyOverrides,
        SlotKind::AltRepeat => Panel::AltRepeat,
    }
}

/// Every keycode that plays slot `index` of `feature`, from the view.
pub fn uses_of(view: Option<&ViewModel>, feature: SlotKind, index: usize) -> Vec<&SlotUseDto> {
    view.map_or_else(Vec::new, |v| {
        v.slot_uses
            .iter()
            .filter(|u| u.feature == feature.id() && u.index == index)
            .collect()
    })
}

/// "1 key", "2 keys" when every place is a key or knob, else "1 place" or "3 places".
pub fn uses_phrase(uses: &[&SlotUseDto]) -> String {
    if uses
        .iter()
        .all(|u| !matches!(u.place, PlaceDto::Slot { .. }))
    {
        return if uses.len() == 1 {
            "1 key".to_string()
        } else {
            format!("{} keys", uses.len())
        };
    }
    if uses.len() == 1 {
        "1 place".to_string()
    } else {
        format!("{} places", uses.len())
    }
}

/// The jump to the first of `uses`: the keys on that layer, the layer of a knob, or the slot.
/// `None` for an empty list, or for a slot place whose feature is not a known kind (the TS
/// version throws on an empty list).
pub fn first_use_jump(uses: &[&SlotUseDto]) -> Option<ChangeJump> {
    let first = uses.first()?;
    match &first.place {
        PlaceDto::Key { layer, .. } => {
            let layer = *layer;
            let key_ids = uses
                .iter()
                .filter_map(|u| match &u.place {
                    PlaceDto::Key { layer: l, key_id } if *l == layer => Some(key_id.clone()),
                    _ => None,
                })
                .collect();
            Some(ChangeJump::Keys { layer, key_ids })
        }
        PlaceDto::Knob { layer, .. } => Some(ChangeJump::Layer { layer: *layer }),
        PlaceDto::Slot { feature, index, .. } => Some(ChangeJump::Slot {
            panel: panel_of(SlotKind::from_id(feature)?),
            index: *index,
        }),
    }
}

/// The Enabled switch of a key override or alt repeat key, from its option bits. `None` for
/// other kinds.
pub fn enabled_of(kind: SlotKind, options: u8) -> Option<bool> {
    let table = match kind {
        SlotKind::KeyOverride => KEY_OVERRIDE_OPTION_BITS,
        SlotKind::AltRepeat => ALT_REPEAT_OPTION_BITS,
        _ => return None,
    };
    let bit = table.iter().find(|entry| entry.name == "enabled")?.bit;
    Some(has_bit(u32::from(options), bit))
}

/// Where a combo's overlay is drawn: the centre of its input keys, labelled with its output.
#[derive(Debug, Clone, PartialEq)]
pub struct ComboOverlay {
    /// The combo slot number.
    pub index: usize,
    /// The board key ids of the input keys, in combo key order.
    pub key_ids: Vec<String>,
    /// The combo's output label (not wire-name fallback).
    pub label: String,
    /// Centre x in key units, after rotation.
    pub cx: f64,
    /// Centre y in key units, after rotation.
    pub cy: f64,
}

fn mean(xs: impl Iterator<Item = f64>) -> f64 {
    let xs: Vec<f64> = xs.collect();
    xs.iter().sum::<f64>() / xs.len() as f64
}

/// Where each combo is drawn on the board: the centre of its input keys, labelled with its
/// output. Combos with fewer than two inputs, or with an input no key carries, are skipped.
pub fn combo_overlays(
    combos: &[ComboDto],
    cells: &[KeyCellDto],
    keys: &[BoardKeyDto],
) -> Vec<ComboOverlay> {
    let mut out = Vec::new();
    for combo in combos {
        let inputs: Vec<&String> = combo
            .keys
            .iter()
            .filter(|k| k.as_str() != "KC_NO")
            .collect();
        if inputs.len() < 2 {
            continue;
        }
        let mut found: Vec<&BoardKeyDto> = Vec::new();
        let mut complete = true;
        for input in inputs {
            let matches: Vec<&BoardKeyDto> = keys
                .iter()
                .enumerate()
                .filter(|(i, _)| cells.get(*i).is_some_and(|c| c.wire == *input))
                .map(|(_, k)| k)
                .collect();
            if matches.is_empty() {
                complete = false;
                break;
            }
            found.extend(matches);
        }
        if !complete {
            continue;
        }
        let centres: Vec<Point> = found
            .iter()
            .map(|k| {
                rotate(
                    k,
                    Point {
                        x: k.x + k.w / 2.0,
                        y: k.y + k.h / 2.0,
                    },
                )
            })
            .collect();
        out.push(ComboOverlay {
            index: combo.index,
            key_ids: found.iter().map(|k| k.id.clone()).collect(),
            label: combo.output_label.clone(),
            cx: mean(centres.iter().map(|p| p.x)),
            cy: mean(centres.iter().map(|p| p.y)),
        });
    }
    out
}

/// What a feature editor's mini board shows: one layer, the keys to highlight on it and a
/// one-line note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MiniBoardData {
    /// The layer shown.
    pub layer: usize,
    /// Board key ids to highlight.
    pub highlight: Vec<String>,
    /// The one-line note under the board.
    pub note: String,
}

fn keys_phrase(count: usize) -> String {
    format!("{count} key{}", if count == 1 { "" } else { "s" })
}

fn empty_slot_board() -> MiniBoardData {
    MiniBoardData {
        layer: 0,
        highlight: Vec::new(),
        note: "Empty slot".to_string(),
    }
}

/// Layer 0 keys whose keycode equals one of the combo's triggers. KC_NO is skipped.
pub fn combo_board(view: Option<&ViewModel>, index: usize) -> MiniBoardData {
    let Some(view) = view else {
        return empty_slot_board();
    };
    let Some(combo) = view.combos.iter().find(|c| c.index == index) else {
        return empty_slot_board();
    };
    if combo.keys.iter().all(|k| k == "KC_NO") && combo.output == "KC_NO" {
        return empty_slot_board();
    }
    let codes: Vec<u16> = (0..4)
        .filter_map(|i| view.keycodes.get(&format!("combo[{index}][{i}]")))
        .filter(|key| key.wire != "KC_NO" && key.code != 0)
        .map(|key| key.code)
        .collect();
    let highlight: Vec<String> = view
        .layers
        .first()
        .map(|layer| {
            layer
                .iter()
                .filter(|cell| codes.contains(&cell.code))
                .map(|cell| cell.id.clone())
                .collect()
        })
        .unwrap_or_default();
    let note = if highlight.is_empty() {
        "No matching key on layer 0".to_string()
    } else {
        let n = highlight.len();
        format!(
            "{n} matching key{} on layer 0",
            if n == 1 { "" } else { "s" }
        )
    };
    MiniBoardData {
        layer: 0,
        highlight,
        note,
    }
}

/// The layers that hold a key assigned to the slot, in the order of its uses.
pub fn use_layers(uses: &[&SlotUseDto]) -> Vec<usize> {
    let mut layers = Vec::new();
    for use_ in uses {
        if let PlaceDto::Key { layer, .. } = use_.place
            && !layers.contains(&layer)
        {
            layers.push(layer);
        }
    }
    layers
}

/// The keys on `layer` that the slot is assigned to.
pub fn uses_board(uses: &[&SlotUseDto], layer: usize) -> MiniBoardData {
    let highlight: Vec<String> = uses
        .iter()
        .filter_map(|u| match &u.place {
            PlaceDto::Key { layer: l, key_id } if *l == layer => Some(key_id.clone()),
            _ => None,
        })
        .collect();
    let note = format!("{} on layer {layer}", keys_phrase(highlight.len()));
    MiniBoardData {
        layer,
        highlight,
        note,
    }
}

/// `actions` with the action at `from` moved to position `to`. Returns a copy of `actions`
/// unchanged when either index is negative or past the end.
pub fn move_action(actions: &[MacroActionDto], from: isize, to: isize) -> Vec<MacroActionDto> {
    let len = actions.len() as isize;
    if from < 0 || to < 0 || from >= len || to >= len {
        return actions.to_vec();
    }
    let mut next = actions.to_vec();
    let action = next.remove(from as usize);
    next.insert(to as usize, action);
    next
}

/// One line per action ("Text: …", "N ms", "down: K + K"), joined with "; ". "Empty" when there
/// are no actions.
pub fn macro_summary(actions: &[MacroActionDto]) -> String {
    let text = actions
        .iter()
        .map(|a| match a.kind.as_str() {
            "text" => format!("Text: {}", a.text),
            "delay" => format!("{} ms", a.delay),
            kind => format!("{kind}: {}", a.keys.join(" + ")),
        })
        .collect::<Vec<_>>()
        .join("; ");
    if text.is_empty() {
        "Empty".to_string()
    } else {
        text
    }
}
