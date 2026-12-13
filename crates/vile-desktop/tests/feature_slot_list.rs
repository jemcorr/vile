//! Ported feature slot list tests (`components/FeatureSlotList.test.ts` + `lib/regions.test.ts`).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    Context, Entity, FocusHandle, Focusable, IntoElement, KeyDownEvent, Modifiers, MouseButton,
    ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window, div, point,
    prelude::*, px,
};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::focus::RegionId;
use vile_app_core::registry::{CommandId, Platform, platform_of};
use vile_app_core::settings::Settings;
use vile_app_core::slot_menu::SlotMenuId;
use vile_app_core::slots::SlotKind;
use vile_desktop::menus;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_desktop::views::workspaces::slot_list::{
    FeatureSlotList, SlotDrag, SlotItem, SlotListHooks,
};
use vile_session::Session;
use vile_session::dto::ClipboardDto;
use vile_ui::overlay::{OverlaySpec, OverlayStack};
use vile_ui::text_input::TextInput;
use vile_ui::theme::ActiveTheme;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    Select(usize, bool),
    Enter(usize),
    Action(SlotMenuId, Vec<usize>),
    Swap(usize, usize),
    CopyTo(Vec<usize>, Vec<usize>),
    Blocked(String),
    Reason(String),
}

struct SlotHarness {
    list: Entity<FeatureSlotList>,
    overlays: OverlayStack,
    input: Entity<TextInput>,
    root_focus: FocusHandle,
    events: Rc<RefCell<Vec<Event>>>,
}

impl SlotHarness {
    fn new(
        kind: SlotKind,
        items: Vec<SlotItem>,
        selected: usize,
        clipboard: Option<ClipboardDto>,
        draft_blocked: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let overlays = OverlayStack::new();
        let root_focus = cx.focus_handle();
        let events: Rc<RefCell<Vec<Event>>> = Rc::new(RefCell::new(Vec::new()));
        let hooks = SlotListHooks {
            on_select: {
                let ev = events.clone();
                Rc::new(move |idx, new, _, _| ev.borrow_mut().push(Event::Select(idx, new)))
            },
            on_enter: {
                let ev = events.clone();
                Rc::new(move |idx, _, _| ev.borrow_mut().push(Event::Enter(idx)))
            },
            on_action: {
                let ev = events.clone();
                Rc::new(move |id, targets, _, _| ev.borrow_mut().push(Event::Action(id, targets)))
            },
            on_swap: {
                let ev = events.clone();
                Rc::new(move |a, b, _, _| ev.borrow_mut().push(Event::Swap(a, b)))
            },
            on_copy_to: {
                let ev = events.clone();
                Rc::new(move |from, to, _, _| ev.borrow_mut().push(Event::CopyTo(from, to)))
            },
            on_blocked: {
                let ev = events.clone();
                Rc::new(move |msg, _, _| ev.borrow_mut().push(Event::Blocked(msg.into())))
            },
            on_reason: {
                let ev = events.clone();
                Rc::new(move |msg, _, _| ev.borrow_mut().push(Event::Reason(msg.into())))
            },
            open_menu: {
                let ov = overlays.clone();
                Rc::new(move |at, menu, fallback, window, cx| {
                    let spec = OverlaySpec::context_menu(at, menu).fallback_focus(fallback.clone());
                    ov.push(spec, window, cx);
                })
            },
        };
        let list = cx.new(|cx| {
            let mut l =
                FeatureSlotList::new(kind, platform_of(PLATFORM), root_focus.clone(), hooks, cx);
            l.sync(items, selected, clipboard, draft_blocked, cx);
            l
        });
        let input = cx.new(|cx| TextInput::new("", cx).initial_text("hello"));
        Self {
            list,
            overlays,
            input,
            root_focus,
            events,
        }
    }
}

impl Render for SlotHarness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = &cx.theme().colors;
        div()
            .id("slot-harness")
            .size_full()
            .bg(c.background)
            .track_focus(&self.root_focus)
            .on_key_down(|_: &KeyDownEvent, _, _| {})
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(320.))
                    .h(px(242.))
                    .child(self.list.clone()),
            )
            .child(self.input.clone())
            .child(self.overlays.render(window, cx))
    }
}

fn init_ui(cx: &mut TestAppContext) {
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
    });
}

