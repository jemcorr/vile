//! Slot context-menu items, reasons and paste targets (from `slot-menu.ts`).

use std::collections::HashSet;

use crate::registry::{CommandId, Platform, format_combo, shortcut};
use crate::slots::SlotKind;
use vile_session::dto::ClipboardDto;

const DRAFT_REASON: &str = "Apply or revert the draft";

/// Singular and plural names of a kind, as the menu and the toasts write them.
pub fn nouns(kind: SlotKind) -> (&'static str, &'static str) {
    match kind {
        SlotKind::Combo => ("combo", "combos"),
        SlotKind::Macro => ("macro", "macros"),
        SlotKind::TapDance => ("tap dance", "tap dances"),
        SlotKind::KeyOverride => ("key override", "key overrides"),
        SlotKind::AltRepeat => ("alt repeat key", "alt repeat keys"),
    }
}

/// One slot of the family as the menu sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotCell {
    /// The slot index.
    pub index: usize,
    /// Whether the slot holds a feature.
    pub set: bool,
    /// Key overrides and alt repeat keys only: the Enabled switch. `None` for other kinds.
    pub enabled: Option<bool>,
}

/// Everything the menu depends on.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotMenuContext {
    /// The feature family.
    pub kind: SlotKind,
    /// The slots the menu acts on: the picked set, or the active slot alone.
    pub targets: Vec<usize>,
    /// Every slot of the family.
    pub cells: Vec<SlotCell>,
    /// The clipboard, when it holds anything.
    pub clipboard: Option<ClipboardDto>,
    /// A macro draft is open and not applied, so every item waits.
    pub draft: bool,
    /// The platform, for the shortcut labels.
    pub platform: Platform,
}

/// The id of a menu item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotMenuId {
    /// Copy, then empty.
    Cut,
    /// Copy to paste elsewhere.
    Copy,
    /// Replace with the copied slots.
    Paste,
    /// Copy into the next empty slot.
    Duplicate,
    /// Swap with the next slot chosen.
    Swap,
    /// Name the slot.
    Rename,
    /// Turn an override or alt repeat key on or off.
    Toggle,
    /// Empty the slot.
    Clear,
}

impl SlotMenuId {
    /// The TS id string.
    pub fn id(self) -> &'static str {
        match self {
            SlotMenuId::Cut => "cut",
            SlotMenuId::Copy => "copy",
            SlotMenuId::Paste => "paste",
            SlotMenuId::Duplicate => "duplicate",
            SlotMenuId::Swap => "swap",
            SlotMenuId::Rename => "rename",
            SlotMenuId::Toggle => "toggle",
            SlotMenuId::Clear => "clear",
        }
    }
}

/// One menu row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotMenuItem {
    /// The item id.
    pub id: SlotMenuId,
    /// The visible label.
    pub label: String,
    /// The hover text.
    pub title: &'static str,
    /// Why the item is off. Empty when it can run.
    pub reason: String,
    /// The shortcut label, or "" when there is none.
    pub shortcut: String,
    /// True on the first item of each group after the first.
    pub divider: bool,
}

/// "a macro" for one, "an alt repeat key" for one of those, "2 macros" for more.
pub fn held_phrase(kind: SlotKind, count: usize) -> String {
    let (singular, plural) = nouns(kind);
    if count != 1 {
        return format!("{count} {plural}");
    }
    let article = if singular.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {singular}")
}

/// Where `n` copied slots land: the selection when it holds `n` slots, else `n` consecutive slots
/// from the single selected slot. `Err` holds the reason they cannot land there. Mirrors
/// `slots::paste_targets` in Rust for the reason text.
pub fn paste_targets(n: usize, selection: &[usize], count: usize) -> Result<Vec<usize>, String> {
    let mut chosen = selection.to_vec();
    chosen.sort_unstable();
    chosen.dedup();
    if chosen.len() == n {
        return Ok(chosen);
    }
    if chosen.len() == 1 {
        let start = chosen[0];
        if start + n > count {
            return Err(format!("Needs {n} slots from {start}"));
        }
        return Ok((start..start + n).collect());
    }
    Err(if n == 1 {
        "Select one slot".to_string()
    } else {
        format!("Select 1 or {n} slots")
    })
}

/// For each set target in ascending order, the first slot after it that is empty, is not a target
/// and is not already chosen, wrapping to 0. `None` when one cannot be found.
pub fn duplicate_targets(cells: &[SlotCell], targets: &[usize]) -> Option<Vec<usize>> {
    let set_at: HashSet<usize> = cells.iter().filter(|c| c.set).map(|c| c.index).collect();
    let picked: HashSet<usize> = targets.iter().copied().collect();
    let count = cells.len();
    let mut sorted = targets.to_vec();
    sorted.sort_unstable();
    let mut chosen: Vec<usize> = Vec::new();
    for target in sorted {
        if !set_at.contains(&target) {
            continue;
        }
        let mut found = None;
        for step in 1..=count {
            let candidate = (target + step) % count;
            if !set_at.contains(&candidate)
                && !picked.contains(&candidate)
                && !chosen.contains(&candidate)
            {
                found = Some(candidate);
                break;
            }
        }
        chosen.push(found?);
    }
    Some(chosen)
}

/// The label of a command's first shortcut combo on the platform, or "" when it has none.
fn shortcut_text(id: CommandId, platform: Platform) -> String {
    shortcut(id)
        .combos(platform)
        .first()
        .map(|combo| format_combo(combo, platform))
        .unwrap_or_default()
}

