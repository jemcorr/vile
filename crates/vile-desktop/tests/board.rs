//! The board canvas: every key laid out on every simulator profile, pointer selection through the
//! shell, and the pointer controller ported from `app/src/components/interactions.test.ts`.

use std::path::PathBuf;

use gpui::{
    Bounds, Entity, Modifiers, MouseButton, MouseUpEvent, PinchEvent, Pixels, ScrollDelta,
    ScrollEvent, TestAppContext, VisualTestContext, point, px, size,
};
use vile_app_core::app::{AppModel, Command, Effect};
use vile_app_core::geometry::{Point, marquee_keys};
use vile_app_core::modes::Mode;
use vile_app_core::registry::CommandId;
use vile_app_core::settings::{BoardZoom, Settings};
use vile_core::board::KeyRect;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_desktop::views::board::hit::{Gesture, U};
use vile_desktop::views::board::paint;
use vile_device::ReadLimits;
use vile_device::worker::read_selected;
use vile_session::Session;
use vile_session::dto::{BoardKeyDto, ComboDto, MacroActionDto, MacroDto, TapDanceDto, ViewModel};

// The bundled simulator profiles, as in `crates/vile-session/tests/profiles.rs`.
const PROFILES: [&str; 8] = [
    "corne-owner",
    "crkbd-vial",
    "crkbd-vial-reduced",
    "bdn9-rev2",
    "southpaw-fullsize",
    "elora",
    "bigbae",
    "winry315",
];

/// corne.vil copied into a fresh temp dir (tests/fixtures is never written).
fn corne_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("board-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

/// A model over a device read of the simulated `spec` (`profile` or `profile=file.vil`).
fn device_model(spec: &str) -> AppModel {
    let mut backend = vile_apply::backend::sim(spec).unwrap();
    let path = backend.list().unwrap()[0].path.clone();
    let read = read_selected(backend.as_mut(), &path, ReadLimits::default()).unwrap();
    let mut session = Session::new();
    session.open_device_read(read).unwrap();
    AppModel::with_session(session, PLATFORM, Settings::default())
}

fn corne_model(tag: &str) -> AppModel {
    device_model(&format!("corne-owner={}", corne_copy(tag).display()))
}

fn mount(cx: &mut TestAppContext, model: AppModel) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
    });
    let (shell, vcx) = cx.add_window_view(move |window, cx| Shell::new(model, window, cx));
    vcx.run_until_parked();
    vcx.update(|window, _| window.refresh());
    vcx.run_until_parked();
    (shell, vcx)
}

fn keys(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<BoardKeyDto> {
    shell.read_with(cx, |s, cx| paint::board_keys(s.model(cx)))
}

fn bounds(cx: &mut VisualTestContext, id: &str) -> Option<Bounds<Pixels>> {
    let sel: &'static str = Box::leak(format!("key-{id}").into_boxed_str());
    cx.debug_bounds(sel)
}

fn centre(cx: &mut VisualTestContext, id: &str) -> gpui::Point<Pixels> {
    bounds(cx, id)
        .unwrap_or_else(|| panic!("{id} has no bounds"))
        .center()
}

fn selection(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<String> {
    shell.read_with(cx, |s, cx| s.model(cx).ui.selection.clone())
}

fn cmd() -> Modifiers {
    Modifiers {
        platform: cfg!(target_os = "macos"),
        control: !cfg!(target_os = "macos"),
        ..Default::default()
    }
}

fn click(cx: &mut VisualTestContext, at: gpui::Point<Pixels>, m: Modifiers) {
    cx.simulate_click(at, m);
    cx.run_until_parked();
}

fn click_key(cx: &mut VisualTestContext, id: &str, m: Modifiers) {
    let at = centre(cx, id);
    click(cx, at, m);
}

fn drag(cx: &mut VisualTestContext, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn every_profile_lays_out_and_selects_by_pointer(cx: &mut TestAppContext) {
    let mut most: Option<(f64, &str, String)> = None;
    for name in PROFILES {
        let (shell, vcx) = mount(cx, device_model(name));
        let ks = keys(&shell, vcx);
        assert!(!ks.is_empty(), "{name}");
        for k in &ks {
            let b = bounds(vcx, &k.id).unwrap_or_else(|| panic!("{name}: {} has no bounds", k.id));
            assert!(
                b.size.width > px(0.) && b.size.height > px(0.),
                "{name}: {}",
                k.id
            );
            if most.as_ref().is_none_or(|(r, _, _)| k.r.abs() > *r) {
                most = Some((k.r.abs(), name, k.id.clone()));
            }
        }
        let (a, b) = (ks[0].id.clone(), ks[ks.len() - 1].id.clone());
        click_key(vcx, &a, Modifiers::default());
        assert_eq!(selection(&shell, vcx), vec![a.clone()], "{name}");
        click_key(vcx, &b, cmd());
        assert_eq!(selection(&shell, vcx), vec![a.clone(), b.clone()], "{name}");
        click_key(vcx, &b, cmd());
        assert_eq!(
            selection(&shell, vcx),
            vec![a.clone()],
            "{name}: ⌘-click toggles"
        );
        click_key(vcx, &b, Modifiers::shift());
        assert_eq!(
            selection(&shell, vcx),
            vec![a.clone(), b],
            "{name}: ⇧-click toggles"
        );
    }
    // A rotated key on the most rotated profile.
    let (r, name, id) = most.unwrap();
    assert!(r > 0.0, "some profile has rotated keys");
    let (shell, vcx) = mount(cx, device_model(name));
    click_key(vcx, &id, Modifiers::default());
    assert_eq!(
        selection(&shell, vcx),
        vec![id],
        "{name}: rotated key ({r}°)"
    );
}

#[gpui::test]
fn marquee_selects_and_blank_click_clears_on_corne(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("marquee"));
    let ks = keys(&shell, vcx);
    let canvas = vcx.debug_bounds("board-canvas").expect("board canvas");
    let start = canvas.origin + point(px(1.), px(1.));
    let target = ks[ks.len() / 3].id.clone();
    let end = centre(vcx, &target);
    drag(vcx, start, end);
    let to_units = |p: gpui::Point<Pixels>, vcx: &mut VisualTestContext| {
        shell.read_with(vcx, |s, cx| {
            let t = s.board.read(cx).view_transform(cx);
            t.to_units(Point {
                x: f64::from(f32::from(p.x - canvas.origin.x)),
                y: f64::from(f32::from(p.y - canvas.origin.y)),
            })
        })
    };
    let (a, b) = (to_units(start, vcx), to_units(end, vcx));
    let expected = marquee_keys(&ks, a, b);
    assert!(expected.len() > 1 && expected.contains(&target));
    let mut got = selection(&shell, vcx);
    got.sort();
    let mut want = expected.clone();
    want.sort();
    assert_eq!(got, want);
    // Blank space clears.
    click(vcx, start, Modifiers::default());
    assert!(selection(&shell, vcx).is_empty());
}

/// vitest: components/interactions.test.ts "board pointer controller > cancels a drag on Escape without an edit"
#[gpui::test]
fn escape_cancels_a_drag(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("escape"));
    let ks = keys(&shell, vcx);
    let doc = shell.read_with(vcx, |s, cx| s.model(cx).view().unwrap().layers.clone());
    let (a, b) = (centre(vcx, &ks[0].id), centre(vcx, &ks[1].id));
    vcx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(b, MouseButton::Left, Modifiers::default());
    vcx.simulate_keystrokes("escape");
    vcx.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    let after = shell.read_with(vcx, |s, cx| s.model(cx).view().unwrap().layers.clone());
    assert_eq!(doc, after);
    assert!(selection(&shell, vcx).is_empty());
}

/// vitest: components/interactions.test.ts "board pointer controller > opens inline editing when a captured double-click targets the SVG"
#[gpui::test]
fn double_click_edits(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("dblclick"));
    let id = keys(&shell, vcx)[0].id.clone();
    let at = centre(vcx, &id);
    vcx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    vcx.simulate_event(MouseUpEvent {
        position: at,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 2,
    });
    vcx.run_until_parked();
    shell.read_with(vcx, |s, cx| {
        assert_eq!(s.model(cx).ui.mode, Mode::Insert);
        assert_eq!(s.model(cx).ui.selection, vec![id.clone()]);
    });
}

