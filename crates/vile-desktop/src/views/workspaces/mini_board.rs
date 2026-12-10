//! Inert mini keyboard preview for feature editors (`MiniBoard.svelte` & `UsesMiniBoard.svelte`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, Render, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};
use vile_app_core::geometry::{Point, rotate};
use vile_app_core::slots::{MiniBoardData, SlotKind, use_layers, uses_board, uses_of};
use vile_session::dto::{BoardDto, BoardKeyDto, ViewModel};
use vile_ui::theme::ActiveTheme;

/// Maximum mini-board width and key-unit pixel scale.
const MAX_W: f64 = 240.0;
const MAX_H: f64 = 110.0;

struct MiniBounds {
    min_x: f64,
    min_y: f64,
    scale: f64,
    width: f64,
    height: f64,
}

fn board_bounds(keys: &[BoardKeyDto]) -> MiniBounds {
    if keys.is_empty() {
        return MiniBounds {
            min_x: 0.0,
            min_y: 0.0,
            scale: 12.0,
            width: 0.0,
            height: 0.0,
        };
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for k in keys {
        for (px, py) in [
            (k.x, k.y),
            (k.x + k.w, k.y),
            (k.x, k.y + k.h),
            (k.x + k.w, k.y + k.h),
        ] {
            let r = rotate(k, Point { x: px, y: py });
            min_x = min_x.min(r.x);
            min_y = min_y.min(r.y);
            max_x = max_x.max(r.x);
            max_y = max_y.max(r.y);
        }
    }
    let span_w = (max_x - min_x).max(1.0);
    let span_h = (max_y - min_y).max(1.0);
    let scale = (MAX_W / span_w).min(MAX_H / span_h).min(18.0);
    MiniBounds {
        min_x,
        min_y,
        scale,
        width: span_w * scale,
        height: span_h * scale,
    }
}

/// Formats the header text `"Layer {n}"` or `"Layer {n} · {name}"`.
pub fn mini_board_header(view: Option<&ViewModel>, layer: usize) -> String {
    let name = view
        .and_then(|v| v.names.layers.get(&layer))
        .map(String::as_str)
        .filter(|n| !n.is_empty());
    match name {
        Some(n) => format!("Layer {layer} · {n}"),
        None => format!("Layer {layer}"),
    }
}

/// Layer-switch callback for [`MiniBoardProps`].
pub type OnMiniLayerFn = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Props for [`render_mini_board`].
pub struct MiniBoardProps<'a> {
    pub id_prefix: &'a str,
    pub view: Option<&'a ViewModel>,
    pub board: Option<&'a BoardDto>,
    pub data: &'a MiniBoardData,
    pub layers: &'a [usize],
    pub on_layer: OnMiniLayerFn,
}

/// Renders an inert mini board preview (`MiniBoard.svelte`).
pub fn render_mini_board(props: MiniBoardProps<'_>, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (c, m) = (&theme.colors, &theme.metrics);
    let header_text = mini_board_header(props.view, props.data.layer);

    let mut switcher = None;
    if props.layers.len() > 1 {
        let mut row = div()
            .id(SharedString::from(format!("{}-layers", props.id_prefix)))
            .debug_selector({
                let p = props.id_prefix.to_string();
                move || format!("{p}-layers")
            })
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(4.));
        for &l in props.layers {
            let active = l == props.data.layer;
            let on_layer = props.on_layer.clone();
            let prefix = props.id_prefix.to_string();
            row = row.child(
                div()
                    .id(SharedString::from(format!("{prefix}-layer-{l}")))
                    .debug_selector(move || format!("{prefix}-layer-{l}"))
                    .role(Role::Button)
                    .aria_selected(active)
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if active { c.accent } else { c.border })
                    .when(active, |d| d.bg(c.selection))
                    .cursor_pointer()
                    .text_size(m.font_size_xxs)
                    .text_color(if active { c.text } else { c.text_muted })
                    .child(format!("Layer {l}"))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        on_layer(l, window, cx);
                    }),
            );
        }
        switcher = Some(row);
    }

    let canvas_el = match props.board {
        Some(board) if !board.keys.is_empty() => {
            let bb = board_bounds(&board.keys);
            let mut box_div = div()
                .id(SharedString::from(format!("{}-keys", props.id_prefix)))
                .relative()
                .w(px(bb.width as f32))
                .h(px(bb.height as f32));
            for (ix, key) in board.keys.iter().enumerate() {
                let highlighted = props.data.highlight.contains(&key.id);
                let top_left = rotate(
                    key,
                    Point {
                        x: key.x + key.w / 2.0,
                        y: key.y + key.h / 2.0,
                    },
                );
                let w = ((key.w - 0.14).max(0.25) * bb.scale) as f32;
                let h = ((key.h - 0.14).max(0.25) * bb.scale) as f32;
                let left = ((top_left.x - bb.min_x) * bb.scale) as f32 - w / 2.0;
                let top = ((top_left.y - bb.min_y) * bb.scale) as f32 - h / 2.0;
                let key_id = key.id.clone();
                let prefix = props.id_prefix.to_string();
                box_div = box_div.child(
                    div()
                        .id(("mini-key", ix))
                        .debug_selector(move || {
                            if highlighted {
                                format!("{prefix}-hit-{key_id}")
                            } else {
                                format!("{prefix}-key-{key_id}")
                            }
                        })
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(w))
                        .h(px(h))
                        .rounded(px(2.))
                        .border_1()
                        .border_color(if highlighted { c.accent } else { c.border })
                        .bg(if highlighted {
                            c.accent
                        } else {
                            c.surface_sunken
                        }),
                );
            }
            Some(box_div)
        }
        _ => None,
    };

    div()
        .id(SharedString::from(props.id_prefix.to_string()))
        .debug_selector({
            let p = props.id_prefix.to_string();
            move || p.clone()
        })
        .flex()
        .flex_col()
        .gap(m.space_2)
        .p(m.space_3)
        .rounded(m.radius_control)
        .border_1()
        .border_color(c.border)
        .bg(c.surface_sunken)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(m.space_2)
                .child(
                    div()
                        .id(SharedString::from(format!("{}-header", props.id_prefix)))
                        .text_size(m.font_size_xs)
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(c.text)
                        .child(header_text),
                )
                .children(switcher),
        )
        .children(canvas_el)
        .child(
            div()
                .id(SharedString::from(format!("{}-note", props.id_prefix)))
                .text_size(m.font_size_xs)
                .text_color(c.text_muted)
                .child(props.data.note.clone()),
        )
        .into_any_element()
}