fn mount(
    cx: &mut TestAppContext,
    kind: SlotKind,
    items: Vec<SlotItem>,
    selected: usize,
    clipboard: Option<ClipboardDto>,
    draft_blocked: bool,
) -> (Entity<SlotHarness>, &mut VisualTestContext) {
    init_ui(cx);
    let (h, vcx) = cx.add_window_view(move |_, cx| {
        SlotHarness::new(kind, items, selected, clipboard, draft_blocked, cx)
    });
    vcx.run_until_parked();
    (h, vcx)
}

fn sample_combos() -> Vec<SlotItem> {
    vec![
        SlotItem {
            index: 0,
            title: "Q + W → Esc".into(),
            empty: false,
            disabled: false,
            changed: false,
        },
        SlotItem {
            index: 1,
            title: "A + S → Tab".into(),
            empty: false,
            disabled: false,
            changed: false,
        },
        SlotItem {
            index: 2,
            title: String::new(),
            empty: true,
            disabled: false,
            changed: false,
        },
        SlotItem {
            index: 3,
            title: String::new(),
            empty: true,
            disabled: false,
            changed: false,
        },
        SlotItem {
            index: 4,
            title: "Z + X → Bspc".into(),
            empty: false,
            disabled: false,
            changed: true,
        },
        SlotItem {
            index: 5,
            title: String::new(),
            empty: true,
            disabled: false,
            changed: false,
        },
    ]
}

fn slots_with_capacity(count: usize) -> Vec<SlotItem> {
    let mut slots = sample_combos();
    slots.extend((slots.len()..count).map(|index| SlotItem {
        index,
        title: String::new(),
        empty: true,
        disabled: false,
        changed: false,
    }));
    slots
}

fn focus_slot(h: &Entity<SlotHarness>, cx: &mut VisualTestContext, idx: usize) {
    let handle = h.read_with(cx, |s, cx| {
        s.list.read(cx).slot_focus(idx).cloned().unwrap()
    });
    h.update_in(cx, |_, w, cx| w.focus(&handle, cx));
    cx.run_until_parked();
}

fn events_of(h: &Entity<SlotHarness>, cx: &mut VisualTestContext) -> Vec<Event> {
    h.read_with(cx, |s, _| s.events.borrow().clone())
}

const CMD_OR_CTRL: &str = if cfg!(target_os = "macos") {
    "cmd"
} else {
    "ctrl"
};

fn corne_shell<'a>(
    cx: &'a mut TestAppContext,
    tag: &str,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("slot-list-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();

    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
    });
    cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        session.open_path(&dst).unwrap();
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    })
}

fn drag_of(kind: SlotKind, from: usize, title: &str) -> SlotDrag {
    SlotDrag {
        kind: kind.id(),
        from,
        title: title.into(),
        mode_chip: Rc::new(RefCell::new("Swap".into())),
    }
}

/// vitest: components/FeatureSlotList.test.ts "marks a changed slot with a dot and says so in the hover"
#[gpui::test]
fn marks_a_changed_slot_with_a_dot_and_says_so_in_the_hover(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    h.read_with(cx, |s, cx| {
        let list = s.list.read(cx);
        assert!(list.slot_tooltip(4).unwrap().contains("Changed"));
        assert!(!list.slot_tooltip(0).unwrap().contains("Changed"));
    });
}

/// vitest: components/FeatureSlotList.test.ts "feature slot actions > uses same-type slot shortcuts and context menu operations"
#[gpui::test]
fn uses_same_type_slot_shortcuts_and_context_menu_operations(cx: &mut TestAppContext) {
    let clip = ClipboardDto {
        kind: "feature".into(),
        feature: Some("combo".into()),
        count: 1,
    };
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, Some(clip), false);
    focus_slot(&h, cx, 0);
    for combo in [
        format!("{CMD_OR_CTRL}-c"),
        format!("{CMD_OR_CTRL}-x"),
        format!("{CMD_OR_CTRL}-v"),
        format!("{CMD_OR_CTRL}-d"),
    ] {
        cx.simulate_keystrokes(&combo);
        cx.run_until_parked();
    }
    assert_eq!(
        events_of(&h, cx),
        vec![
            Event::Action(SlotMenuId::Copy, vec![0]),
            Event::Action(SlotMenuId::Cut, vec![0]),
            Event::Action(SlotMenuId::Paste, vec![0]),
            Event::Action(SlotMenuId::Duplicate, vec![0]),
        ]
    );

    let other = cx.debug_bounds("slot-combo-1").unwrap().center();
    cx.simulate_mouse_down(other, MouseButton::Right, Default::default());
    cx.simulate_mouse_up(other, MouseButton::Right, Default::default());
    cx.run_until_parked();
    h.read_with(cx, |s, cx| {
        assert!(!s.overlays.is_empty());
        assert_eq!(s.list.read(cx).targets(), [1]);
    });
    assert_eq!(events_of(&h, cx).last(), Some(&Event::Select(1, false)));
}

