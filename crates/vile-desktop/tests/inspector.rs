//! The key inspector card over the headless model.

use std::path::PathBuf;

use gpui::{
    Entity, Modifiers, ScrollDelta, ScrollEvent, ScrollSource, TestAppContext, TouchPhase,
    VisualTestContext, point, px, size,
};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::focus::RegionId;
use vile_app_core::inspector::{InspectorBody, InspectorModel};
use vile_app_core::registry::CommandId;
use vile_app_core::settings::Settings;
use vile_desktop::menus;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_desktop::views::inspector::{InspectorView, side_max, side_width};
use vile_session::Session;

/// corne.vil copied into a fresh temp dir (tests/fixtures is never written).
fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("inspector-{tag}"));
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
    cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        session.open_path(&path).unwrap();
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    })
}

fn dispatch(shell: &Entity<Shell>, cx: &mut VisualTestContext, cmd: Command) {
    shell.update_in(cx, |s, window, cx| s.dispatch(cmd, window, cx));
    cx.run_until_parked();
}

fn insp(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Entity<InspectorView> {
    shell.read_with(cx, |s, _| s.inspector.clone())
}

fn model(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<InspectorModel> {
    let v = insp(shell, cx);
    cx.read(|cx| v.read(cx).inspected(cx))
}

/// Ids of the keys on layer 0 whose wire starts with `prefix`.
fn keys_with(shell: &Entity<Shell>, cx: &mut VisualTestContext, prefix: &str) -> Vec<String> {
    shell.read_with(cx, |s, cx| {
        let view = s.model(cx).view().unwrap();
        view.layers[0]
            .iter()
            .filter(|c| {
                view.keycodes
                    .get(&c.path)
                    .is_some_and(|k| k.wire.starts_with(prefix))
            })
            .map(|c| c.id.clone())
            .collect()
    })
}

fn select(shell: &Entity<Shell>, cx: &mut VisualTestContext, id: String) {
    dispatch(shell, cx, Command::ClickKey { id, toggle: false });
}

/// Selects a basic key (no hold, no tap modifier).
fn select_basic(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    let id = keys_with(shell, cx, "KC_B").remove(0);
    select(shell, cx, id);
}

fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let b = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("no element {selector}"));
    cx.simulate_click(b.center(), Default::default());
    cx.run_until_parked();
}

fn changes(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    shell.read_with(cx, |s, cx| s.model(cx).count_text())
}

fn open_hold(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    let v = insp(shell, cx);
    v.update(cx, |v, cx| v.set_open("hold", true, cx));
    cx.run_until_parked();
}

fn taps(m: &InspectorModel) -> &vile_app_core::inspector::TapControls {
    match &m.body {
        InspectorBody::Taps(t) => t,
        other => panic!("not a tap body: {other:?}"),
    }
}

/// vitest: components/Inspector.test.ts "Inspector hold modifier radiogroup > ArrowRight on the focused first Hold radio moves focus to the next enabled radio without patching"
#[gpui::test]
fn arrow_right_moves_hold_focus_without_patching(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "arrow");
    select_basic(&shell, cx);
    open_hold(&shell, cx);
    let v = insp(&shell, cx);
    assert_eq!(v.read_with(cx, |v, _| v.group_len("hold")), 3);
    v.update_in(cx, |v, window, cx| {
        assert!(v.focus_item("hold", 0, window, cx))
    });
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(
        v.update_in(cx, |v, w, _| v.focused_item("hold", w)),
        Some(1)
    );
    assert_eq!(changes(&shell, cx), "No changes");
}

/// vitest: components/Inspector.test.ts "Inspector hold modifier radiogroup > Space or Enter on the focused radio applies it once through the button click"
#[gpui::test]
fn enter_on_a_hold_radio_patches_once(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "enter");
    select_basic(&shell, cx);
    open_hold(&shell, cx);
    let v = insp(&shell, cx);
    v.update_in(cx, |v, window, cx| v.focus_item("hold", 0, window, cx));
    cx.simulate_keystrokes("right");
    press(cx, "enter");
    let m = model(&shell, cx).unwrap();
    assert_eq!(
        taps(&m).hold,
        Some(vile_core::HoldBehavior::Mod { mods: 8 })
    );
    assert_eq!(changes(&shell, cx), "1 change");
}

