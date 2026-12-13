//! P6 parity tests (`WP6.1`, `WP6.5`): matrix view empties, knobs disclosure, macro draft pill,
//! `auto_updates` persistence, and compact viewport layouts.

use std::path::PathBuf;

use gpui::{
    Entity, Modifiers, MouseButton, ScrollDelta, ScrollEvent, ScrollSource, TestAppContext,
    TouchPhase, VisualTestContext, point, px,
};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::bits::KEY_OVERRIDE_OPTION_BITS;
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
    let (shell, cx) = mount_size(cx, "compact-860", false, 860.0, 700.0);
    let save = cx.debug_bounds("save").expect("save button missing");
    assert!(save.right() <= px(860.0), "Save is clipped: {save:?}");

    shell.update_in(cx, |s, window, cx| {
        s.dispatch(Command::Run(CommandId::PanelCombos), window, cx);
    });
    for width in [860., 760., 759., 700., 651., 650., 640.] {
        cx.simulate_resize(gpui::size(px(width), px(700.)));
        cx.run_until_parked();
        let list = cx.debug_bounds("feature-slots-scroll").unwrap();
        let card = cx.debug_bounds("feature-editor").unwrap();
        if width <= 650. {
            assert_eq!(list.left(), card.left());
            assert_eq!(list.bottom() + px(16.), card.top());
        } else {
            assert_eq!(list.size.width, px(320.));
            assert_eq!(list.right() + px(16.), card.left());
            assert_eq!(list.top(), card.top());
        }
    }
}