/// vitest: components/FeatureSlotList.test.ts "feature slot actions > opens the slot menu without a backdrop and closes it on outside click or Escape"
#[gpui::test]
fn opens_the_slot_menu_without_a_backdrop_and_closes_on_outside_click_or_escape(
    cx: &mut TestAppContext,
) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    h.update_in(cx, |s, w, cx| {
        s.list.update(cx, |l, cx| {
            l.open_context_menu(0, Some(point(px(40.), px(40.))), w, cx)
        });
    });
    cx.run_until_parked();
    h.read_with(cx, |s, _| {
        assert!(!s.overlays.is_empty());
        assert!(!s.overlays.modal_open());
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    h.read_with(cx, |s, _| assert!(s.overlays.is_empty()));

    h.update_in(cx, |s, w, cx| {
        s.list.update(cx, |l, cx| {
            l.open_context_menu(0, Some(point(px(40.), px(40.))), w, cx)
        });
    });
    cx.run_until_parked();
    cx.simulate_mouse_move(point(px(700.), px(700.)), None, Default::default());
    cx.simulate_mouse_down(
        point(px(700.), px(700.)),
        gpui::MouseButton::Left,
        Default::default(),
    );
    cx.run_until_parked();
    h.read_with(cx, |s, _| assert!(s.overlays.is_empty()));
}

/// vitest: components/FeatureSlotList.test.ts "feature slot actions > swaps on same-type drag and copies on Alt-drop"
#[gpui::test]
fn swaps_on_same_type_drag_and_copies_on_alt_drop(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    let drag = drag_of(SlotKind::Combo, 0, "Q + W → Esc");
    h.update_in(cx, |s, w, cx| {
        s.list.update(cx, |l, cx| {
            assert!(l.perform_drop(&drag, 1, false, w, cx));
            assert!(l.perform_drop(&drag, 2, true, w, cx));
        });
    });
    assert_eq!(
        events_of(&h, cx),
        vec![Event::Swap(0, 1), Event::CopyTo(vec![0], vec![2])]
    );
}

/// vitest: components/FeatureSlotList.test.ts "feature slot actions > shows the held slot, valid target and live copy mode, then clears on cancel and blur"
#[gpui::test]
fn shows_the_held_slot_valid_target_and_live_copy_mode_then_clears(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    h.update_in(cx, |s, _, cx| {
        s.list.update(cx, |l, cx| {
            let drag = l.start_drag(0, cx).unwrap();
            assert_eq!(l.held_slot(), Some(0));
            assert!(l.update_drag_over(&drag, 1, false, cx));
            assert_eq!(l.drop_target(), Some((1, "Swap".into())));
            assert!(l.update_drag_over(&drag, 1, true, cx));
            assert_eq!(l.drop_target(), Some((1, "Copy".into())));
            assert_eq!(drag.mode_chip.borrow().as_str(), "Copy");
            assert!(l.cancel_swap_or_drag(cx));
            assert_eq!(l.held_slot(), None);
            assert_eq!(l.drop_target(), None);
        });
    });
}

/// vitest: components/FeatureSlotList.test.ts "feature slot actions > ignores cross-type drags and blocks macro slot operations while a draft is dirty"
#[gpui::test]
fn ignores_cross_type_drags_and_blocks_macro_slot_operations_with_dirty_draft(
    cx: &mut TestAppContext,
) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    let macro_drag = drag_of(SlotKind::Macro, 0, "Mac");
    h.update_in(cx, |s, w, cx| {
        s.list.update(cx, |l, cx| {
            assert!(!l.update_drag_over(&macro_drag, 1, false, cx));
            assert!(!l.perform_drop(&macro_drag, 1, false, w, cx));
        });
    });
    assert!(events_of(&h, cx).is_empty());

    let (h2, cx2) = mount(cx, SlotKind::Macro, sample_combos(), 0, None, true);
    let same = drag_of(SlotKind::Macro, 0, "Mac");
    h2.update_in(cx2, |s, w, cx| {
        s.list.update(cx, |l, cx| {
            assert!(!l.perform_drop(&same, 1, false, w, cx));
        });
    });
    focus_slot(&h2, cx2, 0);
    cx2.simulate_keystrokes("delete");
    cx2.run_until_parked();
    assert!(
        events_of(&h2, cx2)
            .iter()
            .any(|e| matches!(e, Event::Blocked(_)))
    );
}

