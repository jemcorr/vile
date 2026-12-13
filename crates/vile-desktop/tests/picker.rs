//! The keycode picker: category bar, popup, search, tiles, assignment and tile drops. Ported from
//! `app/src/components/Picker.test.ts`; the data comes from corne.vil's real catalog instead of
//! the mocked hits of the vitest file.

use std::path::PathBuf;

use gpui::{
    Entity, Modifiers, MouseButton, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase,
    VisualTestContext, point, px, size,
};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::picker::BuildKind;
use vile_app_core::registry::CommandId;
use vile_app_core::settings::Settings;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_session::Session;

/// corne.vil copied into a fresh temp dir (tests/fixtures is never written).
fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("picker-{tag}"));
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
        let b =
            vile_desktop::menus::bindings(vile_desktop::menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
    });
    let (shell, vcx) = cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        session.open_path(&path).unwrap();
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    });
    vcx.run_until_parked();
    vcx.update(|window, _| window.refresh());
    vcx.run_until_parked();
    (shell, vcx)
}

fn dispatch(shell: &Entity<Shell>, cx: &mut VisualTestContext, cmd: Command) {
    shell.update_in(cx, |s, window, cx| s.dispatch(cmd, window, cx));
    cx.run_until_parked();
}

fn show(shell: &Entity<Shell>, cx: &mut VisualTestContext, name: &'static str) {
    shell.update_in(cx, |s, window, cx| {
        s.picker.update(cx, |p, cx| p.show(name, window, cx))
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn is_open(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    shell.read_with(cx, |s, cx| s.picker.read(cx).is_open())
}

fn names(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<String> {
    shell.read_with(cx, |s, cx| s.picker.read(cx).tile_names().to_vec())
}

fn search_focused(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    let f = shell.read_with(cx, |s, cx| s.picker.read(cx).search_focus(cx));
    cx.update(|window, _| f.is_focused(window))
}

/// A key with a keycode on layer 0, selected; returns its id.
fn select_key(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    let id = shell.read_with(cx, |s, cx| {
        let v = s.model(cx).view().unwrap();
        v.layers[0]
            .iter()
            .find(|c| !c.label.is_empty())
            .unwrap()
            .id
            .clone()
    });
    dispatch(
        shell,
        cx,
        Command::ClickKey {
            id: id.clone(),
            toggle: false,
        },
    );
    id
}

fn wire(shell: &Entity<Shell>, cx: &mut VisualTestContext, id: &str) -> String {
    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        m.view().unwrap().layers[m.ui.layer]
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .wire
            .clone()
    })
}

fn query(shell: &Entity<Shell>, cx: &mut VisualTestContext, q: &'static str) {
    shell.update_in(cx, |s, window, cx| {
        s.picker.update(cx, |p, cx| p.type_query(q, window, cx))
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// vitest: components/Picker.test.ts "picker presentation > marks KC_NO and KC_TRNS cards for their theme fills"
#[gpui::test]
fn marks_no_and_transparent_cards(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "marks");
    show(&shell, cx, "Special");
    let n = names(&shell, cx);
    assert!(
        n.iter().any(|x| x == "KC_NO") || n.iter().any(|x| x == "KC_TRNS"),
        "{n:?}"
    );
    let (no, trns) = shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        let hits = m.session().search_keycodes("", 4096);
        let find = |name: &str| {
            let h = hits.iter().find(|h| h.name == name).unwrap();
            vile_app_core::picker::tile(h, m.view())
        };
        (find("KC_NO"), find("KC_TRNS"))
    });
    assert!(no.no_key && !no.transparent_key);
    assert!(trns.transparent_key);
    assert_eq!(trns.glyph, "▽");
    assert!(cx.debug_bounds("tile-KC_NO").is_some() || cx.debug_bounds("tile-KC_TRNS").is_some());
}

/// vitest: components/Picker.test.ts "picker presentation > groups category families and keeps full behavior and raw names in tooltips"
#[gpui::test]
fn click_assigns_and_tooltips_keep_names(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "click");
    let id = select_key(&shell, cx);
    show(&shell, cx, "Basic");
    let first = names(&shell, cx)[0].clone();
    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        let hits = m.session().search_keycodes("", 4096);
        let hit = hits.iter().find(|h| h.name == first).unwrap();
        let t = vile_app_core::picker::tile(hit, m.view());
        assert_eq!(t.title, format!("{}\n{}", hit.description, hit.name));
        assert!(t.aria_label.contains(&hit.name));
        let groups = s.picker.read(cx).picker_state().sections(&hits);
        assert!(groups.iter().all(|g| !g.name.is_empty()));
    });
    let sel: &'static str = Box::leak(format!("tile-{first}").into_boxed_str());
    let at = cx.debug_bounds(sel).expect("first tile is drawn").center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(wire(&shell, cx, &id), first);
    assert!(
        is_open(&shell, cx),
        "the popup stays open after an assignment"
    );
}

