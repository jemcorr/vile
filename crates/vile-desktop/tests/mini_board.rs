//! Ported mini board tests (`components/MiniBoard.test.ts`).

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled,
    TestAppContext, VisualTestContext, Window, div, px, size,
};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::registry::CommandId;
use vile_app_core::settings::Settings;
use vile_app_core::slots::{MiniBoardData, SlotKind, combo_board};
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_desktop::views::board::paint::preview_keys;
use vile_desktop::views::workspaces::mini_board::{
    MiniBoardProps, UsesMiniBoard, mini_board_header, render_mini_board,
};
use vile_session::Session;
use vile_session::dto::{OpDto, ViewModel};
use vile_ui::theme::ActiveTheme;

fn corne_session(tag: &str) -> Session {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mini-board-{tag}"));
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

fn mount_shell(
    cx: &mut TestAppContext,
    session: Session,
) -> (Entity<Shell>, &mut VisualTestContext) {
    init_ui(cx);
    cx.update(vile_desktop::startup::install_guards);
    cx.add_window_view(move |window, cx| {
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    })
}

struct ComboMiniHarness {
    view: ViewModel,
    index: usize,
}

impl Render for ComboMiniHarness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = &cx.theme().colors;
        let data: MiniBoardData = combo_board(Some(&self.view), self.index);
        let body: AnyElement = render_mini_board(
            MiniBoardProps {
                id_prefix: "combo-mini-board",
                view: Some(&self.view),
                board: self.view.board.as_ref(),
                data: &data,
                layers: &[],
                on_layer: Rc::new(|_, _, _| {}),
                min_keys_height: 120.,
            },
            cx,
        );
        div()
            .size_full()
            .bg(c.background)
            .flex()
            .flex_col()
            .child(body)
    }
}

struct UsesMiniHarness {
    inner: Entity<UsesMiniBoard>,
}

impl Render for UsesMiniHarness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = &cx.theme().colors;
        div()
            .size_full()
            .bg(c.background)
            .flex()
            .flex_col()
            .child(self.inner.clone())
    }
}

fn mount_combo(
    cx: &mut TestAppContext,
    view: ViewModel,
    index: usize,
) -> (Entity<ComboMiniHarness>, &mut VisualTestContext) {
    init_ui(cx);
    let (h, vcx) = cx.add_window_view(move |_, _| ComboMiniHarness { view, index });
    vcx.run_until_parked();
    (h, vcx)
}

fn mount_uses(
    cx: &mut TestAppContext,
    feature: SlotKind,
    index: usize,
    view: ViewModel,
) -> (Entity<UsesMiniHarness>, &mut VisualTestContext) {
    init_ui(cx);
    let (h, vcx) = cx.add_window_view(move |_, cx| {
        let inner = cx.new(|_| UsesMiniBoard::new(feature, index, Some(view)));
        UsesMiniHarness { inner }
    });
    vcx.run_until_parked();
    (h, vcx)
}

/// vitest: components/MiniBoard.test.ts "combo mini board > highlights layer 0 keys that match the triggers, as before"
#[gpui::test]
fn combo_mini_board_highlights_layer_0_keys_that_match_the_triggers(cx: &mut TestAppContext) {
    let mut session = corne_session("combo-hit");
    let v0 = session.view().unwrap();
    let q_id = v0.layers[0]
        .iter()
        .find(|c| c.wire == "KC_Q")
        .unwrap()
        .id
        .clone();
    let w_id = v0.layers[0]
        .iter()
        .find(|c| c.wire == "KC_W")
        .unwrap()
        .id
        .clone();
    let view = session
        .apply_op(OpDto::SetCombo {
            index: 0,
            keys: vec!["KC_Q".into(), "KC_W".into(), "KC_NO".into(), "KC_NO".into()],
            output: "KC_ESC".into(),
        })
        .unwrap();

    let (_h, vcx) = mount_combo(cx, view.clone(), 0);
    let data = combo_board(Some(&view), 0);
    assert_eq!(data.layer, 0);
    assert!(data.highlight.contains(&q_id));
    assert!(data.highlight.contains(&w_id));
    let board = view.board.as_ref().unwrap();
    let keys = preview_keys(Some(&view), data.layer, &board.keys, &data.highlight);
    let q = keys.iter().find(|key| key.key.id == q_id).unwrap();
    assert_eq!(q.lines, ["Q"]);
    assert_eq!(q.kind, "basic");
    assert!(q.selected);
    let sel_q: &'static str = Box::leak(format!("combo-mini-board-hit-{q_id}").into_boxed_str());
    let sel_w: &'static str = Box::leak(format!("combo-mini-board-hit-{w_id}").into_boxed_str());
    assert!(vcx.debug_bounds(sel_q).is_some());
    assert!(vcx.debug_bounds(sel_w).is_some());
}

