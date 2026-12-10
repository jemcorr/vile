//! Events, limits, range clamping and undo/redo of `TextInput`.
#![allow(clippy::reversed_empty_ranges)] // reversed ranges are the point of these tests

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Entity, EntityInputHandler, TestAppContext, VisualTestContext};
use vile_ui::text_input::{self, TextInput, TextInputEvent};

type Events = Rc<RefCell<Vec<TextInputEvent>>>;

const PASTE: &str = if cfg!(target_os = "macos") {
    "cmd-v"
} else {
    "ctrl-v"
};
const UNDO: &str = if cfg!(target_os = "macos") {
    "cmd-z"
} else {
    "ctrl-z"
};
const REDO: &str = if cfg!(target_os = "macos") {
    "cmd-shift-z"
} else {
    "ctrl-shift-z"
};

fn setup(
    cx: &mut TestAppContext,
    build: impl FnOnce(TextInput) -> TextInput + 'static,
) -> (Entity<TextInput>, Events, &mut VisualTestContext) {
    cx.update(text_input::bind_keys);
    let (input, cx) = cx.add_window_view(|_, cx| build(TextInput::new("", cx)));
    input.update_in(cx, |input, window, cx| {
        window.focus(&gpui::Focusable::focus_handle(input, cx), cx);
    });
    let events: Events = Rc::default();
    let sink = events.clone();
    cx.update(|_, cx| {
        cx.subscribe(&input, move |_, e: &TextInputEvent, _| {
            sink.borrow_mut().push(e.clone())
        })
        .detach();
    });
    (input, events, cx)
}

fn type_str(input: &Entity<TextInput>, cx: &mut VisualTestContext, s: &str) {
    for ch in s.chars() {
        let t = ch.to_string();
        input.update_in(cx, |i, w, cx| i.replace_text_in_range(None, &t, w, cx));
    }
}

fn text(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> String {
    input.read_with(cx, |i, _| i.text().to_string())
}

#[gpui::test]
fn changed_fires_on_typing(cx: &mut TestAppContext) {
    let (input, events, cx) = setup(cx, |i| i);
    type_str(&input, cx, "ab");
    assert_eq!(
        *events.borrow(),
        vec![
            TextInputEvent::Changed("a".into()),
            TextInputEvent::Changed("ab".into())
        ]
    );
}

#[gpui::test]
fn enter_submits_and_escape_cancels(cx: &mut TestAppContext) {
    let (input, events, cx) = setup(cx, |i| i);
    type_str(&input, cx, "hi");
    events.borrow_mut().clear();
    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes("escape");
    assert_eq!(
        *events.borrow(),
        vec![
            TextInputEvent::Submitted("hi".into()),
            TextInputEvent::Cancelled
        ]
    );
}

#[gpui::test]
fn max_length_truncates_paste(cx: &mut TestAppContext) {
    let (input, events, cx) = setup(cx, |i| i.max_len(5));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("abcdefgh".into()));
    cx.simulate_keystrokes(PASTE);
    assert_eq!(text(&input, cx), "abcde");
    events.borrow_mut().clear();
    type_str(&input, cx, "x");
    assert_eq!(text(&input, cx), "abcde");
    assert!(events.borrow().is_empty());
}

#[gpui::test]
fn max_length_counts_graphemes(cx: &mut TestAppContext) {
    let (input, _events, cx) = setup(cx, |i| i.max_len(2));
    input.update_in(cx, |i, w, cx| {
        i.replace_text_in_range(None, "e\u{301}xyz", w, cx)
    });
    assert_eq!(text(&input, cx), "e\u{301}x");
}

#[gpui::test]
fn out_of_range_and_reversed_ranges_do_not_panic(cx: &mut TestAppContext) {
    let (input, _events, cx) = setup(cx, |i| i.initial_text("héllo😀"));
    input.update_in(cx, |i, w, cx| {
        let mut actual = None;
        assert!(i.text_for_range(100..200, &mut actual, w, cx).is_some());
        assert_eq!(
            i.text_for_range(4..1, &mut actual, w, cx).as_deref(),
            Some("éll")
        );
        i.set_selected_text_range(50..2, w, cx);
        i.selected_text_range(false, w, cx);
        i.bounds_for_range(9..0, Default::default(), w, cx);
        i.replace_and_mark_text_in_range(Some(90..80), "ab", Some(5..1), w, cx);
        i.replace_text_in_range(Some(70..3), "z", w, cx);
        i.replace_text_in_range(Some(1..1000), "!", w, cx);
    });
    assert_eq!(text(&input, cx), "h!");
}

#[gpui::test]
fn undo_and_redo_typing_run(cx: &mut TestAppContext) {
    let (input, _events, cx) = setup(cx, |i| i);
    type_str(&input, cx, "abc");
    cx.simulate_keystrokes(UNDO);
    assert_eq!(text(&input, cx), "");
    cx.simulate_keystrokes(REDO);
    assert_eq!(text(&input, cx), "abc");
}

#[gpui::test]
fn ime_composition_is_one_undo_step(cx: &mut TestAppContext) {
    let (input, _events, cx) = setup(cx, |i| i);
    type_str(&input, cx, "a");
    input.update_in(cx, |i, w, cx| {
        i.replace_and_mark_text_in_range(None, "に", Some(1..1), w, cx);
        i.replace_and_mark_text_in_range(None, "にほ", Some(2..2), w, cx);
        let m = i.marked_text_range(w, cx);
        i.replace_text_in_range(m, "日本", w, cx);
    });
    assert_eq!(text(&input, cx), "a日本");
    cx.simulate_keystrokes(UNDO);
    assert_eq!(text(&input, cx), "a");
    cx.simulate_keystrokes(UNDO);
    assert_eq!(text(&input, cx), "");
}
