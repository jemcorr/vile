//! P6 parity tests (`WP6.1`, `WP6.5`): matrix view empties, knobs disclosure, macro draft pill,
//! `auto_updates` persistence, and compact viewport layouts.

use std::path::PathBuf;

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, px};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::geometry::empty_matrix_cells;
use vile_app_core::registry::CommandId;
use vile_app_core::settings::{self, BoardView, Settings};
use vile_desktop::menus;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::{Shell, board::paint, toolbar};
use vile_session::Session;

fn write_layout_copy(tag: &str, with_encoder: bool) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("parity-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    let mut raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&src).unwrap()).unwrap();
    if with_encoder {
        let layers = raw["layout"].as_array().map_or(1, Vec::len);
        raw["encoder_layout"] =
            serde_json::Value::Array(vec![serde_json::json!([["KC_VOLD", "KC_VOLU"]]); layers]);
    } else if let Some(obj) = raw.as_object_mut() {
        obj.remove("encoder_layout");
    }
    std::fs::write(&dst, serde_json::to_string(&raw).unwrap()).unwrap();
    dst
}

fn mount_size<'a>(
    cx: &'a mut TestAppContext,
    tag: &str,
    with_encoder: bool,
    width: f32,
    height: f32,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let path = write_layout_copy(tag, with_encoder);
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
    });
    let (shell, vcx) = cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        session.open_path(&path).unwrap();
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    });
    vcx.simulate_resize(gpui::size(px(width), px(height)));
    vcx.run_until_parked();
    (shell, vcx)
}

