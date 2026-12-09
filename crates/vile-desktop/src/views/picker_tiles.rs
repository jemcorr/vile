//! The picker's result rows: section headings and rows of keycode tiles, plus the drag payload
//! and ghost of a tile (`Picker.svelte` `.key-group`, `.tile`; `DragPreview.svelte`).
//!
//! `VirtualGrid` has no section headings, so the popup lays the rows out itself and feeds them to
//! GPUI's variable-height `list` (headings and tile rows differ in height).

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};
use vile_app_core::picker::{Section, Tile, tile};
use vile_session::dto::ViewModel;
use vile_ui::dnd::DraggableExt;
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

/// Tile height in the floating popup (`min-height: 62px`).
pub const TILE_H: f32 = 62.;
/// Gap between tiles (`gap: var(--space-2)` less the popup's 1px: 7px as the Svelte grid renders).
pub const GAP: f32 = 7.;
/// Narrowest tile (`minmax(70px, 1fr)`).
pub const MIN_TILE_W: f32 = 70.;

/// What a dragged keycode tile carries. Board keys and the inspector's tap button accept it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileDrag {
    /// The keycode's wire name.
    pub wire: String,
    /// The 16-bit code, when the hit has one (the tap button needs it).
    pub code: Option<u16>,
    /// The tile label shown in the ghost.
    pub label: String,
}

/// One tile of a row.
#[derive(Debug, Clone)]
pub struct Cell {
    /// Index in the screen order (what the highlight and the arrow keys use).
    pub index: usize,
    /// What the tile shows.
    pub tile: Tile,
    /// What dragging it carries.
    pub drag: TileDrag,
}

/// One row of the result list.
#[derive(Debug, Clone)]
pub enum Row {
    /// A section heading (`h3`).
    Heading(String),
    /// Up to one row of tiles.
    Tiles(Vec<Cell>),
}

/// The rows for `sections` at `cols` columns, and for each tile (screen order) its row index.
pub fn layout(
    sections: &[Section<'_>],
    view: Option<&ViewModel>,
    cols: usize,
) -> (Vec<Row>, Vec<usize>) {
    let cols = cols.max(1);
    let mut rows = Vec::new();
    let mut row_of = Vec::new();
    let mut index = 0;
    for section in sections {
        if !section.name.is_empty() {
            rows.push(Row::Heading(section.name.clone()));
        }
        for chunk in section.hits.chunks(cols) {
            let cells = chunk
                .iter()
                .map(|hit| {
                    let t = tile(hit, view);
                    let cell = Cell {
                        index,
                        drag: TileDrag {
                            wire: hit.name.clone(),
                            code: hit.code,
                            label: hit.picker_label.clone(),
                        },
                        tile: t,
                    };
                    row_of.push(rows.len());
                    index += 1;
                    cell
                })
                .collect();
            rows.push(Row::Tiles(cells));
        }
    }
    (rows, row_of)
}

/// The ghost of a dragged tile: a keycap with the tile's label (`Keycap.svelte` look).
pub fn ghost(drag: &TileDrag, cx: &App) -> AnyElement {
    let t = cx.theme();
    let (c, m) = (&t.colors, &t.metrics);
    div()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(44.))
        .min_h(px(40.))
        .max_w(px(160.))
        .px(m.space_2)
        .border_1()
        .border_color(c.accent)
        .rounded(m.radius_control)
        .bg(c.key_basic)
        .text_color(c.key_text)
        .text_size(m.font_size_lg)
        .shadow_md()
        .child(drag.label.replace('\n', " "))
        .into_any_element()
}

/// A section heading row.
pub fn heading(name: &str, cx: &App) -> AnyElement {
    let t = cx.theme();
    let (c, m) = (&t.colors, &t.metrics);
    div()
        .id(SharedString::from(format!("heading:{name}")))
        .role(Role::Heading)
        .aria_label(name.to_string())
        .h(px(26.))
        .flex()
        .items_center()
        .gap(m.space_2)
        .text_size(m.font_size_sm)
        .text_color(c.text_muted)
        .child(div().flex_none().child(name.to_string()))
        .child(
            div()
                .flex_1()
                .border_t_1()
                .border_color(c.key_border)
                .opacity(0.6),
        )
        .into_any_element()
}

type Pick = std::rc::Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A row of tiles. `highlight` is the highlighted tile's screen index; `cols` pads the last row
/// so every tile has the same width.
pub fn tile_row(
    cells: &[Cell],
    cols: usize,
    highlight: usize,
    pick: &Pick,
    cx: &App,
) -> AnyElement {
    let mut row = div().flex().flex_row().gap(px(GAP)).pb(px(GAP)).w_full();
    for cell in cells {
        row = row.child(div().flex_1().min_w_0().child(tile_element(
            cell,
            cell.index == highlight,
            pick,
            cx,
        )));
    }
    for _ in cells.len()..cols {
        row = row.child(div().flex_1().min_w_0());
    }
    row.into_any_element()
}

fn tile_element(cell: &Cell, highlighted: bool, pick: &Pick, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (c, m) = (&theme.colors, &theme.metrics);
    let t = &cell.tile;
    let name = t.name.clone();
    let fill = if t.no_key {
        c.key_no
    } else if t.transparent_key {
        c.key_trns
    } else {
        c.control
    };
    let hover = c.control_hover;
    let pick = pick.clone();
    let index = cell.index;
    let selector = format!("tile-{name}");
    let mut label = div()
        .max_w_full()
        .text_center()
        .text_size(if t.word_label {
            m.font_size_sm
        } else {
            m.font_size_xl
        })
        .line_height(px(if t.word_label { 13. } else { 18. }))
        .text_color(c.key_text)
        .child(t.glyph.clone());
    if t.transparent_key {
        label = label.text_color(c.text_muted);
    }
    div()
        .id(SharedString::from(format!("tile:{name}")))
        .debug_selector(move || selector.clone())
        .role(Role::Button)
        .aria_label(t.aria_label.clone())
        .h(px(TILE_H))
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(3.))
        .px(m.space_1)
        .overflow_hidden()
        .rounded(px(7.))
        .bg(fill)
        .border_1()
        .border_b_2()
        .border_color(if highlighted {
            c.accent
        } else {
            c.border_strong
        })
        .when(highlighted, |d| d.border_2())
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .tooltip(Tooltip::text(t.title.clone()))
        .child(label)
        .child(
            div()
                .max_w_full()
                .text_center()
                .text_size(m.font_size_xxs)
                .line_height(px(11.))
                .text_color(c.text_muted)
                .child(t.caption.clone()),
        )
        .on_click(move |_, window, cx| pick(index, window, cx))
        .draggable(
            cell.drag.clone(),
            |d| GhostChip(d.clone()).into_any_element(),
            |_| SharedString::default(),
        )
        .into_any_element()
}

/// The ghost as a component, so it can read the theme when it renders.
#[derive(IntoElement)]
pub struct GhostChip(pub TileDrag);

impl RenderOnce for GhostChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        ghost(&self.0, cx)
    }
}
