//! Ports of regions.test.ts, roving.test.ts and focus.test.ts onto the pure Rust state.

use vile_app_core::focus::*;

use NavKey::*;
use RegionId::*;

fn regions(visible: &[RegionId]) -> Regions {
    let mut r = Regions::new();
    r.set_visible(visible);
    r
}

fn three() -> Regions {
    regions(&[Toolbar, Workspaces, Board])
}

/// vitest: lib/regions.test.ts "regionElements > lists the Keymap regions in fixed order"
#[test]
fn visible_lists_keymap_regions_in_fixed_order() {
    let r = regions(&[Toast, Picker, Inspector, Board, Ribbon, Workspaces, Toolbar]);
    assert_eq!(
        r.visible().iter().map(|r| r.id()).collect::<Vec<_>>(),
        [
            "toolbar",
            "workspaces",
            "ribbon",
            "board",
            "inspector",
            "picker",
            "toast"
        ]
    );
}

/// vitest: lib/regions.test.ts "regionElements > lists the feature regions in fixed order and omits ribbon and board"
#[test]
fn feature_workspace_omits_ribbon_and_board() {
    let all: Vec<RegionId> = RegionId::ALL
        .into_iter()
        .filter(|r| r.in_workspace(true))
        .collect();
    assert!(!all.contains(&Ribbon) && !all.contains(&Board));
    assert!(all.contains(&Slots) && all.contains(&Editor));
    let r = regions(&[Editor, Slots, Workspaces, Toolbar]);
    assert_eq!(r.visible(), [Toolbar, Workspaces, Slots, Editor]);
    assert!(
        RegionId::ALL
            .iter()
            .filter(|r| r.in_workspace(false))
            .all(|r| ![Slots, Editor].contains(r))
    );
}

/// vitest: lib/regions.test.ts "regionElements > skips hidden regions"
#[test]
fn set_visible_replaces_the_set() {
    let mut r = regions(&[Toolbar, Picker, Toast]);
    r.set_visible(&[Toolbar]);
    assert!(!r.visible().contains(&Picker));
    assert!(!r.visible().contains(&Toast));
}

/// vitest: lib/regions.test.ts "regionElements > includes the feature inspector only when it is visible"
#[test]
fn inspector_follows_visibility() {
    let mut r = regions(&[Toolbar, Slots]);
    assert!(!r.visible().contains(&Inspector));
    r.set_visible(&[Toolbar, Slots, Inspector]);
    assert!(r.visible().contains(&Inspector));
}

/// vitest: lib/regions.test.ts "entryPoint > returns a remembered element that is still connected, visible and enabled"
#[test]
fn entry_point_returns_usable_remembered_key() {
    let mut r = regions(&[Board]);
    r.remember(Board, "r0c0");
    assert_eq!(r.remembered(Board), Some("r0c0"));
    assert_eq!(r.entry_point(Board, |_| true), Some("r0c0"));
}

/// vitest: lib/regions.test.ts "entryPoint > falls back when the remembered element is disabled or detached"
#[test]
fn entry_point_falls_back_when_remembered_key_is_unusable() {
    let mut r = regions(&[Toolbar]);
    r.remember(Toolbar, "undo");
    assert_eq!(r.entry_point(Toolbar, |k| k != "undo"), None);
    r.remember(Toolbar, "gone");
    assert_eq!(r.entry_point(Toolbar, |k| k == "undo"), None);
    r.remember(Toolbar, "undo");
    assert_eq!(r.entry_point(Toolbar, |_| true), Some("undo"));
    assert_eq!(r.entry_point(Picker, |_| true), None);
}

/// vitest: lib/regions.test.ts "entryPoint > returns null when a region has nothing focusable"
#[test]
fn cycle_skips_a_region_with_nothing_to_enter() {
    let mut r = three();
    r.focus(Toolbar);
    assert_eq!(
        r.cycle_skipping(Step::Next, |x| x != Workspaces),
        Some(Board)
    );
    assert_eq!(r.cycle_skipping(Step::Next, |_| false), None);
    assert_eq!(r.current(), Some(Board));
}

