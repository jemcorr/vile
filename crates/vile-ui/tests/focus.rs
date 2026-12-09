//! Focus system tests: regions with remembered focus, roving container.

use gpui::{
    Context, FocusHandle, Focusable, InteractiveElement, IntoElement, ParentElement, Render,
    Styled, TestAppContext, VisualTestContext, Window, div,
};
use vile_ui::focus::{
    CycleDirection, CycleRegionNext, RegionHost, Roving, RovingKey, focus_ring, roving_keys,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Reg {
    A,
    B,
}

struct View {
    host: RegionHost<Reg>,
    a: FocusHandle,
    b: FocusHandle,
    a_items: Vec<FocusHandle>,
    b_item: FocusHandle,
    roving: Roving,
    after: FocusHandle,
    registered: bool,
}

impl View {
    fn new(cx: &mut Context<Self>) -> Self {
        let a_items: Vec<_> = (0..3).map(|_| cx.focus_handle().tab_stop(true)).collect();
        Self {
            host: RegionHost::new(),
            a: cx.focus_handle(),
            b: cx.focus_handle(),
            roving: Roving::new(a_items.clone()),
            a_items,
            b_item: cx.focus_handle().tab_stop(true),
            after: cx.focus_handle().tab_stop(true),
            registered: false,
        }
    }
}

impl Focusable for View {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.a.clone()
    }
}

fn wrap(i: usize, key: RovingKey, len: usize) -> Option<usize> {
    Some(match key {
        RovingKey::Left | RovingKey::Up => (i + len - 1) % len,
        RovingKey::Right | RovingKey::Down => (i + 1) % len,
        RovingKey::Home => 0,
        RovingKey::End => len - 1,
    })
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.registered {
            self.registered = true;
            self.host.register(Reg::A, &self.a, window, cx);
            self.host.register(Reg::B, &self.b, window, cx);
        }
        self.roving.sync(window);
        let host = self.host.clone();
        let b_item = self.b_item.clone();
        let items = self.a_items.clone();
        let row = roving_keys(
            div().flex().track_focus(&self.a).children(
                items
                    .into_iter()
                    .map(|h| focus_ring(div().size_4().track_focus(&h), gpui::red())),
            ),
            &self.roving,
            wrap,
        );
        host.on_cycle(
            div()
                .size_full()
                .child(row)
                .child(
                    div()
                        .track_focus(&self.b)
                        .child(div().size_4().track_focus(&self.b_item)),
                )
                .child(div().size_4().track_focus(&self.after)),
            move |cur, dir| {
                assert_eq!(dir, CycleDirection::Next);
                Some(match cur {
                    Some(Reg::A) => (Reg::B, Some(b_item.clone())),
                    _ => (Reg::A, None),
                })
            },
        )
    }
}

fn setup(cx: &mut TestAppContext) -> (gpui::Entity<View>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|_, cx| View::new(cx));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    (view, cx)
}

fn focused_is(cx: &mut VisualTestContext, h: &FocusHandle) -> bool {
    cx.update(|w, _| h.is_focused(w))
}

#[gpui::test]
fn remembered_child_and_fallback(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let (host, a1, a2, b_item) = view.read_with(cx, |v, _| {
        (
            v.host.clone(),
            v.a_items[1].clone(),
            v.a_items[2].clone(),
            v.b_item.clone(),
        )
    });
    // Remembered child.
    cx.update(|w, cx| w.focus(&a1, cx));
    settle(cx);
    cx.update(|w, cx| w.focus(&b_item, cx));
    settle(cx);
    assert_eq!(host.remembered(Reg::A), Some(a1.clone()));
    cx.update(|w, cx| host.focus_region(Reg::A, None, w, cx));
    assert!(focused_is(cx, &a1));
    // Region B remembered b_item; going back works too.
    cx.update(|w, cx| w.focus(&a2, cx));
    settle(cx);
    cx.update(|w, cx| host.focus_region(Reg::B, None, w, cx));
    assert!(focused_is(cx, &b_item));
    // Fallback: a dead remembered handle.
    let dead = cx.update(|_, cx| cx.focus_handle());
    host.remember(Reg::A, &dead);
    drop(dead);
    let fb = a2.clone();
    cx.update(|w, cx| host.focus_region(Reg::A, Some(&fb), w, cx));
    assert!(focused_is(cx, &a2));
}

#[gpui::test]
fn contains_focused_reports_region(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let (host, a0, b_item, after) = view.read_with(cx, |v, _| {
        (
            v.host.clone(),
            v.a_items[0].clone(),
            v.b_item.clone(),
            v.after.clone(),
        )
    });
    cx.update(|w, cx| w.focus(&a0, cx));
    cx.update(|w, cx| {
        assert_eq!(host.focused_region(w, cx), Some(Reg::A));
        assert!(host.contains_focused(Reg::A, w, cx));
        assert!(!host.contains_focused(Reg::B, w, cx));
    });
    cx.update(|w, cx| w.focus(&b_item, cx));
    cx.update(|w, cx| assert_eq!(host.focused_region(w, cx), Some(Reg::B)));
    cx.update(|w, cx| w.focus(&after, cx));
    cx.update(|w, cx| assert_eq!(host.focused_region(w, cx), None));
}

#[gpui::test]
fn cycle_action_uses_caller_decision(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let (a0, b_item) = view.read_with(cx, |v, _| (v.a_items[0].clone(), v.b_item.clone()));
    cx.update(|w, cx| w.focus(&a0, cx));
    settle(cx);
    cx.dispatch_action(CycleRegionNext);
    assert!(focused_is(cx, &b_item));
}

#[gpui::test]
fn roving_arrows_wrap_home_end(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let items = view.read_with(cx, |v, _| v.a_items.clone());
    cx.update(|w, cx| w.focus(&items[0], cx));
    cx.simulate_keystrokes("right");
    assert!(focused_is(cx, &items[1]));
    cx.simulate_keystrokes("right right");
    assert!(focused_is(cx, &items[0]), "wraps forward");
    cx.simulate_keystrokes("left");
    assert!(focused_is(cx, &items[2]), "wraps backward");
    cx.simulate_keystrokes("home");
    assert!(focused_is(cx, &items[0]));
    cx.simulate_keystrokes("end");
    assert!(focused_is(cx, &items[2]));
}

#[gpui::test]
fn roving_has_one_tab_stop(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let (items, next) = view.read_with(cx, |v, _| (v.a_items.clone(), v.b_item.clone()));
    cx.update(|w, cx| w.focus(&items[1], cx));
    cx.simulate_keystrokes("right");
    settle(cx);
    // Tab from the active item leaves the group.
    cx.update(|w, cx| w.focus_next(cx));
    assert!(focused_is(cx, &next));
    // Shift-tab comes back to the active item only (index 2), not index 1 or 0.
    cx.update(|w, cx| w.focus_prev(cx));
    assert!(focused_is(cx, &items[2]));
    assert_eq!(view.read_with(cx, |v, _| v.roving.active()), 2);
}

/// Draws one frame so focus listeners run (GPUI dispatches them in `draw`).
fn settle(cx: &mut VisualTestContext) {
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}
