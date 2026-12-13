//! Ported slot uses row tests (`components/SlotUses.test.ts`).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    Context, Entity, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke, ParentElement, Render,
    Styled, TestAppContext, VisualTestContext, Window, div,
};
use vile_app_core::modes::{ChangeJump, Panel};
use vile_app_core::slots::SlotKind;
use vile_desktop::views::workspaces::slot_uses::{USES_LIMIT, build_slot_uses, render_slot_uses};
use vile_session::Session;
use vile_session::dto::{OpDto, PlaceDto, SlotUseDto, ViewModel};
use vile_ui::theme::ActiveTheme;

fn corne_session(tag: &str) -> Session {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("slot-uses-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    let mut session = Session::new();
    session.open_path(&dst).unwrap();
    session
}

fn init_ui(cx: &mut TestAppContext) {
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
    });
}

struct UsesHarness {
    view: ViewModel,
    kind: SlotKind,
    index: usize,
    jumps: Rc<RefCell<Vec<ChangeJump>>>,
}

impl Render for UsesHarness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = &cx.theme().colors;
        let jumps = self.jumps.clone();
        let row = render_slot_uses(
            Some(&self.view),
            self.kind,
            self.index,
            Rc::new(move |j, _, _| jumps.borrow_mut().push(j)),
            cx,
        );
        div().size_full().bg(c.background).child(row)
    }
}

fn mount(
    cx: &mut TestAppContext,
    view: ViewModel,
    kind: SlotKind,
    index: usize,
) -> (Entity<UsesHarness>, &mut VisualTestContext) {
    init_ui(cx);
    let jumps = Rc::new(RefCell::new(Vec::new()));
    let (h, vcx) = cx.add_window_view(move |_, _| UsesHarness {
        view,
        kind,
        index,
        jumps,
    });
    vcx.run_until_parked();
    (h, vcx)
}

fn click(vcx: &mut VisualTestContext, selector: &'static str) {
    let center = vcx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing bounds for {selector}"))
        .center();
    vcx.simulate_click(center, Default::default());
    vcx.run_until_parked();
}

/// vitest: components/SlotUses.test.ts "slot uses row > names each place: the key on its layer, a combo field"
#[gpui::test]
fn slot_uses_row_names_each_place_key_on_layer_combo_field(cx: &mut TestAppContext) {
    let mut session = corne_session("names");
    let k0 = session.view().unwrap().board.as_ref().unwrap().keys[0]
        .id
        .clone();
    session
        .apply_op(OpDto::SetKeys {
            layer: 0,
            keys: vec![k0],
            keycode: "M7".into(),
        })
        .unwrap();
    let view = session
        .apply_op(OpDto::SetCombo {
            index: 1,
            keys: vec!["KC_Q".into(), "KC_W".into(), "KC_NO".into(), "KC_NO".into()],
            output: "M7".into(),
        })
        .unwrap();

    let (h, vcx) = mount(cx, view.clone(), SlotKind::Macro, 7);
    let data = build_slot_uses(Some(&view), SlotKind::Macro, 7);
    let labels: Vec<&str> = data.visible.iter().map(|c| c.label.as_str()).collect();
    assert!(labels.iter().any(|l| l.starts_with("Layer 0 · ")));
    assert_eq!(labels.get(1), Some(&"Combo 1 · Output"));
    assert!(vcx.debug_bounds("slot-uses").is_some());
    click(vcx, "slot-use-chip-1");
    h.read_with(vcx, |s, _| {
        assert_eq!(
            s.jumps.borrow().as_slice(),
            &[ChangeJump::Slot {
                panel: Panel::Combos,
                index: 1,
            }]
        );
    });
}