/// vitest: components/FeatureSlotList.test.ts "feature slot actions > does not advertise a macro drop target while the draft is dirty"
#[gpui::test]
fn does_not_advertise_macro_drop_target_while_draft_is_dirty(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Macro, sample_combos(), 0, None, true);
    h.read_with(cx, |s, cx| {
        assert!(!s.list.read(cx).drop_armed());
        for item in s.list.read(cx).menu_items() {
            assert!(!item.reason.is_empty());
        }
    });
}

/// vitest: components/FeatureSlotList.test.ts "feature slot actions > leaves Cmd+C and Cmd+V alone in feature text inputs"
#[gpui::test]
fn leaves_cmd_c_and_cmd_v_alone_in_feature_text_inputs(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    let input_focus = h.read_with(cx, |s, cx| s.input.focus_handle(cx));
    h.update_in(cx, |_, w, cx| w.focus(&input_focus, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes(&format!("{CMD_OR_CTRL}-c {CMD_OR_CTRL}-v"));
    cx.run_until_parked();
    assert!(events_of(&h, cx).is_empty());
}

/// vitest: components/FeatureSlotList.test.ts "feature slot selection > toggles a picked set with Shift and Command clicks, seeded with the active slot"
#[gpui::test]
fn toggles_a_picked_set_with_shift_and_command_clicks_seeded_with_active_slot(
    cx: &mut TestAppContext,
) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 1, None, false);
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    let command = Modifiers {
        platform: platform_of(PLATFORM) == Platform::Mac,
        control: platform_of(PLATFORM) == Platform::Other,
        ..Default::default()
    };
    let fourth = cx.debug_bounds("slot-combo-4").unwrap().center();
    let third = cx.debug_bounds("slot-combo-3").unwrap().center();
    let second = cx.debug_bounds("slot-combo-2").unwrap().center();

    cx.simulate_click(fourth, shift);
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).targets(), [1, 4]));
    cx.simulate_click(third, command);
    cx.simulate_click(second, command);
    h.read_with(cx, |s, cx| {
        assert_eq!(s.list.read(cx).targets(), [1, 2, 3, 4])
    });
    cx.simulate_click(second, command);
    h.read_with(cx, |s, cx| {
        let list = s.list.read(cx);
        assert_eq!(list.targets(), [1, 3, 4]);
        assert_eq!(list.selected(), 3);
    });
}

/// vitest: components/FeatureSlotList.test.ts "feature slot selection > moves with arrows within a column and jumps between the two columns"
#[gpui::test]
fn moves_with_arrows_within_column_and_jumps_between_columns(cx: &mut TestAppContext) {
    // A partial second column still starts at row capacity 16 for combos.
    let (h, cx) = mount(cx, SlotKind::Combo, slots_with_capacity(18), 0, None, false);
    let active = cx.debug_bounds("slot-combo-0").unwrap();
    let first_right = cx.debug_bounds("slot-combo-16").unwrap();
    assert_eq!(active.size.height, px(28.));
    assert_eq!(first_right.origin.y, active.origin.y);
    assert_eq!(first_right.size.width, active.size.width);
    assert!(first_right.origin.x > active.origin.x);
    focus_slot(&h, cx, 0);
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).selected(), 1));
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).selected(), 17));
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).selected(), 1));
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).selected(), 0));
    cx.simulate_keystrokes("up left");
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).selected(), 0));
}

