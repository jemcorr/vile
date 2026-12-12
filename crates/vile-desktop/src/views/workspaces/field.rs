//! Shared keycap field control for feature workspaces (`Field.svelte`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, ElementId, FocusHandle, FontWeight, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Role, SharedString, StatefulInteractiveElement,
    Styled, Toggled, Window, div, prelude::*, px,
};
use vile_app_core::changes::short_label;
use vile_app_core::style::{KeycapKind, keycap_kind};
use vile_session::dto::{KeycodeView, ViewModel};
use vile_ui::dnd::DropTargetExt;
use vile_ui::theme::{ActiveTheme, ThemeColors};
use vile_ui::tooltip::Tooltip;

use super::super::picker::TileDrag;

/// Returns whether the diff contains an edit at `path`.
pub fn diff_has_field(view: Option<&ViewModel>, path: &str) -> bool {
    let Some(v) = view else {
        return false;
    };
    if v.diff.iter().any(|d| d.field.as_deref() == Some(path)) {
        return true;
    }
    if let Some(rest) = path.strip_prefix("encoder_layout[") {
        let nums: Vec<usize> = rest
            .split('[')
            .filter_map(|p| p.split(']').next()?.parse().ok())
            .collect();
        if nums.len() == 3 {
            let dir = if nums[2] == 0 { "ccw" } else { "cw" };
            return v.diff.iter().any(|d| {
                d.section == "encoder"
                    && d.layer == Some(nums[0])
                    && d.index == Some(nums[1])
                    && d.field.as_deref() == Some(dir)
            });
        }
    }
    false
}

/// Small 6px dot used to mark modified slots and fields.
pub fn changed_dot(color: Hsla, size: f32) -> gpui::Div {
    div().w(px(size)).h(px(size)).rounded_full().bg(color)
}

/// Resolves the board keycap fill color for a keycode view.
pub fn keycap_bg(c: &ThemeColors, key: Option<&KeycodeView>) -> Hsla {
    let Some(k) = key else {
        return c.key_no;
    };
    match keycap_kind(k.code, &k.category) {
        KeycapKind::Basic => c.key_basic,
        KeycapKind::Modifier => c.key_modifier,
        KeycapKind::Mods => c.key_mods,
        KeycapKind::ModTap => c.key_mod_tap,
        KeycapKind::LayerTap => c.key_layer_tap,
        KeycapKind::LayerMod => c.key_layer_mod,
        KeycapKind::Layer => c.key_layer,
        KeycapKind::OneShotMod => c.key_one_shot_mod,
        KeycapKind::TapDance => c.key_tap_dance,
        KeycapKind::Macro => c.key_macro,
        KeycapKind::User => c.key_user,
        KeycapKind::Mouse => c.key_mouse,
        KeycapKind::Media => c.key_media,
        KeycapKind::No => c.key_no,
        KeycapKind::Trns => c.key_trns,
        KeycapKind::Other => c.key_other,
    }
}

