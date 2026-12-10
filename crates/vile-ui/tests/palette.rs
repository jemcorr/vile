//! Palette behaviour with a fake provider.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Render, SharedString,
    Styled, TestAppContext, VisualTestContext, Window, div,
};
use vile_ui::overlay::{OverlayId, OverlayStack};
use vile_ui::palette::{
    ArgSpec, Palette, PaletteEvent, PaletteItem, PaletteMode, PaletteProvider, PaletteTexts,
    open_palette,
};
use vile_ui::text_input;
use vile_ui::theme::{
    Appearance, Metrics, SYSTEM_UI_FONT, Theme, ThemeColors, ThemeMode, init as init_theme,
};

fn theme(appearance: Appearance) -> Theme {
    let c = gpui::hsla(0., 0., 0.5, 1.);
    Theme {
        colors: ThemeColors {
            background: c,
            surface: c,
            surface_raised: c,
            surface_sunken: c,
            control: c,
            control_hover: c,
            border: c,
            border_strong: c,
            text: c,
            text_muted: c,
            text_faint: c,
            accent: c,
            accent_text: c,
            focus_ring: c,
            selection: c,
            selection_hover: c,
            danger: c,
            warning: c,
            success: c,
            scrim: c,
            tooltip_bg: c,
            tooltip_text: c,
            key_basic: c,
            key_modifier: c,
            key_mods: c,
            key_mod_tap: c,
            key_layer_tap: c,
            key_layer_mod: c,
            key_layer: c,
            key_one_shot_mod: c,
            key_tap_dance: c,
            key_macro: c,
            key_user: c,
            key_mouse: c,
            key_media: c,
            key_no: c,
            key_trns: c,
            key_other: c,
            key_text: c,
            key_border: c,
            changed_marker: c,
        },
        metrics: Metrics::default(),
        ui_font: SYSTEM_UI_FONT.into(),
        appearance,
    }
}

type Log = Rc<RefCell<Vec<String>>>;

/// Items: alpha, beta (disabled), gamma (needs a number from 0 to 3), alpine.
struct Fake {
    log: Log,
}

impl PaletteProvider for Fake {
    fn items(&self, query: &str, _: &App) -> Vec<PaletteItem> {
        self.log.borrow_mut().push(format!("query {query:?}"));
        let all = [
            PaletteItem::new("alpha", "Alpha").hint(["cmd-a"]),
            PaletteItem::new("beta", "Beta").disabled("Open a layout first"),
            PaletteItem::new("gamma", "Gamma").needs_arg(ArgSpec::new(
                "Gamma layer",
                "Layer number (0 to 3)",
                |text| match text.trim().parse::<u8>() {
                    Ok(n) if n <= 3 => Ok(n.to_string()),
                    _ => Err("enter a layer number from 0 to 3".into()),
                },
            )),
            PaletteItem::new("alpine", "Alpine"),
        ];
        all.into_iter()
            .filter(|i| i.label.to_lowercase().contains(&query.to_lowercase()))
            .collect()
    }

    fn run(&mut self, id: &SharedString, arg: Option<String>, _: &mut Window, _: &mut App) {
        self.log.borrow_mut().push(format!("run {id} {arg:?}"));
    }
}

fn texts() -> PaletteTexts {
    PaletteTexts {
        label: "palette".into(),
        input_label: "command".into(),
        placeholder: "Type".into(),
        empty: "Nothing".into(),
        footer: "Footer".into(),
        footer_keys: None,
    }
}

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init_theme(
            cx,
            theme(Appearance::Light),
            theme(Appearance::Dark),
            ThemeMode::Light,
        );
        text_input::bind_keys(cx);
    });
}

struct Harness {
    palette: Entity<Palette>,
    log: Log,
    events: Rc<RefCell<Vec<PaletteEvent>>>,
}

fn setup(cx: &mut TestAppContext) -> (Harness, &mut VisualTestContext) {
    init(cx);
    let log: Log = Rc::default();
    let provider = Fake { log: log.clone() };
    let (palette, cx) =
        cx.add_window_view(|window, cx| Palette::new(provider, texts(), window, cx));
    let events: Rc<RefCell<Vec<PaletteEvent>>> = Rc::default();
    let sink = events.clone();
    cx.update(|window, cx| {
        window
            .subscribe(&palette, cx, move |_, e: &PaletteEvent, _, _| {
                sink.borrow_mut().push(e.clone())
            })
            .detach();
        let handle = palette.read(cx).input_focus(cx);
        window.focus(&handle, cx);
    });
    cx.run_until_parked();
    log.borrow_mut().clear();
    (
        Harness {
            palette,
            log,
            events,
        },
        cx,
    )
}

fn ids(h: &Harness, cx: &mut VisualTestContext) -> Vec<String> {
    h.palette.read_with(cx, |p, _| {
        p.item_ids().iter().map(|s| s.to_string()).collect()
    })
}

fn runs(h: &Harness) -> Vec<String> {
    h.log
        .borrow()
        .iter()
        .filter(|l| l.starts_with("run"))
        .cloned()
        .collect()
}