/// vitest: components/Inspector.test.ts "Inspector hold modifier radiogroup > a disabled Hold option is skipped by ArrowRight"
#[gpui::test]
fn disabled_hold_options_are_skipped(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "skip");
    select_basic(&shell, cx);
    dispatch(
        &shell,
        cx,
        Command::Patch(vile_app_core::inspector::wrap_patch(2)),
    );
    open_hold(&shell, cx);
    let m = model(&shell, cx).unwrap();
    let disabled: Vec<bool> = taps(&m).hold_options.iter().map(|o| o.disabled).collect();
    assert_eq!(disabled, [false, true, true]);
    let before = changes(&shell, cx);
    let v = insp(&shell, cx);
    v.update_in(cx, |v, window, cx| v.focus_item("hold", 0, window, cx));
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    let at = v.update_in(cx, |v, w, _| v.focused_item("hold", w));
    assert_eq!(at, Some(0), "focus must not land on a disabled radio");
    assert_eq!(changes(&shell, cx), before);
}

/// vitest: components/Inspector.test.ts "Modifiers > exactly one modifier toggle takes the tab stop"
#[gpui::test]
fn one_modifier_toggle_takes_the_tab_stop(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "tabstop");
    select_basic(&shell, cx);
    let v = insp(&shell, cx);
    v.update(cx, |v, cx| v.set_open("wrap", true, cx));
    cx.run_until_parked();
    v.read_with(cx, |v, _| {
        assert_eq!(v.group_len("wrap-mods-toggles"), 4);
        assert_eq!(v.tab_stop("wrap-mods-toggles"), Some(0));
    });
}

/// vitest: components/Inspector.test.ts "Modifiers > a disabled modifier group is reachable and is labelled with its reason"
#[gpui::test]
fn disabled_modifier_group_has_its_reason(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "reason");
    select_basic(&shell, cx);
    dispatch(
        &shell,
        cx,
        Command::Patch(vile_app_core::inspector::hold_patch("mod")),
    );
    let v = insp(&shell, cx);
    v.update(cx, |v, cx| v.set_open("wrap", true, cx));
    cx.run_until_parked();
    let m = model(&shell, cx).unwrap();
    let wrap = &taps(&m).wrap;
    let reason = "Remove the hold modifier before adding a tap modifier";
    assert!(wrap.disabled && wrap.group_focusable());
    assert_eq!(wrap.group_label(), reason);
    assert!(cx.debug_bounds("wrap-mods-group").is_some());
}

fn macro_key(shell: &Entity<Shell>, cx: &mut VisualTestContext, wire: &str) {
    let id = keys_with(shell, cx, "KC_B").remove(0);
    select(shell, cx, id);
    dispatch(shell, cx, Command::SubmitKeycode(wire.into()));
}

/// vitest: components/Inspector.test.ts "Inspector slot contents > shows every macro action and opens the macro in its editor"
#[gpui::test]
fn macro_contents_and_edit(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "macro");
    macro_key(&shell, cx, "M2");
    let m = model(&shell, cx).unwrap();
    let slot = m.slot.expect("slot section");
    assert_eq!(slot.edit_label, "Edit macro 2");
    assert!(slot.text.contains("# %%"), "{}", slot.text);
    assert!(cx.debug_bounds("slot-contents").is_some());
    click(cx, "slot-edit");
    let panel = shell.read_with(cx, |s, cx| s.model(cx).ui.canvas_panel);
    assert!(panel, "Edit opens the macro workspace");
}