/// vitest: lib/regions.test.ts "cycle > wraps forward past the last region"
#[test]
fn cycle_wraps_forward() {
    assert_eq!(three().cycle_from(Some(Board), Step::Next), Some(Toolbar));
}

/// vitest: lib/regions.test.ts "cycle > wraps backward past the first region"
#[test]
fn cycle_wraps_backward() {
    assert_eq!(three().cycle_from(Some(Toolbar), Step::Prev), Some(Board));
}

/// vitest: lib/regions.test.ts "cycle > steps through the middle in either direction"
#[test]
fn cycle_steps_through_the_middle() {
    let r = three();
    assert_eq!(r.cycle_from(Some(Toolbar), Step::Next), Some(Workspaces));
    assert_eq!(r.cycle_from(Some(Board), Step::Prev), Some(Workspaces));
}

/// vitest: lib/regions.test.ts "cycle > starts at the first region going forward and the last going backward when current is missing"
#[test]
fn cycle_from_missing_current() {
    let r = three();
    assert_eq!(r.cycle_from(None, Step::Next), Some(Toolbar));
    assert_eq!(r.cycle_from(Some(Editor), Step::Prev), Some(Board));
}

/// vitest: lib/regions.test.ts "cycle > returns null for an empty list"
#[test]
fn cycle_empty_is_none() {
    let mut r = Regions::new();
    assert_eq!(r.cycle_from(Some(Toolbar), Step::Next), None);
    assert_eq!(r.cycle(Step::Next), None);
}

/// extra (no vitest case): rule from the TS source
#[test]
fn cycle_updates_current_and_skips_hidden() {
    let mut r = regions(&[Toolbar, Board]);
    r.focus(Board);
    assert_eq!(r.cycle(Step::Next), Some(Toolbar));
    assert_eq!(r.current(), Some(Toolbar));
    assert_eq!(r.cycle(Step::Next), Some(Board));
}

/// extra (no vitest case): rule from the TS source
#[test]
fn cycle_outside_every_region_starts_from_main() {
    let mut r = three();
    assert_eq!(r.cycle(Step::Next), Some(Toolbar));
    let mut r = three();
    assert_eq!(r.cycle(Step::Prev), Some(Workspaces));
}

/// vitest: lib/regions.test.ts "isVisible and mainRegion > uses slots in feature workspaces and board in Keymap"
#[test]
fn main_region_by_workspace_kind() {
    assert_eq!(RegionId::main(true), Slots);
    assert_eq!(RegionId::main(false), Board);
    let mut r = Regions::new();
    assert_eq!(r.main(), Board);
    r.set_feature(true);
    assert_eq!(r.main(), Slots);
}

/// extra (no vitest case): rule from the TS source
#[test]
fn region_ids_match_ts_strings() {
    let ids: Vec<_> = RegionId::ALL.iter().map(|r| r.id()).collect();
    assert_eq!(
        ids,
        [
            "toolbar",
            "workspaces",
            "ribbon",
            "board",
            "slots",
            "editor",
            "inspector",
            "picker",
            "toast"
        ]
    );
}

/// vitest: App.svelte Escape rule (no vitest case)
#[test]
fn escape_returns_to_main_only_from_another_region() {
    let mut r = three();
    assert!(!r.escape_consumes());
    r.focus(Board);
    assert!(!r.escape_consumes());
    r.focus(Toolbar);
    assert!(r.escape_consumes());
    assert_eq!(r.escape(), Board);
    assert_eq!(r.current(), Some(Board));
    r.clear_current();
    assert!(!r.escape_consumes());
}

fn h(len: usize, wrap: bool) -> Roving1D {
    let mut g = Roving1D::new(len, Orientation::Horizontal, wrap);
    g.set_disabled(1, true);
    g
}