/// vitest: components/MiniBoard.test.ts "combo mini board > says so for an empty slot"
#[gpui::test]
fn combo_mini_board_says_so_for_an_empty_slot(cx: &mut TestAppContext) {
    let mut session = corne_session("combo-empty");
    let view = session
        .apply_op(OpDto::ClearFeatureSlots {
            kind: "combo".into(),
            indices: vec![0],
        })
        .unwrap();
    let (_h, vcx) = mount_combo(cx, view.clone(), 0);
    let data = combo_board(Some(&view), 0);
    assert_eq!(data.note, "Empty slot");
    assert!(data.highlight.is_empty());
    assert!(vcx.debug_bounds("combo-mini-board").is_some());
}

/// vitest: components/MiniBoard.test.ts "uses mini board > shows a slot used only on layer 0 without a switcher"
#[gpui::test]
fn uses_mini_board_shows_slot_used_only_on_layer_0_without_switcher(cx: &mut TestAppContext) {
    let mut session = corne_session("uses-l0");
    let first_id = session.view().unwrap().board.as_ref().unwrap().keys[0]
        .id
        .clone();
    let view = session
        .apply_op(OpDto::SetKeys {
            layer: 0,
            keys: vec![first_id.clone()],
            keycode: "M7".into(),
        })
        .unwrap();

    let (h, vcx) = mount_uses(cx, SlotKind::Macro, 7, view.clone());
    h.read_with(vcx, |s, cx| {
        let u = s.inner.read(cx);
        assert!(u.visible());
        assert_eq!(u.layers(), vec![0]);
        assert_eq!(u.active_layer(), Some(0));
        assert_eq!(u.data().unwrap().highlight, vec![first_id.clone()]);
    });
    assert!(vcx.debug_bounds("uses-mini-board").is_some());
    assert!(vcx.debug_bounds("uses-mini-board-layers").is_none());
    assert_eq!(mini_board_header(Some(&view), 0), "Layer 0 · Base");
}

/// vitest: components/MiniBoard.test.ts "uses mini board > opens on the first use's layer and switches between the layers that hold one"
#[gpui::test]
fn uses_mini_board_opens_on_first_use_layer_and_switches_layers(cx: &mut TestAppContext) {
    let mut session = corne_session("uses-multi");
    let v0 = session.view().unwrap();
    let k0 = v0.board.as_ref().unwrap().keys[0].id.clone();
    let k1 = v0.board.as_ref().unwrap().keys[1].id.clone();
    session
        .apply_op(OpDto::SetKeys {
            layer: 1,
            keys: vec![k0.clone()],
            keycode: "M8".into(),
        })
        .unwrap();
    let view = session
        .apply_op(OpDto::SetKeys {
            layer: 2,
            keys: vec![k1.clone()],
            keycode: "M8".into(),
        })
        .unwrap();

    let (h, vcx) = mount_uses(cx, SlotKind::Macro, 8, view.clone());
    h.read_with(vcx, |s, cx| {
        let u = s.inner.read(cx);
        assert_eq!(u.layers(), vec![1, 2]);
        assert_eq!(u.active_layer(), Some(1));
        let data = u.data().unwrap();
        assert_eq!(data.highlight, vec![k0.clone()]);
        let board = view.board.as_ref().unwrap();
        let keys = preview_keys(Some(&view), data.layer, &board.keys, &data.highlight);
        assert_eq!(keys[0].lines, ["M8"]);
        assert_eq!(keys[0].kind, "macro");
        assert!(keys[0].selected);
    });
    assert!(vcx.debug_bounds("uses-mini-board-layers").is_some());

    let layer_2 = vcx.debug_bounds("uses-mini-board-layer-2").unwrap();
    vcx.simulate_click(layer_2.center(), gpui::Modifiers::default());
    vcx.run_until_parked();
    h.read_with(vcx, |s, cx| {
        let u = s.inner.read(cx);
        assert_eq!(u.active_layer(), Some(2));
        let data = u.data().unwrap();
        assert_eq!(data.highlight, vec![k1.clone()]);
        let board = view.board.as_ref().unwrap();
        let keys = preview_keys(Some(&view), data.layer, &board.keys, &data.highlight);
        assert_ne!(keys[0].lines, ["M8"]);
        assert!(!keys[0].selected);
        assert_eq!(keys[1].lines, ["M8"]);
        assert_eq!(keys[1].kind, "macro");
        assert!(keys[1].selected);
    });
}

