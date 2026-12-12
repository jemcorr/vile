//! End-to-end integration tests for all five feature workspaces and editors through `Shell`.

use std::path::PathBuf;

use gpui::{Entity, MouseButton, TestAppContext, VisualTestContext};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::bits::{ALT_REPEAT_OPTION_BITS, KEY_OVERRIDE_OPTION_BITS, MOD_BITS, has_bit};
use vile_app_core::modes::Panel;
use vile_app_core::registry::CommandId;
use vile_app_core::settings::Settings;
use vile_desktop::menus;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_session::Session;
use vile_session::dto::MacroActionDto;

fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("feature-editors-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn mount<'a>(cx: &'a mut TestAppContext, tag: &str) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let path = fixture_copy(tag);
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
    vcx.run_until_parked();
    (shell, vcx)
}

fn dispatch(shell: &Entity<Shell>, cx: &mut VisualTestContext, cmd: Command) {
    shell.update_in(cx, |s, w, cx| s.dispatch(cmd, w, cx));
    cx.run_until_parked();
}

#[gpui::test]
fn all_five_workspace_tabs_render_matching_editors_and_switch_back_to_keymap(
    cx: &mut TestAppContext,
) {
    let (shell, cx) = mount(cx, "switch-all");
    for (cmd, panel, sel) in [
        (CommandId::PanelCombos, Panel::Combos, "combo-editor"),
        (CommandId::PanelMacros, Panel::Macros, "macro-editor"),
        (
            CommandId::PanelTapDances,
            Panel::TapDances,
            "tap-dance-editor",
        ),
        (
            CommandId::PanelKeyOverrides,
            Panel::KeyOverrides,
            "key-override-editor",
        ),
        (
            CommandId::PanelAltRepeat,
            Panel::AltRepeat,
            "alt-repeat-editor",
        ),
    ] {
        dispatch(&shell, cx, Command::Run(cmd));
        shell.read_with(cx, |s, cx| {
            let m = s.model(cx);
            assert!(m.ui.canvas_panel);
            assert_eq!(m.ui.panel, panel);
        });
        assert!(cx.debug_bounds(sel).is_some(), "missing editor {sel}");
    }

    dispatch(&shell, cx, Command::Run(CommandId::PanelKeymap));
    shell.read_with(cx, |s, cx| assert!(!s.model(cx).ui.canvas_panel));
    assert!(cx.debug_bounds("board-canvas").is_some());
}

#[gpui::test]
fn combo_editor_board_triggers_overlays_and_rename(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "combo-triggers-and-rename");
    dispatch(&shell, cx, Command::Run(CommandId::PanelCombos));
    assert!(cx.debug_bounds("combo-pick-triggers").is_some());
    assert!(cx.debug_bounds("combo-mini-board").is_some());

    // Enter board trigger mode for combo 0.
    dispatch(&shell, cx, Command::ToggleTriggers(0));
    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        assert_eq!(m.ui.combo_editing, Some(0));
        assert!(!m.ui.canvas_panel);
    });
    assert!(cx.debug_bounds("combo-editing-banner").is_some());

    // Pick KC_Q and KC_W on layer 0, then finish trigger picking via Done button.
    let (q_id, w_id) = shell.read_with(cx, |s, cx| {
        let l0 = &s.model(cx).view().unwrap().layers[0];
        let q = l0.iter().find(|c| c.wire == "KC_Q").unwrap().id.clone();
        let w = l0.iter().find(|c| c.wire == "KC_W").unwrap().id.clone();
        (q, w)
    });
    dispatch(
        &shell,
        cx,
        Command::ClickKey {
            id: q_id,
            toggle: false,
        },
    );
    dispatch(
        &shell,
        cx,
        Command::ClickKey {
            id: w_id,
            toggle: false,
        },
    );
    let done = cx.debug_bounds("combo-editing-done").unwrap().center();
    cx.simulate_mouse_down(done, MouseButton::Left, Default::default());
    cx.simulate_mouse_up(done, MouseButton::Left, Default::default());
    cx.run_until_parked();

    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        assert_eq!(m.ui.combo_editing, None);
        assert!(m.ui.canvas_panel);
        assert_eq!(m.ui.panel, Panel::Combos);
        assert!(m.view().unwrap().combos[0].keys.contains(&"KC_Q".into()));
        assert!(m.view().unwrap().combos[0].keys.contains(&"KC_W".into()));
    });

    // Assign output key so overlay badge displays on keymap when show_combos is on.
    dispatch(&shell, cx, Command::SelectField("combo[0][4]".into()));
    let esc = shell.read_with(cx, |s, cx| {
        s.model(cx).session().keycode_view("KC_ESC").unwrap()
    });
    dispatch(&shell, cx, Command::Assign(esc));
    dispatch(&shell, cx, Command::Run(CommandId::PanelKeymap));
    dispatch(&shell, cx, Command::Run(CommandId::ToggleComboOverlay));
    assert!(cx.debug_bounds("combo-overlay-0").is_some());

    // Rename combo 0.
    dispatch(&shell, cx, Command::Run(CommandId::PanelCombos));
    dispatch(
        &shell,
        cx,
        Command::OpenRename {
            kind: "combo",
            index: 0,
        },
    );
    dispatch(&shell, cx, Command::RenameSubmit("Escape chord".into()));
    shell.read_with(cx, |s, cx| {
        assert_eq!(
            s.model(cx)
                .view()
                .unwrap()
                .names
                .combos
                .get(&0)
                .map(String::as_str),
            Some("Escape chord")
        );
    });
}