/// Clicks the element with debug selector `sel`.
fn click(cx: &mut VisualTestContext, sel: &'static str) {
    let at = cx
        .debug_bounds(sel)
        .unwrap_or_else(|| panic!("{sel} is drawn"))
        .center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn pick_kind(cx: &mut VisualTestContext, kind: &'static str) {
    click(cx, "builder-kind");
    click(cx, kind);
}

fn preview(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> vile_session::dto::KeycodeView {
    shell.read_with(cx, |s, cx| {
        s.picker
            .read(cx)
            .builder_preview()
            .cloned()
            .expect("a preview")
    })
}

/// vitest: components/Picker.test.ts "picker presentation > uses full behavior for builder previews while keeping their captions short"
#[gpui::test]
fn builder_preview_keeps_full_title_and_short_caption(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "preview");
    show(&shell, cx, "Layers");
    assert!(cx.debug_bounds("builder-preview").is_some());
    let p = preview(&shell, cx);
    assert_eq!(
        vile_app_core::picker::preview_title(&p),
        format!("{}\n{}", p.tooltip, p.wire)
    );
    let text = vile_app_core::picker::preview_text(&p);
    assert!(!text.contains(&p.tooltip) && !text.contains(&p.description));
    assert!(!text.contains('\n'));
    let expected = shell.read_with(cx, |s, cx| {
        let ps = s.picker.read(cx).picker_state();
        let parts = vile_app_core::picker::build_parts(ps.build_kind, ps.layer, ps.mods, ps.tap);
        s.model(cx).session().compose_keycode(parts).unwrap()
    });
    assert_eq!(p.wire, expected.wire);
    assert_eq!(p.label, expected.label);
}

/// Builds `kind`, clicks the preview and returns the wire of the selected key.
fn assigned(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> (String, String) {
    let id = select_key(shell, cx);
    click(cx, "builder-preview");
    (wire(shell, cx, &id), preview(shell, cx).wire)
}

/// Not in vitest: the Layers builder composes LT(2, KC_A) and the preview assigns it.
#[gpui::test]
fn layer_tap_builder_assigns(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "lt");
    show(&shell, cx, "Layers");
    pick_kind(cx, "builder-kind-LT");
    click(cx, "builder-layer-2");
    let p = preview(&shell, cx);
    assert_eq!(p.wire, "LT2(KC_A)");
    let (got, want) = assigned(&shell, cx);
    assert_eq!(got, "LT2(KC_A)");
    assert_eq!(got, want);
}

/// Not in vitest: the Layers builder composes MO(1) and TG(3) from the layer buttons.
#[gpui::test]
fn layer_builder_kinds(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "mo");
    show(&shell, cx, "Layers");
    click(cx, "builder-layer-1");
    assert_eq!(preview(&shell, cx).wire, "MO(1)");
    pick_kind(cx, "builder-kind-TG");
    click(cx, "builder-layer-3");
    assert_eq!(preview(&shell, cx).wire, "TG(3)");
    let (got, _) = assigned(&shell, cx);
    assert_eq!(got, "TG(3)");
}

/// Not in vitest: the Modifiers builder composes a mod-tap with Gui and Shift on KC_A.
#[gpui::test]
fn mod_tap_builder_assigns(cx: &mut TestAppContext) {
    use vile_core::{HoldBehavior, KeyParts};
    let (shell, cx) = mount(cx, "mt");
    show(&shell, cx, "Modifiers");
    click(cx, "builder-mod-Shift");
    let p = preview(&shell, cx);
    assert_eq!(
        p.parts,
        KeyParts::Tap {
            base: 4,
            wrap_mods: 0,
            hold: HoldBehavior::Mod { mods: 10 }
        }
    );
    let (got, want) = assigned(&shell, cx);
    assert_eq!(got, want);
}