/// vitest: components/interactions.test.ts "board pointer controller > moves focus off a toolbar button when the board is pressed"
#[gpui::test]
fn pressing_the_board_focuses_it(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("focus"));
    let other = vcx.update(|window, cx| {
        let f = cx.focus_handle();
        window.focus(&f, cx);
        f
    });
    let id = keys(&shell, vcx)[0].id.clone();
    click_key(vcx, &id, Modifiers::default());
    let focused = vcx.update(|window, cx| {
        let board = shell.read(cx).board_focus.clone();
        (board.is_focused(window), other.is_focused(window))
    });
    assert_eq!(focused, (true, false));
}

/// Arrow keys still move the cursor through the model after a click.
#[gpui::test]
fn arrows_navigate_after_a_click(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("arrows"));
    let id = keys(&shell, vcx)[0].id.clone();
    click_key(vcx, &id, Modifiers::default());
    vcx.simulate_keystrokes("right");
    let cursor = shell.read_with(vcx, |s, cx| s.model(cx).ui.cursor.clone());
    assert_ne!(cursor, id);
    assert!(!cursor.is_empty());
}

// The pointer controller, on the two-key board of interactions.test.ts. Its pointer positions are
// client px with an identity screen matrix, so key units are px / U.

fn two_keys() -> Vec<BoardKeyDto> {
    let key = |id: &str, col: usize, x: f64| BoardKeyDto {
        id: id.into(),
        row: 0,
        col,
        x,
        y: 0.0,
        w: 1.0,
        h: 1.0,
        r: 0.0,
        rx: 0.0,
        ry: 0.0,
        secondary: None,
        name: None,
    };
    vec![key("a", 0, 0.0), key("b", 1, 2.0)]
}

fn at(x: f64, y: f64) -> Point {
    Point { x: x / U, y: y / U }
}

/// A press at `from`, optional moves, release at `to`.
fn gesture(
    keys: &[BoardKeyDto],
    from: (f64, f64),
    moves: &[(f64, f64)],
    to: (f64, f64),
    additive: bool,
    alt: bool,
) -> Option<Command> {
    let mut g = Gesture::press(keys, at(from.0, from.1), additive);
    for m in moves {
        g.move_to(keys, at(m.0, m.1));
    }
    g.release(keys, at(to.0, to.1), alt)
}

fn click_cmd(id: &str, toggle: bool) -> Option<Command> {
    Some(Command::ClickKey {
        id: id.into(),
        toggle,
    })
}

fn marquee_b() -> Option<Command> {
    Some(Command::Marquee {
        ids: vec!["b".into()],
        additive: false,
        end: Some("b".into()),
    })
}

/// vitest: components/interactions.test.ts "board pointer controller > selects a captured pointer click once even when the browser retargets click to the SVG"
#[test]
fn click_selects_once() {
    assert_eq!(
        gesture(&two_keys(), (30., 30.), &[], (30., 30.), false, false),
        click_cmd("a", false)
    );
}