/// Stateful mini board wrapper showing every layer a macro or tap dance is placed on
/// (`UsesMiniBoard.svelte`). Renders nothing when no key plays the slot.
pub struct UsesMiniBoard {
    feature: SlotKind,
    index: usize,
    view: Option<ViewModel>,
    chosen_layer: Option<usize>,
}

impl UsesMiniBoard {
    /// Creates a uses mini board for `feature[index]`.
    pub fn new(feature: SlotKind, index: usize, view: Option<ViewModel>) -> Self {
        Self {
            feature,
            index,
            view,
            chosen_layer: None,
        }
    }

    /// Updates the slot target and view model.
    pub fn sync(&mut self, feature: SlotKind, index: usize, view: Option<ViewModel>) {
        if self.feature != feature || self.index != index {
            self.feature = feature;
            self.index = index;
            self.chosen_layer = None;
        }
        self.view = view;
    }

    /// Layers holding at least one key assigned to this slot.
    pub fn layers(&self) -> Vec<usize> {
        let uses = uses_of(self.view.as_ref(), self.feature, self.index);
        use_layers(&uses)
    }

    /// True when at least one layer holds a key playing this slot.
    pub fn visible(&self) -> bool {
        !self.layers().is_empty()
    }

    /// Currently active layer, or `None` when unused on keys.
    pub fn active_layer(&self) -> Option<usize> {
        let layers = self.layers();
        if layers.is_empty() {
            return None;
        }
        Some(
            self.chosen_layer
                .filter(|l| layers.contains(l))
                .unwrap_or(layers[0]),
        )
    }

    /// Computed board highlights and note for the active layer.
    pub fn data(&self) -> Option<MiniBoardData> {
        let layer = self.active_layer()?;
        let uses = uses_of(self.view.as_ref(), self.feature, self.index);
        Some(uses_board(&uses, layer))
    }

    /// Switches to `layer` when that layer holds a use of this slot.
    pub fn set_layer(&mut self, layer: usize, cx: &mut Context<Self>) {
        self.chosen_layer = Some(layer);
        cx.notify();
    }
}

impl Render for UsesMiniBoard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layers = self.layers();
        let Some(active) = self.active_layer() else {
            return div().into_any_element();
        };
        let uses = uses_of(self.view.as_ref(), self.feature, self.index);
        let data = uses_board(&uses, active);
        let board = self.view.as_ref().and_then(|v| v.board.as_ref());
        let entity = cx.entity().downgrade();
        render_mini_board(
            MiniBoardProps {
                id_prefix: "uses-mini-board",
                view: self.view.as_ref(),
                board,
                data: &data,
                layers: &layers,
                on_layer: Rc::new(move |layer, _, cx| {
                    entity.update(cx, |this, cx| this.set_layer(layer, cx)).ok();
                }),
            },
            cx,
        )
    }
}
