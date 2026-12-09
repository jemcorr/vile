//! Key hint formatting, binding lookup and the modal guard.

use gpui::{
    App, Context, FocusHandle, Focusable, Global, InteractiveElement, IntoElement, KeyBinding,
    ParentElement, Render, TestAppContext, VisualTestContext, Window, actions, div,
};
use vile_ui::actions::{
    KeyHint, ModalGuardExt, all_binding_keystrokes, all_binding_keystrokes_in_context,
    binding_keystrokes, format_keystroke, format_keystrokes,
};

actions!(guard_test, [Fire, Close, Elsewhere]);

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = guard_test, no_json)]
struct Run(u32);

#[derive(Default)]
struct Modal(bool);
impl Global for Modal {}

#[derive(Default)]
struct GlobalFired(u32);
impl Global for GlobalFired {}

struct Root {
    focus: FocusHandle,
    fired: u32,
    run: Vec<u32>,
    closed: u32,
}

impl Focusable for Root {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("Root")
            .track_focus(&self.focus)
            .modal_guard::<Fire>(|cx| cx.global::<Modal>().0, |_| false)
            .modal_guard::<Elsewhere>(|cx| cx.global::<Modal>().0, |_| false)
            .modal_guard::<Run>(|cx| cx.global::<Modal>().0, |a| a.0 == 0)
            .on_action(cx.listener(|this, _: &Fire, _, _| this.fired += 1))
            .on_action(cx.listener(|this, a: &Run, _, _| this.run.push(a.0)))
            .on_action(cx.listener(|this, _: &Close, _, _| this.closed += 1))
            .child("root")
    }
}

fn setup(cx: &mut TestAppContext) -> (gpui::Entity<Root>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.set_global(Modal(false));
        cx.set_global(GlobalFired::default());
        cx.bind_keys([
            KeyBinding::new("ctrl-j", Fire, None),
            KeyBinding::new("ctrl-shift-j", Fire, Some("Root")),
            KeyBinding::new("escape", Close, None),
        ]);
    });
    let (root, cx) = cx.add_window_view(|_, cx| Root {
        focus: cx.focus_handle(),
        fired: 0,
        run: Vec::new(),
        closed: 0,
    });
    root.update_in(cx, |root, window, cx| {
        window.focus(&root.focus.clone(), cx);
    });
    (root, cx)
}

fn set_modal(cx: &mut VisualTestContext, open: bool) {
    cx.update(|_, cx| cx.global_mut::<Modal>().0 = open);
}

#[gpui::test]
fn a_global_action_fires_without_a_modal(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    cx.dispatch_action(Fire);
    cx.simulate_keystrokes("ctrl-j");
    assert_eq!(root.read_with(cx, |r, _| r.fired), 2);
}

#[gpui::test]
fn an_open_modal_swallows_menu_and_key_actions(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    set_modal(cx, true);
    // A native menu click is `App::dispatch_action`; a shortcut is a key binding. Both are blocked.
    cx.dispatch_action(Fire);
    cx.simulate_keystrokes("ctrl-j");
    assert_eq!(root.read_with(cx, |r, _| r.fired), 0);
    set_modal(cx, false);
    cx.dispatch_action(Fire);
    assert_eq!(root.read_with(cx, |r, _| r.fired), 1);
}

#[gpui::test]
fn an_open_modal_also_blocks_app_level_handlers(cx: &mut TestAppContext) {
    let (_root, cx) = setup(cx);
    // `cx.on_action` handlers run last in the bubble phase. The capture guard stops the dispatch
    // before them. `Elsewhere` has no view handler, so only the app-level one can run.
    cx.update(|_, cx| {
        cx.on_action(|_: &Elsewhere, cx| cx.global_mut::<GlobalFired>().0 += 1);
    });
    cx.dispatch_action(Elsewhere);
    assert_eq!(cx.update(|_, cx| cx.global::<GlobalFired>().0), 1);
    set_modal(cx, true);
    cx.dispatch_action(Elsewhere);
    assert_eq!(cx.update(|_, cx| cx.global::<GlobalFired>().0), 1);
}