#[gpui::test]
fn reveals_slots_when_navigating_past_the_visible_rows_and_columns(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Macro, slots_with_capacity(19), 0, None, false);
    let viewport = cx.debug_bounds("feature-slot-viewport").unwrap();
    assert!(cx.debug_bounds("slot-macro-7").unwrap().bottom() > viewport.bottom());
    focus_slot(&h, cx, 0);
    cx.simulate_keystrokes("right right");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).selected(), 16));
    let selected = cx.debug_bounds("slot-macro-16").unwrap();
    assert!(
        viewport.contains(&selected.origin),
        "{selected:?} outside {viewport:?}"
    );
    assert!(
        selected.right() <= viewport.right(),
        "{selected:?} outside {viewport:?}"
    );

    cx.simulate_keystrokes("left left down down down down down down down down");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).selected(), 7));
    let selected = cx.debug_bounds("slot-macro-7").unwrap();
    assert!(
        viewport.contains(&selected.origin),
        "{selected:?} outside {viewport:?}"
    );
    assert!(
        selected.bottom() <= viewport.bottom(),
        "{selected:?} outside {viewport:?}"
    );
    let other = cx.debug_bounds("slot-macro-15").unwrap().center();
    cx.simulate_click(other, Default::default());
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).selected(), 15));
}

#[gpui::test]
fn pointer_drag_updates_target_and_copy_mode_and_clears_on_escape(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    let source = cx.debug_bounds("slot-combo-0").unwrap().center();
    let filled = cx.debug_bounds("slot-combo-1").unwrap().center();
    let empty = cx.debug_bounds("slot-combo-2").unwrap().center();
    let no_mods = Modifiers::default();
    let alt = Modifiers {
        alt: true,
        ..no_mods
    };

    cx.simulate_mouse_move(source, None, no_mods);
    cx.simulate_mouse_down(source, MouseButton::Left, no_mods);
    cx.simulate_mouse_move(source + point(px(4.), px(0.)), MouseButton::Left, no_mods);
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).held_slot(), Some(0)));
    cx.simulate_mouse_move(filled, MouseButton::Left, no_mods);
    h.read_with(cx, |s, cx| {
        assert_eq!(s.list.read(cx).drop_target(), Some((1, "Swap".into())))
    });
    cx.simulate_mouse_move(empty, MouseButton::Left, no_mods);
    h.read_with(cx, |s, cx| {
        assert_eq!(s.list.read(cx).drop_target(), Some((2, "Move".into())))
    });
    cx.simulate_modifiers_change(alt);
    h.read_with(cx, |s, cx| {
        assert_eq!(s.list.read(cx).drop_target(), Some((2, "Copy".into())))
    });
    cx.simulate_modifiers_change(no_mods);
    h.read_with(cx, |s, cx| {
        assert_eq!(s.list.read(cx).drop_target(), Some((2, "Move".into())))
    });
    let viewport = cx.update(|window, _| window.viewport_size());
    cx.simulate_mouse_move(
        point(viewport.width - px(2.), viewport.height - px(2.)),
        MouseButton::Left,
        no_mods,
    );
    cx.run_until_parked();
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).drop_target(), None));
    let preview = cx.debug_bounds("drag-preview").unwrap();
    assert_eq!(preview.left(), viewport.width - px(348.));
    assert_eq!(preview.top(), viewport.height - px(56.));
    assert!(preview.size.height >= px(34.));
    assert!(preview.right() <= viewport.width - px(8.));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| {
        assert_eq!(s.list.read(cx).held_slot(), None);
        assert_eq!(s.list.read(cx).drop_target(), None);
    });
    assert!(events_of(&h, cx).is_empty());
}

/// vitest: components/FeatureSlotList.test.ts "feature slot selection > extends the picked range with Shift+arrows from the anchor"
#[gpui::test]
fn extends_the_picked_range_with_shift_arrows_from_the_anchor(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    focus_slot(&h, cx, 0);
    cx.simulate_keystrokes("shift-down");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| {
        assert_eq!(s.list.read(cx).picked(), &[0, 1]);
    });
    cx.simulate_keystrokes("shift-down");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| {
        assert_eq!(s.list.read(cx).picked(), &[0, 1, 2]);
    });
}

