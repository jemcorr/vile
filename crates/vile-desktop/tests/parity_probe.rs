//! Regression tests for Tauri interactions through the GPUI shell, including pointer-down events.

use std::path::PathBuf;

use gpui::{Entity, TestAppContext, VisualTestContext};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::modes::Panel;
use vile_app_core::registry::CommandId;
use vile_app_core::settings::Settings;
use vile_desktop::menus;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_session::Session;
use vile_session::dto::MacroActionDto;

const PRIMARY: &str = if cfg!(target_os = "macos") {
    "cmd"
} else {
    "ctrl"
};

fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("parity-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn mount<'a>(cx: &'a mut TestAppContext, tag: &str) -> (Entity<Shell>, &'a mut VisualTestContext) {
    mount_path(cx, fixture_copy(tag))
}

fn mount_path(cx: &mut TestAppContext, path: PathBuf) -> (Entity<Shell>, &mut VisualTestContext) {
    static SIM: std::sync::Once = std::sync::Once::new();
    SIM.call_once(|| {
        vile_device::worker::install(Box::new(|| {
            vile_apply::backend::sim(&vile_desktop::backend::default_sim_spec())
        }))
        .unwrap();
    });
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        cx.bind_keys(vile_desktop::startup::keymap());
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

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"))
        .center();
    cx.simulate_click(at, Default::default());
    cx.run_until_parked();
}

fn replace_input(cx: &mut VisualTestContext, selector: &'static str, value: &str) {
    click(cx, selector);
    cx.simulate_keystrokes(&format!("{PRIMARY}-a"));
    cx.simulate_input(value);
    cx.run_until_parked();
}

fn draft(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    dispatch(shell, cx, Command::Run(CommandId::PanelMacros));
    let editor = shell.read_with(cx, |s, cx| s.workspaces.read(cx).macro_editor().clone());
    editor.update_in(cx, |e, w, cx| {
        e.set_draft(
            vec![MacroActionDto {
                kind: "text".into(),
                keys: vec![],
                text: "FROM_A".into(),
                delay: 0,
            }],
            Some(w),
            cx,
        )
    });
    cx.run_until_parked();
    assert!(shell.read_with(cx, |s, cx| s.model(cx).has_drafts()));
}

#[gpui::test]
fn discard_on_file_open(cx: &mut TestAppContext) {
    // Open refreshes the definition on a dedicated simulator thread.
    cx.executor().allow_parking();
    let (shell, cx) = mount(cx, "probe-A");
    draft(&shell, cx);
    dispatch(&shell, cx, Command::Run(CommandId::Open));
    dispatch(&shell, cx, Command::UnsavedDiscard);
    let other = fixture_copy("probe-B");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(move |_| Some(vec![other]));
    cx.run_until_parked();
    let editor = shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        assert!(m.view().unwrap().path.as_ref().unwrap().contains("probe-B"));
        assert!(!m.has_drafts());
        s.workspaces.read(cx).macro_editor().clone()
    });
    editor.read_with(cx, |e, _| {
        assert!(!e.is_dirty());
        assert!(e.draft_actions().iter().all(|a| a.text != "FROM_A"));
    });
    assert!(!editor.update_in(cx, |e, w, cx| e.apply_draft(w, cx)));
    dispatch(&shell, cx, Command::Run(CommandId::PanelMacros));
    shell.read_with(cx, |s, cx| {
        let actions = &s.model(cx).view().unwrap().macros[0].actions;
        assert_eq!(editor.read(cx).draft_actions(), actions);
    });
}

#[gpui::test]
fn same_slot_retains_draft(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-same");
    draft(&shell, cx);
    click(cx, "slot-macro-0");
    shell.read_with(cx, |s, cx| {
        let editor = s.workspaces.read(cx).macro_editor().read(cx);
        assert!(
            editor.is_dirty(),
            "reselect removed draft, app still blocks save = {}",
            s.model(cx).has_drafts()
        );
    });
}

#[gpui::test]
fn different_slot_while_dirty(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-different");
    draft(&shell, cx);
    click(cx, "slot-macro-1");
    shell.read_with(cx, |s, cx| {
        assert!(s.workspaces.read(cx).macro_editor().read(cx).is_dirty())
    });
}

#[gpui::test]
fn combo_new_starts_triggers(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-combo");
    dispatch(&shell, cx, Command::Run(CommandId::PanelCombos));
    // Slot 4 is the first free combo on the Corne fixture.
    click(cx, "slot-combo-4");
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).ui.combo_editing, Some(4))
    });
}

