//! Shared keycap field control for feature workspaces (`Field.svelte`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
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

/// Inputs required to render one keycap [`render_field`] control.
pub struct FieldProps {
    pub id: String,
    pub path: String,
    pub label: Option<String>,
    pub aria_label: String,
    pub key: Option<KeycodeView>,
    pub active: bool,
    pub changed: bool,
    pub hint: Option<String>,
    pub focus_handle: FocusHandle,
    pub on_select: FieldAction,
    pub on_edit: FieldAction,
    pub on_clear: FieldAction,
    pub on_drop_wire: DropWireAction,
}

/// Renders one clickable, droppable feature keycode field (`Field.svelte`).
pub fn render_field(props: FieldProps, _window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (c, m) = (&theme.colors, &theme.metrics);
    let empty = props.key.as_ref().is_none_or(|k| k.code == 0);
    let primary_text = match &props.key {
        Some(k) if k.code != 0 => k.label.replace('\n', " "),
        _ => "Empty".into(),
    };
    let wire_text = props
        .key
        .as_ref()
        .map(|k| k.wire.clone())
        .unwrap_or_else(|| "KC_NO".into());
    let tooltip_text = match &props.key {
        Some(k) if k.code != 0 => {
            if props.changed {
                format!("{} · {} (changed)", k.tooltip, k.wire)
            } else {
                format!("{} · {}", k.tooltip, k.wire)
            }
        }
        _ => {
            if props.changed {
                "Empty (KC_NO) · changed".into()
            } else {
                "Click to assign a keycode".into()
            }
        }
    };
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
        .min_w(px(88.))
        .min_h(px(46.))
        .px(m.space_3)
        .py(m.space_2)
        .rounded(m.radius_control)
        .bg(bg)
        .border_2()
        .border_color(if active {
            c.accent
        } else if props.changed {
            c.warning
        } else {
            c.key_border
        })
        .cursor_pointer()
        .hover(|s| s.border_color(c.border_strong))
        .focus_visible(move |s| s.border_color(focus_ring))
        .tooltip(Tooltip::text(tooltip_text))
        .flex()
        .flex_col()
        .items_start()
        .justify_center()
        .gap(px(2.))
        .child(
            div()
                .text_size(m.font_size_sm)
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(if empty { c.text_muted } else { c.key_text })
                .child(primary_text),
        )
        .child(
            div()
                .font_family("Menlo")
                .text_size(m.font_size_xxs)
                .text_color(c.text_muted)
                .child(wire_text),
        )
        .on_click({
            let focus = focus.clone();
            let on_select = on_select.clone();
            move |_, window, cx| {
                cx.stop_propagation();
                window.focus(&focus, cx);
                on_select(window, cx);
            }
        })
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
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
        );

    if props.changed {
        keycap = keycap.child(
            changed_dot(c.warning, 6.)
                .absolute()
                .top(px(5.))
                .right(px(5.)),
        );
    }

    let mut wrapper = div().flex().flex_col().items_start().gap(px(4.));
    if let Some(label) = props.label {
        wrapper = wrapper.child(
            div()
                .text_size(m.font_size_xs)
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(c.text_muted)
                .child(label),
        );
    }
    wrapper = wrapper.child(keycap);
    if let Some(hint) = props.hint {
        wrapper = wrapper.child(
            div()
                .text_size(m.font_size_xs)
                .text_color(c.text_muted)
                .child(hint),
        );
    }
    wrapper.into_any_element()
}