/// Zero-argument UI callback for keycap field interactions.
pub type FieldAction = Rc<dyn Fn(&mut Window, &mut App)>;
/// Keycode wire-name drop callback for keycap fields.
pub type DropWireAction = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Square keycap size (`60px` standard feature field, `46px` inside macro key rows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FieldSize {
    #[default]
    Md,
    Sm,
}

/// Inputs required to render one keycap [`render_field`] control.
pub struct FieldProps {
    pub id: String,
    pub path: String,
    pub label: Option<String>,
    pub aria_label: String,
    pub key: Option<KeycodeView>,
    pub previous_key: Option<KeycodeView>,
    pub active: bool,
    pub changed: bool,
    pub size: FieldSize,
    pub hint: Option<String>,
    pub focus_handle: FocusHandle,
    pub on_select: FieldAction,
    pub on_edit: FieldAction,
    pub on_clear: FieldAction,
    pub on_drop_wire: DropWireAction,
}

/// Renders one clickable, droppable feature keycode field (`Field.svelte` + `Keycap.svelte`).
pub fn render_field(props: FieldProps, _window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (c, m) = (&theme.colors, &theme.metrics);
    let sm = props.size == FieldSize::Sm;
    let box_size = if sm { px(46.) } else { px(60.) };
    let caption_w = if sm { px(60.) } else { px(88.) };
    let empty = props.key.as_ref().is_none_or(|k| k.code == 0);
    let primary_text = match &props.key {
        Some(k) if k.code != 0 => k.label.replace('\n', " "),
        _ => "No key".into(),
    };
    let mut tooltip_text = match &props.key {
        Some(k) => format!("{}\n{}", k.tooltip, k.wire),
        None => "Click to assign a keycode".into(),
    };
    if props.changed
        && let Some(previous) = props.previous_key.as_ref()
    {
        tooltip_text.push_str(&format!("\nWas {}", short_label(Some(previous))));
    }
    let bg = keycap_bg(c, props.key.as_ref());
    let full_aria = format!("{}: {}", props.aria_label, primary_text);

    let on_select = props.on_select.clone();
    let on_edit = props.on_edit.clone();
    let on_clear = props.on_clear.clone();
    let on_drop = props.on_drop_wire.clone();
    let focus = props.focus_handle.clone();
    let active = props.active;
    let focus_ring = c.focus_ring;
    let drop_ring = c.accent;

    let mut legend = div()
        .w_full()
        .h_full()
        .px(px(4.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .overflow_hidden();
    if !empty && let Some(k) = &props.key {
        let hold = matches!(
            keycap_kind(k.code, &k.category),
            KeycapKind::ModTap | KeycapKind::LayerTap
        );
        let mut lines: Vec<&str> = k.label.split('\n').collect();
        if hold {
            lines.reverse();
        }
        for (li, line) in lines.into_iter().enumerate() {
            let is_hold = hold && li == 0;
            let text_sz = if is_hold {
                px(10.)
            } else if sm || line.chars().count() > 4 {
                px(12.)
            } else {
                px(15.)
            };
            let line_h = if is_hold {
                px(11.)
            } else if sm {
                px(13.)
            } else {
                px(16.)
            };
            let color = if is_hold { c.text_muted } else { c.key_text };
            legend = legend.child(
                div()
                    .max_w_full()
                    .text_center()
                    .text_size(text_sz)
                    .line_height(line_h)
                    .text_color(color)
                    .child(line.to_string()),
            );
        }
    }

    let mut keycap = div()
        .id(ElementId::Name(SharedString::from(props.id.clone())))
        .debug_selector({
            let path = props.path.clone();
            move || format!("field-{path}")
        })
        .role(Role::Button)
        .aria_label(full_aria)
        .track_focus(&focus)
        .relative()
        .flex_none()
        .size(box_size)
        .rounded(px(7.))
        .bg(bg)
        .when(active, |d| d.border_2().border_color(c.accent))
        .when(!active, |d| d.border_1().border_color(c.key_border))
        .when(empty, |d| d.opacity(0.4))
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s
            } else {
                s.border_color(c.border_strong)
            }
        })
        .focus_visible(move |s| s.border_color(focus_ring))
        .tooltip(Tooltip::text(tooltip_text))
        .child(legend)
        .on_click({
            let focus = focus.clone();
            let on_select = on_select.clone();
            let on_edit = on_edit.clone();
            move |e, window, cx| {
                cx.stop_propagation();
                if !e.is_keyboard() {
                    window.focus(&focus, cx);
                    on_select(window, cx);
                    if e.click_count() == 2 {
                        on_edit(window, cx);
                    }
                }
            }
        })
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            if e.keystroke.modifiers.modified() {
                return;
            }
            let key = e.keystroke.key.as_str();
            if key == "enter" || key == "space" {
                cx.stop_propagation();
                if active {
                    on_edit(window, cx);
                } else {
                    on_select(window, cx);
                }
            } else if (key == "backspace" || key == "delete") && active {
                cx.stop_propagation();
                on_clear(window, cx);
            }
        })
        .drop_target::<TileDrag>(
            |_| true,
            move |drag, _, window, cx| {
                on_drop(drag.wire.clone(), window, cx);
            },
            gpui::StyleRefinement::default()
                .border_2()
                .border_color(drop_ring)
                .rounded(px(7.)),
        );

    if props.changed {
        keycap = keycap.child(
            changed_dot(c.warning, 5.)
                .absolute()
                .top(px(4.))
                .right(px(4.)),
        );
    }

    let mut wrapper = div().flex().flex_col().items_center().gap(m.space_1);
    wrapper = wrapper.child(keycap);
    if let Some(label) = props.label {
        wrapper = wrapper.child(
            div()
                .w(caption_w)
                .truncate()
                .text_center()
                .text_size(px(if sm { 11. } else { 12. }))
                .text_color(c.text_muted)
                .child(label),
        );
    }
    if let Some(hint) = props.hint {
        wrapper = wrapper.child(
            div()
                .w(caption_w)
                .text_center()
                .text_size(m.font_size_xs)
                .text_color(c.text_muted)
                .child(hint),
        );
    }
    wrapper.into_any_element()
}