#[gpui::test]
fn an_allowlisted_value_still_fires(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    set_modal(cx, true);
    cx.dispatch_action(Run(1));
    cx.dispatch_action(Run(0));
    assert_eq!(root.read_with(cx, |r, _| r.run.clone()), vec![0]);
    set_modal(cx, false);
    cx.dispatch_action(Run(1));
    assert_eq!(root.read_with(cx, |r, _| r.run.clone()), vec![0, 1]);
}

#[gpui::test]
fn an_unguarded_action_fires_in_a_modal(cx: &mut TestAppContext) {
    let (root, cx) = setup(cx);
    set_modal(cx, true);
    cx.simulate_keystrokes("escape");
    cx.dispatch_action(Close);
    assert_eq!(root.read_with(cx, |r, _| r.closed), 2);
}

#[gpui::test]
fn binding_lookup_finds_keystrokes(cx: &mut TestAppContext) {
    let (_root, cx) = setup(cx);
    let all = cx.update(|window, _| all_binding_keystrokes(window, &Fire));
    assert_eq!(all, vec![vec!["ctrl-j"], vec!["ctrl-shift-j"]]);
    let top = cx.update(|window, _| binding_keystrokes(window, &Fire));
    assert_eq!(top, Some(vec!["ctrl-shift-j".to_string()]));
    let none = cx.update(|window, _| binding_keystrokes(window, &Run(3)));
    assert_eq!(none, None);
    let in_ctx = cx.update(|window, _| all_binding_keystrokes_in_context(window, &Fire, "Root"));
    assert_eq!(in_ctx.len(), 2);
    let other = cx.update(|window, _| all_binding_keystrokes_in_context(window, &Fire, "Other"));
    assert_eq!(other, vec![vec!["ctrl-j"]]);
}

#[test]
fn key_hint_formats_for_mac() {
    assert_eq!(format_keystroke("cmd-shift-s", true), "⇧⌘S");
    assert_eq!(format_keystroke("ctrl-alt-shift-cmd-k", true), "⌃⌥⇧⌘K");
    assert_eq!(format_keystroke("ctrl-tab", true), "⌃⇥");
    assert_eq!(format_keystroke("cmd-enter", true), "⌘↩");
    assert_eq!(format_keystroke("escape", true), "⎋");
    assert_eq!(format_keystroke("cmd--", true), "⌘−");
    assert_eq!(format_keystroke("cmd-=", true), "⌘=");
    assert_eq!(format_keystroke("cmd-left", true), "⌘←");
    assert_eq!(format_keystrokes(&["cmd-k", "cmd-s"], true), "⌘K ⌘S");
    assert_eq!(KeyHint::new(["cmd-shift-s"]).mac(true).label(), "⇧⌘S");
}

#[test]
fn key_hint_formats_for_other_platforms() {
    assert_eq!(format_keystroke("ctrl-shift-s", false), "Ctrl+Shift+S");
    assert_eq!(
        format_keystroke("ctrl-alt-delete", false),
        "Ctrl+Alt+Delete"
    );
    assert_eq!(format_keystroke("ctrl-tab", false), "Ctrl+Tab");
    assert_eq!(format_keystroke("escape", false), "Esc");
    assert_eq!(format_keystroke("ctrl-=", false), "Ctrl+=");
    assert_eq!(format_keystroke("f5", false), "F5");
    assert_eq!(
        format_keystrokes(&["ctrl-k", "ctrl-s"], false),
        "Ctrl+K Ctrl+S"
    );
    assert_eq!(KeyHint::new(["ctrl-s"]).mac(false).label(), "Ctrl+S");
}

#[test]
fn key_hint_keeps_an_unparsable_string() {
    assert_eq!(format_keystroke("hyper-s", true), "hyper-s");
}
