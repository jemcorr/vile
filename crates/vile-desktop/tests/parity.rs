//! P6 parity tests (`WP6.1`, `WP6.5`): matrix view empties, knobs disclosure, macro draft pill,
//! `auto_updates` persistence, and compact viewport layouts.

use std::path::PathBuf;

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, px};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::geometry::empty_matrix_cells;
use vile_app_core::registry::CommandId;
use vile_app_core::settings::{self, BoardView, BoardZoom, Settings};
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
    let mut session = Session::new();
    session
        .open_path(&write_layout_copy(tag, with_encoder))
        .unwrap();
    mount_session(cx, session, width, height)
}

fn mount_session(
    cx: &mut TestAppContext,
    session: Session,
    width: f32,
    height: f32,
) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
    });
    let (shell, vcx) = cx.add_window_view(move |window, cx| {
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

#[gpui::test]
fn palette_fits_fourteen_rows_and_adapts_to_a_shorter_window(cx: &mut TestAppContext) {
    let (shell, cx) = mount_size(cx, "palette-height", false, 1100., 760.);
    shell.update_in(cx, |s, window, cx| {
        s.dispatch(Command::Menu(CommandId::Palette), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        cx.debug_bounds("palette-rows").unwrap().size.height,
        px(14. * 30.)
    );
    cx.simulate_resize(gpui::size(px(640.), px(540.)));
    cx.run_until_parked();
    assert_eq!(
        cx.debug_bounds("palette-rows").unwrap().size.height,
        px(9. * 30.)
    );
    let dialog = cx.debug_bounds("overlay-panel").unwrap();
    assert!(dialog.top() >= px(0.) && dialog.bottom() <= px(540.));
}

#[gpui::test]
fn minimum_viewport_keeps_the_stacked_override_fields_visible(cx: &mut TestAppContext) {
    let (shell, cx) = mount_size(cx, "compact-overrides", false, 640., 540.);
    shell.update_in(cx, |s, window, cx| {
        s.dispatch(Command::Run(CommandId::PanelKeyOverrides), window, cx);
    });
    cx.run_until_parked();
    let body = cx.debug_bounds("feature-workspace-stacked").unwrap();
    for selector in [
        "field-key_override[0].trigger",
        "field-key_override[0].replacement",
    ] {
        let field = cx.debug_bounds(selector).unwrap();
        assert!(
            field.top() >= body.top()
                && field.bottom() <= body.bottom()
                && field.bottom() <= px(540.),
            "{selector} at {field:?} must fit inside {body:?}"
        );
    }
}

#[gpui::test]
fn minimum_viewport_fits_board_and_keeps_controls_in_view(cx: &mut TestAppContext) {
    // The file alone has the tall matrix fallback. Use the physical split board for Fit.
    let mut backend = vile_apply::backend::sim(&vile_desktop::backend::default_sim_spec()).unwrap();
    let path = backend.list().unwrap()[0].path.clone();
    let read =
        vile_device::worker::read_selected(backend.as_mut(), &path, Default::default()).unwrap();
    let mut session = Session::new();
    session.open_device_read(read).unwrap();
    let (shell, cx) = mount_session(cx, session, 640., 540.);
    let visible = |cx: &mut VisualTestContext, selector: &'static str| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} missing"));
        assert!(bounds.size.width > px(0.) && bounds.size.height > px(0.));
        assert!(
            bounds.origin.x >= px(0.)
                && bounds.origin.y >= px(0.)
                && bounds.right() <= px(640.)
                && bounds.bottom() <= px(540.),
            "{selector} lies outside the viewport: {bounds:?}"
        );
        bounds
    };
    let canvas = visible(cx, "board-canvas");
    let picker = visible(cx, "picker-bar");
    let zoom = visible(cx, "zoom-controls");
    assert!(picker.bottom() <= zoom.origin.y);
    for selector in [
        "save",
        "board-view-keyboard",
        "board-view-matrix",
        "zoom-out",
        "zoom-level",
        "zoom-in",
        "workspace-key-overrides",
    ] {
        visible(cx, selector);
    }
    let basic = visible(cx, "picker-cat-Basic");
    for selector in [
        "picker-cat-Symbols",
        "picker-cat-Numbers and F-keys",
        "picker-cat-Modifiers",
        "picker-cat-Layers",
        "picker-cat-Mouse",
        "picker-cat-Media",
        "picker-cat-Macros",
        "picker-cat-Quantum",
    ] {
        visible(cx, selector);
    }
    let special = visible(cx, "picker-cat-Special");
    assert!(special.origin.y > basic.origin.y);

    let (content, transform) = shell.read_with(cx, |shell, cx| {
        let model = shell.model(cx);
        assert_eq!(model.settings.board_zoom, BoardZoom::Fit);
        (
            paint::content(&paint::board_keys(model)),
            shell.board.read(cx).view_transform(cx),
        )
    });
    let width = f64::from(f32::from(canvas.size.width));
    let height = f64::from(f32::from(canvas.size.height));
    let left = transform.offset.x + content.x * transform.scale;
    let top = transform.offset.y + content.y * transform.scale;
    let right = left + content.w * transform.scale;
    let bottom = top + content.h * transform.scale;
    assert!(left >= -0.01 && right <= width + 0.01);
    assert!(top >= -0.01 && bottom <= height + 0.01);
    assert!(
        right - left >= width * 0.9,
        "board should fill the available width"
    );

    let overrides = visible(cx, "workspace-key-overrides");
    cx.simulate_click(overrides.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("feature-workspace-stacked").is_some());
    visible(cx, "save");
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