/// Not in vitest: one-shot modifiers with two modifiers, and the side radio.
#[gpui::test]
fn one_shot_builder_with_two_mods(cx: &mut TestAppContext) {
    use vile_core::KeyParts;
    let (shell, cx) = mount(cx, "osm");
    show(&shell, cx, "Modifiers");
    pick_kind(cx, "builder-kind-OSM");
    click(cx, "builder-mod-Ctrl");
    assert_eq!(preview(&shell, cx).parts, KeyParts::OneShot { mods: 9 });
    click(cx, "builder-side-right");
    assert_eq!(preview(&shell, cx).parts, KeyParts::OneShot { mods: 25 });
    click(cx, "builder-side-left");
    let (got, want) = assigned(&shell, cx);
    assert_eq!(got, want);
    assert_eq!(preview(&shell, cx).parts, KeyParts::OneShot { mods: 9 });
}

/// Not in vitest: "Choose tap key" makes the next tile the builder's tap key.
#[gpui::test]
fn builder_tap_key_comes_from_a_tile(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "tap");
    show(&shell, cx, "Layers");
    pick_kind(cx, "builder-kind-LT");
    click(cx, "builder-tap");
    assert!(shell.read_with(cx, |s, cx| s.picker.read(cx).picker_state().builder_base));
    let first = names(&shell, cx)[1].clone();
    let sel: &'static str = Box::leak(format!("tile-{first}").into_boxed_str());
    click(cx, sel);
    let (code, building) = shell.read_with(cx, |s, cx| {
        let ps = s.picker.read(cx).picker_state();
        (ps.tap, ps.building())
    });
    assert!(building);
    assert_ne!(code, 4);
}

/// vitest: components/Picker.test.ts "picker presentation > keeps ranked search results in order without category group headings"
#[gpui::test]
fn search_keeps_ranked_order(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "rank");
    show(&shell, cx, "Basic");
    query(&shell, cx, "esc");
    let got = names(&shell, cx);
    let expected = shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        let ps = s.picker.read(cx).picker_state().clone();
        let hits = m.session().search_keycodes("esc", 4096);
        assert_eq!(ps.sections(&hits).len(), 1);
        assert!(ps.sections(&hits)[0].name.is_empty());
        ps.ordered(&hits)
            .iter()
            .map(|h| h.name.clone())
            .collect::<Vec<_>>()
    });
    assert!(!got.is_empty());
    assert_eq!(got, expected);
}

/// vitest: components/Picker.test.ts "picker presentation > picks the highlighted search result with Enter, the first by default"
#[gpui::test]
fn enter_picks_the_highlight(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "enter");
    let id = select_key(&shell, cx);
    show(&shell, cx, "Search");
    query(&shell, cx, "ctrl");
    let n = names(&shell, cx);
    assert!(n.len() >= 3, "{n:?}");
    let hl = |shell: &Entity<Shell>, cx: &mut VisualTestContext| {
        shell.read_with(cx, |s, cx| s.picker.read(cx).picker_state().highlight)
    };
    assert_eq!(hl(&shell, cx), 0);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(wire(&shell, cx, &id), n[0]);
    cx.simulate_keystrokes("down down up");
    cx.run_until_parked();
    assert_eq!(hl(&shell, cx), 1);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(wire(&shell, cx, &id), n[1]);
    // A new query starts again at the first result.
    query(&shell, cx, "ent");
    assert_eq!(hl(&shell, cx), 0);
}

/// vitest: components/Picker.test.ts "picker keyboard > opens the search popup on canvas-find-keycode and focuses its input"
#[gpui::test]
fn find_keycode_opens_the_search(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "find");
    assert!(!is_open(&shell, cx));
    dispatch(&shell, cx, Command::Run(CommandId::FindKeycode));
    assert!(is_open(&shell, cx));
    assert!(shell.read_with(cx, |s, cx| s.picker.read(cx).picker_state().searching));
    assert!(search_focused(&shell, cx));
    assert!(shell.read_with(cx, |s, cx| s.model(cx).sheets.keycode_picker_open));
}

/// vitest: components/Picker.test.ts "picker keyboard > returns focus to the element focused before canvas-find-keycode on Escape"
#[gpui::test]
fn escape_returns_focus(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "escape");
    let board = shell.read_with(cx, |s, _| s.board_focus.clone());
    cx.update(|window, cx| window.focus(&board, cx));
    dispatch(&shell, cx, Command::Run(CommandId::FindKeycode));
    assert!(search_focused(&shell, cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_open(&shell, cx));
    assert!(cx.update(|window, _| board.is_focused(window)));
    assert!(!shell.read_with(cx, |s, cx| s.model(cx).sheets.keycode_picker_open));
}

/// vitest: components/Picker.test.ts "picker keyboard > closes the search popup when canvas-find-keycode fires again"
#[gpui::test]
fn find_keycode_twice_closes(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "twice");
    dispatch(&shell, cx, Command::Run(CommandId::FindKeycode));
    assert!(is_open(&shell, cx));
    dispatch(&shell, cx, Command::Run(CommandId::FindKeycode));
    assert!(!is_open(&shell, cx));
}

