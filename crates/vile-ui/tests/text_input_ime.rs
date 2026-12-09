//! Dead-key and IME composition tests. They call the `EntityInputHandler`
//! methods exactly as the macOS platform layer does (marked text, commit,
//! UTF-16 ranges).

use std::ops::Range;

use gpui::{Entity, EntityInputHandler, TestAppContext, VisualTestContext};
use vile_ui::text_input::{self, TextInput};

fn setup(cx: &mut TestAppContext) -> (Entity<TextInput>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(text_input::bindings()));
    let (input, cx) = cx.add_window_view(|_, cx| TextInput::new("", cx));
    input.update_in(cx, |input, window, cx| {
        window.focus(&gpui::Focusable::focus_handle(input, cx), cx);
    });
    (input, cx)
}

fn mark(
    input: &Entity<TextInput>,
    cx: &mut VisualTestContext,
    range: Option<Range<usize>>,
    text: &str,
    sel: Option<Range<usize>>,
) {
    input.update_in(cx, |i, w, cx| {
        i.replace_and_mark_text_in_range(range, text, sel, w, cx)
    });
}

fn commit(
    input: &Entity<TextInput>,
    cx: &mut VisualTestContext,
    range: Option<Range<usize>>,
    text: &str,
) {
    input.update_in(cx, |i, w, cx| i.replace_text_in_range(range, text, w, cx));
}

fn marked(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> Option<Range<usize>> {
    input.update_in(cx, |i, w, cx| i.marked_text_range(w, cx))
}

fn text(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> String {
    input.read_with(cx, |i, _| i.text().to_string())
}

#[gpui::test]
fn dead_key_acute(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx);
    mark(&input, cx, None, "´", Some(1..1));
    assert_eq!(text(&input, cx), "´");
    let m = marked(&input, cx);
    assert_eq!(m, Some(0..1));
    commit(&input, cx, m, "á");
    assert_eq!(text(&input, cx), "á");
    assert_eq!(marked(&input, cx), None);
}

#[gpui::test]
fn dead_key_tilde(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx);
    mark(&input, cx, None, "~", Some(1..1));
    let m = marked(&input, cx);
    commit(&input, cx, m, "ñ");
    assert_eq!(text(&input, cx), "ñ");
    assert_eq!(marked(&input, cx), None);
}

#[gpui::test]
fn dead_key_then_non_combining(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx);
    mark(&input, cx, None, "´", Some(1..1));
    let m = marked(&input, cx);
    commit(&input, cx, m, "´x");
    assert_eq!(text(&input, cx), "´x");
    assert_eq!(marked(&input, cx), None);
}

#[gpui::test]
fn dead_key_commit_without_range_uses_marked(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx);
    commit(&input, cx, None, "ab");
    mark(&input, cx, None, "´", Some(1..1));
    commit(&input, cx, None, "á");
    assert_eq!(text(&input, cx), "abá");
}

#[gpui::test]
fn japanese_romaji(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx);
    mark(&input, cx, None, "k", Some(1..1));
    assert_eq!(marked(&input, cx), Some(0..1));
    // Marked range is passed back as None: the handler must reuse it.
    mark(&input, cx, None, "か", Some(1..1));
    assert_eq!(text(&input, cx), "か");
    assert_eq!(marked(&input, cx), Some(0..1));
    mark(&input, cx, None, "かn", Some(2..2));
    assert_eq!(text(&input, cx), "かn");
    assert_eq!(marked(&input, cx), Some(0..2));
    commit(&input, cx, None, "かん");
    assert_eq!(text(&input, cx), "かん");
    assert_eq!(marked(&input, cx), None);
}

#[gpui::test]
fn composition_replaces_selection(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx);
    commit(&input, cx, None, "abc");
    input.update_in(cx, |i, w, cx| i.set_selected_text_range(1..2, w, cx));
    mark(&input, cx, None, "´", Some(1..1));
    assert_eq!(text(&input, cx), "a´c");
    let m = marked(&input, cx);
    assert_eq!(m, Some(1..2));
    commit(&input, cx, m, "é");
    assert_eq!(text(&input, cx), "aéc");
}

#[gpui::test]
fn emoji_backspace_removes_grapheme(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx);
    commit(&input, cx, None, "a👍🏽");
    assert_eq!(text(&input, cx), "a👍🏽");
    cx.simulate_keystrokes("backspace");
    assert_eq!(text(&input, cx), "a");
}

#[gpui::test]
fn utf16_ranges_after_surrogate_pair(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx);
    commit(&input, cx, None, "😀");
    assert_eq!(
        input.update_in(cx, |i, w, cx| i.text_length_utf16(w, cx)),
        Some(2)
    );
    let sel = input.update_in(cx, |i, w, cx| i.selected_text_range(false, w, cx));
    assert_eq!(sel.map(|s| s.range), Some(2..2));
    mark(&input, cx, Some(2..2), "´", Some(1..1));
    assert_eq!(marked(&input, cx), Some(2..3));
    let mut actual = None;
    let s = input.update_in(cx, |i, w, cx| i.text_for_range(2..3, &mut actual, w, cx));
    assert_eq!(s.as_deref(), Some("´"));
    assert_eq!(actual, Some(2..3));
    let s = input.update_in(cx, |i, w, cx| i.text_for_range(0..2, &mut actual, w, cx));
    assert_eq!(s.as_deref(), Some("😀"));
    commit(&input, cx, Some(2..3), "é");
    assert_eq!(text(&input, cx), "😀é");
    assert_eq!(marked(&input, cx), None);
}