#[gpui::test]
fn feature_card_caps_painted_width_independently_of_scroll_viewport(cx: &mut TestAppContext) {
    let (shell, cx) = mount_size(cx, "wide-feature-card", false, 1792., 1084.);
    for panel in [
        CommandId::PanelCombos,
        CommandId::PanelMacros,
        CommandId::PanelTapDances,
        CommandId::PanelKeyOverrides,
        CommandId::PanelAltRepeat,
    ] {
        shell.update_in(cx, |s, window, cx| {
            s.dispatch(Command::Run(panel), window, cx);
        });
        cx.run_until_parked();
        let heading = cx.debug_bounds("feature-heading").unwrap();
        let card = cx.debug_bounds("feature-editor").unwrap();
        let form = cx.debug_bounds("feature-form").unwrap();
        assert_eq!(heading.top(), px(156.), "{panel:?}");
        assert!((f32::from(card.top()) - 243.).abs() <= 1., "{panel:?}");
        assert_eq!(form.size.width, px(1408.), "{panel:?}");
        assert_eq!(card.size.width, px(754.), "{panel:?}");
        assert_eq!(card.origin, form.origin, "{panel:?}");
        assert!(card.bottom() >= form.bottom(), "{panel:?}");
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
fn minimum_viewport_keeps_override_fields_reachable_with_picker_visible(cx: &mut TestAppContext) {
    let (shell, cx) = mount_size(cx, "compact-override-picker", false, 640., 540.);
    shell.update_in(cx, |s, window, cx| {
        s.dispatch(Command::Run(CommandId::PanelKeyOverrides), window, cx);
    });
    cx.run_until_parked();

    for (selector, path) in [
        ("field-key_override[0].trigger", "key_override[0].trigger"),
        (
            "field-key_override[0].replacement",
            "key_override[0].replacement",
        ),
        ("field-key_override[0].trigger", "key_override[0].trigger"),
    ] {
        let field = cx.debug_bounds(selector).unwrap();
        let form = cx.debug_bounds("feature-form").unwrap();
        assert!(
            field.left() >= form.left()
                && field.right() <= form.right()
                && field.top() >= form.top()
                && field.bottom() <= form.bottom(),
            "{selector} at {field:?}, form {form:?}"
        );
        cx.simulate_click(field.center(), Modifiers::default());
        cx.run_until_parked();
        shell.read_with(cx, |s, cx| {
            assert_eq!(s.model(cx).active_feature_path(), [path])
        });
        let picker = cx.debug_bounds("picker-bar").unwrap();
        let form = cx.debug_bounds("feature-form").unwrap();
        assert!(
            form.bottom() < picker.top(),
            "form {form:?}, picker {picker:?}"
        );
        let list = cx.debug_bounds("feature-slot-viewport").unwrap();
        let first_slot = cx.debug_bounds("slot-keyOverride-0").unwrap();
        assert_eq!(first_slot.size.height, px(28.));
        assert!(
            first_slot.top() >= list.top() && first_slot.bottom() <= list.bottom(),
            "first slot {first_slot:?}, list viewport {list:?}"
        );
    }

    // Scrolling down to the last switch leaves the slot list and inspector in place.
    let form = cx.debug_bounds("feature-form").unwrap();
    let list = cx.debug_bounds("feature-slots-scroll").unwrap();
    let inspector = cx.debug_bounds("inspector-card").unwrap();
    let enabled_before_scroll = cx.debug_bounds("ko-enabled").unwrap().center();
    assert!(enabled_before_scroll.y > form.bottom());
    cx.simulate_event(ScrollEvent {
        position: form.center(),
        delta: ScrollDelta::Pixels(point(px(0.), form.center().y - enabled_before_scroll.y)),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
        source: ScrollSource::Pointer,
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("feature-slots-scroll"), Some(list));
    assert_eq!(cx.debug_bounds("inspector-card"), Some(inspector));
    let enabled = cx.debug_bounds("ko-enabled").unwrap().center();
    assert!(
        form.contains(&enabled),
        "Enabled at {enabled:?}, form {form:?}"
    );
    let options = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |s, cx| {
            s.model(cx).view().unwrap().key_overrides[0].options
        })
    };
    let before = options(cx);
    cx.simulate_click(enabled, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(options(cx), before ^ (1 << 7));
}

#[gpui::test]
fn selected_override_fields_leave_every_switch_center_clickable(cx: &mut TestAppContext) {
    for (width, height, tag) in [(1100., 760., "mid"), (1792., 1084., "wide")] {
        let (shell, cx) = mount_size(cx, tag, false, width, height);
        shell.update_in(cx, |s, window, cx| {
            s.dispatch(Command::Run(CommandId::PanelKeyOverrides), window, cx);
            s.dispatch(
                Command::SelectField("key_override[0].trigger".into()),
                window,
                cx,
            );
        });
        cx.run_until_parked();
        let options = |cx: &mut VisualTestContext| {
            shell.read_with(cx, |s, cx| {
                s.model(cx).view().unwrap().key_overrides[0].options
            })
        };
        for state in ["expanded", "resized", "collapsed"] {
            match state {
                "resized" => {
                    let resize = cx.debug_bounds("inspector-resize").unwrap();
                    cx.simulate_click(resize.origin + point(px(2.), px(40.)), Modifiers::default());
                    cx.simulate_keystrokes("end");
                    cx.run_until_parked();
                    assert_eq!(
                        cx.debug_bounds("inspector-card").unwrap().size.width,
                        px(320.)
                    );
                }
                "collapsed" => {
                    let toggle = cx.debug_bounds("inspector-toggle").unwrap();
                    cx.simulate_click(toggle.center(), Modifiers::default());
                    cx.run_until_parked();
                    assert!(shell.read_with(cx, |s, cx| s.model(cx).settings.inspector_collapsed));
                }
                _ => {}
            }
            let form = cx
                .debug_bounds("feature-form")
                .unwrap_or_else(|| panic!("missing form at {width} with {state} inspector"));
            let inspector = cx.debug_bounds("inspector-card").unwrap();
            assert!(
                form.right() < inspector.left(),
                "form {form:?}, inspector {inspector:?}"
            );
            for (field, selector) in [
                ("key_override[0].trigger", "field-key_override[0].trigger"),
                (
                    "key_override[0].replacement",
                    "field-key_override[0].replacement",
                ),
            ] {
                let target = cx.debug_bounds(selector).unwrap().center();
                cx.simulate_click(target, Modifiers::default());
                cx.run_until_parked();
                shell.read_with(cx, |s, cx| {
                    assert_eq!(s.model(cx).active_feature_path(), [field])
                });
                for (bit, switch) in KEY_OVERRIDE_OPTION_BITS.iter().zip([
                    "ko-opt-track-activation: trigger down",
                    "ko-opt-track-activation: required mod down",
                    "ko-opt-track-activation: negative mod up",
                    "ko-opt-track-one mod",
                    "ko-opt-track-no reregister trigger",
                    "ko-opt-track-no unregister on other key down",
                    "ko-enabled",
                ]) {
                    let center = cx.debug_bounds(switch).unwrap().center();
                    assert!(
                        form.contains(&center),
                        "{state} inspector at {width}: {switch} at {center:?}, form {form:?}"
                    );
                    let before = options(cx);
                    cx.simulate_click(center, Modifiers::default());
                    cx.run_until_parked();
                    assert_eq!(
                        options(cx),
                        before ^ (1 << bit.bit),
                        "{state} at {width}: {switch}"
                    );
                }
            }
        }
    }
}

#[gpui::test]
fn tall_feature_split_reserves_at_least_the_reference_picker_inset(cx: &mut TestAppContext) {
    let (shell, cx) = mount_size(cx, "tall-feature-picker", false, 1792., 1084.);
    shell.update_in(cx, |s, window, cx| {
        s.dispatch(Command::Run(CommandId::PanelKeyOverrides), window, cx);
    });
    cx.run_until_parked();
    let trigger = cx.debug_bounds("field-key_override[0].trigger").unwrap();
    cx.simulate_click(trigger.center(), Modifiers::default());
    cx.run_until_parked();
    let form = cx.debug_bounds("feature-form").unwrap();
    let card = cx.debug_bounds("feature-editor").unwrap();
    let picker = cx.debug_bounds("picker-bar").unwrap();
    let workspace = cx.debug_bounds("feature-workspace").unwrap();
    assert_eq!(
        form.bottom(),
        workspace.bottom() - px(125.),
        "wide form {form:?}, picker {picker:?}"
    );
    assert_eq!(card.bottom(), form.bottom());

    // A taller wrapped bar can require more than the reference inset.
    cx.simulate_resize(gpui::size(px(640.), px(850.)));
    cx.run_until_parked();
    let picker = cx.debug_bounds("picker-bar").unwrap();
    let form = cx.debug_bounds("feature-form").unwrap();
    let workspace = cx.debug_bounds("feature-workspace").unwrap();
    assert!(
        form.bottom() < workspace.bottom() - px(125.) && form.bottom() < picker.top(),
        "narrow form {form:?}, picker {picker:?}"
    );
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