/// vitest: components/interactions.test.ts "board pointer controller > passes Shift as the toggle modifier on key clicks"
#[test]
fn shift_toggles() {
    let k = two_keys();
    assert_eq!(
        gesture(&k, (30., 30.), &[], (30., 30.), false, false),
        click_cmd("a", false)
    );
    assert_eq!(
        gesture(&k, (30., 30.), &[], (30., 30.), true, false),
        click_cmd("a", true)
    );
}

/// vitest: components/interactions.test.ts "board pointer controller > reports a completed empty click once but ignores marquee and canceled gestures"
#[test]
fn blank_click_and_marquee() {
    let k = two_keys();
    assert_eq!(
        gesture(&k, (70., -10.), &[], (70., -10.), false, false),
        Some(Command::BlankClick)
    );
    assert_eq!(
        gesture(&k, (70., -10.), &[(190., 70.)], (190., 70.), false, false),
        marquee_b()
    );
    // A canceled gesture is dropped without a release (`BoardView::cancel`).
}

/// vitest: components/interactions.test.ts "board pointer controller > starts a marquee from a gap between keys"
#[test]
fn marquee_from_a_gap() {
    assert_eq!(
        gesture(
            &two_keys(),
            (92., 20.),
            &[(160., 70.)],
            (160., 70.),
            false,
            false
        ),
        marquee_b()
    );
}

/// vitest: components/interactions.test.ts "board pointer controller > treats the curve of a keycap corner as blank and the body as the key"
#[test]
fn corner_curve_is_blank() {
    let k = two_keys();
    assert_eq!(
        gesture(&k, (59., 59.), &[], (59., 59.), false, false),
        Some(Command::BlankClick)
    );
    assert_eq!(
        gesture(&k, (50., 50.), &[], (50., 50.), false, false),
        click_cmd("a", false)
    );
}

/// vitest: components/interactions.test.ts "board pointer controller > treats an unpainted key gutter as blank, including rotated secondary keys"
#[test]
fn gutter_is_blank_on_rotated_secondary() {
    let mut k = two_keys();
    k.truncate(1);
    k[0].r = 90.0;
    k[0].secondary = Some(KeyRect {
        x: 1.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
    });
    assert_eq!(
        gesture(&k, (-30., 61.), &[], (-30., 61.), false, false),
        Some(Command::BlankClick)
    );
    assert_eq!(
        gesture(&k, (-30., 90.), &[], (-30., 90.), false, false),
        click_cmd("a", false)
    );
}

/// vitest: components/interactions.test.ts "board pointer controller > ignores other pointers and checks the release position even without a move event"
/// GPUI has one mouse pointer, so only the release-position half applies.
#[test]
fn release_position_counts_without_moves() {
    let k = two_keys();
    assert_eq!(
        gesture(&k, (70., -10.), &[], (190., 70.), false, false),
        marquee_b()
    );
    assert_eq!(
        gesture(&k, (30., 30.), &[], (150., 30.), false, false),
        Some(Command::DragKey {
            from: "a".into(),
            to: "b".into(),
            copy: false
        })
    );
}

/// vitest: components/interactions.test.ts "board pointer controller > swaps a dragged key and suppresses its trailing click"
#[test]
fn drag_swaps() {
    assert_eq!(
        gesture(
            &two_keys(),
            (30., 30.),
            &[(150., 30.)],
            (150., 30.),
            false,
            false
        ),
        Some(Command::DragKey {
            from: "a".into(),
            to: "b".into(),
            copy: false
        })
    );
}

/// vitest: components/interactions.test.ts "board pointer controller > uses Alt at drop for copy"
#[test]
fn alt_copies() {
    assert_eq!(
        gesture(
            &two_keys(),
            (30., 30.),
            &[(150., 30.)],
            (150., 30.),
            false,
            true
        ),
        Some(Command::DragKey {
            from: "a".into(),
            to: "b".into(),
            copy: true
        })
    );
}

/// vitest: components/interactions.test.ts "board pointer controller > starts marquee selection only in empty board space"
#[test]
fn marquee_only_from_blank() {
    let k = two_keys();
    assert_eq!(
        gesture(&k, (70., -10.), &[(190., 70.)], (190., 70.), false, false),
        marquee_b()
    );
    let mut g = Gesture::press(&k, at(30., 30.), false);
    g.move_to(&k, at(190., 70.));
    assert_eq!(g.marquee(), None);
}

/// vitest: components/interactions.test.ts "board pointer controller > marks only selected keys, and keeps the cursor class without a selection"
#[gpui::test]
fn marks_selected_and_cursor(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("marks"));
    let id = keys(&shell, vcx)[0].id.clone();
    let painted = |shell: &Entity<Shell>, vcx: &mut VisualTestContext| {
        shell.read_with(vcx, |s, cx| {
            let m = s.model(cx);
            let k = paint::keys(m, &paint::board_keys(m));
            (k[0].selected, k[0].cursor)
        })
    };
    click_key(vcx, &id, Modifiers::default());
    assert_eq!(painted(&shell, vcx), (true, true));
    click_key(vcx, &id, cmd());
    assert_eq!(painted(&shell, vcx), (false, true));
}

/// The wire of key `id` on the shown layer.
fn wire_of(shell: &Entity<Shell>, cx: &mut VisualTestContext, id: &str) -> String {
    shell.read_with(cx, |s, cx| {
        let m = s.model(cx);
        m.view().unwrap().layers[m.ui.layer]
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.wire.clone())
            .unwrap()
    })
}

