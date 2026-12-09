//! Port of `lib/slot-menu.test.ts`.

use vile_app_core::registry::platform_of;
use vile_app_core::slot_menu::{
    SlotCell, SlotMenuContext, SlotMenuId, SlotMenuItem, duplicate_targets, paste_targets,
    slot_menu,
};
use vile_app_core::slots::SlotKind;
use vile_session::dto::ClipboardDto;

fn cells(set: &[usize], total: usize, enabled: &[usize]) -> Vec<SlotCell> {
    (0..total)
        .map(|index| SlotCell {
            index,
            set: set.contains(&index),
            enabled: Some(enabled.contains(&index)),
        })
        .collect()
}

fn ctx(kind: SlotKind, targets: Vec<usize>, cells: Vec<SlotCell>) -> SlotMenuContext {
    SlotMenuContext {
        kind,
        targets,
        cells,
        clipboard: None,
        draft: false,
        platform: platform_of("MacIntel"),
    }
}

fn ids(items: &[SlotMenuItem]) -> Vec<SlotMenuId> {
    items.iter().map(|i| i.id).collect()
}

fn item(items: &[SlotMenuItem], id: SlotMenuId) -> &SlotMenuItem {
    items.iter().find(|i| i.id == id).expect("item present")
}

fn clip(kind: &str, feature: Option<&str>, count: usize) -> ClipboardDto {
    ClipboardDto {
        kind: kind.to_string(),
        feature: feature.map(str::to_string),
        count,
    }
}

fn feature_clip(feature: &str, count: usize) -> ClipboardDto {
    clip("feature", Some(feature), count)
}

/// vitest: lib/slot-menu.test.ts "slot menu items > offers rename only to combos and macros, and the enable switch only to overrides and alt repeat"
#[test]
fn offers_rename_only_to_combos_and_macros_and_toggle_only_to_overrides_and_alt_repeat() {
    use SlotMenuId::*;
    assert_eq!(
        ids(&slot_menu(&ctx(
            SlotKind::Combo,
            vec![0],
            cells(&[0], 8, &[])
        ))),
        vec![Cut, Copy, Paste, Duplicate, Swap, Rename, Clear]
    );
    assert_eq!(
        ids(&slot_menu(&ctx(
            SlotKind::TapDance,
            vec![0],
            cells(&[0], 8, &[])
        ))),
        vec![Cut, Copy, Paste, Duplicate, Swap, Clear]
    );
    assert_eq!(
        ids(&slot_menu(&ctx(
            SlotKind::KeyOverride,
            vec![0],
            cells(&[0], 8, &[])
        ))),
        vec![Cut, Copy, Paste, Duplicate, Swap, Toggle, Clear]
    );
    assert_eq!(
        ids(&slot_menu(&ctx(
            SlotKind::AltRepeat,
            vec![0],
            cells(&[0], 8, &[])
        ))),
        vec![Cut, Copy, Paste, Duplicate, Swap, Toggle, Clear]
    );
}

/// vitest: lib/slot-menu.test.ts "slot menu items > starts a divider on the first item of each group after the first"
#[test]
fn starts_a_divider_on_the_first_item_of_each_group_after_the_first() {
    let items = slot_menu(&ctx(SlotKind::Combo, vec![0], cells(&[0], 8, &[])));
    let dividers: Vec<SlotMenuId> = items.iter().filter(|i| i.divider).map(|i| i.id).collect();
    assert_eq!(dividers, vec![SlotMenuId::Rename, SlotMenuId::Clear]);
}

/// vitest: lib/slot-menu.test.ts "slot menu items > counts the targets in labels only when there are several"
#[test]
fn counts_the_targets_in_labels_only_when_there_are_several() {
    let three = slot_menu(&ctx(
        SlotKind::Combo,
        vec![0, 1, 2],
        cells(&[0, 1, 2], 8, &[]),
    ));
    assert_eq!(item(&three, SlotMenuId::Cut).label, "Cut 3 combos");
    assert_eq!(item(&three, SlotMenuId::Copy).label, "Copy 3 combos");
    assert_eq!(
        item(&three, SlotMenuId::Duplicate).label,
        "Duplicate 3 combos"
    );
    assert_eq!(item(&three, SlotMenuId::Clear).label, "Clear 3 combos");
    assert_eq!(item(&three, SlotMenuId::Paste).label, "Paste");
    let one = slot_menu(&ctx(SlotKind::Combo, vec![0], cells(&[0], 8, &[])));
    assert_eq!(item(&one, SlotMenuId::Cut).label, "Cut");
    assert_eq!(item(&one, SlotMenuId::Clear).label, "Clear");
}