#[gpui::test]
fn new_fields_target_picker(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-targets");
    let mut missing = vec![];
    for (c, selector, field) in [
        (
            CommandId::PanelTapDances,
            "slot-tapDance-0",
            "tap_dance[0][0]",
        ),
        (
            CommandId::PanelKeyOverrides,
            "slot-keyOverride-0",
            "key_override[0].trigger",
        ),
        (
            CommandId::PanelAltRepeat,
            "slot-altRepeat-0",
            "alt_repeat_key[0].keycode",
        ),
    ] {
        dispatch(&shell, cx, Command::Run(c));
        click(cx, selector);
        if !shell.read_with(cx, |s, cx| {
            s.model(cx)
                .active_feature_path()
                .contains(&field.to_string())
        }) {
            missing.push(field);
        }
    }
    assert!(missing.is_empty(), "new slots missing targets {missing:?}");
}

#[gpui::test]
fn modal_blocks_direct_write_shortcut(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-modal");
    dispatch(&shell, cx, Command::Menu(CommandId::Shortcuts));
    cx.simulate_keystrokes("cmd-shift-k");
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        assert!(m.sheets.showing_shortcuts);
        assert!(
            m.sheets.picker.is_none(),
            "device picker opened over shortcut sheet"
        )
    });
}

#[gpui::test]
fn export_over_open_layout(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = fixture_copy("probe-export");
    let src = fixture.with_file_name("layout.png");
    std::fs::copy(fixture, &src).unwrap();
    let before = std::fs::read(&src).unwrap();
    let (shell, cx) = mount_path(cx, src.clone());
    dispatch(&shell, cx, Command::Run(CommandId::ExportPng));
    let picked = src.clone();
    cx.simulate_new_path_selection(move |_| Some(picked));
    // The export worker runs on a dedicated OS thread outside GPUI's test executor.
    for _ in 0..600 {
        cx.run_until_parked();
        if !shell.read_with(cx, |s, cx| s.model(cx).busy()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    shell.read_with(cx, |s, cx| {
        let model = s.model(cx);
        assert!(!model.busy());
        let toast = model.toast.as_ref().unwrap();
        assert!(
            toast.error && toast.text.contains("open layout file"),
            "{toast:?}"
        );
    });
    assert_eq!(std::fs::read(src).unwrap(), before);
}

#[gpui::test]
fn slot_swap_with_mouse(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-swap");
    dispatch(&shell, cx, Command::Run(CommandId::PanelCombos));
    click(cx, "slot-combo-0");
    let list = shell.read_with(cx, |s, cx| {
        s.workspaces
            .read(cx)
            .slot_list(Panel::Combos)
            .unwrap()
            .clone()
    });
    let first = shell.read_with(cx, |s, cx| {
        s.model(cx).view().unwrap().combos[0].output.clone()
    });
    cx.simulate_keystrokes("alt-enter down down down enter");
    cx.run_until_parked();
    assert_eq!(
        list.read_with(cx, |s, _| s.swap_from()),
        Some(0),
        "swap must be armed"
    );
    click(cx, "slot-combo-1");
    shell.read_with(cx, |s, cx| {
        assert_eq!(
            s.model(cx).view().unwrap().combos[1].output,
            first,
            "mouse swap didn't execute"
        )
    });
}

#[gpui::test]
fn duplicate_selects_destination(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-duplicate");
    dispatch(&shell, cx, Command::Run(CommandId::PanelCombos));
    click(cx, "slot-combo-0");
    cx.simulate_keystrokes(&format!("{PRIMARY}-d"));
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        let v = s.model(cx).view().unwrap();
        assert_eq!(v.combos[4].output, v.combos[0].output, "did not copy");
        assert_eq!(
            s.workspaces.read(cx).active_slot(Panel::Combos),
            4,
            "did not move to copy"
        );
    });
}

#[gpui::test]
fn slot_first_arrow_up(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-up");
    dispatch(&shell, cx, Command::Run(CommandId::PanelCombos));
    click(cx, "slot-combo-0");
    cx.simulate_keystrokes("up left");
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.workspaces.read(cx).active_slot(Panel::Combos), 0)
    });
}

#[gpui::test]
fn shift_click_toggles_only_target(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-shift");
    dispatch(&shell, cx, Command::Run(CommandId::PanelCombos));
    click(cx, "slot-combo-0");
    let b = cx.debug_bounds("slot-combo-3").unwrap();
    cx.simulate_click(
        b.center(),
        gpui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert_eq!(
            s.workspaces
                .read(cx)
                .slot_list(Panel::Combos)
                .unwrap()
                .read(cx)
                .targets(),
            vec![0, 3]
        )
    });
}