#[gpui::test]
fn macro_editor_draft_blocks_until_applied_reverted_and_renames(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "macro-draft");
    dispatch(&shell, cx, Command::Run(CommandId::PanelMacros));
    let macro_ed = shell.read_with(cx, |s, cx| s.workspaces.read(cx).macro_editor().clone());

    // Add a text action -> draft becomes dirty, blocks slot switch and Undo.
    macro_ed.update_in(cx, |m, w, cx| {
        m.set_draft(
            vec![MacroActionDto {
                kind: "text".into(),
                keys: Vec::new(),
                text: "hi".into(),
                delay: 0,
            }],
            Some(w),
            cx,
        );
    });
    cx.run_until_parked();

    shell.read_with(cx, |s, cx| {
        assert!(s.model(cx).has_drafts());
        assert_eq!(s.model(cx).ui.draft_macro, Some(0));
    });
    assert!(cx.debug_bounds("macro-draft-badge").is_some());

    // Switching to slot 1 is blocked while dirty.
    let switched = macro_ed.update_in(cx, |m, w, cx| m.select_slot(1, w, cx));
    assert!(!switched);

    // Undo is blocked while draft is open.
    dispatch(&shell, cx, Command::Run(CommandId::Undo));
    shell.read_with(cx, |s, cx| assert!(s.model(cx).has_drafts()));

    // Revert restores clean state.
    macro_ed.update_in(cx, |m, w, cx| m.revert_draft(Some(w), cx));
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| assert!(!s.model(cx).has_drafts()));

    // Apply draft writes macro 0 and clears draft.
    macro_ed.update_in(cx, |m, w, cx| {
        m.set_draft(
            vec![
                MacroActionDto {
                    kind: "text".into(),
                    keys: Vec::new(),
                    text: "abc".into(),
                    delay: 0,
                },
                MacroActionDto {
                    kind: "delay".into(),
                    keys: Vec::new(),
                    text: String::new(),
                    delay: 25,
                },
            ],
            Some(w),
            cx,
        );
        m.move_row(0, 1, Some(w), cx);
        assert!(m.apply_draft(w, cx));
    });
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        assert!(!m.has_drafts());
        let mac0 = &m.view().unwrap().macros[0];
        assert_eq!(mac0.actions[0].kind, "delay");
        assert_eq!(mac0.actions[1].kind, "text");
        assert_eq!(mac0.actions[1].text, "abc");
    });

    // Rename macro 0.
    dispatch(
        &shell,
        cx,
        Command::OpenRename {
            kind: "macro",
            index: 0,
        },
    );
    dispatch(&shell, cx, Command::RenameSubmit("Greeting".into()));
    shell.read_with(cx, |s, cx| {
        assert_eq!(
            s.model(cx)
                .view()
                .unwrap()
                .names
                .macros
                .get(&0)
                .map(String::as_str),
            Some("Greeting")
        );
    });
}

