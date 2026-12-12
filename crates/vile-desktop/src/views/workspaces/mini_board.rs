//! Inert mini keyboard preview for feature editors (`MiniBoard.svelte` & `UsesMiniBoard.svelte`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, Render, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, prelude::*, px,
    relative,
};
use vile_app_core::geometry::Box as ViewBox;
use vile_app_core::slots::{MiniBoardData, SlotKind, use_layers, uses_board, uses_of};
use vile_session::dto::{BoardDto, ViewModel};
use vile_ui::theme::ActiveTheme;

use crate::views::board::{
    hit::GAP,
    paint::{Scene, ViewTransform, key_bounds, preview_keys},
};

/// Formats the header text with the custom or default layer name.
pub fn mini_board_header(view: Option<&ViewModel>, layer: usize) -> String {
    let name = view
        .and_then(|v| v.names.layers.get(&layer))
        .filter(|n| !n.is_empty())
        .map(String::as_str);
    match name {
        Some(n) => format!("Layer {layer} · {n}"),
        None if layer == 0 => "Layer 0 · Base".to_string(),
        None => format!("Layer {layer} · L{layer}"),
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

    let board = props
        .board
        .and_then(|board| render_board(&props, board, cx));

    div()
        .id(SharedString::from(props.id_prefix.to_string()))
        .debug_selector({
            let p = props.id_prefix.to_string();
            move || p.clone()
        })
        .flex()
        .flex_col()
        .min_w_0()
        .pt(m.space_3)
        .border_t_1()
        .border_color(c.key_border)
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(m.space_2)
                .text_size(m.font_size_sm)
                .text_color(c.text_muted)
                .when(switcher.is_none(), |d| {
                    d.child(
                        div()
                            .id(SharedString::from(format!("{}-header", props.id_prefix)))
                            .child(header_text),
                    )
                })
                .children(switcher)
                .child(
                    div()
                        .id(SharedString::from(format!("{}-note", props.id_prefix)))
                        .child(props.data.note.clone()),
                ),
        )
        .children(board)
        .into_any_element()
}

fn render_board(props: &MiniBoardProps<'_>, board: &BoardDto, cx: &App) -> Option<AnyElement> {
    let key_boxes: Vec<_> = board.keys.iter().map(key_bounds).collect();
    let mut view_box = key_boxes.iter().copied().reduce(|a, b| {
        let x = a.x.min(b.x);
        let y = a.y.min(b.y);
        ViewBox {
            x,
            y,
            w: (a.x + a.w).max(b.x + b.w) - x,
            h: (a.y + a.h).max(b.y + b.h) - y,
        }
    })?;
    view_box.w += GAP;
    view_box.h += GAP;

    let keys = preview_keys(
        props.view,
        props.data.layer,
        &board.keys,
        &props.data.highlight,
    );
    let markers = cfg!(debug_assertions)
        .then(|| {
            key_boxes.iter().zip(&keys).map(|(b, key)| {
                let part = if key.selected { "hit" } else { "key" };
                div()
                    .debug_selector(|| format!("{}-{part}-{}", props.id_prefix, key.key.id))
                    .absolute()
                    .left(relative(((b.x - view_box.x) / view_box.w) as f32))
                    .top(relative(((b.y - view_box.y) / view_box.h) as f32))
                    .w(relative((b.w / view_box.w) as f32))
                    .h(relative((b.h / view_box.h) as f32))
            })
        })
        .into_iter()
        .flatten();
    let frame = div()
        .id(SharedString::from(format!("{}-keys", props.id_prefix)))
        .debug_selector(|| format!("{}-keys", props.id_prefix))
        .relative()
        .w_full()
        .aspect_ratio((view_box.w / view_box.h) as f32)
        .children(markers);
    let colors = cx.theme().colors.clone();
    let painter = canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let scale = (f64::from(bounds.size.width) / view_box.w)
                .min(f64::from(bounds.size.height) / view_box.h);
            if scale > 0.0 {
                Scene {
                    keys,
                    view: ViewTransform::view_box(view_box, scale),
                    colors,
                    focused: false,
                    drop: None,
                    marquee: None,
                    combo_overlays: Vec::new(),
                    matrix: false,
                    matrix_empties: Vec::new(),
                }
                .paint(bounds, window, cx);
            }
        },
    )
    .absolute()
    .size_full();
    let inset = cx.theme().metrics.space_4;
    Some(
        div()
            .px(inset)
            .pt(inset)
            .child(frame.child(painter))
            .into_any_element(),
    )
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