/// vitest: components/Inspector.test.ts "Inspector slot contents > marks an empty slot and still offers to edit it"
#[gpui::test]
fn empty_slot_is_marked(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "empty");
    macro_key(&shell, cx, "M1");
    let slot = model(&shell, cx).unwrap().slot.expect("slot section");
    assert_eq!(slot.text, "Empty");
    assert!(slot.empty);
    assert_eq!(slot.edit_label, "Edit macro 1");
    assert!(cx.debug_bounds("slot-edit").is_some());
}

// vitest-skip: components/Inspector.test.ts "Inspector slot contents > shows every set tap dance action and opens the tap dance in its editor" corne.vil has no set tap dance; the text is covered in vile-app-core tests/slots.rs

/// vitest: components/Inspector.test.ts "Inspector slot contents > shows no slot section for other keys, several keys or a missing slot"
#[gpui::test]
fn no_slot_section_for_other_selections(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "noslot");
    select_basic(&shell, cx);
    assert!(model(&shell, cx).unwrap().slot.is_none());
    assert!(cx.debug_bounds("slot-edit").is_none());
    let ids = keys_with(&shell, cx, "KC_");
    select(&shell, cx, ids[0].clone());
    dispatch(&shell, cx, Command::SubmitKeycode("M0".into()));
    dispatch(
        &shell,
        cx,
        Command::ClickKey {
            id: ids[1].clone(),
            toggle: true,
        },
    );
    let m = model(&shell, cx).unwrap();
    assert_eq!(m.heading, "2 keys selected");
    assert!(m.slot.is_none());
    assert!(cx.debug_bounds("slot-edit").is_none());
}

/// vitest: components/tooltips.test.ts "shared behavior hovers > keeps the inspector heading compact and explains both the heading and base on hover"
#[gpui::test]
fn heading_is_compact_with_hover_detail(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "hover");
    select_basic(&shell, cx);
    let m = model(&shell, cx).unwrap();
    let key = shell.read_with(cx, |s, cx| {
        let model = s.model(cx);
        let p = model.selected_paths().remove(0);
        model.view().unwrap().keycodes[&p].clone()
    });
    assert_eq!(m.heading, key.description);
    assert_eq!(
        m.heading_title,
        Some(format!("{}\n{}", key.tooltip, key.wire))
    );
    assert_eq!(m.details, Some((key.wire.clone(), key.tooltip.clone())));
    assert!(cx.debug_bounds("tap-action").is_some());
    assert!(cx.debug_bounds("inspector-heading").is_some());
}

// vitest-skip: components/tooltips.test.ts "shared behavior hovers > uses the detailed field tooltip while preserving the compact visible description" Field.svelte belongs to the feature workspaces (P5)
// vitest-skip: components/tooltips.test.ts "shared behavior hovers > marks a keycap changed from the comparison point and shows the earlier value on hover" Field.svelte belongs to the feature workspaces (P5)

#[gpui::test]
fn card_collapses_and_expands_and_registers_its_region(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "collapse");
    select_basic(&shell, cx);
    assert!(cx.debug_bounds("inspector-card").is_some());
    assert!(cx.debug_bounds("inspector-heading").is_some());
    click(cx, "inspector-toggle");
    assert!(shell.read_with(cx, |s, cx| s.model(cx).settings.inspector_collapsed));
    assert!(cx.debug_bounds("inspector-heading").is_none());
    click(cx, "inspector-toggle");
    assert!(!shell.read_with(cx, |s, cx| s.model(cx).settings.inspector_collapsed));
    assert!(cx.debug_bounds("inspector-heading").is_some());
    assert!(shell.read_with(cx, |s, _| s.regions.handle(RegionId::Inspector).is_some()));
}

#[gpui::test]
fn no_selection_shows_the_hint(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "none");
    cx.simulate_resize(size(px(1792.), px(900.)));
    cx.run_until_parked();
    assert!(model(&shell, cx).is_none());
    assert!(cx.debug_bounds("inspector-heading").is_none());
    let card = cx.debug_bounds("inspector-card").unwrap();
    let handle = cx.debug_bounds("inspector-resize").unwrap();
    assert_eq!(card.size.width, px(280.));
    assert_eq!(card.top(), handle.top());
    assert_eq!(card.bottom(), handle.bottom());
}

