//! Job tests. The worker side is deterministic: a manual spawner stores the
//! thread body and the test runs it when it chooses (no real threads, no
//! scheduler parking). One test uses a real thread via `thread_spawner`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{AppContext, Context, TestAppContext};
use vile_ui::jobs::{Latest, Pending, spawn_job, spawn_job_with};

type Body = Box<dyn FnOnce() + Send>;
type Slot = Rc<RefCell<Option<Body>>>;

fn manual(slot: &Slot) -> impl FnOnce(&str, Body) + use<> {
    let slot = slot.clone();
    move |_, body| *slot.borrow_mut() = Some(body)
}

#[derive(Default)]
struct Model {
    progress: Vec<u32>,
    done: Vec<&'static str>,
    pending: Pending,
    latest: Latest<&'static str>,
}

#[gpui::test]
fn progress_in_order_and_result_once(cx: &mut TestAppContext) {
    let m = cx.new(|_| Model::default());
    let slot: Slot = Default::default();
    let sp = manual(&slot);
    m.update(cx, |_, cx| {
        spawn_job_with(
            cx,
            "t",
            sp,
            |r, _| {
                for i in 0..3 {
                    r.report(i);
                }
                "ok"
            },
            |m: &mut Model, p, _| m.progress.push(p),
            |m, r, _| m.done.push(r),
        );
    });
    cx.run_until_parked();
    assert!(m.read_with(cx, |m, _| m.progress.is_empty()));
    (slot.borrow_mut().take().unwrap())();
    cx.run_until_parked();
    m.read_with(cx, |m, _| {
        assert_eq!(m.progress, [0, 1, 2]);
        assert_eq!(m.done, ["ok"]);
    });
}

#[gpui::test]
fn real_thread_delivers(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let m = cx.new(|_| Model::default());
    m.update(cx, |_, cx| {
        spawn_job(
            cx,
            "vile-test",
            |r, _| {
                r.report(7);
                "ok"
            },
            |m: &mut Model, p, _| m.progress.push(p),
            |m, r, _| m.done.push(r),
        );
    });
    for _ in 0..200 {
        cx.run_until_parked();
        if !m.read_with(cx, |m, _| m.done.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    m.read_with(cx, |m, _| {
        assert_eq!(m.progress, [7]);
        assert_eq!(m.done, ["ok"]);
    });
}

#[gpui::test]
fn dropped_entity_does_not_panic(cx: &mut TestAppContext) {
    let m = cx.new(|_| Model::default());
    let slot: Slot = Default::default();
    let sp = manual(&slot);
    let ran = Rc::new(RefCell::new(false));
    let ran2 = ran.clone();
    m.update(cx, |_, cx| {
        spawn_job_with(
            cx,
            "t",
            sp,
            move |r, _| {
                r.report(1);
                "ok"
            },
            |m: &mut Model, p, _| m.progress.push(p),
            |m, r, _| m.done.push(r),
        );
    });
    drop(m);
    cx.run_until_parked();
    (slot.borrow_mut().take().unwrap())();
    cx.run_until_parked();
    *ran2.borrow_mut() = true;
    assert!(*ran.borrow());
}

#[gpui::test]
fn cancel_sets_token(cx: &mut TestAppContext) {
    let m = cx.new(|_| Model::default());
    let slot: Slot = Default::default();
    let sp = manual(&slot);
    let seen = Rc::new(RefCell::new(None));
    let seen_w = std::sync::Arc::new(std::sync::Mutex::new(None));
    let seen_w2 = seen_w.clone();
    let handle = m.update(cx, |_, cx| {
        spawn_job_with(
            cx,
            "t",
            sp,
            move |_, tok| {
                *seen_w2.lock().unwrap() = Some(tok.is_cancelled());
                "x"
            },
            |_: &mut Model, _: u32, _| {},
            |m, r, _| m.done.push(r),
        )
    });
    assert!(!handle.is_cancelled());
    handle.cancel();
    (slot.borrow_mut().take().unwrap())();
    cx.run_until_parked();
    *seen.borrow_mut() = *seen_w.lock().unwrap();
    assert_eq!(*seen.borrow(), Some(true));
    // The job ignored the token, so its result still arrives.
    assert_eq!(m.read_with(cx, |m, _| m.done.clone()), ["x"]);
}

#[gpui::test]
fn latest_discards_superseded(cx: &mut TestAppContext) {
    let m = cx.new(|_| Model::default());
    let (s1, s2): (Slot, Slot) = Default::default();
    let (sp1, sp2) = (manual(&s1), manual(&s2));
    m.update(cx, |model, cx: &mut Context<Model>| {
        let mut latest = std::mem::take(&mut model.latest);
        let first = latest.spawn_with(
            cx,
            "k",
            "a",
            sp1,
            |r, _| {
                r.report(1);
                "old"
            },
            |m: &mut Model, p, _| m.progress.push(p),
            |m, r, _| m.done.push(r),
        );
        latest.spawn_with(
            cx,
            "k",
            "b",
            sp2,
            |r, _| {
                r.report(2);
                "new"
            },
            |m: &mut Model, p, _| m.progress.push(p),
            |m, r, _| m.done.push(r),
        );
        assert!(first.is_cancelled());
        assert!(latest.is_pending(&"k"));
        model.latest = latest;
    });
    (s1.borrow_mut().take().unwrap())();
    (s2.borrow_mut().take().unwrap())();
    cx.run_until_parked();
    m.read_with(cx, |m, _| {
        assert_eq!(m.progress, [2]);
        assert_eq!(m.done, ["new"]);
        assert!(!m.latest.is_pending(&"k"));
    });
}

#[gpui::test]
fn pending_stays_false_for_fast_job(cx: &mut TestAppContext) {
    let m = cx.new(|_| Model::default());
    let id = m.update(cx, |m, cx| m.pending.start(cx));
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    assert!(!m.read_with(cx, |m, _| m.pending.is_pending()));
    assert!(m.update(cx, |m, cx| m.pending.finish(id, cx)));
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert!(!m.read_with(cx, |m, _| m.pending.is_pending()));
}

#[gpui::test]
fn pending_turns_on_after_delay_and_clears(cx: &mut TestAppContext) {
    let m = cx.new(|_| Model::default());
    let id = m.update(cx, |m, cx| m.pending.start(cx));
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    assert!(m.read_with(cx, |m, _| m.pending.is_pending()));
    let stale = m.update(cx, |m, cx| {
        let newer = m.pending.start(cx);
        (newer, m.pending.finish(id, cx))
    });
    assert!(!stale.1, "older id is stale");
    assert!(m.update(cx, |m, cx| m.pending.finish(stale.0, cx)));
    assert!(!m.read_with(cx, |m, _| m.pending.is_pending()));
}