/// vitest: lib/slot-menu.test.ts "slot menu items > flips the toggle label with the switch and counts only set targets"
#[test]
fn flips_the_toggle_label_with_the_switch_and_counts_only_set_targets() {
    let off = slot_menu(&ctx(SlotKind::KeyOverride, vec![4], cells(&[4], 8, &[])));
    assert_eq!(item(&off, SlotMenuId::Toggle).label, "Enable");
    let on = slot_menu(&ctx(SlotKind::KeyOverride, vec![4], cells(&[4], 8, &[4])));
    assert_eq!(item(&on, SlotMenuId::Toggle).label, "Disable");
    let mixed = slot_menu(&ctx(
        SlotKind::KeyOverride,
        vec![4, 5, 9],
        cells(&[4, 9], 16, &[4]),
    ));
    assert_eq!(item(&mixed, SlotMenuId::Toggle).label, "Enable 2");
    let all = slot_menu(&ctx(
        SlotKind::KeyOverride,
        vec![4, 5, 9],
        cells(&[4, 9], 16, &[4, 9]),
    ));
    assert_eq!(item(&all, SlotMenuId::Toggle).label, "Disable 2");
}

/// vitest: lib/slot-menu.test.ts "slot menu items > uses the platform's shortcuts and none for rename and toggle"
#[test]
fn uses_the_platforms_shortcuts_and_none_for_rename_and_toggle() {
    let mut c = ctx(SlotKind::Combo, vec![0], cells(&[0], 8, &[]));
    c.platform = platform_of("Win32");
    let items = slot_menu(&c);
    assert_eq!(item(&items, SlotMenuId::Cut).shortcut, "Ctrl+X");
    assert_eq!(item(&items, SlotMenuId::Copy).shortcut, "Ctrl+C");
    assert_eq!(item(&items, SlotMenuId::Paste).shortcut, "Ctrl+V");
    assert_eq!(item(&items, SlotMenuId::Duplicate).shortcut, "Ctrl+D");
    assert_eq!(item(&items, SlotMenuId::Clear).shortcut, "Delete");
    assert_eq!(item(&items, SlotMenuId::Rename).shortcut, "");
}

/// vitest: lib/slot-menu.test.ts "slot menu reasons > disables every item while a macro draft is open"
#[test]
fn disables_every_item_while_a_macro_draft_is_open() {
    let mut c = ctx(SlotKind::Macro, vec![2], cells(&[0, 2, 3], 16, &[]));
    c.draft = true;
    let items = slot_menu(&c);
    assert!(
        items
            .iter()
            .all(|i| i.reason == "Apply or revert the draft")
    );
}

/// vitest: lib/slot-menu.test.ts "slot menu reasons > explains empty cut, clear and duplicate targets"
#[test]
fn explains_empty_cut_clear_and_duplicate_targets() {
    let items = slot_menu(&ctx(SlotKind::Combo, vec![1], cells(&[0], 8, &[])));
    assert_eq!(item(&items, SlotMenuId::Cut).reason, "Already empty");
    assert_eq!(item(&items, SlotMenuId::Clear).reason, "Already empty");
    assert_eq!(
        item(&items, SlotMenuId::Duplicate).reason,
        "Nothing to duplicate"
    );
    assert_eq!(item(&items, SlotMenuId::Copy).reason, "");
}

/// vitest: lib/slot-menu.test.ts "slot menu reasons > explains a duplicate without room"
#[test]
fn explains_a_duplicate_without_room() {
    let full: Vec<usize> = (0..16).collect();
    let one = slot_menu(&ctx(SlotKind::Combo, vec![3], cells(&full, 16, &[])));
    assert_eq!(item(&one, SlotMenuId::Duplicate).reason, "No empty slot");
    let two = slot_menu(&ctx(SlotKind::Combo, vec![0, 1], cells(&full, 16, &[])));
    assert_eq!(
        item(&two, SlotMenuId::Duplicate).reason,
        "Needs 2 empty slots"
    );
}

/// vitest: lib/slot-menu.test.ts "slot menu reasons > explains paste from the clipboard and the selection"
#[test]
fn explains_paste_from_the_clipboard_and_the_selection() {
    let paste = |clipboard: Option<ClipboardDto>, targets: Vec<usize>, kind: SlotKind| {
        let mut c = ctx(kind, targets, cells(&[0], 32, &[]));
        c.clipboard = clipboard;
        item(&slot_menu(&c), SlotMenuId::Paste).reason.clone()
    };
    assert_eq!(paste(None, vec![0], SlotKind::Combo), "Clipboard is empty");
    assert_eq!(
        paste(Some(clip("keys", None, 1)), vec![0], SlotKind::Combo),
        "Clipboard holds keys"
    );
    assert_eq!(
        paste(Some(clip("layer", None, 1)), vec![0], SlotKind::Combo),
        "Clipboard holds a layer"
    );
    assert_eq!(
        paste(Some(feature_clip("macro", 1)), vec![0], SlotKind::Combo),
        "Clipboard holds a macro"
    );
    assert_eq!(
        paste(Some(feature_clip("macro", 2)), vec![0], SlotKind::Combo),
        "Clipboard holds 2 macros"
    );
    assert_eq!(
        paste(Some(feature_clip("combo", 2)), vec![5], SlotKind::Combo),
        ""
    );
    assert_eq!(
        paste(
            Some(feature_clip("combo", 2)),
            vec![5, 9, 10],
            SlotKind::Combo
        ),
        "Select 1 or 2 slots"
    );
    assert_eq!(
        paste(Some(feature_clip("combo", 2)), vec![31], SlotKind::Combo),
        "Needs 2 slots from 31"
    );
}