#[gpui::test]
fn macro_editor_commits_structural_edits_without_a_draft(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "macro-structural");
    dispatch(&shell, cx, Command::Run(CommandId::PanelMacros));
    let slot = cx.debug_bounds("slot-macro-1").unwrap().center();
    cx.simulate_click(slot, Default::default());
    cx.run_until_parked();
    let editor = shell.read_with(cx, |s, cx| s.workspaces.read(cx).macro_editor().clone());
    let actions = |cx: &VisualTestContext| {
        shell.read_with(cx, |s, cx| {
            let model = s.model(cx);
            assert!(!model.has_drafts());
            model.view().unwrap().macros[1].actions.clone()
        })
    };

    editor.update_in(cx, |m, w, cx| {
        assert_eq!(m.index(), 1);
        for kind in ["tap", "down", "up", "delay"] {
            m.add_action(kind, Some(w), cx);
        }
        assert!(!m.is_dirty());
    });
    cx.run_until_parked();
    let added = actions(cx);
    assert_eq!(added.len(), 4);
    for (action, kind) in added.iter().zip(["tap", "down", "up"]) {
        assert_eq!(action.kind, kind);
        assert_eq!(action.keys, ["KC_NO"]);
    }
    assert_eq!(added[3].kind, "delay");
    assert_eq!(added[3].delay, 1);

    editor.update_in(cx, |m, w, cx| {
        m.move_row(3, 0, Some(w), cx);
        m.remove_row(1, Some(w), cx);
        assert!(!m.is_dirty());
    });
    cx.run_until_parked();
    assert_eq!(
        actions(cx),
        [added[3].clone(), added[1].clone(), added[2].clone()]
    );

    dispatch(&shell, cx, Command::Run(CommandId::Undo));
    assert_eq!(
        actions(cx),
        [
            added[3].clone(),
            added[0].clone(),
            added[1].clone(),
            added[2].clone()
        ]
    );
}

#[gpui::test]
fn tap_dance_term_commits_on_enter_blur_and_slot_change(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "tap-dance-term");
    // GPUI reports focus changes through the active window's focus path.
    shell.update_in(cx, |_, window, _| window.activate_window());
    cx.run_until_parked();
    dispatch(&shell, cx, Command::Run(CommandId::PanelTapDances));

    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        let at = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
    };
    let replace_term = |cx: &mut VisualTestContext, value: &str| {
        click(cx, "tap-dance-term-input");
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        });
        cx.simulate_input(value);
    };
    let snapshot = |cx: &VisualTestContext| {
        shell.read_with(cx, |s, cx| {
            let view = s.model(cx).view().unwrap();
            (
                view.revision,
                view.tap_dances[0].tapping_term,
                view.tap_dances[1].tapping_term,
            )
        })
    };
    let (rev, first, second) = snapshot(cx);

    replace_term(cx, "311");
    assert_eq!(snapshot(cx), (rev, first, second));
    click(cx, "field-tap_dance[0][0]");
    assert_eq!(snapshot(cx), (rev + 1, 311, second));

    replace_term(cx, "312");
    cx.simulate_keystrokes("enter");
    assert_eq!(snapshot(cx), (rev + 2, 312, second));
    click(cx, "field-tap_dance[0][0]");
    assert_eq!(snapshot(cx), (rev + 2, 312, second));

    replace_term(cx, "313");
    click(cx, "slot-tapDance-1");
    assert!(cx.debug_bounds("field-tap_dance[1][0]").is_some());
    assert_eq!(snapshot(cx), (rev + 3, 313, second));

    for invalid in ["65536", "-1", "abc"] {
        replace_term(cx, invalid);
        cx.simulate_keystrokes("enter");
        assert_eq!(snapshot(cx), (rev + 3, 313, second));
    }
    replace_term(cx, "65535");
    cx.simulate_keystrokes("enter");
    assert_eq!(snapshot(cx), (rev + 4, 313, 65535));
}

