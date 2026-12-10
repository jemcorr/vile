//! Ported slot uses row tests (`components/SlotUses.test.ts`).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    Context, Entity, IntoElement, MouseButton, ParentElement, Render, Styled, TestAppContext,
    VisualTestContext, Window, div,
};
use vile_app_core::modes::ChangeJump;
use vile_app_core::slots::SlotKind;
use vile_desktop::views::workspaces::slot_uses::{USES_LIMIT, build_slot_uses, render_slot_uses};
use vile_session::Session;
use vile_session::dto::{OpDto, ViewModel};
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
            keycode: "M0".into(),
        })
        .unwrap();
    let view = session
        .apply_op(OpDto::SetCombo {
            index: 1,
            keys: vec!["KC_Q".into(), "KC_W".into(), "KC_NO".into(), "KC_NO".into()],
            output: "M0".into(),
        })
        .unwrap();

    let (_h, vcx) = mount(cx, view.clone(), SlotKind::Macro, 0);
    let data = build_slot_uses(Some(&view), SlotKind::Macro, 0);
    let labels: Vec<&str> = data.visible.iter().map(|c| c.label.as_str()).collect();
    assert!(labels.iter().any(|l| l.starts_with("L0 · ")));
    assert!(labels.iter().any(|l| l == &"Combo 1 · output"));
    assert!(vcx.debug_bounds("slot-uses").is_some());
}

/// vitest: components/SlotUses.test.ts "slot uses row > shows eight chips and a +N chip for the rest"
#[gpui::test]
fn slot_uses_row_shows_eight_chips_and_a_plus_n_chip_for_the_rest(cx: &mut TestAppContext) {
    let mut session = corne_session("overflow");
    let keys: Vec<String> = session
        .view()
        .unwrap()
        .board
        .as_ref()
        .unwrap()
        .keys
        .iter()
        .take(10)
        .map(|k| k.id.clone())
        .collect();
    for id in &keys {
        session
            .apply_op(OpDto::SetKeys {
                layer: 0,
                keys: vec![id.clone()],
                keycode: "M7".into(),
            })
            .unwrap();
    }
    let view = session.view().unwrap();

    let (_h, vcx) = mount(cx, view.clone(), SlotKind::Macro, 7);
    let data = build_slot_uses(Some(&view), SlotKind::Macro, 7);
    assert_eq!(data.visible.len(), USES_LIMIT);
    assert_eq!(data.overflow, 2);
    assert_eq!(data.total, 10);
    assert!(vcx.debug_bounds("slot-uses-overflow").is_some());
}

/// vitest: components/SlotUses.test.ts "slot uses row > says when nothing plays the slot"
#[gpui::test]
fn slot_uses_row_says_when_nothing_plays_the_slot(cx: &mut TestAppContext) {
    let session = corne_session("unused");
    let view = session.view().unwrap();
    let (_h, vcx) = mount(cx, view.clone(), SlotKind::Macro, 9);
    let data = build_slot_uses(Some(&view), SlotKind::Macro, 9);
    assert_eq!(data.total, 0);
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
    let chip = vcx
        .debug_bounds("slot-use-chip-0")
        .expect("slot use chip bounds");
    vcx.simulate_mouse_down(chip.center(), MouseButton::Left, Default::default());
    vcx.simulate_mouse_up(chip.center(), MouseButton::Left, Default::default());
    vcx.run_until_parked();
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