/// vitest: components/FeatureSlotList.test.ts "feature slot selection > leaves arrow keys alone inside a text field"
#[gpui::test]
fn leaves_arrow_keys_alone_inside_a_text_field(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    let input_focus = h.read_with(cx, |s, cx| s.input.focus_handle(cx));
    h.update_in(cx, |_, w, cx| w.focus(&input_focus, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("down right");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).selected(), 0));
}

/// vitest: components/FeatureSlotList.test.ts "feature slot selection > refuses Shift-clicks while a macro draft is unapplied"
#[gpui::test]
fn refuses_slot_selection_while_a_macro_draft_is_unapplied(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Macro, sample_combos(), 0, None, true);
    let other = cx.debug_bounds("slot-macro-3").unwrap().center();
    cx.simulate_click(other, Default::default());
    cx.simulate_click(
        other,
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    focus_slot(&h, cx, 0);
    cx.simulate_keystrokes("down shift-down");
    cx.simulate_mouse_down(other, MouseButton::Right, Default::default());
    cx.simulate_mouse_up(other, MouseButton::Right, Default::default());

    h.read_with(cx, |s, cx| {
        assert_eq!(s.list.read(cx).selected(), 0);
        assert!(s.list.read(cx).picked().is_empty());
        assert!(s.overlays.is_empty());
    });
    let events = events_of(&h, cx);
    assert_eq!(events.len(), 5);
    assert!(events.iter().all(|e| matches!(e, Event::Blocked(_))));
}

/// vitest: components/FeatureSlotList.test.ts "feature slot menu > clears the picked slots with Delete and Backspace"
#[gpui::test]
fn clears_the_picked_slots_with_delete_and_backspace(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    h.update_in(cx, |s, w, cx| {
        s.list
            .update(cx, |l, cx| l.click_slot(1, true, false, w, cx));
    });
    focus_slot(&h, cx, 1);
    cx.simulate_keystrokes(&format!(
        "shift-delete shift-backspace alt-delete {CMD_OR_CTRL}-backspace {CMD_OR_CTRL}-shift-d {CMD_OR_CTRL}-alt-x"
    ));
    assert_eq!(events_of(&h, cx), vec![Event::Select(1, false)]);
    cx.simulate_keystrokes("delete backspace");
    cx.run_until_parked();
    assert!(events_of(&h, cx).contains(&Event::Action(SlotMenuId::Clear, vec![0, 1])));
    assert_eq!(
        events_of(&h, cx)
            .iter()
            .filter(|e| matches!(e, Event::Action(SlotMenuId::Clear, _)))
            .count(),
        2
    );
}

/// vitest: components/FeatureSlotList.test.ts "feature slot menu > duplicates into the next empty slot with Command-D and cuts with Command-X"
#[gpui::test]
fn duplicates_into_next_empty_slot_with_command_d_and_cuts_with_command_x(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    focus_slot(&h, cx, 0);
    cx.simulate_keystrokes(&format!("{CMD_OR_CTRL}-d {CMD_OR_CTRL}-x"));
    cx.run_until_parked();
    assert_eq!(
        events_of(&h, cx),
        vec![
            Event::Action(SlotMenuId::Duplicate, vec![0]),
            Event::Action(SlotMenuId::Cut, vec![0]),
        ]
    );
}

/// vitest: components/FeatureSlotList.test.ts "feature slot menu > says why paste is off and runs nothing when the clipboard is empty"
#[gpui::test]
fn says_why_paste_is_off_and_runs_nothing_when_clipboard_is_empty(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    focus_slot(&h, cx, 0);
    cx.simulate_keystrokes(&format!("{CMD_OR_CTRL}-v"));
    cx.run_until_parked();
    let evs = events_of(&h, cx);
    assert!(
        !evs.iter()
            .any(|e| matches!(e, Event::Action(SlotMenuId::Paste, _)))
    );
    assert!(
        evs.iter()
            .any(|e| matches!(e, Event::Reason(r) if r.contains("empty")))
    );
}

/// vitest: components/FeatureSlotList.test.ts "feature slot menu > opens a menu of the family's items with their reasons"
#[gpui::test]
fn opens_a_menu_of_the_familys_items_with_their_reasons(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::KeyOverride, sample_combos(), 0, None, false);
    h.read_with(cx, |s, cx| {
        let menu = s.list.read(cx).menu_items();
        let ids: Vec<_> = menu.iter().map(|m| m.id).collect();
        assert!(ids.contains(&SlotMenuId::Toggle));
        assert!(!ids.contains(&SlotMenuId::Rename));
        let paste = menu.iter().find(|m| m.id == SlotMenuId::Paste).unwrap();
        assert_eq!(paste.reason, "Clipboard is empty");
    });
}