/// Renders an encoder/plain horizontal row (`<Field plain />` in `Field.svelte`).
pub fn render_plain_field(props: FieldProps, _window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (c, m) = (&theme.colors, &theme.metrics);
    let empty = props.key.as_ref().is_none_or(|k| k.code == 0);
    let value_text = match &props.key {
        Some(k) if !k.label.is_empty() => k.label.replace('\n', " "),
        Some(k) if !k.description.is_empty() => k.description.clone(),
        _ => "No key".into(),
    };
    let mut tooltip_text = match &props.key {
        Some(k) => format!("{}\n{}", k.tooltip, k.wire),
        None => props.path.clone(),
    };
    if props.changed
        && let Some(previous) = props.previous_key.as_ref()
    {
        tooltip_text.push_str(&format!("\nWas {}", short_label(Some(previous))));
    }
    let label_text = props.label.unwrap_or_default();
    let full_aria = format!("{}: {}", props.aria_label, value_text);

    let on_select = props.on_select.clone();
    let on_edit = props.on_edit.clone();
    let on_clear = props.on_clear.clone();
    let on_drop = props.on_drop_wire.clone();
    let focus = props.focus_handle.clone();
    let active = props.active;
    let focus_ring = c.focus_ring;
    let drop_ring = c.accent;

    div()
        .id(ElementId::Name(SharedString::from(props.id)))
        .debug_selector({
            let path = props.path;
            move || format!("field-{path}")
        })
        .role(Role::Button)
        .aria_label(full_aria)
        .track_focus(&focus)
        .flex()
        .flex_row()
        .items_center()
        .gap(m.space_2)
        .min_h(px(37.))
        .px(m.space_2)
        .py(m.space_2)
        .rounded(m.radius_control)
        .border_1()
        .border_color(if active { c.accent } else { c.border_strong })
        .bg(if active { c.selection } else { c.control })
        .cursor_pointer()
        .hover(move |s| s.bg(if active { c.selection } else { c.control_hover }))
        .focus_visible(move |s| s.border_color(focus_ring))
        .tooltip(Tooltip::text(tooltip_text))
        .child(
            div()
                .text_size(m.font_size_md)
                .text_color(c.text_muted)
                .child(label_text),
        )
        .when(props.changed, |d| {
            d.child(changed_dot(c.changed_marker, 4.))
        })
        .child(
            div()
                .ml_auto()
                .text_size(px(13.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(if empty { c.text_muted } else { c.text })
                .child(value_text),
        )
        .on_click({
            let focus = focus.clone();
            let on_select = on_select.clone();
            let on_edit = on_edit.clone();
            move |e, window, cx| {
                cx.stop_propagation();
                if !e.is_keyboard() {
                    window.focus(&focus, cx);
                    on_select(window, cx);
                    if e.click_count() == 2 {
                        on_edit(window, cx);
                    }
                }
            }
        })
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            if e.keystroke.modifiers.modified() {
                return;
            }
            let key = e.keystroke.key.as_str();
            if key == "enter" || key == "space" {
                cx.stop_propagation();
                if active {
                    on_edit(window, cx);
                } else {
                    on_select(window, cx);
                }
            } else if (key == "backspace" || key == "delete") && active {
                cx.stop_propagation();
                on_clear(window, cx);
            }
        })
        .drop_target::<TileDrag>(
            |_| true,
            move |drag, _, window, cx| {
                on_drop(drag.wire.clone(), window, cx);
            },
            gpui::StyleRefinement::default()
                .border_2()
                .border_color(drop_ring)
                .rounded(m.radius_control),
        )
        .into_any_element()
}