#[gpui::test]
fn typing_requeries_the_provider(cx: &mut TestAppContext) {
    let (h, cx) = setup(cx);
    cx.simulate_input("al");
    assert_eq!(ids(&h, cx), ["alpha", "alpine"]);
    assert_eq!(h.log.borrow().last().unwrap(), "query \"al\"");
    assert!(h.log.borrow().len() >= 2);
    h.palette.read_with(cx, |p, _| {
        assert_eq!(p.query(), "al");
        assert_eq!(p.active(), Some(0));
    });
}

#[gpui::test]
fn empty_result_has_no_active_row_and_enter_does_nothing(cx: &mut TestAppContext) {
    let (h, cx) = setup(cx);
    cx.simulate_input("zzz");
    assert!(ids(&h, cx).is_empty());
    h.palette.read_with(cx, |p, _| assert_eq!(p.active(), None));
    cx.simulate_keystrokes("enter");
    assert!(runs(&h).is_empty());
    assert!(h.events.borrow().is_empty());
}

/// vitest: components/Palette.test.ts "runs the highlighted command with Enter when several match"
#[gpui::test]
fn enter_runs_the_active_row_and_down_then_enter_runs_the_second(cx: &mut TestAppContext) {
    let (h, cx) = setup(cx);
    cx.simulate_input("al");
    cx.simulate_keystrokes("enter");
    assert_eq!(runs(&h), ["run alpha None"]);
    cx.simulate_keystrokes("down enter");
    assert_eq!(runs(&h), ["run alpha None", "run alpine None"]);
    assert_eq!(
        *h.events.borrow(),
        [
            PaletteEvent::Ran {
                id: "alpha".into(),
                arg: None
            },
            PaletteEvent::Ran {
                id: "alpine".into(),
                arg: None
            },
        ]
    );
}

/// vitest: components/Palette.test.ts "exposes the command input as a combobox that points at the active option"
/// Only the active-row part maps: the active row follows Up/Down and clamps at both ends.
#[gpui::test]
fn up_and_down_move_the_active_row_and_clamp(cx: &mut TestAppContext) {
    let (h, cx) = setup(cx);
    let active = |cx: &mut VisualTestContext| h.palette.read_with(cx, |p, _| p.active());
    assert_eq!(active(cx), Some(0));
    cx.simulate_keystrokes("up");
    assert_eq!(active(cx), Some(0));
    cx.simulate_keystrokes("down");
    assert_eq!(active(cx), Some(1));
    cx.simulate_keystrokes("down down down down");
    assert_eq!(active(cx), Some(3));
    cx.simulate_keystrokes("up");
    assert_eq!(active(cx), Some(2));
}

#[gpui::test]
fn focus_stays_in_the_input_while_navigating(cx: &mut TestAppContext) {
    let (h, cx) = setup(cx);
    cx.simulate_keystrokes("down down");
    let input: FocusHandle = h.palette.read_with(cx, |p, cx| p.focus_handle(cx));
    cx.update(|window, _| assert!(input.is_focused(window)));
}

/// vitest: components/Palette.test.ts "keeps disabled commands reachable and reports the reason instead of running them"
#[gpui::test]
fn enter_on_a_disabled_item_does_nothing_but_shows_the_reason(cx: &mut TestAppContext) {
    let (h, cx) = setup(cx);
    cx.simulate_keystrokes("down enter");
    assert!(runs(&h).is_empty());
    assert!(h.events.borrow().is_empty());
    h.palette.read_with(cx, |p, _| {
        assert_eq!(p.notice().map(|s| s.as_ref()), Some("Open a layout first"));
        assert_eq!(p.mode(), PaletteMode::List);
    });
    // Moving the highlight clears the notice.
    cx.simulate_keystrokes("down");
    h.palette
        .read_with(cx, |p, _| assert!(p.notice().is_none()));
}

#[gpui::test]
fn arg_item_enters_arg_mode_validates_and_runs_with_the_arg(cx: &mut TestAppContext) {
    let (h, cx) = setup(cx);
    cx.simulate_keystrokes("down down enter");
    h.palette
        .read_with(cx, |p, _| assert_eq!(p.mode(), PaletteMode::Arg));
    assert!(runs(&h).is_empty());

    cx.simulate_input("9");
    cx.simulate_keystrokes("enter");
    h.palette.read_with(cx, |p, _| {
        assert_eq!(p.mode(), PaletteMode::Arg);
        assert_eq!(
            p.error().map(|s| s.as_ref()),
            Some("enter a layer number from 0 to 3")
        );
    });
    assert!(runs(&h).is_empty());

    // Typing clears the error; a valid value runs with the validated arg.
    cx.simulate_keystrokes("backspace");
    h.palette.read_with(cx, |p, _| assert!(p.error().is_none()));
    cx.simulate_input("2");
    cx.simulate_keystrokes("enter");
    assert_eq!(runs(&h), ["run gamma Some(\"2\")"]);
    assert_eq!(
        h.events.borrow().last(),
        Some(&PaletteEvent::Ran {
            id: "gamma".into(),
            arg: Some("2".into())
        })
    );
}

