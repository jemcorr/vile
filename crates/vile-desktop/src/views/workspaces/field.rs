//! Shared keycap field control for feature workspaces (`Field.svelte`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, ElementId, FocusHandle, FontWeight, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Role, SharedString,
    StatefulInteractiveElement, Styled, Toggled, Window, div, prelude::*, px,
};
use vile_app_core::changes::short_label;
use vile_app_core::style::{KeycapKind, keycap_kind};
use vile_session::dto::{KeycodeView, ViewModel};
use vile_ui::controls::focus_ring;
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
    let size = if sm { 46. } else { 60. };
    let box_size = px(size);
    let scale = size / 56.;
    // Reserve the square in the row, and let the caption use the adjacent gap.
    // This leaves neighboring controls with distinct hit areas.
    let caption_w = box_size + m.space_3;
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
    let full_aria = format!(
        "{}: {}{}",
        props.aria_label,
        primary_text,
        if props.changed { ", changed" } else { "" }
    );

    let on_select = props.on_select;
    let on_edit = props.on_edit;
    let on_clear = props.on_clear;
    let on_drop = props.on_drop_wire;
    let focus = props.focus_handle;
    let active = props.active;
    let group = SharedString::from(props.id);
    let mut keycap = div()
        .debug_selector({
            let path = props.path.clone();
            move || format!("field-{path}")
        })
        .relative()
        .flex_none()
        .size(box_size)
        .rounded(px(7. * scale))
        .bg(keycap_bg(c, props.key.as_ref()))
        .border_color(if active { c.accent } else { c.key_border })
        .when(!active, |d| {
            d.group_hover(group.clone(), |s| s.border_color(c.border_strong))
        })
        .when(empty, |d| d.opacity(0.4));
    let outline = px(if active { 2. } else { 1.5 } * scale).into();
    let border_widths = &mut keycap.style().border_widths;
    border_widths.top = Some(outline);
    border_widths.bottom = Some(outline);
    border_widths.left = Some(outline);
    border_widths.right = Some(outline);

    if let Some(k) = &props.key {
        let hold = matches!(
            keycap_kind(k.code, &k.category),
            KeycapKind::ModTap | KeycapKind::LayerTap
        );
        let mut lines: Vec<&str> = k.label.lines().collect();
        if hold {
            lines.reverse();
        }
        let line_height = px(17. * scale);
        let mut legend = div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .justify_center();
        for (i, line) in lines.into_iter().enumerate() {
            let is_hold = hold && i == 0;
            legend = legend.child(
                div()
                    .truncate()
                    .text_center()
                    .text_size(px(if is_hold { 10. } else { 16. } * scale))
                    .line_height(line_height)
                    .text_color(if is_hold { c.text_muted } else { c.key_text })
                    .child(line.to_owned()),
            );
        }
        keycap = keycap.child(legend);
    }

    if props.changed {
        keycap = keycap.child(
            changed_dot(c.changed_marker, 6. * scale)
                .absolute()
                .top(px(3. * scale))
                .right(px(4. * scale)),
        );
    }

    let focus_color = c.focus_ring;
    let drop_style = focus_ring(gpui::StyleRefinement::default(), c.accent);
    let mut button = div()
        .id(ElementId::Name(group.clone()))
        .group(group)
        .role(Role::Button)
        .aria_label(full_aria)
        .aria_toggled(if active {
            Toggled::True
        } else {
            Toggled::False
        })
        .track_focus(&focus)
        .tab_stop(true)
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .gap(m.space_1)
        .w(caption_w)
        .rounded(px(7.))
        .cursor_pointer()
        .focus_visible(move |style| focus_ring(style, focus_color))
        .tooltip(Tooltip::text(tooltip_text))
        .on_click({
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
            drop_style,
        )
        .child(keycap);

    if let Some(label) = props.label {
        button = button.child(
            div()
                .debug_selector({
                    let path = props.path;
                    move || format!("field-caption-{path}")
                })
                .w_full()
                .truncate()
                .text_center()
                .text_size(px(if sm { 11. } else { 12. }))
                .line_height(px(if sm { 15.4 } else { 16.8 }))
                .text_color(c.text_muted)
                .child(label),
        );
    }
    if let Some(hint) = props.hint {
        button = button.child(
            div()
                .w_full()
                .text_center()
                .text_size(m.font_size_xs)
                .text_color(c.text_muted)
                .child(hint),
        );
    }
    div()
        .w(box_size)
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .child(button)
        .into_any_element()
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

/// Groups modifier or layer chips under a labeled divider.
pub(super) fn toggle_group(title: &'static str, controls: Div, cx: &App) -> Div {
    toggle_section(title, controls, true, cx)
}

/// Groups the switches under their options legend.
pub(super) fn options_group(controls: Div, cx: &App) -> Div {
    toggle_section("Options", controls, false, cx)
}

fn toggle_section(title: &'static str, controls: Div, divider: bool, cx: &App) -> Div {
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
                .when(divider, |d| d.child(div().flex_1().h(px(1.)).bg(c.border))),
        )
        .child(controls)
}

/// Places chips and switches in equal columns, matching the feature editor form.
pub(super) fn toggle_columns(chips: Div, options: Div, cx: &App) -> Div {
    div()
        .w_full()
        .flex()
        .items_start()
        .gap(cx.theme().metrics.space_5)
        .child(
            chips
                .debug_selector(|| "toggle-chips-column".into())
                .flex_1()
                .min_w_0(),
        )
        .child(
            options
                .debug_selector(|| "toggle-options-column".into())
                .flex_1()
                .min_w_0(),
        )
}

/// Fits the widest chip label with its padding and border before adding a column.
pub(super) fn chip_columns(
    content_width: Pixels,
    preferred_columns: u16,
    min_chip_width: Pixels,
    cx: &App,
) -> u16 {
    let metrics = &cx.theme().metrics;
    let column_width = (content_width - metrics.space_5) / 2.;
    let gap = metrics.space_2;
    let fit = f32::from(column_width + gap) / f32::from(min_chip_width + gap);
    (fit as u16).clamp(1, preferred_columns)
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
    id: (&'static str, usize),
    name: &'static str,
    enabled_selector: &'static str,
    label: &'static str,
    tooltip: &'static str,
    on: bool,
    compact: bool,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let (c, m) = (&theme.colors, &theme.metrics);
    let (prefix, _) = id;
    let track = div()
        .debug_selector(move || {
            if name == "enabled" {
                enabled_selector.into()
            } else {
                format!("{prefix}-track-{name}")
            }
        })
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
    div()
        .id(id)
        .debug_selector(move || format!("{prefix}-{name}"))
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
        .gap(if compact { m.space_2 } else { m.space_3 })
        .min_h(if compact { px(28.) } else { px(32.) })
        .mx(-m.space_2)
        .px(m.space_2 - px(1.))
        .py(if compact { m.space_1 } else { m.space_2 } - px(1.))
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