/// Opens the picker on Basic and presses the KC_B tile; returns a target key and its old wire.
fn press_tile(
    shell: &Entity<Shell>,
    cx: &mut VisualTestContext,
) -> (String, String, gpui::Point<Pixels>) {
    shell.update_in(cx, |s, window, cx| {
        s.picker.update(cx, |p, cx| p.show("Basic", window, cx))
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let id = keys(shell, cx)[5].id.clone();
    let before = wire_of(shell, cx, &id);
    assert_ne!(before, "KC_B");
    let from = cx.debug_bounds("tile-KC_B").expect("KC_B tile").center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(from.x + px(8.), from.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    (id, before, from)
}

/// vitest: components/interactions.test.ts "picker pointer dragging > assigns only the key under the drop and suppresses the source click"
#[gpui::test]
fn picker_tile_drop_assigns_only_the_key_under_it(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("tiledrop"));
    let (id, _, _) = press_tile(&shell, vcx);
    let other = keys(&shell, vcx)[6].id.clone();
    let other_before = wire_of(&shell, vcx, &other);
    let to = centre(vcx, &id);
    vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(wire_of(&shell, vcx, &id), "KC_B");
    assert_eq!(wire_of(&shell, vcx, &other), other_before);
    // The source click is suppressed: dropping did not also assign to a selection.
    assert!(selection(&shell, vcx).is_empty());
}

/// vitest: components/interactions.test.ts "picker pointer dragging > cancels picker dragging on Escape without assignment"
#[gpui::test]
fn picker_tile_drag_cancels_on_escape(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("tileesc"));
    let (id, before, _) = press_tile(&shell, vcx);
    let to = centre(vcx, &id);
    vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    vcx.simulate_keystrokes("escape");
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(wire_of(&shell, vcx, &id), before);
}

// vitest-skip: components/interactions.test.ts "macro and tap dance keys on the board > captions a key with the macro name or a cut summary, under the unchanged label" covered by AppModel::key_caption tests in vile-app-core; painted here
// vitest-skip: components/interactions.test.ts "macro and tap dance keys on the board > draws no caption without slot details" mini boards are P5

// ===== WP3.2c: key labels, hover tooltips and accessibility =====

/// Replaces the model's view through a definition refresh, as the core tests do.
fn inject(m: &mut AppModel, edit: impl FnOnce(&mut ViewModel)) {
    let request = m
        .start()
        .into_iter()
        .find_map(|e| match e {
            Effect::RefreshDefinition { request } => Some(request),
            _ => None,
        })
        .expect("a definition refresh");
    m.on_definition_refreshed(request, |s| {
        let mut v = s.view().ok_or("no document")?;
        edit(&mut v);
        Ok(v)
    });
}

/// The accessibility tree of the last frame, as GPUI's debug JSON.
fn ax_tree(cx: &mut VisualTestContext) -> serde_json::Value {
    cx.simulate_accessibility_activation();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let json = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("an accessibility tree");
    serde_json::from_str(&json).unwrap()
}

/// The `aria` objects of the tree's `Button` nodes.
fn ax_buttons(tree: &serde_json::Value) -> Vec<serde_json::Value> {
    tree["nodes"]
        .as_object()
        .unwrap()
        .values()
        .map(|n| n["aria"].clone())
        .filter(|a| a["role"] == "Button")
        .collect()
}

fn ax_key(tree: &serde_json::Value, label: &str) -> serde_json::Value {
    ax_buttons(tree)
        .into_iter()
        .find(|a| a["label"] == label)
        .unwrap_or_else(|| panic!("no key button labelled {label:?}"))
}

/// Hovers a key long enough for its tooltip; true when the tooltip shows exactly `text`.
fn hover_shows(cx: &mut VisualTestContext, id: &str, text: &str) -> bool {
    let at = centre(cx, id);
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let sel: &'static str = Box::leak(format!("key-tooltip:{text}").into_boxed_str());
    cx.debug_bounds(sel).is_some()
}

fn key_name(k: &BoardKeyDto) -> String {
    k.name.clone().unwrap_or_else(|| k.id.clone())
}

#[gpui::test]
fn every_key_is_a_labelled_button_and_no_tab_stop(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("ax-all"));
    let ks = keys(&shell, vcx);
    let tree = ax_tree(vcx);
    for k in &ks {
        let label = shell.read_with(vcx, |s, cx| paint::key_aria_label(s.model(cx), k));
        assert!(label.starts_with(&format!("{}: ", key_name(k))), "{label}");
        assert!(
            label.len() > key_name(k).len() + 2,
            "{label} names no keycode"
        );
        let node = ax_key(&tree, &label);
        assert_eq!(node["selected"], false, "{label}");
    }
    // The board is one Tab stop: the keys add none.
    assert!(tree["frame"]["tab_stop_count"].as_u64().unwrap() < ks.len() as u64);
    // Selecting a key shows in its node.
    click_key(vcx, &ks[0].id, Modifiers::default());
    let label = shell.read_with(vcx, |s, cx| paint::key_aria_label(s.model(cx), &ks[0]));
    assert_eq!(ax_key(&ax_tree(vcx), &label)["selected"], true);
}

