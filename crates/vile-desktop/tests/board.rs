//! The board canvas: every key laid out on every simulator profile, pointer selection through the
//! shell, and the pointer controller ported from `app/src/components/interactions.test.ts`.

use std::path::PathBuf;

use gpui::{
    Bounds, Entity, Modifiers, MouseButton, MouseUpEvent, Pixels, TestAppContext,
    VisualTestContext, point, px,
};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::geometry::{Point, marquee_keys};
use vile_app_core::modes::Mode;
use vile_app_core::settings::Settings;
use vile_core::board::KeyRect;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_desktop::views::board::hit::{Gesture, U};
use vile_desktop::views::board::paint;
use vile_device::ReadLimits;
use vile_device::worker::read_selected;
use vile_session::Session;
use vile_session::dto::BoardKeyDto;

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
        platform: true,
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

// vitest-skip: components/interactions.test.ts "board pointer controller > marks a changed key and shows its value at the comparison point on hover" WP3.2c (hover text and AX labels; the change mark is painted from KeyCellDto::changed)
// vitest-skip: components/interactions.test.ts "board pointer controller > uses detailed behavior in the board hover while keeping the drawn label compact" WP3.2c (hover text)
// vitest-skip: components/interactions.test.ts "picker pointer dragging > assigns only the key under the drop and suppresses the source click" WP3.5 (picker)
// vitest-skip: components/interactions.test.ts "picker pointer dragging > cancels picker dragging on Escape without assignment" WP3.5 (picker)
// vitest-skip: components/interactions.test.ts "macro and tap dance keys on the board > adds every action to the hover of a macro or tap dance key" WP3.2c (hover text)
// vitest-skip: components/interactions.test.ts "macro and tap dance keys on the board > adds nothing to the hover without slot details, as on mini boards" WP3.2c (hover text)
// vitest-skip: components/interactions.test.ts "macro and tap dance keys on the board > captions a key with the macro name or a cut summary, under the unchanged label" covered by AppModel::key_caption tests in vile-app-core; painted here
// vitest-skip: components/interactions.test.ts "macro and tap dance keys on the board > draws no caption without slot details" mini boards are P5
// vitest-skip: components/interactions.test.ts "explicit keycode completion > *" WP3.5 (keycode input, not the board)