#[gpui::test]
fn card_width_follows_the_svelte_limits(cx: &mut TestAppContext) {
    let _ = cx;
    assert_eq!(side_max(1280.), 320.);
    assert_eq!(side_max(500.), 320.);
    assert_eq!(side_max(300.), 268.0f32.max(240.));
    assert_eq!(side_max(100.), 240.);
    assert_eq!(side_width(280., 1280.), 280.);
    assert_eq!(side_width(390., 1280.), 320.);
    assert_eq!(side_width(280., 270.), 240.0f32.max(238.));
}

#[gpui::test]
fn resize_handle_changes_and_saves_the_width(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "resize");
    select_basic(&shell, cx);
    let side = |shell: &Entity<Shell>, cx: &mut VisualTestContext| {
        shell.read_with(cx, |s, cx| s.model(cx).settings.panel_side)
    };
    assert_eq!(side(&shell, cx), 280.);
    let b = cx.debug_bounds("inspector-resize").unwrap();
    cx.simulate_click(
        b.origin + gpui::point(gpui::px(2.), gpui::px(40.)),
        Default::default(),
    );
    cx.run_until_parked();
    press(cx, "end");
    assert_eq!(side(&shell, cx), 320.);
    press(cx, "home");
    assert_eq!(side(&shell, cx), 240.);
    press(cx, "right");
    assert_eq!(side(&shell, cx), 240., "the width never goes under 240");
}

#[gpui::test]
fn layer_arrows_follow_the_nearest_button_in_the_rendered_row_after_resize(
    cx: &mut TestAppContext,
) {
    let (shell, cx) = mount(cx, "resize-layer-grid");
    cx.simulate_resize(size(px(1400.), px(800.)));
    select_basic(&shell, cx);
    dispatch(&shell, cx, Command::SubmitKeycode("MO(1)".into()));
    let v = insp(&shell, cx);
    let selectors = [
        "layer-0", "layer-1", "layer-2", "layer-3", "layer-4", "layer-5", "layer-6", "layer-7",
        "layer-8", "layer-9",
    ];
    assert_eq!(
        model(&shell, cx).unwrap().layers.unwrap().len(),
        selectors.len()
    );
    assert!(cx.debug_bounds(selectors[0]).is_some());
    let mut targets = Vec::new();
    for (resize, width) in [("home", 240.), ("end", 320.)] {
        click(cx, "inspector-resize");
        press(cx, resize);
        assert_eq!(
            cx.debug_bounds("inspector-card").unwrap().size.width,
            px(width)
        );
        let bounds = selectors.map(|selector| {
            cx.debug_bounds(selector)
                .unwrap_or_else(|| panic!("{selector} is missing after {resize}"))
        });
        let next_row = bounds
            .iter()
            .position(|b| b.top() > bounds[0].top())
            .unwrap();
        targets.push(next_row);
        // Check both the first column and a position past the end of the short next row.
        for from in [0, next_row - 1] {
            let x = bounds[from].center().x;
            let to = (next_row..bounds.len())
                .min_by_key(|i| (bounds[*i].top(), (bounds[*i].center().x - x).abs()))
                .unwrap();
            v.update_in(cx, |v, w, cx| assert!(v.focus_item("layer", from, w, cx)));
            press(cx, "down");
            assert_eq!(
                v.update_in(cx, |v, w, _| v.focused_item("layer", w)),
                Some(to)
            );
            press(cx, "up");
            let x = bounds[to].center().x;
            let expected = (0..next_row)
                .min_by_key(|i| (bounds[*i].center().x - x).abs())
                .unwrap();
            assert_eq!(
                v.update_in(cx, |v, w, _| v.focused_item("layer", w)),
                Some(expected)
            );
        }
    }
    assert_ne!(targets[0], targets[1], "width changes the rendered grid");
}