/// vitest: lib/roving.test.ts "roving tab stop > gives tabindex 0 to exactly one item, the first enabled one, and marks the node"
#[test]
fn tab_stop_starts_on_first_enabled() {
    assert_eq!(h(4, true).index(), 0);
    let mut g = Roving1D::new(3, Orientation::Horizontal, true);
    g.set_disabled(0, true);
    assert_eq!(g.index(), 1);
}

/// vitest: lib/roving.test.ts "roving tab stop > ArrowRight skips a disabled item"
#[test]
fn right_skips_disabled() {
    let mut g = h(4, true);
    assert!(g.handle(Right));
    assert_eq!(g.index(), 2);
}

/// vitest: lib/roving.test.ts "roving tab stop > Home and End go to the first and last items"
#[test]
fn home_and_end() {
    let mut g = h(4, true);
    assert!(g.handle(End));
    assert_eq!(g.index(), 3);
    assert!(g.handle(Home));
    assert_eq!(g.index(), 0);
}

/// vitest: lib/roving.test.ts "roving tab stop > wraps at both ends when wrap is on"
#[test]
fn wraps_when_on() {
    let mut g = h(4, true);
    g.set_current(3);
    assert!(g.handle(Right));
    assert_eq!(g.index(), 0);
    assert!(g.handle(Left));
    assert_eq!(g.index(), 3);
}

/// vitest: lib/roving.test.ts "roving tab stop > clamps at the ends when wrap is off"
#[test]
fn clamps_when_off() {
    let mut g = h(4, false);
    g.set_current(3);
    assert!(g.consumes(Right));
    assert!(!g.handle(Right));
    assert_eq!(g.index(), 3);
}

/// vitest: lib/roving.test.ts "roving tab stop > calls activate with the item that receives focus"
#[test]
fn handle_reports_change_so_caller_can_activate() {
    let mut g = h(4, true);
    assert!(g.handle(Right));
    assert_eq!(g.index(), 2);
}

/// vitest: lib/roving.test.ts "roving tab stop > re-syncs the tab stop when an item is added and the current one changes"
#[test]
fn resync_on_current_change_and_added_item() {
    let mut g = Roving1D::new(4, Orientation::Horizontal, true);
    g.set_current(0);
    assert_eq!(g.index(), 0);
    g.set_len(5);
    g.set_current(4);
    assert_eq!(g.index(), 4);
    g.set_disabled(4, true);
    assert_eq!(g.index(), 0);
}

/// vitest: lib/roving.test.ts "roving tab stop > vertical orientation ignores ArrowLeft and moves on ArrowDown"
#[test]
fn vertical_ignores_left() {
    let mut g = Roving1D::new(4, Orientation::Vertical, true);
    g.set_disabled(1, true);
    assert!(!g.consumes(Left));
    assert!(!g.handle(Left));
    assert_eq!(g.index(), 0);
    assert!(g.handle(Down));
    assert_eq!(g.index(), 2);
}

/// vitest: lib/roving.test.ts "roving tab stop > grid falls back to linear movement when every rect is zero"
#[test]
fn grid_without_geometry_is_linear() {
    let mut g = Roving2D::linear(4, true);
    g.set_disabled(1, true);
    assert!(g.handle(Down));
    assert_eq!(g.index(), 2);
    assert!(g.handle(Right));
    assert_eq!(g.index(), 3);
}

/// extra (no vitest case): rule from the TS source
#[test]
fn grid_rows_jump_to_nearest_centre() {
    let mut g = Roving2D::new(vec![vec![0.0, 10.0, 20.0], vec![4.0, 18.0]], true);
    g.set_current(1);
    assert!(g.handle(Down));
    assert_eq!(g.position(), Some((1, 0)));
    assert!(g.handle(Down));
    assert_eq!(g.position(), Some((0, 0)));
    g.set_current(2);
    assert!(g.handle(Down));
    assert_eq!(g.index(), 4);
    assert!(g.handle(Left));
    assert_eq!(g.index(), 3);
    assert!(g.handle(End));
    assert_eq!(g.index(), 4);
    assert!(g.handle(Home));
    assert_eq!(g.index(), 0);
}