/// Why paste is off: the clipboard, its kind, or the selection.
fn paste_reason(ctx: &SlotMenuContext) -> String {
    let Some(clipboard) = &ctx.clipboard else {
        return "Clipboard is empty".to_string();
    };
    match clipboard.kind.as_str() {
        "keys" => return "Clipboard holds keys".to_string(),
        "layer" => return "Clipboard holds a layer".to_string(),
        _ => {}
    }
    let held = clipboard.feature.as_deref().unwrap_or(ctx.kind.id());
    if held != ctx.kind.id() {
        return match SlotKind::from_id(held) {
            Some(kind) => format!("Clipboard holds {}", held_phrase(kind, clipboard.count)),
            None => format!("Clipboard holds {held}"),
        };
    }
    match paste_targets(clipboard.count, &ctx.targets, ctx.cells.len()) {
        Ok(_) => String::new(),
        Err(reason) => reason,
    }
}

/// The menu for the current targets. Items a family cannot have are absent.
pub fn slot_menu(ctx: &SlotMenuContext) -> Vec<SlotMenuItem> {
    let (_, plural) = nouns(ctx.kind);
    let n = ctx.targets.len();
    let set_targets: Vec<usize> = ctx
        .targets
        .iter()
        .copied()
        .filter(|&index| ctx.cells.iter().any(|c| c.index == index && c.set))
        .collect();
    let with_count = |verb: &str| {
        if n > 1 {
            format!("{verb} {n} {plural}")
        } else {
            verb.to_string()
        }
    };
    let off = |reason: String| {
        if ctx.draft {
            DRAFT_REASON.to_string()
        } else {
            reason
        }
    };

    let toggle_on = |index: usize| {
        ctx.cells
            .iter()
            .find(|c| c.index == index)
            .and_then(|c| c.enabled)
            == Some(true)
    };
    let all_on = !set_targets.is_empty() && set_targets.iter().all(|&i| toggle_on(i));
    let toggle_verb = if all_on { "Disable" } else { "Enable" };
    let toggle_label = if n > 1 {
        format!("{toggle_verb} {}", set_targets.len())
    } else {
        toggle_verb.to_string()
    };
    let toggle_reason = if !set_targets.is_empty() {
        ""
    } else if n == 1 {
        "Empty slot"
    } else {
        "No set slots"
    };

    let duplicate_reason = if set_targets.is_empty() {
        "Nothing to duplicate".to_string()
    } else if duplicate_targets(&ctx.cells, &ctx.targets).is_some() {
        String::new()
    } else if n == 1 {
        "No empty slot".to_string()
    } else {
        format!("Needs {} empty slots", set_targets.len())
    };

    let empty_reason = if set_targets.is_empty() {
        "Already empty"
    } else {
        ""
    };

    let item =
        |id: SlotMenuId, label: String, title: &'static str, reason: String, shortcut: String| {
            SlotMenuItem {
                id,
                label,
                title,
                reason,
                shortcut,
                divider: false,
            }
        };

    let mut groups: Vec<Vec<SlotMenuItem>> = vec![vec![
        item(
            SlotMenuId::Cut,
            with_count("Cut"),
            "Copy, then empty. Keys that use it keep their number",
            off(empty_reason.to_string()),
            shortcut_text(CommandId::CutKeys, ctx.platform),
        ),
        item(
            SlotMenuId::Copy,
            with_count("Copy"),
            "Copy to paste into another slot",
            off(String::new()),
            shortcut_text(CommandId::CopyKeys, ctx.platform),
        ),
        item(
            SlotMenuId::Paste,
            "Paste".to_string(),
            "Replace with the copied slots",
            off(paste_reason(ctx)),
            shortcut_text(CommandId::PasteKeys, ctx.platform),
        ),
        item(
            SlotMenuId::Duplicate,
            with_count("Duplicate"),
            "Copy into the next empty slot",
            off(duplicate_reason),
            shortcut_text(CommandId::DuplicateSlots, ctx.platform),
        ),
        item(
            SlotMenuId::Swap,
            "Swap with…".to_string(),
            "Swap this slot with the next one you choose",
            off(if n != 1 { "Choose one slot" } else { "" }.to_string()),
            String::new(),
        ),
    ]];
    if matches!(ctx.kind, SlotKind::Combo | SlotKind::Macro) {
        groups.push(vec![item(
            SlotMenuId::Rename,
            "Rename…".to_string(),
            "Name this slot; names show in pickers and the changes sheet",
            off(if n > 1 { "Select one slot" } else { "" }.to_string()),
            String::new(),
        )]);
    }
    if matches!(ctx.kind, SlotKind::KeyOverride | SlotKind::AltRepeat) {
        groups.push(vec![item(
            SlotMenuId::Toggle,
            toggle_label,
            "Turn on or off without opening it",
            off(toggle_reason.to_string()),
            String::new(),
        )]);
    }
    groups.push(vec![item(
        SlotMenuId::Clear,
        with_count("Clear"),
        "Empty the slot. Keys that use it keep their number",
        off(empty_reason.to_string()),
        "Delete".to_string(),
    )]);

    groups
        .into_iter()
        .enumerate()
        .flat_map(|(g, group)| {
            group.into_iter().enumerate().map(move |(i, mut entry)| {
                entry.divider = g > 0 && i == 0;
                entry
            })
        })
        .collect()
}
