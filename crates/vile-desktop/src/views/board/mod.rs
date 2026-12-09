//! The board: one layer of keys, painted from the model. Minimal until WP3.2a rewrites it.
//!
//! Clicks select (Cmd or Shift toggles), and plain navigation keys (arrows, Home, End, digits,
//! Escape) go to the model as [`Command::Key`] with target `Board`. Registry shortcuts reach
//! the model through `RunCommand` key bindings instead.

use gpui::{
    Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Role, SharedString, StatefulInteractiveElement, Styled, div, px,
};
use vile_app_core::app::{AppModel, Command, KeyTarget};
use vile_app_core::registry::KeyLike;
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::{AppState, Shell};

const UNIT: f32 = 54.0; // px per 1u key
const GAP: f32 = 3.0;

/// One key, ready to paint.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyPaint {
    /// The key id.
    pub id: String,
    /// Left, top, width, height in px.
    pub rect: (f32, f32, f32, f32),
    /// The keycap label.
    pub label: String,
    /// Hover text: wire name and description.
    pub tip: String,
    /// Changed against the diff base.
    pub changed: bool,
    /// In the selection.
    pub selected: bool,
    /// The cursor key.
    pub cursor: bool,
}

/// The current layer's keys, and the board size in px.
pub fn paint_data(model: &AppModel) -> (Vec<KeyPaint>, (f32, f32)) {
    let Some(view) = model.view() else {
        return (Vec::new(), (0., 0.));
    };
    let Some(board) = &view.board else {
        return (Vec::new(), (0., 0.));
    };
    let cells = view.layers.get(model.ui.layer);
    let (mut max_x, mut max_y) = (0f32, 0f32);
    let keys = board
        .keys
        .iter()
        .map(|key| {
            // GPUI divs have no transform: rotated keys sit at their rotated centre, upright.
            let (cx_u, cy_u) = rotated_centre(key.x, key.y, key.w, key.h, key.r, key.rx, key.ry);
            let w = key.w as f32 * UNIT - GAP;
            let h = key.h as f32 * UNIT - GAP;
            let left = cx_u * UNIT - w / 2.0;
            let top = cy_u * UNIT - h / 2.0;
            max_x = max_x.max(left + w);
            max_y = max_y.max(top + h);
            let cell = cells.and_then(|c| c.iter().find(|c| c.id == key.id));
            KeyPaint {
                id: key.id.clone(),
                rect: (left, top, w, h),
                label: cell.map(|c| c.label.clone()).unwrap_or_default(),
                tip: cell
                    .map(|c| format!("{} — {}", c.wire, c.description))
                    .unwrap_or_default(),
                changed: cell.is_some_and(|c| c.changed),
                selected: model.ui.selection.contains(&key.id),
                cursor: model.ui.cursor == key.id,
            }
        })
        .collect();
    (keys, (max_x, max_y))
}

fn rotated_centre(x: f64, y: f64, w: f64, h: f64, r: f64, rx: f64, ry: f64) -> (f32, f32) {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    if r == 0.0 {
        return (cx as f32, cy as f32);
    }
    let (s, c) = r.to_radians().sin_cos();
    let (dx, dy) = (cx - rx, cy - ry);
    ((rx + dx * c - dy * s) as f32, (ry + dx * s + dy * c) as f32)
}

/// The DOM-style key name of a GPUI key, for the keys the board hands to the model.
fn dom_key(key: &str) -> Option<String> {
    Some(match key {
        "left" => "ArrowLeft".into(),
        "right" => "ArrowRight".into(),
        "up" => "ArrowUp".into(),
        "down" => "ArrowDown".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "escape" => "Escape".into(),
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() => k.into(),
        _ => return None,
    })
}

/// The model's view of a key event, for unbound navigation keys only (`None` for the rest,
/// which key bindings handle).
pub fn key_like(event: &KeyDownEvent) -> Option<KeyLike> {
    let k = &event.keystroke;
    let m = k.modifiers;
    if m.platform || m.control || m.alt || m.function {
        return None;
    }
    Some(KeyLike {
        key: dom_key(&k.key)?,
        ctrl_key: false,
        meta_key: false,
        shift_key: m.shift,
        alt_key: false,
    })
}

/// The board element.
pub fn render(
    app: &Entity<AppState>,
    focus: &FocusHandle,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let model = &app.read(cx).model;
    let (keys, (w, h)) = paint_data(model);
    let (layer_count, current) = (model.view().map_or(0, |v| v.layer_count), model.ui.layer);
    let c = cx.theme().colors.clone();
    let layers: Vec<_> = (0..layer_count)
        .map(|i| {
            let active = i == current;
            // Minimal layer switcher; WP3.3 replaces it with the layer bar.
            div()
                .id(("layer", i))
                .role(Role::Tab)
                .aria_label(SharedString::from(format!("Layer {i}")))
                .px_3()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .bg(if active { c.accent } else { c.control })
                .text_color(if active { c.accent_text } else { c.text })
                .child(format!("{i}"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.dispatch(Command::SelectLayer(i), window, cx)
                }))
        })
        .collect();
    let caps = keys.into_iter().map(|k| {
        let (left, top, kw, kh) = k.rect;
        let id = k.id.clone();
        let tip: SharedString = k.tip.into();
        let bg = if k.selected { c.selection } else { c.key_basic };
        let border = if k.cursor {
            c.focus_ring
        } else if k.changed {
            c.changed_marker
        } else {
            c.key_border
        };
        let hover = c.selection_hover;
        div()
            .id(SharedString::from(format!("key-{}", k.id)))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{} {}", k.id, tip)))
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(kw))
            .h(px(kh))
            .rounded_md()
            .border_1()
            .border_color(border)
            .bg(bg)
            .hover(move |s| s.bg(hover))
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(c.key_text)
            .overflow_hidden()
            .child(k.label)
            .tooltip(Tooltip::text(tip))
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                let m = e.modifiers();
                window.focus(&this.board_focus, cx);
                this.dispatch(
                    Command::ClickKey {
                        id: id.clone(),
                        toggle: m.platform || m.shift,
                    },
                    window,
                    cx,
                );
            }))
    });
    div()
        .id("board")
        .key_context("Board")
        .track_focus(focus)
        .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            if let Some(key) = key_like(e) {
                cx.stop_propagation();
                this.dispatch(
                    Command::Key {
                        key,
                        target: KeyTarget::Board,
                    },
                    window,
                    cx,
                );
            }
        }))
        .flex()
        .flex_col()
        .gap_3()
        .child(div().flex().gap_2().children(layers))
        .child(div().relative().w(px(w)).h(px(h)).children(caps))
}