#[gpui::test]
fn tap_dance_key_override_and_alt_repeat_editors_apply_changes(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "td-ko-ar");

    // Tap Dance: tapping term update.
    dispatch(&shell, cx, Command::Run(CommandId::PanelTapDances));
    let td_ed = shell.read_with(cx, |s, cx| s.workspaces.read(cx).tap_dance_editor().clone());
    td_ed.update_in(cx, |td, w, cx| td.apply_tapping_term("310", w, cx));
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).view().unwrap().tap_dances[0].tapping_term, 310);
    });

    // Key Override: toggle enabled switch, trigger mod bit, layer bit, and option.
    dispatch(&shell, cx, Command::Run(CommandId::PanelKeyOverrides));
    let ko_layer = cx.debug_bounds("ko-layer-0").unwrap().center();
    cx.simulate_mouse_down(ko_layer, MouseButton::Left, Default::default());
    cx.simulate_mouse_up(ko_layer, MouseButton::Left, Default::default());
    cx.run_until_parked();

    let mod_sel: &'static str =
        Box::leak(format!("ko-trigger-{}", MOD_BITS[0].name).into_boxed_str());
    let ko_mod = cx.debug_bounds(mod_sel).unwrap().center();
    cx.simulate_mouse_down(ko_mod, MouseButton::Left, Default::default());
    cx.simulate_mouse_up(ko_mod, MouseButton::Left, Default::default());
    cx.run_until_parked();

    let ko_opt_before = shell.read_with(cx, |s, cx| {
        has_bit(
            u32::from(s.model(cx).view().unwrap().key_overrides[0].options),
            KEY_OVERRIDE_OPTION_BITS[0].bit,
        )
    });
    let ko_opt_sel: &'static str =
        Box::leak(format!("ko-opt-{}", KEY_OVERRIDE_OPTION_BITS[0].name).into_boxed_str());
    let ko_opt = cx.debug_bounds(ko_opt_sel).unwrap().center();
    cx.simulate_mouse_down(ko_opt, MouseButton::Left, Default::default());
    cx.simulate_mouse_up(ko_opt, MouseButton::Left, Default::default());
    cx.run_until_parked();

    shell.read_with(cx, |s, cx| {
        let ko = &s.model(cx).view().unwrap().key_overrides[0];
        assert!(has_bit(u32::from(ko.trigger_mods), MOD_BITS[0].bit));
        assert_eq!(
            has_bit(u32::from(ko.options), KEY_OVERRIDE_OPTION_BITS[0].bit),
            !ko_opt_before
        );
    });

    // Alt Repeat: assign key via field click + assign, toggle allowed mod and option.
    dispatch(&shell, cx, Command::Run(CommandId::PanelAltRepeat));
    dispatch(
        &shell,
        cx,
        Command::SelectField("alt_repeat_key[0].keycode".into()),
    );
    shell.read_with(cx, |s, cx| {
        assert_eq!(
            s.model(cx).active_feature_path(),
            vec!["alt_repeat_key[0].keycode".to_string()]
        );
    });
    let kv_a = shell.read_with(cx, |s, cx| {
        s.model(cx).session().keycode_view("KC_A").unwrap()
    });
    dispatch(&shell, cx, Command::Assign(kv_a));

    let ar_mod_sel: &'static str =
        Box::leak(format!("ar-mod-{}", MOD_BITS[0].name).into_boxed_str());
    let ar_mod = cx.debug_bounds(ar_mod_sel).unwrap().center();
    cx.simulate_mouse_down(ar_mod, MouseButton::Left, Default::default());
    cx.simulate_mouse_up(ar_mod, MouseButton::Left, Default::default());
    cx.run_until_parked();

    let non_enabled = ALT_REPEAT_OPTION_BITS
        .iter()
        .find(|b| b.name != "enabled")
        .unwrap();
    let ar_opt_sel: &'static str =
        Box::leak(format!("ar-opt-{}", non_enabled.name).into_boxed_str());
    let ar_opt = cx.debug_bounds(ar_opt_sel).unwrap().center();
    cx.simulate_mouse_down(ar_opt, MouseButton::Left, Default::default());
    cx.simulate_mouse_up(ar_opt, MouseButton::Left, Default::default());
    cx.run_until_parked();

    shell.read_with(cx, |s, cx| {
        let ar = &s.model(cx).view().unwrap().alt_repeat_keys[0];
        assert_eq!(ar.keycode, "KC_A");
        assert!(has_bit(u32::from(ar.allowed_mods), MOD_BITS[0].bit));
        assert!(has_bit(u32::from(ar.options), non_enabled.bit));
    });
}