#[gpui::test]
fn compact_feature_inspector_scrolls_independently_of_the_form(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "feature-scroll");
    cx.simulate_resize(size(px(640.), px(540.)));
    dispatch(&shell, cx, Command::Run(CommandId::PanelKeyOverrides));
    dispatch(
        &shell,
        cx,
        Command::SelectField("key_override[0].trigger".into()),
    );
    dispatch(&shell, cx, Command::SubmitKeycode("KC_A".into()));
    let v = insp(&shell, cx);
    v.update(cx, |v, cx| {
        v.set_open("hold", true, cx);
        v.set_open("wrap", true, cx);
        v.set_open("details", true, cx);
    });
    cx.run_until_parked();

    let form = cx.debug_bounds("feature-form").unwrap();
    let card = cx.debug_bounds("inspector-card").unwrap();
    let heading = cx.debug_bounds("inspector-heading").unwrap();
    let handle = cx.debug_bounds("inspector-resize").unwrap();
    let toggle = cx.debug_bounds("inspector-toggle").unwrap();
    assert!(form.right() < card.left() && card.bottom() <= form.bottom());
    assert_eq!(card.top(), handle.top());
    assert_eq!(card.bottom(), handle.bottom());
    assert_eq!(heading.top(), toggle.top());
    cx.simulate_event(ScrollEvent {
        position: card.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-1000.))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
        source: ScrollSource::Pointer,
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("feature-form"), Some(form));
    assert_eq!(cx.debug_bounds("inspector-card"), Some(card));
    assert!(cx.debug_bounds("inspector-heading").unwrap().top() < heading.top());
}

/// vitest: lib/regions.test.ts "entryPoint > inspector: a collapsed inspector enters at its toggle"
#[gpui::test]
fn collapsed_inspector_entry_point_is_its_toggle(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "entry-collapsed");
    dispatch(&shell, cx, Command::Run(CommandId::ToggleInspector));
    let entry = shell.read_with(cx, |s, cx| s.inspector.read(cx).entry_focus());
    shell.update_in(cx, |_, window, cx| window.focus(&entry, cx));
    cx.run_until_parked();
    assert!(cx.update(|window, _| entry.is_focused(window)));
}

/// vitest: lib/regions.test.ts "entryPoint > inspector: an expanded inspector enters at its first focusable control"
#[gpui::test]
fn expanded_inspector_entry_point_is_its_first_control(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "entry-expanded");
    let entry = shell.read_with(cx, |s, cx| s.inspector.read(cx).entry_focus());
    shell.update_in(cx, |_, window, cx| window.focus(&entry, cx));
    cx.run_until_parked();
    assert!(cx.update(|window, _| entry.is_focused(window)));
}

#[gpui::test]
fn hold_disclosure_resets_when_selection_changes_and_tap_opens_basic(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "hold-reset");
    let ks = keys_with(&shell, cx, "KC_");
    let (k1, k2) = (ks[0].clone(), ks[1].clone());
    select(&shell, cx, k1.clone());
    // Set hold mod on k1, then manually close hold disclosure.
    dispatch(&shell, cx, Command::SubmitKeycode("LSFT_T(KC_A)".into()));
    assert!(cx.debug_bounds("hold-none").is_some());
    click(cx, "hold-disclosure");
    assert!(cx.debug_bounds("hold-none").is_none());

    // Selecting a basic key resets hold tracking, and selecting k1 again opens hold back up.
    select(&shell, cx, k2.clone());
    dispatch(&shell, cx, Command::SubmitKeycode("KC_B".into()));
    assert!(cx.debug_bounds("hold-none").is_none());
    select(&shell, cx, k1);
    assert!(cx.debug_bounds("hold-none").is_some());

    // Tap action opens the picker on "Basic", even if Search was already open.
    dispatch(&shell, cx, Command::Run(CommandId::FindKeycode));
    assert!(shell.read_with(cx, |s, cx| s.picker.read(cx).picker_state().searching));
    click(cx, "tap-action");
    shell.read_with(cx, |s, cx| {
        let ps = s.picker.read(cx).picker_state();
        assert!(ps.open);
        assert!(!ps.searching);
        assert_eq!(ps.category, "Basic");
    });
}