/// vitest: components/SlotUses.test.ts "slot uses row > shows eight chips and a +N chip for the rest"
#[gpui::test]
fn slot_uses_row_shows_eight_chips_and_a_plus_n_chip_for_the_rest(cx: &mut TestAppContext) {
    let mut session = corne_session("overflow");
    let board = session.view().unwrap().board.unwrap();
    let mut keys: Vec<_> = board.keys.iter().take(10).collect();
    keys.sort_by_key(|key| (key.row, key.col));
    for key in &keys {
        session
            .apply_op(OpDto::SetKeys {
                layer: 0,
                keys: vec![key.id.clone()],
                keycode: "M7".into(),
            })
            .unwrap();
    }
    let view = session.view().unwrap();

    let data = build_slot_uses(Some(&view), SlotKind::Macro, 7);
    assert_eq!(data.visible.len(), USES_LIMIT);
    assert_eq!(data.total, 10);
    let next = data.overflow.unwrap();
    assert_eq!(next.label, "+2");
    let ninth = keys[USES_LIMIT];
    let ninth_label = ninth
        .name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or(&ninth.id);
    assert_eq!(
        next.title,
        format!("Show the next of the 2 more: Layer 0 · {ninth_label}")
    );

    let (h, vcx) = mount(cx, view, SlotKind::Macro, 7);
    assert!(vcx.debug_bounds("slot-use-chip-8").is_none());
    click(vcx, "slot-uses-overflow");
    let keystroke = Keystroke::parse("enter").unwrap();
    vcx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    vcx.simulate_event(KeyUpEvent { keystroke });
    h.read_with(vcx, |s, _| {
        let jump = ChangeJump::Keys {
            layer: 0,
            key_ids: vec![ninth.id.clone()],
        };
        assert_eq!(s.jumps.borrow().as_slice(), &[jump.clone(), jump],);
    });
}

#[gpui::test]
fn tap_dance_overflow_jumps_to_ninth_knob_or_feature(cx: &mut TestAppContext) {
    let mut view = corne_session("tap-dance-knob-overflow").view().unwrap();
    let keys = &view.board.as_ref().unwrap().keys;
    view.slot_uses = keys
        .iter()
        .take(USES_LIMIT)
        .map(|key| SlotUseDto {
            feature: "tapDance".into(),
            index: 2,
            path: format!("layout[0][{}][{}]", key.row, key.col),
            place: PlaceDto::Key {
                layer: 0,
                key_id: key.id.clone(),
            },
        })
        .chain([
            SlotUseDto {
                feature: "tapDance".into(),
                index: 2,
                path: "encoder_layout[1][0][0]".into(),
                place: PlaceDto::Knob {
                    layer: 1,
                    knob: 0,
                    clockwise: false,
                },
            },
            SlotUseDto {
                feature: "tapDance".into(),
                index: 2,
                path: "macro[3][1][1]".into(),
                place: PlaceDto::Slot {
                    feature: "macro".into(),
                    index: 3,
                    field: "action2".into(),
                },
            },
        ])
        .collect();
    let data = build_slot_uses(Some(&view), SlotKind::TapDance, 2);
    assert_eq!(
        data.overflow.unwrap().title,
        "Show the next of the 2 more: Layer 1 · knob 1 ↺"
    );

    let (h, vcx) = mount(cx, view, SlotKind::TapDance, 2);
    click(vcx, "slot-uses-overflow");
    h.read_with(vcx, |s, _| {
        assert_eq!(
            s.jumps.borrow().as_slice(),
            &[ChangeJump::Layer { layer: 1 }]
        );
    });

    // Move the knob into the visible chips and the macro into the first hidden place.
    h.update(vcx, |s, cx| {
        s.view.slot_uses.remove(0);
        cx.notify();
    });
    vcx.run_until_parked();
    click(vcx, "slot-use-chip-7");
    click(vcx, "slot-uses-overflow");
    h.read_with(vcx, |s, _| {
        let overflow = build_slot_uses(Some(&s.view), SlotKind::TapDance, 2)
            .overflow
            .unwrap();
        assert_eq!(overflow.label, "+1");
        assert_eq!(
            overflow.title,
            "Show the next of the 1 more: Macro 3 · Action 2"
        );
        assert_eq!(
            s.jumps.borrow().as_slice(),
            &[
                ChangeJump::Layer { layer: 1 },
                ChangeJump::Layer { layer: 1 },
                ChangeJump::Slot {
                    panel: Panel::Macros,
                    index: 3,
                },
            ]
        );
    });
}