/// Aligns two standard keycaps and their captions around a directional arrow.
pub(super) fn keycode_pair(from: AnyElement, to: AnyElement, cx: &App) -> Div {
    let (c, m) = (&cx.theme().colors, &cx.theme().metrics);
    div()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(m.space_3)
        .child(div().w(px(60.)).flex_none().child(from))
        .child(
            div()
                .mt(px(18.))
                .text_size(px(18.))
                .line_height(px(24.))
                .text_color(c.text_muted)
                .child("→"),
        )
        .child(div().w(px(60.)).flex_none().child(to))
}

/// Groups modifier, layer, or option controls under a labeled divider.
pub(super) fn toggle_group(title: &'static str, controls: Div, cx: &App) -> Div {
    let (c, m) = (&cx.theme().colors, &cx.theme().metrics);
    div()
        .flex()
        .flex_col()
        .gap(m.space_2)
        .child(
            div()
                .flex()
                .items_center()
                .gap(m.space_2)
                .text_size(m.font_size_sm)
                .line_height(px(15.))
                .font_weight(FontWeight(550.))
                .text_color(c.text_muted)
                .child(title)
                .child(div().flex_1().h(px(1.)).bg(c.border)),
        )
        .child(controls)
}

/// Places the chips and option switches side by side when the card has room.
pub(super) fn toggle_columns(chips: Div, options: Div, cx: &App) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(cx.theme().metrics.space_5)
        .child(chips.flex_basis(px(220.)).flex_grow_1().min_w_0())
        .child(options.flex_basis(px(220.)).flex_grow_1().min_w_0())
}

/// Renders a layer or modifier chip with checkbox semantics and keyboard activation.
pub fn checkbox_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let theme = cx.theme();
    let (c, m) = (&theme.colors, &theme.metrics);
    let label = label.into();
    div()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(label.clone())
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .focusable()
        .tab_stop(true)
        .focus_visible(|s| s.border_color(c.focus_ring))
        .flex()
        .items_center()
        .justify_center()
        .min_w_0()
        .min_h(px(29.))
        .px(m.space_1)
        .py(m.space_1)
        .rounded(px(6.))
        .border_1()
        .border_color(if on { c.accent } else { c.border_strong })
        .bg(if on { c.selection } else { c.control })
        .cursor_pointer()
        .hover(|s| {
            s.bg(if on {
                c.selection_hover
            } else {
                c.control_hover
            })
            .text_color(c.text)
        })
        .text_center()
        .text_size(m.font_size_sm)
        .line_height(px(14.))
        .text_color(if on { c.text } else { c.text_muted })
        .child(label)
}

/// Renders one clickable vertical option switch row matching `canvas.css` `.override-options`.
#[allow(clippy::too_many_arguments)]
pub fn option_switch_row(
    id: ElementId,
    selector: &'static str,
    track_selector: Option<&'static str>,
    label: &'static str,
    tooltip: &'static str,
    on: bool,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let (c, m) = (&theme.colors, &theme.metrics);
    let mut track = div()
        .relative()
        .flex_none()
        .w(px(27.))
        .h(px(16.))
        .rounded(px(10.))
        .border_1()
        .border_color(if on { c.accent } else { c.border_strong })
        .bg(if on { c.selection } else { c.control })
        .child(
            div()
                .absolute()
                .top(px(2.))
                .left(if on { px(13.) } else { px(2.) })
                .size(px(10.))
                .rounded_full()
                .bg(if on { c.text } else { c.text_muted }),
        );
    if let Some(sel) = track_selector {
        track = track.debug_selector(move || sel.into());
    }
    div()
        .id(id)
        .debug_selector(move || selector.into())
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .focusable()
        .tab_stop(true)
        .focus_visible(|s| s.border_color(c.focus_ring))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(m.space_3)
        .min_h(px(32.))
        .mx(-m.space_2)
        .px(m.space_2 - px(1.))
        .py(m.space_2 - px(1.))
        .rounded(px(6.))
        .border_1()
        .border_color(gpui::transparent_black())
        .cursor_pointer()
        .hover(|s| s.bg(c.control_hover))
        .when(!tooltip.is_empty(), |d| d.tooltip(Tooltip::text(tooltip)))
        .child(
            div()
                .min_w_0()
                .text_size(m.font_size_sm)
                .line_height(px(14.))
                .text_color(c.text)
                .child(label),
        )
        .child(track)
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            on_toggle(w, cx);
        })
        .into_any_element()
}