/// vitest: components/interactions.test.ts "board pointer controller > marks a changed key and shows its value at the comparison point on hover"
#[gpui::test]
fn changed_key_label_and_hover(cx: &mut TestAppContext) {
    let mut m = corne_model("ax-changed");
    let first = paint::board_keys(&m)[0].clone();
    inject(&mut m, |v| {
        let i = v.layers[0].iter().position(|c| c.id == first.id).unwrap();
        let path = v.layers[0][i].path.clone();
        let mut before = v.keycodes[&path].clone();
        before.code = 4;
        before.wire = "KC_A".into();
        before.label = "A".into();
        before.description = "A".into();
        v.baseline.keycodes.insert(path, before);
        let cell = &mut v.layers[0][i];
        cell.changed = true;
        cell.code = 5;
        cell.wire = "KC_B".into();
        cell.label = "B".into();
        cell.description = "B".into();
        cell.previous = "KC_A".into();
    });
    let (shell, vcx) = mount(cx, m);
    let hover = shell.read_with(vcx, |s, cx| s.model(cx).key_hover(&first.id));
    assert!(hover.contains("\nWas A"), "{hover}");
    let label = format!("{}: B, changed", key_name(&first));
    ax_key(&ax_tree(vcx), &label);
    let painted = shell.read_with(vcx, |s, cx| {
        let m = s.model(cx);
        paint::keys(m, &paint::board_keys(m))[0].changed
    });
    assert!(painted);
    assert!(hover_shows(vcx, &first.id, &hover));
}

/// vitest: components/interactions.test.ts "board pointer controller > uses detailed behavior in the board hover while keeping the drawn label compact"
#[gpui::test]
fn hover_has_the_detail_and_the_label_stays_compact(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("ax-detail"));
    let first = keys(&shell, vcx)[0].clone();
    let (cell, hover, lines) = shell.read_with(vcx, |s, cx| {
        let m = s.model(cx);
        let cell = m.view().unwrap().layers[m.ui.layer]
            .iter()
            .find(|c| c.id == first.id)
            .unwrap()
            .clone();
        let lines = paint::keys(m, &paint::board_keys(m))[0].lines.clone();
        (cell, m.key_hover(&first.id), lines)
    });
    assert!(!cell.tooltip.is_empty());
    assert_eq!(hover, format!("{} · {}", cell.tooltip, cell.wire));
    assert_eq!(lines.join("\n"), cell.label);
    assert!(lines.iter().all(|l| !l.contains(&cell.tooltip)));
    assert!(!hover_shows(vcx, &first.id, "not the hover"));
    assert!(hover_shows(vcx, &first.id, &hover));
}

/// The four keys of the TS `slotBoard`: macros 0 and 2, macro 1 (empty) and tap dance 1.
fn slot_model(tag: &str, with_details: bool) -> (AppModel, Vec<String>) {
    let mut m = corne_model(tag);
    let ids: Vec<String> = paint::board_keys(&m)[..4]
        .iter()
        .map(|k| k.id.clone())
        .collect();
    let codes = [0x7700_u16, 0x7702, 0x7701, 0x5701];
    let cell_ids = ids.clone();
    inject(&mut m, move |v| {
        for (id, code) in cell_ids.iter().zip(codes) {
            let cell = v.layers[0].iter_mut().find(|c| &c.id == id).unwrap();
            let macro_ = code >= 0x7700;
            let wire = if macro_ {
                format!("M{}", code - 0x7700)
            } else {
                format!("TD({})", code - 0x5700)
            };
            cell.code = code;
            cell.label = if macro_ {
                wire.clone()
            } else {
                format!("TD{}", code - 0x5700)
            };
            cell.kind = if macro_ { "macro" } else { "tapDance" }.into();
            cell.changed = false;
            cell.description = wire.clone();
            cell.tooltip = "Plays a slot.".into();
            cell.previous = wire.clone();
            cell.wire = wire;
        }
        if !with_details {
            v.macros.clear();
            v.tap_dances.clear();
            return;
        }
        let act = |kind: &str, keys: &[&str], text: &str, delay| MacroActionDto {
            kind: kind.into(),
            keys: keys.iter().map(|k| k.to_string()).collect(),
            text: text.into(),
            delay,
        };
        v.macros = vec![
            MacroDto {
                index: 0,
                actions: vec![
                    act("down", &["KC_LSFT"], "", 0),
                    act("tap", &["KC_A"], "", 0),
                    act("text", &[], "hello", 0),
                    act("delay", &[], "", 50),
                    act("up", &["KC_LSFT"], "", 0),
                ],
            },
            MacroDto {
                index: 1,
                actions: vec![],
            },
            MacroDto {
                index: 2,
                actions: vec![act("tap", &["KC_A"], "", 0)],
            },
        ];
        v.tap_dances = vec![TapDanceDto {
            index: 1,
            on_tap: "KC_A".into(),
            on_hold: "KC_LCTL".into(),
            on_double_tap: "KC_NO".into(),
            on_tap_hold: "KC_NO".into(),
            tapping_term: 200,
        }];
        v.names.macros = [(2, "Wake".to_string())].into();
        let template = v.keycodes.values().next().unwrap().clone();
        for (path, label) in [
            ("macro[0][0][1]", "Shift"),
            ("macro[0][1][1]", "A"),
            ("macro[0][4][1]", "Shift"),
            ("macro[2][0][1]", "A"),
            ("tap_dance[1][0]", "A"),
            ("tap_dance[1][1]", "Ctrl"),
        ] {
            let mut k = template.clone();
            k.label = label.into();
            v.keycodes.insert(path.into(), k);
        }
    });
    (m, ids)
}

/// vitest: components/interactions.test.ts "macro and tap dance keys on the board > adds every action to the hover of a macro or tap dance key"
#[gpui::test]
fn slot_hover_lists_every_action(cx: &mut TestAppContext) {
    let (m, ids) = slot_model("ax-slots", true);
    let (shell, vcx) = mount(cx, m);
    let title = |vcx: &mut VisualTestContext, id: &str| {
        shell.read_with(vcx, |s, cx| s.model(cx).key_hover(id))
    };
    let expected = [
        "Plays a slot. · M0\n↓Shift A \"hello\" 50 ms ↑Shift",
        "Plays a slot. · M2\nWake: A",
        "Plays a slot. · M1",
        "Plays a slot. · TD(1)\nTap A · Hold Ctrl",
    ];
    for (id, want) in ids.iter().zip(expected) {
        assert_eq!(title(vcx, id), want);
    }
    assert!(hover_shows(vcx, &ids[0], expected[0]));
}