#[test]
fn slot_use_key_names_follow_board_name_base_label_and_id_order() {
    let mut view = corne_session("key-name-fallback").view().unwrap();
    let key_id = {
        let key = &mut view.board.as_mut().unwrap().keys[0];
        key.name = Some("Physical key".into());
        key.id.clone()
    };
    let base = view.layers[0]
        .iter_mut()
        .find(|cell| cell.id == key_id)
        .unwrap();
    base.label = "Base label".into();
    base.kind = "basic".into();
    view.names.layers.insert(1, "Symbols".into());
    view.slot_uses = vec![SlotUseDto {
        feature: "macro".into(),
        index: 3,
        path: "layout[1][0][0]".into(),
        place: PlaceDto::Key {
            layer: 1,
            key_id: key_id.clone(),
        },
    }];
    let chip = |view: &ViewModel| {
        build_slot_uses(Some(view), SlotKind::Macro, 3)
            .visible
            .remove(0)
    };

    assert_eq!(chip(&view).label, "Layer 1 · Physical key");
    assert_eq!(
        chip(&view).title,
        format!("Layer 1 (Symbols), key {key_id}. Show it")
    );
    view.board.as_mut().unwrap().keys[0].name = None;
    assert_eq!(chip(&view).label, "Layer 1 · Base label");
    for kind in ["no", "trns", "macro", "tapDance"] {
        view.layers[0]
            .iter_mut()
            .find(|cell| cell.id == key_id)
            .unwrap()
            .kind = kind.into();
        assert_eq!(chip(&view).label, format!("Layer 1 · {key_id}"));
    }
    view.layers[0]
        .iter_mut()
        .find(|cell| cell.id == key_id)
        .unwrap()
        .kind = "basic".into();
    view.slot_uses[0].place = PlaceDto::Key {
        layer: 0,
        key_id: key_id.clone(),
    };
    assert_eq!(chip(&view).label, format!("Layer 0 · {key_id}"));
}

/// vitest: components/SlotUses.test.ts "slot uses row > says when nothing plays the slot"
#[gpui::test]
fn slot_uses_row_says_when_nothing_plays_the_slot(cx: &mut TestAppContext) {
    let session = corne_session("unused");
    let view = session.view().unwrap();
    let (_h, vcx) = mount(cx, view.clone(), SlotKind::Macro, 9);
    let data = build_slot_uses(Some(&view), SlotKind::Macro, 9);
    assert_eq!(data.total, 0);
    assert!(data.overflow.is_none());
    assert!(vcx.debug_bounds("slot-uses-empty").is_some());
    assert!(vcx.debug_bounds("slot-uses").is_none());
}

/// vitest: components/SlotUses.test.ts "slot uses row > jumps to the key when its chip is clicked"
#[gpui::test]
fn slot_uses_row_jumps_to_key_when_its_chip_is_clicked(cx: &mut TestAppContext) {
    let mut session = corne_session("jump");
    let k0 = session.view().unwrap().board.as_ref().unwrap().keys[0]
        .id
        .clone();
    let view = session
        .apply_op(OpDto::SetKeys {
            layer: 1,
            keys: vec![k0.clone()],
            keycode: "M8".into(),
        })
        .unwrap();

    let (h, vcx) = mount(cx, view, SlotKind::Macro, 8);
    click(vcx, "slot-use-chip-0");
    h.read_with(vcx, |s, _| {
        assert_eq!(
            s.jumps.borrow().as_slice(),
            &[ChangeJump::Keys {
                layer: 1,
                key_ids: vec![k0],
            }]
        );
    });
}