#[gpui::test]
fn matrix_toggle_empties_and_suppresses_combo_overlays(cx: &mut TestAppContext) {
    let (shell, cx) = mount_size(cx, "matrix", false, 1100.0, 740.0);

    // Default Keyboard view: toggle works via debug selector click, combo overlays allowed.
    let matrix_bounds = cx
        .debug_bounds("board-view-matrix")
        .expect("Matrix toggle button missing");
    cx.simulate_mouse_move(matrix_bounds.center(), None, Modifiers::default());
    cx.simulate_mouse_down(
        matrix_bounds.center(),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(
        matrix_bounds.center(),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.run_until_parked();

    shell.read_with(cx, |s, cx| {
        let model = s.model(cx);
        assert_eq!(model.settings.board_view, BoardView::Matrix);
        let keys = paint::board_keys(model);
        // Corne has thumb gaps in its matrix (8 rows x 7 cols = 56 vs 42 keys).
        let empties = empty_matrix_cells(&keys);
        assert!(
            !empties.is_empty(),
            "matrix view must compute empty matrix cells"
        );
        assert_eq!(toolbar::state(model).board_view, BoardView::Matrix);
    });

    // Enable combo overlays; none are painted when in Matrix view.
    shell.update_in(cx, |s, window, cx| {
        s.dispatch(Command::Run(CommandId::ToggleComboOverlay), window, cx);
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("combo-overlay-0").is_none(),
        "combo overlays should stay suppressed in Matrix view"
    );

    // Switch back to Keyboard via toggle button.
    let kb_bounds = cx
        .debug_bounds("board-view-keyboard")
        .expect("Keyboard toggle button missing");
    cx.simulate_mouse_move(kb_bounds.center(), None, Modifiers::default());
    cx.simulate_mouse_down(kb_bounds.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(kb_bounds.center(), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).settings.board_view, BoardView::Keyboard);
    });
}

#[gpui::test]
fn knobs_disclosure_appears_for_encoders_and_collapsing_clears_target(cx: &mut TestAppContext) {
    // Corne without encoders must NOT show the Knobs section.
    {
        let (_shell, cx) = mount_size(cx, "no-knobs", false, 1100.0, 740.0);
        assert!(cx.debug_bounds("board-knobs").is_none());
    }

    // With encoders: shows collapsed by default, missing-definition note + fields when expanded.
    let (shell, cx) = mount_size(cx, "with-knobs", true, 1100.0, 740.0);
    assert!(cx.debug_bounds("board-knobs").is_some());
    assert!(cx.debug_bounds("knobs-fields").is_none());

    // Open Knobs disclosure.
    let disc = cx
        .debug_bounds("knobs-disclosure")
        .expect("knobs-disclosure missing");
    cx.simulate_mouse_down(disc.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(disc.center(), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();

    assert!(cx.debug_bounds("knobs-fields").is_some());
    assert!(
        cx.debug_bounds("knobs-missing-def").is_some(),
        "corne geometry omits encoder indices so missing-definition note must appear"
    );
    assert!(cx.debug_bounds("knobs-changed-dot").is_none());

    // Select an encoder field and modify it; changed dot should appear on Knobs.
    shell.update_in(cx, |s, window, cx| {
        s.dispatch(
            Command::SelectField("encoder_layout[0][0][0]".into()),
            window,
            cx,
        );
        s.dispatch(
            Command::ClearField("encoder_layout[0][0][0]".into()),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("knobs-changed-dot").is_some());

    // Select a board key too? Wait: check SelectField sets inspector_paths, then collapse clears it.
    shell.read_with(cx, |s, cx| {
        assert_eq!(
            s.model(cx).ui.inspector_paths,
            vec!["encoder_layout[0][0][0]".to_string()]
        );
    });
    let disc = cx.debug_bounds("knobs-disclosure").unwrap();
    cx.simulate_mouse_down(disc.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(disc.center(), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();

    shell.read_with(cx, |s, cx| {
        assert!(
            s.model(cx).ui.inspector_paths.is_empty(),
            "collapsing Knobs must clear encoder_layout inspector target"
        );
    });
}

#[gpui::test]
fn macro_draft_pill_tracks_macro_draft_state(cx: &mut TestAppContext) {
    let (shell, cx) = mount_size(cx, "draft", false, 1100.0, 740.0);
    assert!(cx.debug_bounds("macro-draft-pill").is_none());

    shell.update_in(cx, |s, window, cx| {
        s.dispatch(
            Command::Draft {
                editor: "macros".into(),
                on: true,
                macro_index: Some(2),
            },
            window,
            cx,
        );
    });
    cx.run_until_parked();

    shell.read_with(cx, |s, cx| {
        assert_eq!(toolbar::state(s.model(cx)).macro_draft, Some(2));
    });
    assert!(cx.debug_bounds("macro-draft-pill").is_some());

    shell.update_in(cx, |s, window, cx| {
        s.dispatch(
            Command::Draft {
                editor: "macros".into(),
                on: false,
                macro_index: None,
            },
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("macro-draft-pill").is_none());
}

#[gpui::test]
fn compact_toolbar_and_stacked_workspaces_trigger_below_breakpoints(cx: &mut TestAppContext) {
    // 860x700 -> toolbar is compact (< 900) and stays inside viewport; workspace (>= 760) is split.
    {
        let (shell, cx) = mount_size(cx, "compact-860", false, 860.0, 700.0);
        let save = cx.debug_bounds("save").expect("save button missing");
        assert!(
            save.right() <= px(860.0),
            "compact toolbar save button clipped past 860px: {:?}",
            save
        );
        shell.update_in(cx, |s, window, cx| {
            s.dispatch(Command::Run(CommandId::PanelCombos), window, cx);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("feature-workspace-split").is_some());
    }

    // 700x700 -> workspace (< 760) stacks vertically.
    {
        let (shell, cx) = mount_size(cx, "compact-700", false, 700.0, 700.0);
        shell.update_in(cx, |s, window, cx| {
            s.dispatch(Command::Run(CommandId::PanelCombos), window, cx);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("feature-workspace-stacked").is_some());
    }
}

#[test]
fn auto_updates_setting_persists() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("parity-settings");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");

    let mut s = Settings::default();
    assert!(!s.auto_updates);
    s.auto_updates = true;
    settings::save(&path, &s).unwrap();
    assert!(settings::load(&path).auto_updates);
}