/// vitest: components/interactions.test.ts "macro and tap dance keys on the board > adds nothing to the hover without slot details, as on mini boards"
#[gpui::test]
fn slot_hover_without_details(cx: &mut TestAppContext) {
    let (m, ids) = slot_model("ax-noslots", false);
    let (shell, vcx) = mount(cx, m);
    let hover = shell.read_with(vcx, |s, cx| s.model(cx).key_hover(&ids[0]));
    assert_eq!(hover, "Plays a slot. · M0");
    assert!(hover_shows(vcx, &ids[0], &hover));
}

// Zoom, pan, pinch and reveal (`Keyboard.svelte`'s wheel, gesture and `revealCursor`). The
// Svelte suite has no board zoom cases; `zoom.test.ts`, `reveal.test.ts` and the App zoom case
// are ported in vile-app-core.

fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn run(shell: &Entity<Shell>, cx: &mut VisualTestContext, cmd: Command) {
    shell.update_in(cx, |s, window, cx| s.dispatch(cmd, window, cx));
    settle(cx);
}

fn zoom(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> BoardZoom {
    shell.read_with(cx, |s, cx| s.model(cx).settings.board_zoom)
}

fn scroll(cx: &mut VisualTestContext, at: gpui::Point<Pixels>, dy: f32, modifiers: Modifiers) {
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        modifiers,
        ..Default::default()
    });
    settle(cx);
}

fn canvas(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds("board-canvas").expect("board canvas")
}

fn inside(outer: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    b.origin.x >= outer.origin.x
        && b.origin.y >= outer.origin.y
        && b.bottom_right().x <= outer.bottom_right().x
        && b.bottom_right().y <= outer.bottom_right().y
}

/// The key whose centre is nearest the canvas centre, at a zoom that overflows the test window.
fn middle_key(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    run(shell, cx, Command::SetBoardZoom(BoardZoom::Scale(3.0)));
    let mid = canvas(cx).center();
    let ks = keys(shell, cx);
    let dist = |p: gpui::Point<Pixels>| f32::from(p.x - mid.x).hypot(f32::from(p.y - mid.y));
    ks.iter()
        .min_by(|a, b| dist(centre(cx, &a.id)).total_cmp(&dist(centre(cx, &b.id))))
        .unwrap()
        .id
        .clone()
}

fn near(a: gpui::Point<Pixels>, b: gpui::Point<Pixels>) -> bool {
    (f32::from(a.x - b.x)).abs() < 1.0 && (f32::from(a.y - b.y)).abs() < 1.0
}

#[gpui::test]
fn board_fit_cap_and_caption_follow_window_breakpoints(cx: &mut TestAppContext) {
    let mut model = corne_model("tall-fit");
    inject(&mut model, |v| {
        for (i, key) in v.board.as_mut().unwrap().keys.iter_mut().enumerate() {
            key.y += (i % 2) as f64 * 18.;
        }
    });
    let (shell, cx) = mount(cx, model);
    for (width, inset, cap) in [(899., 24., 360.), (900., 16., 455.), (1792., 45., 455.)] {
        cx.simulate_resize(size(px(width), px(1084.)));
        settle(cx);
        let area = canvas(cx);
        assert_eq!(area.left(), px(inset));
        assert_eq!(area.right(), px(width - inset));
        let fitted = shell.read_with(cx, |s, cx| {
            let content = paint::content(&paint::board_keys(s.model(cx)));
            s.board.read(cx).view_transform(cx).scale * content.h
        });
        assert!((fitted - cap).abs() < 0.01, "{width}px: {fitted}");
        let zoom = cx.debug_bounds("zoom-controls").unwrap();
        assert_eq!(zoom.size, size(px(112.), px(24.)));
        assert_eq!(zoom.right(), px(width - 28.));
        assert_eq!(zoom.bottom(), px(1074.));
    }
}

#[gpui::test]
fn long_combo_badge_scales_around_the_rotated_input_center(cx: &mut TestAppContext) {
    let mut model = corne_model("combo-badge");
    inject(&mut model, |v| {
        let key = &mut v.board.as_mut().unwrap().keys[0];
        key.r = 37.;
        key.rx = key.x;
        key.ry = key.y;
        v.layers[0][0].wire = "Combo-input-A".into();
        v.layers[0][1].wire = "Combo-input-B".into();
        v.combos[0] = ComboDto {
            index: 0,
            keys: vec!["Combo-input-A".into(), "Combo-input-B".into()],
            output: "KC_A".into(),
            output_label: "Long combo output label".into(),
        };
    });
    let (shell, cx) = mount(cx, model);
    run(&shell, cx, Command::Run(CommandId::ToggleComboOverlay));
    let mut widths = Vec::new();
    for scale in [0.5, 1., 2.] {
        run(&shell, cx, Command::SetBoardZoom(BoardZoom::Scale(scale)));
        let area = canvas(cx);
        let badge = cx.debug_bounds("combo-overlay-0").unwrap();
        let expected = shell.read_with(cx, |s, cx| {
            let model = s.model(cx);
            let v = model.view().unwrap();
            let keys = paint::board_keys(model);
            let overlays = vile_app_core::slots::combo_overlays(&v.combos, &v.layers[0], &keys);
            let overlay = &overlays[0];
            s.board.read(cx).view_transform(cx).to_px(Point {
                x: overlay.cx,
                y: overlay.cy,
            })
        });
        assert!(near(
            badge.center(),
            area.origin + point(px(expected.x as f32), px(expected.y as f32))
        ));
        assert_eq!(badge.size.height, px(22. * scale as f32));
        let width = f32::from(badge.size.width) / scale as f32;
        assert!(width > 44., "{badge:?}");
        widths.push(width);
    }
    assert!(
        widths.iter().all(|w| (w - widths[1]).abs() < 2.),
        "{widths:?}"
    );
}

