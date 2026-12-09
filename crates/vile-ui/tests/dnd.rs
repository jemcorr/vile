//! Drag and drop behaviour: drops, accept rules, Alt mode, Escape, threshold.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Entity, Modifiers, MouseButton, Render, TestAppContext, VisualTestContext, Window, div, point,
    prelude::*, px,
};
use vile_ui::dnd::{DragGhost, DragMode, DraggableExt, DropTargetExt};

#[derive(Clone, Debug, PartialEq)]
struct Item(u32);

#[derive(Default)]
struct Log {
    drops: Vec<(&'static str, u32, DragMode)>,
    ghost: Option<Entity<DragGhost>>,
    clicks: u32,
}

struct Root(Rc<RefCell<Log>>);

fn label(mode: DragMode) -> gpui::SharedString {
    match mode {
        DragMode::Move => "Swap".into(),
        DragMode::Copy => "Copy".into(),
    }
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let log = self.0.clone();
        let (l1, l2, l3) = (log.clone(), log.clone(), log.clone());
        div()
            .size_full()
            .child(
                div()
                    .id("source")
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w(px(100.))
                    .h(px(40.))
                    .on_click(move |_, _, _| l3.borrow_mut().clicks += 1)
                    .draggable_with(
                        Item(7),
                        |item| div().child(format!("item {}", item.0)).into_any_element(),
                        label,
                        move |ghost, _| l1.borrow_mut().ghost = Some(ghost.clone()),
                    ),
            )
            .child(target("accept", 100., |_| true, log.clone()))
            .child(target("reject", 400., |_| false, l2))
    }
}

fn target(
    name: &'static str,
    left: f32,
    accept: fn(&Item) -> bool,
    log: Rc<RefCell<Log>>,
) -> impl IntoElement {
    div()
        .id(name)
        .absolute()
        .left(px(left))
        .top(px(0.))
        .w(px(100.))
        .h(px(40.))
        .drop_target::<Item>(
            accept,
            move |item, mode, _, _| log.borrow_mut().drops.push((name, item.0, mode)),
            Default::default(),
        )
}

fn setup(cx: &mut TestAppContext) -> (Rc<RefCell<Log>>, &mut VisualTestContext) {
    let log = Rc::new(RefCell::new(Log::default()));
    let (_, cx) = cx.add_window_view({
        let log = log.clone();
        move |_, _| Root(log)
    });
    (log, cx)
}

fn start_drag(cx: &mut VisualTestContext) {
    let none = Modifiers::default();
    cx.simulate_mouse_move(point(px(10.), px(10.)), None, none);
    cx.simulate_mouse_down(point(px(10.), px(10.)), MouseButton::Left, none);
    cx.simulate_mouse_move(point(px(60.), px(10.)), MouseButton::Left, none);
    assert!(cx.update(|_, cx| cx.has_active_drag()));
}

fn alt() -> Modifiers {
    Modifiers {
        alt: true,
        ..Modifiers::default()
    }
}

#[gpui::test]
fn drop_on_accepting_target(cx: &mut TestAppContext) {
    let (log, cx) = setup(cx);
    start_drag(cx);
    cx.simulate_mouse_move(
        point(px(150.), px(10.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(
        point(px(150.), px(10.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    assert_eq!(log.borrow().drops, vec![("accept", 7, DragMode::Move)]);
    assert!(!cx.update(|_, cx| cx.has_active_drag()));
}

#[gpui::test]
fn rejecting_target_gets_no_drop(cx: &mut TestAppContext) {
    let (log, cx) = setup(cx);
    start_drag(cx);
    cx.simulate_mouse_move(
        point(px(450.), px(10.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(
        point(px(450.), px(10.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    assert!(log.borrow().drops.is_empty());
}

#[gpui::test]
fn alt_at_drop_gives_copy(cx: &mut TestAppContext) {
    let (log, cx) = setup(cx);
    start_drag(cx);
    cx.simulate_mouse_move(point(px(150.), px(10.)), MouseButton::Left, alt());
    cx.simulate_mouse_up(point(px(150.), px(10.)), MouseButton::Left, alt());
    assert_eq!(log.borrow().drops, vec![("accept", 7, DragMode::Copy)]);
}

#[gpui::test]
fn chip_label_follows_alt(cx: &mut TestAppContext) {
    let (log, cx) = setup(cx);
    start_drag(cx);
    let ghost = log.borrow().ghost.clone().expect("ghost created");
    assert_eq!(ghost.read_with(cx, |g, _| g.chip_label()), "Swap");
    cx.simulate_modifiers_change(alt());
    next_frame(cx);
    assert_eq!(ghost.read_with(cx, |g, _| g.mode()), DragMode::Copy);
    assert_eq!(ghost.read_with(cx, |g, _| g.chip_label()), "Copy");
    cx.simulate_modifiers_change(Modifiers::default());
    next_frame(cx);
    assert_eq!(ghost.read_with(cx, |g, _| g.chip_label()), "Swap");
}

#[gpui::test]
fn escape_cancels_drag(cx: &mut TestAppContext) {
    let (log, cx) = setup(cx);
    start_drag(cx);
    cx.simulate_keystrokes("escape");
    assert!(!cx.update(|_, cx| cx.has_active_drag()));
    cx.simulate_mouse_move(
        point(px(150.), px(10.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(
        point(px(150.), px(10.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    assert!(log.borrow().drops.is_empty());
}

#[gpui::test]
fn one_pixel_press_is_a_click(cx: &mut TestAppContext) {
    let (log, cx) = setup(cx);
    let none = Modifiers::default();
    cx.simulate_mouse_move(point(px(10.), px(10.)), None, none);
    cx.simulate_mouse_down(point(px(10.), px(10.)), MouseButton::Left, none);
    cx.simulate_mouse_move(point(px(11.), px(10.)), MouseButton::Left, none);
    cx.simulate_mouse_up(point(px(11.), px(10.)), MouseButton::Left, none);
    assert!(log.borrow().ghost.is_none());
    assert_eq!(log.borrow().clicks, 1);
    assert!(log.borrow().drops.is_empty());
}

#[gpui::test]
fn three_pixel_move_drops(cx: &mut TestAppContext) {
    let (log, cx) = setup(cx);
    let none = Modifiers::default();
    cx.simulate_mouse_move(point(px(98.), px(10.)), None, none);
    cx.simulate_mouse_down(point(px(98.), px(10.)), MouseButton::Left, none);
    cx.simulate_mouse_move(point(px(101.), px(10.)), MouseButton::Left, none);
    cx.simulate_mouse_up(point(px(101.), px(10.)), MouseButton::Left, none);
    assert_eq!(log.borrow().drops, vec![("accept", 7, DragMode::Move)]);
}

/// Runs one frame, as the platform would after the modifier event.
fn next_frame(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

struct Bare(Rc<RefCell<Log>>);

impl Render for Bare {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let log = self.0.clone();
        div()
            .size_full()
            .child(div().id("source").w(px(100.)).h(px(40.)).draggable_with(
                Item(1),
                |_| div().child("ghost").into_any_element(),
                |_| "".into(),
                move |ghost, _| log.borrow_mut().ghost = Some(ghost.clone()),
            ))
    }
}

#[gpui::test]
fn empty_chip_label_is_allowed(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(Log::default()));
    let (_, cx) = cx.add_window_view({
        let log = log.clone();
        move |_, _| Bare(log)
    });
    start_drag(cx);
    let ghost = log.borrow().ghost.clone().expect("ghost created");
    assert!(ghost.read_with(cx, |g, _| g.chip_label().is_empty()));
    next_frame(cx);
}