/// vitest: components/Picker.test.ts "picker keyboard > walks a browsed category with arrows and picks the second tile in DOM order"
#[gpui::test]
fn arrows_walk_the_browsed_category(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "walk");
    let id = select_key(&shell, cx);
    show(&shell, cx, "Basic");
    let n = names(&shell, cx);
    let expected = shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        let hits = m.session().search_keycodes("", 4096);
        s.picker
            .read(cx)
            .picker_state()
            .ordered(&hits)
            .iter()
            .map(|h| h.name.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(n, expected);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(wire(&shell, cx, &id), n[1]);
}

// vitest-skip: components/Picker.test.ts "picker keyboard > gives the category bar exactly one tab stop" GPUI tab stops belong to vile-ui's Roving (tested in crates/vile-ui/tests/focus.rs); the bar is built on it

/// vitest: components/Picker.test.ts "picker keyboard > keeps the popup open on Escape inside the results grid and returns focus to the input"
#[gpui::test]
fn escape_in_results_returns_to_search(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "results");
    show(&shell, cx, "Basic");
    let at = cx.debug_bounds("picker-results").expect("results").center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    assert!(!search_focused(&shell, cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(is_open(&shell, cx));
    assert!(search_focused(&shell, cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_open(&shell, cx));
}

#[gpui::test]
fn compact_picker_scrolls_the_builder_and_results_together(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "shared-body");
    cx.simulate_resize(size(px(640.), px(540.)));
    cx.run_until_parked();
    show(&shell, cx, "Layers");

    let search = cx.debug_bounds("picker-search").unwrap();
    let selector = cx.debug_bounds("builder-kind").unwrap();
    let body = cx.debug_bounds("picker-results").unwrap();
    assert_eq!(selector.size.width, px(270.));
    assert!(body.contains(&selector.center()));

    // Scroll from a builder control. The body must continue into the result rows.
    cx.simulate_event(ScrollEvent {
        position: selector.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-650.))),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("picker-search"), Some(search));
    assert!(
        cx.debug_bounds("builder-kind")
            .is_none_or(|kind| kind.bottom() <= body.top()),
    );
    assert!(names(&shell, cx).iter().any(|name| {
        cx.debug_bounds(Box::leak(format!("tile-{name}").into_boxed_str()))
            .is_some_and(|tile| body.contains(&tile.center()))
    }));
}

#[gpui::test]
fn compact_builder_tab_reveals_its_preview(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "builder-tab-reveal");
    cx.simulate_resize(size(px(640.), px(540.)));
    cx.run_until_parked();
    show(&shell, cx, "Layers");
    shell.update_in(cx, |s, _, cx| {
        s.picker
            .update(cx, |p, cx| p.set_build_state(BuildKind::Lt, 2, 0, cx));
    });
    cx.run_until_parked();

    let body = cx.debug_bounds("picker-results").unwrap();
    let preview = cx.debug_bounds("builder-preview").unwrap();
    assert!(preview.bottom() > body.bottom());

    // From search, the tab stops are kind, layer, tap key, preview, and results.
    for _ in 0..4 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
    }
    let preview = cx.debug_bounds("builder-preview").unwrap();
    assert!(body.contains(&preview.center()), "{body:?}, {preview:?}");
    assert!(preview.bottom() <= body.bottom());
}

#[gpui::test]
fn wrapped_tile_copy_can_grow_past_the_minimum_height(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "wrapped-tile");
    show(&shell, cx, "Search");
    query(&shell, cx, "QK_CLEAR_EEPROM");
    let tile = cx.debug_bounds("tile-QK_CLEAR_EEPROM").unwrap();
    assert!(
        tile.size.height > px(vile_desktop::views::picker_tiles::TILE_H),
        "{tile:?}",
    );
}

#[gpui::test]
fn keyboard_reveals_unmeasured_rows_in_the_compact_picker(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "keyboard-reveal");
    cx.simulate_resize(size(px(640.), px(540.)));
    cx.run_until_parked();
    let target = select_key(&shell, cx);
    show(&shell, cx, "Search");
    let last = names(&shell, cx).pop().expect("browse results");
    let body = cx.debug_bounds("picker-results").unwrap();
    let selector: &'static str = Box::leak(format!("tile-{last}").into_boxed_str());
    assert!(cx.debug_bounds(selector).is_none());

    cx.simulate_click(body.center(), Modifiers::default());
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    let tile = cx
        .debug_bounds(selector)
        .expect("End reveals the last tile");
    assert!(body.contains(&tile.center()));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(wire(&shell, cx, &target), last);
}