#[gpui::test]
fn zoom_in_then_click_selects_the_key_under_the_pointer(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("zoom-click"));
    for _ in 0..8 {
        run(&shell, vcx, Command::Run(CommandId::ZoomIn));
    }
    assert!(matches!(zoom(&shell, vcx), BoardZoom::Scale(s) if s > 1.0));
    let area = canvas(vcx);
    let ks = keys(&shell, vcx);
    let mut clicked = 0;
    for k in &ks {
        let b = bounds(vcx, &k.id).unwrap();
        // The floating inspector card covers part of the board.
        let card = vcx.debug_bounds("inspector-card");
        if !area.contains(&b.center()) || card.is_some_and(|c| c.contains(&b.center())) {
            continue;
        }
        click(vcx, b.center(), Modifiers::default());
        assert_eq!(selection(&shell, vcx), vec![k.id.clone()]);
        clicked += 1;
    }
    assert!(clicked > 0 && clicked < ks.len(), "zoomed past the area");
}

#[gpui::test]
fn wheel_pans_a_zoomed_board(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("wheel-pan"));
    let id = keys(&shell, vcx)[0].id.clone();
    let fit = bounds(vcx, &id).unwrap();
    let mid = canvas(vcx).center();
    // At fit a plain wheel does nothing.
    scroll(vcx, mid, -40., Modifiers::default());
    assert_eq!(bounds(vcx, &id).unwrap(), fit);
    run(&shell, vcx, Command::SetBoardZoom(BoardZoom::Scale(4.0)));
    let before = bounds(vcx, &id).unwrap();
    // GPUI's negative y is the DOM's positive deltaY: scroll down, the board moves up.
    scroll(vcx, mid, -40., Modifiers::default());
    let after = bounds(vcx, &id).unwrap();
    assert!((f32::from(before.origin.y - after.origin.y) - 40.).abs() < 1.0);
    assert_eq!(before.origin.x, after.origin.x);
}

#[gpui::test]
fn command_wheel_zooms_around_the_pointer(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("wheel-zoom"));
    let id = middle_key(&shell, vcx);
    let at = centre(vcx, &id);
    let size = bounds(vcx, &id).unwrap().size;
    scroll(vcx, at, 10., cmd());
    assert!(matches!(zoom(&shell, vcx), BoardZoom::Scale(s) if s > 3.0));
    assert!(bounds(vcx, &id).unwrap().size.width > size.width);
    assert!(
        near(centre(vcx, &id), at),
        "the key stays under the pointer"
    );
    // ctrl-wheel too, and zooming out again.
    let ctrl = Modifiers {
        control: true,
        ..Default::default()
    };
    scroll(vcx, at, -10., ctrl);
    assert!(near(centre(vcx, &id), at));
    click(vcx, at, Modifiers::default());
    assert_eq!(selection(&shell, vcx), vec![id]);
}

#[gpui::test]
fn pinch_zooms_around_the_pointer(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("pinch"));
    let id = middle_key(&shell, vcx);
    let at = centre(vcx, &id);
    vcx.simulate_event(PinchEvent {
        position: at,
        delta: 0.2,
        ..Default::default()
    });
    settle(vcx);
    assert!(matches!(zoom(&shell, vcx), BoardZoom::Scale(s) if (s - 3.6).abs() < 1e-6));
    assert!(near(centre(vcx, &id), at));
}

#[gpui::test]
fn reveal_brings_an_off_screen_key_into_view(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("reveal"));
    run(&shell, vcx, Command::SetBoardZoom(BoardZoom::Scale(3.0)));
    let area = canvas(vcx);
    let ks = keys(&shell, vcx);
    let far = ks
        .iter()
        .find(|k| !inside(area, bounds(vcx, &k.id).unwrap()))
        .expect("an off-screen key")
        .id
        .clone();
    shell.update_in(vcx, |s, window, cx| {
        s.run_effects(vec![Effect::RevealKey(far.clone())], window, cx)
    });
    settle(vcx);
    assert!(inside(area, bounds(vcx, &far).unwrap()));
}

#[gpui::test]
fn arrows_reveal_the_cursor_key(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("reveal-arrows"));
    run(&shell, vcx, Command::SetBoardZoom(BoardZoom::Scale(3.0)));
    let area = canvas(vcx);
    let cursor =
        |vcx: &mut VisualTestContext| shell.read_with(vcx, |s, cx| s.model(cx).ui.cursor.clone());
    let mut seen_hidden = false;
    for _ in 0..12 {
        vcx.simulate_keystrokes("right");
        settle(vcx);
        let id = cursor(vcx);
        if id.is_empty() {
            continue;
        }
        assert!(inside(area, bounds(vcx, &id).unwrap()), "{id} in view");
        seen_hidden = true;
    }
    assert!(seen_hidden, "arrows moved the cursor");
}

