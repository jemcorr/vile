//! Virtual list and grid behaviour.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Entity, IntoElement, Modifiers, ParentElement, TestAppContext, VisualTestContext, div, point,
    px,
};
use vile_ui::list::{Columns, RowKind, VirtualGrid, VirtualList};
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

fn press(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
}

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init_theme(
            cx,
            theme(Appearance::Light),
            theme(Appearance::Dark),
            ThemeMode::Light,
        )
    });
}

/// Rows: 0 heading, 1 item, 2 item, 3 disabled, 4 item, 5 heading, 6 item.
fn list(
    cx: &mut TestAppContext,
    count: usize,
) -> (Entity<VirtualList>, Log, &mut VisualTestContext) {
    init(cx);
    let log: Log = Rc::default();
    let (l1, l2, l3) = (log.clone(), log.clone(), log.clone());
    let (list, cx) = cx.add_window_view(|_, cx| {
        VirtualList::new(
            "l",
            |ix, _, _| div().child(format!("row {ix}")).into_any_element(),
            cx,
        )
        .count(count)
        .row_height(px(20.))
        .kind(|ix| {
            if ix == 0 || ix == 5 {
                RowKind::Heading
            } else {
                RowKind::Item
            }
        })
        .is_disabled(|ix| ix == 3)
        .on_navigate(move |ix, _, _| l1.borrow_mut().push(format!("nav {ix}")))
        .on_activate(move |ix, _, _| l2.borrow_mut().push(format!("act {ix}")))
        .on_select(move |ix, m, _, _| {
            l3.borrow_mut()
                .push(format!("sel {ix} shift={} cmd={}", m.shift, m.platform))
        })
    });
    list.update_in(cx, |l, window, cx| {
        window.focus(&gpui::Focusable::focus_handle(l, cx), cx);
    });
    (list, log, cx)
}

fn active(l: &Entity<VirtualList>, cx: &mut VisualTestContext) -> Option<usize> {
    l.read_with(cx, |l, _| l.active())
}

#[gpui::test]
fn up_down_skip_heading_and_disabled(cx: &mut TestAppContext) {
    let (l, log, cx) = list(cx, 7);
    for want in [1, 2, 4, 6, 6] {
        press(cx, "down");
        assert_eq!(active(&l, cx), Some(want));
    }
    for want in [4, 2, 1, 1] {
        press(cx, "up");
        assert_eq!(active(&l, cx), Some(want));
    }
    assert_eq!(log.borrow().first().map(String::as_str), Some("nav 1"));
    // A move that does not change the index reports nothing new.
    assert_eq!(log.borrow().iter().filter(|e| *e == "nav 6").count(), 1);
}

#[gpui::test]
fn home_end(cx: &mut TestAppContext) {
    let (l, _, cx) = list(cx, 7);
    press(cx, "end");
    assert_eq!(active(&l, cx), Some(6));
    press(cx, "home");
    assert_eq!(active(&l, cx), Some(1));
}

#[gpui::test]
fn page_keys_land_on_items(cx: &mut TestAppContext) {
    let (l, _, cx) = list(cx, 1000);
    press(cx, "down");
    press(cx, "pagedown");
    let a = active(&l, cx).unwrap();
    assert!(a > 5, "page down moved to {a}");
    press(cx, "pageup");
    assert_eq!(active(&l, cx), Some(1));
}

#[gpui::test]
fn enter_activates_active_index(cx: &mut TestAppContext) {
    let (_, log, cx) = list(cx, 7);
    press(cx, "enter");
    assert!(log.borrow().is_empty(), "no active index yet");
    press(cx, "down");
    press(cx, "down");
    press(cx, "enter");
    assert_eq!(log.borrow().last().map(String::as_str), Some("act 2"));
}

#[gpui::test]
fn clicks_report_modifiers(cx: &mut TestAppContext) {
    let (_, log, cx) = list(cx, 7);
    let at = |row: f32| point(px(30.), px(row * 20. + 10.));
    cx.simulate_click(at(2.), Modifiers::shift());
    cx.simulate_click(at(4.), Modifiers::command());
    cx.simulate_click(at(1.), Modifiers::none());
    // Disabled row and heading ignore clicks.
    cx.simulate_click(at(3.), Modifiers::none());
    cx.simulate_click(at(0.), Modifiers::none());
    assert_eq!(
        *log.borrow(),
        vec![
            "sel 2 shift=true cmd=false".to_string(),
            "sel 4 shift=false cmd=true".to_string(),
            "sel 1 shift=false cmd=false".to_string(),
        ]
    );
}

#[gpui::test]
fn scroll_to_reveal_moves_the_viewport(cx: &mut TestAppContext) {
    let (l, _, cx) = list(cx, 1000);
    cx.simulate_resize(gpui::size(px(400.), px(300.)));
    l.update(cx, |l, cx| l.scroll_to_reveal(500, cx));
    cx.run_until_parked();
    let handle = l.read_with(cx, |l, _| l.scroll_handle().clone());
    let offset = handle.0.borrow().base_handle.offset();
    assert!(offset.y < px(0.), "offset {offset:?}");
    // Rows are 20px, so the first visible row is -offset / 20. The viewport height comes from the laid-out handle.
    // `item` is the viewport; the row height is contents / count.
    let row = handle
        .0
        .borrow()
        .last_item_size
        .expect("laid out")
        .contents
        .height
        / 1000.;
    assert_eq!(row, px(20.));
    let top = (-offset.y / row) as usize;
    let visible = (handle.0.borrow().base_handle.bounds().size.height / px(20.)) as usize;
    assert!(
        visible > 0 && top <= 500 && 500 < top + visible,
        "top {top} visible {visible}"
    );
}

fn grid(cx: &mut TestAppContext) -> (Entity<VirtualGrid>, &mut VisualTestContext) {
    init(cx);
    let (grid, cx) = cx.add_window_view(|_, cx| {
        VirtualGrid::new(
            "g",
            |ix, _, _| div().child(format!("c{ix}")).into_any_element(),
            cx,
        )
        .count(30)
        .columns(Columns::Fixed(4))
        .row_height(px(20.))
    });
    grid.update_in(cx, |g, window, cx| {
        window.focus(&gpui::Focusable::focus_handle(g, cx), cx);
    });
    (grid, cx)
}

#[gpui::test]
fn grid_arrows_move_by_one_and_by_columns(cx: &mut TestAppContext) {
    let (g, cx) = grid(cx);
    let at = |cx: &mut VisualTestContext| g.read_with(cx, |g, _| g.active());
    press(cx, "down");
    assert_eq!(at(cx), Some(0));
    press(cx, "right");
    assert_eq!(at(cx), Some(1));
    press(cx, "down");
    assert_eq!(at(cx), Some(5));
    press(cx, "left");
    assert_eq!(at(cx), Some(4));
    press(cx, "up");
    assert_eq!(at(cx), Some(0));
    press(cx, "up");
    assert_eq!(at(cx), Some(0));
    press(cx, "end");
    assert_eq!(at(cx), Some(29));
    press(cx, "home");
    assert_eq!(at(cx), Some(0));
}

#[gpui::test]
fn grid_min_width_computes_columns(cx: &mut TestAppContext) {
    init(cx);
    let (g, cx) = cx.add_window_view(|_, cx| {
        VirtualGrid::new(
            "g",
            |ix, _, _| div().child(format!("c{ix}")).into_any_element(),
            cx,
        )
        .count(100)
        .columns(Columns::MinWidth(px(100.)))
    });
    cx.run_until_parked();
    let cols = g.read_with(cx, |g, _| g.column_count());
    assert!(cols > 1, "columns {cols}");
}