/// vitest: lib/slot-menu.test.ts "slot menu reasons > offers Swap with… for one target only, and waits for a draft"
#[test]
fn offers_swap_with_for_one_target_only_and_waits_for_a_draft() {
    let one = slot_menu(&ctx(SlotKind::Combo, vec![0], cells(&[0], 8, &[])));
    let swap = item(&one, SlotMenuId::Swap);
    assert_eq!(swap.label, "Swap with…");
    assert_eq!(swap.title, "Swap this slot with the next one you choose");
    assert_eq!(swap.shortcut, "");
    assert_eq!(swap.reason, "");
    let picked = slot_menu(&ctx(SlotKind::Combo, vec![0, 1], cells(&[0, 1], 8, &[])));
    assert_eq!(item(&picked, SlotMenuId::Swap).reason, "Choose one slot");
    let empty = slot_menu(&ctx(SlotKind::Combo, vec![5], cells(&[0], 8, &[])));
    assert_eq!(item(&empty, SlotMenuId::Swap).reason, "");
    let mut draft = ctx(SlotKind::Macro, vec![0], cells(&[0, 2, 3], 16, &[]));
    draft.draft = true;
    assert_eq!(
        item(&slot_menu(&draft), SlotMenuId::Swap).reason,
        "Apply or revert the draft"
    );
}

/// vitest: lib/slot-menu.test.ts "slot menu reasons > explains rename with several targets and toggle without a set target"
#[test]
fn explains_rename_with_several_targets_and_toggle_without_a_set_target() {
    let several = slot_menu(&ctx(SlotKind::Combo, vec![0, 1], cells(&[0, 1], 8, &[])));
    assert_eq!(item(&several, SlotMenuId::Rename).reason, "Select one slot");
    let single = slot_menu(&ctx(SlotKind::KeyOverride, vec![1], cells(&[0], 8, &[])));
    assert_eq!(item(&single, SlotMenuId::Toggle).reason, "Empty slot");
    let multi = slot_menu(&ctx(SlotKind::AltRepeat, vec![1, 2], cells(&[0], 8, &[])));
    assert_eq!(item(&multi, SlotMenuId::Toggle).reason, "No set slots");
}

/// vitest: lib/slot-menu.test.ts "duplicateTargets > wraps to the start and skips set and chosen slots"
#[test]
fn wraps_to_the_start_and_skips_set_and_chosen_slots() {
    assert_eq!(
        duplicate_targets(&cells(&[30, 31], 32, &[]), &[30]),
        Some(vec![0])
    );
    assert_eq!(
        duplicate_targets(&cells(&[30], 32, &[]), &[30]),
        Some(vec![31])
    );
    assert_eq!(
        duplicate_targets(&cells(&[0, 1], 4, &[]), &[0, 1]),
        Some(vec![2, 3])
    );
}

/// vitest: lib/slot-menu.test.ts "duplicateTargets > returns null when no empty slot is left"
#[test]
fn returns_none_when_no_empty_slot_is_left() {
    assert_eq!(duplicate_targets(&cells(&[0, 1, 2], 3, &[]), &[0]), None);
}

/// vitest: lib/slot-menu.test.ts "pasteTargets > matches the Rust rules"
#[test]
fn paste_targets_matches_the_rust_rules() {
    assert_eq!(paste_targets(2, &[5], 32), Ok(vec![5, 6]));
    assert_eq!(paste_targets(2, &[5, 9], 32), Ok(vec![5, 9]));
    assert_eq!(paste_targets(2, &[9, 5], 32), Ok(vec![5, 9]));
    assert_eq!(
        paste_targets(2, &[1, 2, 3], 32),
        Err("Select 1 or 2 slots".to_string())
    );
    assert_eq!(
        paste_targets(2, &[31], 32),
        Err("Needs 2 slots from 31".to_string())
    );
    assert_eq!(
        paste_targets(2, &[], 32),
        Err("Select 1 or 2 slots".to_string())
    );
}