/// extra (no vitest case): rule from the TS source
#[test]
fn grid_rows_clamp_without_wrap() {
    let mut g = Roving2D::new(vec![vec![0.0, 10.0], vec![0.0]], false);
    assert!(!g.handle(Up));
    assert!(g.handle(Down));
    assert!(!g.handle(Down));
    assert_eq!(g.index(), 2);
    assert!(!g.handle(Right));
}

/// vitest: lib/focus.test.ts "focusScope Tab handling > wraps Tab from the last control to the first and Shift+Tab from the first to the last"
#[test]
fn tab_wraps_both_ways() {
    assert_eq!(tab_target(3, Some(2), false), Some(0));
    assert_eq!(tab_target(3, Some(0), true), Some(2));
}

/// vitest: lib/focus.test.ts "focusScope Tab handling > moves Tab to the next control from the middle"
#[test]
fn tab_from_middle() {
    assert_eq!(tab_target(3, Some(1), false), Some(2));
    assert_eq!(tab_target(3, None, false), Some(0));
    assert_eq!(tab_target(3, None, true), Some(2));
    assert_eq!(tab_target(0, None, false), None);
}

/// vitest: lib/focus.test.ts "focusScope focus repair > keeps focus in the container when the focused control is removed"
#[test]
fn repair_when_focus_leaves_top_scope() {
    let mut s = FocusScopes::new();
    let id = s.push(None);
    assert!(s.needs_repair(id, false));
    assert!(!s.needs_repair(id, true));
}

/// vitest: lib/focus.test.ts "focusScope focus repair > keeps focus in the container when the focused control is disabled"
#[test]
fn repair_only_for_top_scope() {
    let mut s = FocusScopes::new();
    let a = s.push(None);
    let b = s.push(None);
    assert!(!s.needs_repair(a, false));
    assert!(s.needs_repair(b, false));
    assert!(s.is_top(b));
}

/// vitest: lib/focus.test.ts "focusScope destroy > returns focus to the previously focused outside control"
#[test]
fn pop_restores_previous() {
    let mut s = FocusScopes::new();
    let id = s.push(Some("outside".into()));
    assert_eq!(s.pop(id, true), Restore::Previous("outside".into()));
    assert_eq!(s.depth(), 0);
}

/// vitest: lib/focus.test.ts "focusScope destroy > calls the fallback once when the previous element was removed"
#[test]
fn pop_runs_fallback_once_when_previous_is_gone() {
    let mut s = FocusScopes::new();
    s.set_fallback(true);
    let id = s.push(Some("outside".into()));
    assert_eq!(s.pop(id, false), Restore::Fallback);
    assert_eq!(s.pop(id, false), Restore::Nothing);
    let outer = s.push(None);
    let inner = s.push(None);
    assert_eq!(s.pop(inner, false), Restore::Nothing);
    assert_eq!(s.pop(outer, false), Restore::Fallback);
}

// DOM-only cases with no meaning for plain focus state. The view layer decides region
// visibility, nesting and entry points; GPUI view tests cover them in P3:
// vitest-skip: lib/regions.test.ts "regionElements > lists a toast only when it is shown and has a button" DOM query
// vitest-skip: lib/regions.test.ts "regionOf > picks the ribbon over the board for a ribbon button" DOM nesting
// vitest-skip: lib/regions.test.ts "regionOf > returns the board for a board key and null outside every region" DOM nesting
// vitest-skip: lib/regions.test.ts "isVisible and mainRegion > treats hidden, hidden-attribute and inert ancestors as not visible" DOM attributes
// vitest-skip: lib/roving.test.ts "roving tab stop > ignores keys that come from an input inside the group" DOM event target