/// Tile drag onto the inspector's tap button writes the base through `drop_patch`.
#[gpui::test]
fn tile_drop_on_the_tap_button_sets_the_base(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "tap");
    // A mod-tap key has a tap button.
    let id = select_key(&shell, cx);
    dispatch(&shell, cx, Command::SubmitKeycode("LSFT_T(KC_A)".into()));
    let _ = id;
    show(&shell, cx, "Basic");
    let name = names(&shell, cx)
        .into_iter()
        .find(|n| n == "KC_B")
        .expect("KC_B tile");
    let from = cx.debug_bounds("tile-KC_B").expect("tile").center();
    let to = cx
        .debug_bounds("tap-drop")
        .expect("tap drop target")
        .center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        gpui::point(from.x + gpui::px(10.), from.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    let w = shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        let v = m.view().unwrap();
        let sel = &m.ui.selection[0];
        v.layers[m.ui.layer]
            .iter()
            .find(|c| &c.id == sel)
            .unwrap()
            .wire
            .clone()
    });
    assert_eq!(w, "LSFT_T(KC_B)", "tile {name} dropped on the tap button");
}

/// Svelte `regions.ts`: the picker region is `.floating-picker-host`; entering it without a
/// remembered element focuses its first focusable element, the search button.
#[gpui::test]
fn region_cycle_enters_the_picker(cx: &mut TestAppContext) {
    use vile_app_core::focus::RegionId;
    let (shell, cx) = mount(cx, "region");
    let inspector = shell.read_with(cx, |s, _| s.inspector_focus.clone());
    cx.update(|window, cx| window.focus(&inspector, cx));
    // The shell does not report FocusIn to the model yet; do it by hand.
    dispatch(&shell, cx, Command::FocusIn(Some(RegionId::Inspector)));
    dispatch(&shell, cx, Command::Menu(CommandId::NextRegion));
    let (region, entry, focused) = shell.read_with(cx, |s, cx| {
        let p = s.picker.read(cx);
        (
            p.region_focus(),
            p.entry_focus(),
            s.regions.handle(RegionId::Picker),
        )
    });
    assert_eq!(focused, Some(region.clone()));
    let cur = shell.read_with(cx, |s, cx| s.model(cx).regions.current());
    assert_eq!(cur, Some(RegionId::Picker));
    assert!(cx.update(|window, _| entry.is_focused(window)));
    assert!(cx.update(|window, cx| region.contains_focused(window, cx)));
}

/// A closed picker does not capture the pointer: a click on the board through its area selects.
#[gpui::test]
fn closed_picker_passes_clicks_through(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "through");
    let id = shell.read_with(cx, |s, cx| {
        let v = s.model(cx).view().unwrap();
        v.layers[0]
            .iter()
            .find(|c| !c.label.is_empty())
            .unwrap()
            .id
            .clone()
    });
    let sel: &'static str = Box::leak(format!("key-{id}").into_boxed_str());
    let at = cx.debug_bounds(sel).expect("key").center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |s, cx| s.model(cx).ui.selection.clone()),
        vec![id]
    );
    assert!(!is_open(&shell, cx));
}

#[gpui::test]
fn kind_menu_closes_on_escape_and_category_switch_and_builder_roves(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "builder-ux");
    show(&shell, cx, "Layers");
    let kind_btn = cx.debug_bounds("builder-kind").expect("builder-kind");
    cx.simulate_click(kind_btn.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("builder-kind-menu").is_some());

    // Escape closes kind_menu without closing the picker popup.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("builder-kind-menu").is_none());
    assert!(is_open(&shell, cx));

    // Reopen kind_menu, then switch to Modifiers: kind_menu closes.
    let kind_btn = cx.debug_bounds("builder-kind").expect("builder-kind");
    cx.simulate_click(kind_btn.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("builder-kind-menu").is_some());
    show(&shell, cx, "Modifiers");
    assert!(cx.debug_bounds("builder-kind-menu").is_none());

    // Roving arrows on mod toggles move focus between Ctrl and Shift.
    let ctrl_f = shell.read_with(cx, |s, cx| s.picker.read(cx).builder_mod_focus(0).unwrap());
    shell.update_in(cx, |_, window, cx| window.focus(&ctrl_f, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    let shift_f = shell.read_with(cx, |s, cx| s.picker.read(cx).builder_mod_focus(1).unwrap());
    assert!(cx.update(|w, _| shift_f.is_focused(w)));
}