/// vitest: components/FeatureSlotList.test.ts "feature slot new entries > shows + New in the first empty slot, and in others only on hover or focus"
#[gpui::test]
fn shows_plus_new_in_first_empty_slot_and_in_others_only_on_hover_or_focus(
    cx: &mut TestAppContext,
) {
    // Empty slots are 2, 3, 5. First empty is 2.
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    h.read_with(cx, |s, cx| {
        let l = s.list.read(cx);
        assert!(l.shows_new(2));
        assert!(!l.shows_new(3));
        assert!(!l.shows_new(5));
    });
    focus_slot(&h, cx, 3);
    h.read_with(cx, |s, cx| {
        let l = s.list.read(cx);
        assert!(l.shows_new(2));
        assert!(l.shows_new(3));
        assert!(!l.shows_new(5));
    });
}

/// vitest: components/FeatureSlotList.test.ts "feature slot new entries > selects an empty slot and then starts a new entry, without a write"
#[gpui::test]
fn selects_an_empty_slot_and_then_starts_a_new_entry_without_a_write(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    h.update_in(cx, |s, w, cx| {
        s.list
            .update(cx, |l, cx| l.click_slot(2, false, false, w, cx));
    });
    assert_eq!(events_of(&h, cx), vec![Event::Select(2, true)]);
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).selected(), 2));
}

/// vitest: components/FeatureSlotList.test.ts "slot drag feedback > says Move while a drag is held over an empty slot"
#[gpui::test]
fn says_move_while_a_drag_is_held_over_an_empty_slot(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    let drag = drag_of(SlotKind::Combo, 0, "Q + W → Esc");
    h.update_in(cx, |s, _, cx| {
        s.list.update(cx, |l, cx| {
            assert!(l.update_drag_over(&drag, 2, false, cx));
            assert_eq!(l.drop_target(), Some((2, "Move".into())));
            assert_eq!(drag.mode_chip.borrow().as_str(), "Move");
        });
    });
}

/// vitest: components/FeatureSlotList.test.ts "feature slot keyboard work > gives the list one tab stop, on the active slot"
#[gpui::test]
fn gives_the_list_one_tab_stop_on_the_active_slot(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 1, None, false);
    h.read_with(cx, |s, cx| {
        let l = s.list.read(cx);
        assert_eq!(l.entry_focus(), l.slot_focus(1).cloned());
        assert_ne!(l.entry_focus(), l.slot_focus(0).cloned());
    });
}

/// vitest: components/FeatureSlotList.test.ts "feature slot keyboard work > opens the slot menu on Alt+Enter at the cell"
#[gpui::test]
fn opens_the_slot_menu_on_alt_enter_at_the_cell(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    focus_slot(&h, cx, 0);
    cx.simulate_keystrokes("alt-shift-enter");
    h.read_with(cx, |s, _| assert!(s.overlays.is_empty()));
    cx.simulate_keystrokes("alt-enter");
    cx.run_until_parked();
    h.read_with(cx, |s, _| assert!(!s.overlays.is_empty()));
}

/// vitest: components/FeatureSlotList.test.ts "feature slot keyboard work > moves through open menu items with ArrowDown, skipping disabled ones"
#[gpui::test]
fn moves_through_open_menu_items_with_arrow_down_skipping_disabled_ones(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    focus_slot(&h, cx, 0);
    cx.simulate_keystrokes("alt-enter");
    cx.run_until_parked();
    // Slot 0 is set, Clipboard is empty -> Copy, Cut (both enabled); Paste is disabled -> next enabled is Duplicate.
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    // Menu executes the skipped item past disabled Paste cleanly.
    h.read_with(cx, |s, _| assert!(s.overlays.is_empty()));
    assert!(!events_of(&h, cx).is_empty());
}