/// vitest: components/MiniBoard.test.ts "uses mini board > renders nothing when no key plays the slot"
#[gpui::test]
fn uses_mini_board_renders_nothing_when_no_key_plays_the_slot(cx: &mut TestAppContext) {
    let session = corne_session("uses-none");
    let view = session.view().unwrap();
    let (h, vcx) = mount_uses(cx, SlotKind::Macro, 7, view);
    h.read_with(vcx, |s, cx| {
        let u = s.inner.read(cx);
        assert!(!u.visible());
        assert!(u.layers().is_empty());
    });
    assert!(vcx.debug_bounds("uses-mini-board").is_none());
}

#[gpui::test]
fn preview_fills_the_form_at_wide_size_and_keeps_its_minimum_in_the_small_form(
    cx: &mut TestAppContext,
) {
    let mut session = corne_session("feature-preview-size");
    let key = session.view().unwrap().board.unwrap().keys[0].id.clone();
    session
        .apply_op(OpDto::SetKeys {
            layer: 0,
            keys: vec![key.clone()],
            keycode: "M0".into(),
        })
        .unwrap();

    let (shell, vcx) = mount_shell(cx, session);

    let macro_key_selector = Box::leak(format!("uses-mini-board-hit-{key}").into_boxed_str());
    for (panel, area_selector, drawing_selector, minimum) in [
        (
            CommandId::PanelCombos,
            "combo-mini-board-keys-area",
            "combo-mini-board-keys",
            120.,
        ),
        (
            CommandId::PanelMacros,
            "uses-mini-board-keys-area",
            "uses-mini-board-keys",
            200.,
        ),
    ] {
        shell.update_in(vcx, |s, window, cx| {
            s.dispatch(Command::Run(panel), window, cx);
        });
        for (width, height) in [(640., 540.), (1792., 1084.)] {
            vcx.simulate_resize(size(px(width), px(height)));
            vcx.run_until_parked();
            let area = vcx.debug_bounds(area_selector).unwrap();
            let drawing = vcx.debug_bounds(drawing_selector).unwrap();
            assert_eq!(drawing.left() - area.left(), px(16.));
            assert_eq!(drawing.top() - area.top(), px(16.));
            assert_eq!(area.right() - drawing.right(), px(16.));
            assert_eq!(area.bottom() - drawing.bottom(), px(16.));
            if width == 640. {
                assert_eq!(area.size.height, px(minimum), "{panel:?}");
                let form = vcx.debug_bounds("feature-form").unwrap();
                assert!(area.bottom() > form.bottom());
            } else {
                assert!(area.size.height > px(minimum), "{panel:?}");
                assert_eq!(drawing.size.width, px(688.));
                let card = vcx.debug_bounds("feature-editor").unwrap();
                assert_eq!(area.bottom() + px(1.), card.bottom());
            }
            if panel == CommandId::PanelMacros {
                let key = vcx.debug_bounds(macro_key_selector).unwrap();
                assert!(key.left() >= drawing.left() && key.right() <= drawing.right());
                assert!(key.top() >= drawing.top() && key.bottom() <= drawing.bottom());
                assert!(key.size.width > px(0.) && key.size.height > px(0.));
            }
        }
    }
}