#[gpui::test]
fn arg_mode_typing_does_not_requery(cx: &mut TestAppContext) {
    let (h, cx) = setup(cx);
    cx.simulate_input("gam");
    cx.simulate_keystrokes("enter");
    h.log.borrow_mut().clear();
    cx.simulate_input("1");
    assert!(h.log.borrow().is_empty());
}

#[gpui::test]
fn escape_in_arg_mode_returns_to_the_list_and_escape_in_list_mode_dismisses(
    cx: &mut TestAppContext,
) {
    let (h, cx) = setup(cx);
    cx.simulate_input("ga");
    cx.simulate_keystrokes("enter");
    h.palette
        .read_with(cx, |p, _| assert_eq!(p.mode(), PaletteMode::Arg));
    cx.simulate_keystrokes("escape");
    h.palette.read_with(cx, |p, _| {
        assert_eq!(p.mode(), PaletteMode::List);
        assert_eq!(p.query(), "ga");
        assert_eq!(p.active(), Some(0));
    });
    assert_eq!(ids(&h, cx), ["gamma"]);
    assert!(h.events.borrow().is_empty());

    cx.simulate_keystrokes("escape");
    assert_eq!(*h.events.borrow(), [PaletteEvent::Dismissed]);
    assert!(runs(&h).is_empty());
}

struct Root {
    stack: OverlayStack,
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.stack.render(window, cx))
    }
}

fn open(
    cx: &mut TestAppContext,
) -> (
    OverlayStack,
    OverlayId,
    Entity<Palette>,
    Log,
    &mut VisualTestContext,
) {
    init(cx);
    let (root, cx) = cx.add_window_view(|_, _| Root {
        stack: OverlayStack::new(),
    });
    cx.update(|w, _| w.activate_window());
    let stack = root.read_with(cx, |r, _| r.stack.clone());
    let log: Log = Rc::default();
    let provider = Fake { log: log.clone() };
    let s = stack.clone();
    let (id, palette) = cx.update(|w, cx| open_palette(&s, provider, texts(), w, cx));
    cx.run_until_parked();
    (stack, id, palette, log, cx)
}

#[gpui::test]
fn open_palette_closes_the_overlay_when_an_item_runs(cx: &mut TestAppContext) {
    let (stack, id, _palette, log, cx) = open(cx);
    assert!(stack.contains(id));
    cx.simulate_input("alpi");
    cx.simulate_keystrokes("enter");
    assert!(log.borrow().iter().any(|l| l == "run alpine None"));
    assert!(!stack.contains(id));
}

#[gpui::test]
fn open_palette_closes_the_overlay_on_escape_once(cx: &mut TestAppContext) {
    let (stack, id, _palette, log, cx) = open(cx);
    assert!(stack.contains(id));
    cx.simulate_keystrokes("down down enter escape");
    // Escape left arg mode; the overlay is still open.
    assert!(stack.contains(id));
    cx.simulate_keystrokes("escape");
    assert!(!stack.contains(id));
    assert!(!log.borrow().iter().any(|l| l.starts_with("run")));
}

#[gpui::test]
fn open_palette_disabled_enter_keeps_the_overlay_open(cx: &mut TestAppContext) {
    let (stack, id, _palette, log, cx) = open(cx);
    cx.simulate_keystrokes("down enter");
    assert!(stack.contains(id));
    assert!(!log.borrow().iter().any(|l| l.starts_with("run")));
}

#[gpui::test]
fn clicking_disabled_and_enabled_rows_works_without_reentrancy_panic(cx: &mut TestAppContext) {
    let (stack, id, palette, log, cx) = open(cx);
    cx.simulate_input("beta");
    cx.run_until_parked();
    let panel = cx.debug_bounds("overlay-panel").expect("panel");
    let x = panel.center().x;
    // Step down the panel until clicking hits the disabled row ("beta") and shows its notice.
    let mut y = panel.top() + gpui::px(20.);
    while palette.read_with(cx, |p, _| p.notice().is_none()) && y < panel.bottom() {
        cx.simulate_click(gpui::point(x, y), gpui::Modifiers::default());
        cx.run_until_parked();
        y += gpui::px(8.);
    }
    palette.read_with(cx, |p, _| {
        assert_eq!(p.notice().map(|s| s.as_ref()), Some("Open a layout first"));
        assert_eq!(p.active(), Some(0));
    });
    assert!(stack.contains(id));
    assert!(!log.borrow().iter().any(|l| l.starts_with("run")));

    // Filter to "alpine" and click the enabled row: runs it and closes the overlay.
    cx.simulate_keystrokes("backspace backspace backspace backspace");
    cx.simulate_input("alpi");
    cx.run_until_parked();
    let panel = cx.debug_bounds("overlay-panel").expect("panel");
    let mut y = panel.top() + gpui::px(20.);
    while stack.contains(id) && y < panel.bottom() {
        cx.simulate_click(gpui::point(x, y), gpui::Modifiers::default());
        cx.run_until_parked();
        y += gpui::px(8.);
    }
    assert!(!stack.contains(id));
    assert!(log.borrow().iter().any(|l| l == "run alpine None"));
}