/// vitest: components/FeatureSlotList.test.ts "feature slot keyboard work > swaps with the next slot chosen after Swap with…"
#[gpui::test]
fn swaps_with_the_next_slot_chosen_after_swap_with(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    h.update_in(cx, |s, w, cx| {
        s.list.update(cx, |l, cx| {
            l.open_context_menu(0, Some(point(px(20.), px(20.))), w, cx)
        });
    });
    cx.run_until_parked();
    // Enabled items on Combo slot 0 (no clipboard): Copy(0), Cut(1), Duplicate(2), Swap with…(3)
    cx.simulate_keystrokes("down down down enter");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).swap_from(), Some(0)));
    let destination = cx.debug_bounds("slot-combo-1").unwrap().center();
    cx.simulate_click(destination, Default::default());
    assert_eq!(events_of(&h, cx), vec![Event::Swap(0, 1)]);
    h.read_with(cx, |s, cx| {
        assert_eq!(s.list.read(cx).swap_from(), None);
        assert_eq!(s.list.read(cx).selected(), 0);
    });
}

/// vitest: components/FeatureSlotList.test.ts "feature slot keyboard work > cancels a swap on Escape, so the next click only selects"
#[gpui::test]
fn cancels_a_swap_on_escape_so_the_next_click_only_selects(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    h.update_in(cx, |s, w, cx| {
        s.list.update(cx, |l, cx| {
            l.open_context_menu(0, Some(point(px(20.), px(20.))), w, cx)
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("down down down enter");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).swap_from(), Some(0)));
    focus_slot(&h, cx, 0);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    h.read_with(cx, |s, cx| assert_eq!(s.list.read(cx).swap_from(), None));
    h.update_in(cx, |s, w, cx| {
        s.list
            .update(cx, |l, cx| l.click_slot(1, false, false, w, cx));
    });
    assert_eq!(events_of(&h, cx), vec![Event::Select(1, false)]);
}

/// vitest: components/FeatureSlotList.test.ts "feature slot keyboard work > moves Enter from the active set slot into the sibling editor"
#[gpui::test]
fn moves_enter_from_the_active_set_slot_into_the_sibling_editor(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    focus_slot(&h, cx, 0);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(events_of(&h, cx), vec![Event::Enter(0)]);
}

/// vitest: components/FeatureSlotList.test.ts "feature slot keyboard work > selects every slot with Ctrl+A"
#[gpui::test]
fn selects_every_slot_with_ctrl_a(cx: &mut TestAppContext) {
    let (h, cx) = mount(cx, SlotKind::Combo, sample_combos(), 0, None, false);
    focus_slot(&h, cx, 0);
    cx.simulate_keystrokes(&format!("{CMD_OR_CTRL}-a"));
    cx.run_until_parked();
    h.read_with(cx, |s, cx| {
        assert_eq!(s.list.read(cx).picked(), &[0, 1, 2, 3, 4, 5]);
    });
}

/// vitest: lib/regions.test.ts "entryPoint > slots: uses the active slot, else the first slot"
#[gpui::test]
fn entry_point_slots_uses_the_active_slot_else_the_first_slot(cx: &mut TestAppContext) {
    let (shell, cx) = corne_shell(cx, "entry-point-slots");
    shell.update_in(cx, |s, w, cx| {
        s.dispatch(Command::Run(CommandId::PanelCombos), w, cx);
    });
    cx.run_until_parked();

    // Initially active slot is 0, so entering Slots focuses slot 0.
    shell.update_in(cx, |s, w, cx| {
        let entry = s
            .workspaces
            .read(cx)
            .slots_entry_focus(vile_app_core::modes::Panel::Combos, cx)
            .unwrap();
        s.regions.focus_region(RegionId::Slots, Some(&entry), w, cx);
    });
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        let panel = s.model(cx).ui.panel;
        let list = s.workspaces.read(cx).slot_list(panel).unwrap().read(cx);
        assert_eq!(list.entry_focus(), list.slot_focus(0).cloned());
    });

    // After focusing slot 3, entering Slots returns slot 3.
    shell.update_in(cx, |s, w, cx| {
        s.workspaces.update(cx, |wv, cx| {
            wv.focus_slot(vile_app_core::modes::Panel::Combos, 3, w, cx);
        });
    });
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        let list = s
            .workspaces
            .read(cx)
            .slot_list(vile_app_core::modes::Panel::Combos)
            .unwrap()
            .read(cx);
        assert_eq!(list.entry_focus(), list.slot_focus(3).cloned());
    });
}