#[gpui::test]
fn fit_restores_the_fitted_board(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("fit"));
    let ks = keys(&shell, vcx);
    let fitted: Vec<_> = ks.iter().map(|k| bounds(vcx, &k.id).unwrap()).collect();
    let canvas_size = canvas(vcx).size;
    let mid = canvas(vcx).center();
    scroll(vcx, mid, 60., cmd());
    scroll(vcx, mid, -40., Modifiers::default());
    assert_ne!(bounds(vcx, &ks[0].id).unwrap(), fitted[0]);
    run(&shell, vcx, Command::Run(CommandId::ZoomFit));
    assert_eq!(zoom(&shell, vcx), BoardZoom::Fit);
    let now: Vec<_> = ks.iter().map(|k| bounds(vcx, &k.id).unwrap()).collect();
    assert_eq!(now, fitted);
    // The fit is capped at 1040×455 px.
    let (l, r) = (
        now.iter()
            .map(|b| f32::from(b.origin.x))
            .fold(f32::MAX, f32::min),
        now.iter()
            .map(|b| f32::from(b.bottom_right().x))
            .fold(f32::MIN, f32::max),
    );
    assert!(r - l <= 1040.0 && r - l <= f32::from(canvas_size.width));
}

/// vitest: App.test.ts "desktop editing workflow > does not swap a key when the pointer lands in its visible gutter"
#[gpui::test]
fn pointer_in_gutter_does_not_swap_and_clears_swap_mark(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("gutter-swap"));
    let ks = keys(&shell, vcx);
    let (a, b) = (ks[0].id.clone(), ks[1].id.clone());
    let before_a = shell.read_with(vcx, |s, cx| {
        s.model(cx).view().unwrap().layers[0][0].wire.clone()
    });
    let before_b = shell.read_with(vcx, |s, cx| {
        s.model(cx).view().unwrap().layers[0][1].wire.clone()
    });
    click_key(vcx, &a, Modifiers::default());
    shell.update_in(vcx, |s, window, cx| {
        s.dispatch(Command::Run(CommandId::SwapKeys), window, cx)
    });
    vcx.run_until_parked();
    assert!(shell.read_with(vcx, |s, cx| s.model(cx).ui.swap_mark.is_some()));
    // Midpoint between adjacent keys 0 and 1 lies in the 4 px visible gutter.
    let b0 = bounds(vcx, &a).unwrap();
    let b1 = bounds(vcx, &b).unwrap();
    let gutter_pt = point((b0.right() + b1.left()) * 0.5, b0.center().y);
    click(vcx, gutter_pt, Modifiers::default());
    assert!(selection(&shell, vcx).is_empty());
    assert_eq!(
        shell.read_with(vcx, |s, cx| s.model(cx).ui.swap_mark.clone()),
        None
    );
    assert_eq!(
        shell.read_with(vcx, |s, cx| s.model(cx).view().unwrap().layers[0][0]
            .wire
            .clone()),
        before_a
    );
    assert_eq!(
        shell.read_with(vcx, |s, cx| s.model(cx).view().unwrap().layers[0][1]
            .wire
            .clone()),
        before_b
    );
}

#[gpui::test]
fn space_and_shift_space_click_and_toggle_cursor_key(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("space-key"));
    let ks = keys(&shell, vcx);
    let a = ks[0].id.clone();
    click_key(vcx, &a, Modifiers::default());
    vcx.simulate_keystrokes("right");
    vcx.run_until_parked();
    let cur = shell.read_with(vcx, |s, cx| s.model(cx).ui.cursor.clone());
    assert_ne!(cur, a);
    assert_eq!(selection(&shell, vcx), vec![cur.clone()]);
    // Shift+Space toggles the cursor key off; Space clicks it back on.
    vcx.simulate_keystrokes("shift-space");
    vcx.run_until_parked();
    assert!(selection(&shell, vcx).is_empty());
    vcx.simulate_keystrokes("space");
    vcx.run_until_parked();
    assert_eq!(selection(&shell, vcx), vec![cur]);
}

#[gpui::test]
fn board_caption_zoom_buttons_step_and_fit(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("caption-zoom"));
    assert!(vcx.debug_bounds("board-caption").is_some());
    let zoom_in = vcx.debug_bounds("zoom-in").unwrap();
    let zoom_out = vcx.debug_bounds("zoom-out").unwrap();
    let zoom_fit = vcx.debug_bounds("zoom-level").unwrap();
    assert_eq!(zoom(&shell, vcx), BoardZoom::Fit);
    click(vcx, zoom_in.center(), Modifiers::default());
    assert_ne!(zoom(&shell, vcx), BoardZoom::Fit);
    let after_in = zoom(&shell, vcx);
    click(vcx, zoom_out.center(), Modifiers::default());
    assert_ne!(zoom(&shell, vcx), after_in);
    click(vcx, zoom_fit.center(), Modifiers::default());
    assert_eq!(zoom(&shell, vcx), BoardZoom::Fit);
}

#[gpui::test]
fn select_all_and_rename_shortcuts_work_from_board_focus(cx: &mut TestAppContext) {
    let (shell, vcx) = mount(cx, corne_model("board-shortcuts"));
    vcx.update(|_, cx| {
        let b =
            vile_desktop::menus::bindings(vile_desktop::menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
    });
    let ks = keys(&shell, vcx);
    click_key(vcx, &ks[0].id, Modifiers::default());
    let select_all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    let rename = if cfg!(target_os = "macos") {
        "cmd-r"
    } else {
        "ctrl-r"
    };
    vcx.simulate_keystrokes(select_all);
    vcx.run_until_parked();
    assert_eq!(selection(&shell, vcx).len(), ks.len());
    vcx.simulate_keystrokes(rename);
    vcx.run_until_parked();
    assert!(shell.read_with(vcx, |s, cx| s.model(cx).sheets.rename.is_some()));
}