#[gpui::test]
fn populated_tap_dance_fields_wrap_with_the_inspector_at_minimum_width(cx: &mut TestAppContext) {
    let mut session = corne_session("tap-dance-wrap");
    session
        .apply_op(OpDto::SetTapDance {
            index: 0,
            on_tap: "KC_A".into(),
            on_hold: "KC_B".into(),
            on_double_tap: "KC_C".into(),
            on_tap_hold: "KC_D".into(),
            tapping_term: 200,
        })
        .unwrap();
    let (shell, vcx) = mount_shell(cx, session);
    vcx.simulate_resize(size(px(640.), px(540.)));
    shell.update_in(vcx, |s, window, cx| {
        s.dispatch(Command::Run(CommandId::PanelTapDances), window, cx);
        s.dispatch(Command::SelectField("tap_dance[0][0]".into()), window, cx);
    });
    vcx.run_until_parked();
    let card = vcx.debug_bounds("feature-editor").unwrap();
    let fields = [
        "field-tap_dance[0][0]",
        "field-tap_dance[0][1]",
        "field-tap_dance[0][2]",
        "field-tap_dance[0][3]",
    ]
    .map(|id| vcx.debug_bounds(id).unwrap());
    for field in fields {
        assert_eq!(field.size, size(px(60.), px(60.)));
        assert!(field.left() >= card.left() && field.right() <= card.right());
    }
    assert!(fields[3].top() > fields[0].bottom());
    let term = vcx.debug_bounds("tap-dance-term-input").unwrap();
    assert!(term.top() > fields[3].bottom());
    assert_eq!(term.size.width, px(78.));
    assert!((f32::from(term.size.height) - 34.8).abs() <= 0.5);
}

#[gpui::test]
fn tap_dance_title_and_term_keep_reference_spacing_with_and_without_preview(
    cx: &mut TestAppContext,
) {
    let session = corne_session("tap-dance-spacing");
    let key = session.view().unwrap().board.unwrap().keys[0].id.clone();
    let (shell, vcx) = mount_shell(cx, session);
    vcx.simulate_resize(size(px(1792.), px(1084.)));
    shell.update_in(vcx, |s, window, cx| {
        s.dispatch(Command::Run(CommandId::PanelTapDances), window, cx);
    });
    vcx.run_until_parked();

    for (usage_selector, gap, term_inset) in
        [("slot-uses-empty", 16., 169.), ("slot-uses", 24., 184.2)]
    {
        let card = vcx.debug_bounds("feature-editor").unwrap();
        let title = vcx.debug_bounds("tap-dance-heading").unwrap();
        let usage = vcx.debug_bounds(usage_selector).unwrap();
        let term = vcx.debug_bounds("tap-dance-term-input").unwrap();
        assert_eq!(title.top() - card.top(), px(17.));
        assert_eq!(usage.top() - title.bottom(), px(gap));
        let actual_inset = f32::from(term.top() - card.top());
        assert!(
            (actual_inset - term_inset).abs() <= 1.,
            "Expected term top inset {term_inset}px with {usage_selector}, measured {actual_inset}px",
        );
        if usage_selector == "slot-uses-empty" {
            assert!(vcx.debug_bounds("uses-mini-board").is_none());
            shell.update_in(vcx, |s, window, cx| {
                assert!(s.apply_op(
                    OpDto::SetKeys {
                        layer: 0,
                        keys: vec![key.clone()],
                        keycode: "TD(0)".into(),
                    },
                    "Assign tap dance",
                    window,
                    cx,
                ));
            });
            vcx.run_until_parked();
            assert!(vcx.debug_bounds("uses-mini-board").is_some());
        }
    }
}