#[gpui::test]
fn double_click_on_combo_field(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-field");
    dispatch(&shell, cx, Command::Run(CommandId::PanelCombos));
    let at = cx.debug_bounds("field-combo[0][4]").unwrap().center();
    cx.simulate_click(at, Default::default());
    cx.run_until_parked();
    cx.simulate_event(gpui::MouseDownEvent {
        position: at,
        button: gpui::MouseButton::Left,
        modifiers: Default::default(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(gpui::MouseUpEvent {
        position: at,
        button: gpui::MouseButton::Left,
        modifiers: Default::default(),
        click_count: 2,
    });
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).ui.inspector_paths, vec!["combo[0][4]"]);
        assert_eq!(s.model(cx).ui.mode, vile_app_core::modes::Mode::Insert)
    });
}

#[gpui::test]
fn slot_context_changes_editor(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-context");
    dispatch(&shell, cx, Command::Run(CommandId::PanelCombos));
    let b = cx.debug_bounds("slot-combo-1").unwrap();
    cx.simulate_mouse_down(b.center(), gpui::MouseButton::Right, Default::default());
    cx.simulate_mouse_up(b.center(), gpui::MouseButton::Right, Default::default());
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        let ws = s.workspaces.read(cx);
        assert_eq!(ws.slot_list(Panel::Combos).unwrap().read(cx).selected(), 1);
        assert_eq!(ws.active_slot(Panel::Combos), 1, "menu and editor disagree");
    });
}

#[gpui::test]
fn invalid_delay_cannot_commit(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-delay");
    dispatch(&shell, cx, Command::Run(CommandId::PanelMacros));
    let editor = shell.read_with(cx, |s, cx| s.workspaces.read(cx).macro_editor().clone());
    editor.update_in(cx, |e, w, cx| {
        e.set_draft(
            vec![MacroActionDto {
                kind: "delay".into(),
                keys: vec![],
                text: String::new(),
                delay: 100,
            }],
            Some(w),
            cx,
        )
    });
    cx.run_until_parked();
    let revision = shell.read_with(cx, |s, cx| s.model(cx).view().unwrap().revision);
    for value in ["-3", "65025", "4294967296", "2.5"] {
        replace_input(cx, "macro-input-0", value);
        assert!(
            cx.debug_bounds("macro-delay-error").is_some(),
            "input {value}"
        );
        assert!(!editor.update_in(cx, |e, w, cx| e.apply_draft(w, cx)));
    }
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).view().unwrap().revision, revision);
        assert!(s.model(cx).has_drafts());
    });
    replace_input(cx, "macro-input-0", "311");
    assert!(editor.update_in(cx, |e, w, cx| e.apply_draft(w, cx)));
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).view().unwrap().macros[0].actions[0].delay, 311);
    });
}

#[gpui::test]
fn tap_dance_on_blur(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-blur");
    // The test platform starts inactive and only dispatches focus changes in active windows.
    shell.update_in(cx, |_, window, _| window.activate_window());
    cx.run_until_parked();
    dispatch(&shell, cx, Command::Run(CommandId::PanelTapDances));
    replace_input(cx, "tap-dance-term-input", "311");
    click(cx, "field-tap_dance[0][0]");
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).view().unwrap().tap_dances[0].tapping_term, 311);
    });
}

#[gpui::test]
fn shift_delete_does_not_clear(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-shift-delete");
    dispatch(&shell, cx, Command::Run(CommandId::PanelCombos));
    click(cx, "slot-combo-0");
    cx.simulate_keystrokes("shift-backspace");
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).view().unwrap().combos[0].output, "KC_QUOTE")
    });
}

#[gpui::test]
fn click_does_not_expand_delete_set(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "probe-delete-set");
    dispatch(&shell, cx, Command::Run(CommandId::PanelCombos));
    click(cx, "slot-combo-0");
    let b = cx.debug_bounds("slot-combo-3").unwrap();
    cx.simulate_click(
        b.center(),
        gpui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        let items = &s.model(cx).view().unwrap().combos;
        let cleared: Vec<_> = items[..4]
            .iter()
            .filter(|i| i.output == "KC_NO")
            .map(|i| i.index)
            .collect();
        assert_eq!(cleared, vec![0, 3], "slots cleared");
    });
}

#[gpui::test]
fn alt_repeat_modifier_responds_to_space(cx: &mut TestAppContext) {
    use vile_app_core::bits::{MOD_BITS, has_bit};
    let (shell, cx) = mount(cx, "modifier-keyboard");
    dispatch(&shell, cx, Command::Run(CommandId::PanelAltRepeat));
    let checked = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |s, cx| {
            let mods = s.model(cx).view().unwrap().alt_repeat_keys[0].allowed_mods;
            has_bit(u32::from(mods), MOD_BITS[0].bit)
        })
    };
    let before = checked(cx);
    click(cx, "ar-mod-LCTL");
    assert_ne!(checked(cx), before);
    let keystroke = gpui::Keystroke::parse("space").unwrap();
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    assert_eq!(checked(cx), before);
}
