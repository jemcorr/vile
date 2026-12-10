//! Virtualized lists and grids.
//!
//! [`VirtualList`] and [`VirtualGrid`] are views built on GPUI's `uniform_list`.
//! They are generic over caller data: the caller supplies a render closure per
//! index. The widgets do not own selection policy. They report intents
//! (`on_navigate`, `on_activate`, `on_select`) and ask the caller how a row
//! looks (`is_selected`, `is_disabled`, `kind`).
//!
//! Keyboard handling uses `on_key_down` on the focused container, so the app
//! binds no actions: Up/Down (grid: also Left/Right), Home/End, PageUp/PageDown
//! and Enter. Navigation skips headings and disabled items.
//!
//! GPUI facts (rev 322df1c): `uniform_list` draws no scrollbar, so a simple
//! non-interactive thumb is drawn in a fixed right gutter that is always
//! reserved (content width never jumps). `Role` has `List`, `ListItem`, `Grid`,
//! `GridCell`, `Heading`; there is no disabled flag, so a disabled row only
//! looks dimmed and ignores input. Selection is exposed through `aria_selected`.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, ElementId, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, Modifiers, ParentElement, Pixels, Render, Role, ScrollStrategy,
    StatefulInteractiveElement, Styled, UniformListScrollHandle, Window, canvas, div,
    prelude::FluentBuilder, px, uniform_list,
};

use crate::focus::focus_ring;
use crate::theme::ActiveTheme;

/// Width of the reserved scrollbar gutter.
pub const GUTTER: Pixels = px(10.);

/// What a row is. Headings are never active, selected or clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// A selectable item (unless the caller reports it disabled).
    Item,
    /// A group heading.
    Heading,
}

type Render1 = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;
type Index1 = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type Select1 = Rc<dyn Fn(usize, Modifiers, &mut Window, &mut App)>;

struct Hooks {
    render: Render1,
    kind: Rc<dyn Fn(usize) -> RowKind>,
    is_selected: Rc<dyn Fn(usize) -> bool>,
    is_disabled: Rc<dyn Fn(usize) -> bool>,
    on_navigate: Option<Index1>,
    on_activate: Option<Index1>,
    on_select: Option<Select1>,
}

impl Hooks {
    fn new(render: Render1) -> Self {
        Self {
            render,
            kind: Rc::new(|_| RowKind::Item),
            is_selected: Rc::new(|_| false),
            is_disabled: Rc::new(|_| false),
            on_navigate: None,
            on_activate: None,
            on_select: None,
        }
    }
}

/// Keys the widgets handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Nav {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Shared navigation state and rules for list and grid.
struct Core {
    id: ElementId,
    count: usize,
    row_height: Pixels,
    hooks: Hooks,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    active: Option<usize>,
}

impl Core {
    fn selectable(&self, ix: usize) -> bool {
        ix < self.count && (self.hooks.kind)(ix) == RowKind::Item && !(self.hooks.is_disabled)(ix)
    }

    /// First selectable index found by stepping from `start` (exclusive) by `stride`.
    fn scan(&self, start: isize, stride: isize) -> Option<usize> {
        let mut i = start;
        loop {
            i += stride;
            if i < 0 || i >= self.count as isize {
                return None;
            }
            if self.selectable(i as usize) {
                return Some(i as usize);
            }
        }
    }

    /// Move `pages` strides, clamped to the range, then land on a selectable item.
    fn paged(&self, from: Option<usize>, stride: isize, pages: usize) -> Option<usize> {
        let Some(a) = from else {
            return if stride > 0 {
                self.scan(-1, 1)
            } else {
                self.scan(self.count as isize, -1)
            };
        };
        let mut t = a as isize;
        for _ in 0..pages {
            let n = t + stride;
            if n < 0 || n >= self.count as isize {
                break;
            }
            t = n;
        }
        self.scan(t - stride, stride)
            .or_else(|| self.scan(t, -stride))
    }

    /// Target of a key. `cols` is 1 for a list.
    fn target(&self, key: Nav, cols: usize, page_rows: usize) -> Option<usize> {
        let c = cols as isize;
        match key {
            Nav::Down => self.paged(self.active, c, 1),
            Nav::Up => self.paged(self.active, -c, 1),
            Nav::Right if cols > 1 => self.paged(self.active, 1, 1),
            Nav::Left if cols > 1 => self.paged(self.active, -1, 1),
            Nav::Right | Nav::Left => None,
            Nav::Home => self.scan(-1, 1),
            Nav::End => self.scan(self.count as isize, -1),
            Nav::PageDown => self.paged(self.active, c, page_rows),
            Nav::PageUp => self.paged(self.active, -c, page_rows),
        }
    }

    /// Rows visible in one page (at least 1, 10 before the first layout).
    fn page_rows(&self) -> usize {
        let s = self.scroll.0.borrow();
        let vh = s.base_handle.bounds().size.height;
        if vh <= px(0.) {
            return 10;
        }
        ((vh / self.row_height) as usize).saturating_sub(1).max(1)
    }

    fn reveal(&self, ix: usize, cols: usize) {
        self.scroll
            .scroll_to_item(ix / cols.max(1), ScrollStrategy::Nearest);
    }

    fn key(&mut self, ev: &KeyDownEvent, cols: usize, window: &mut Window, cx: &mut App) -> bool {
        let m = ev.keystroke.modifiers;
        if m.control || m.alt || m.platform || m.function {
            return false;
        }
        let key = match ev.keystroke.key.as_str() {
            "up" => Nav::Up,
            "down" => Nav::Down,
            "left" => Nav::Left,
            "right" => Nav::Right,
            "home" => Nav::Home,
            "end" => Nav::End,
            "pageup" => Nav::PageUp,
            "pagedown" => Nav::PageDown,
            "enter" => {
                if let (Some(a), Some(f)) = (self.active, self.hooks.on_activate.clone())
                    && self.selectable(a)
                {
                    f(a, window, cx);
                    return true;
                }
                return false;
            }
            _ => return false,
        };
        if let Some(t) = self.target(key, cols, self.page_rows()) {
            self.set_active_and_report(t, cols, window, cx);
        }
        true
    }

    fn set_active_and_report(&mut self, ix: usize, cols: usize, window: &mut Window, cx: &mut App) {
        let changed = self.active != Some(ix);
        self.active = Some(ix);
        self.reveal(ix, cols);
        if changed && let Some(f) = self.hooks.on_navigate.clone() {
            f(ix, window, cx);
        }
    }

    /// One row or cell wrapper: role, selection tint, hover, active ring, click.
    fn cell<V: 'static>(
        &self,
        ix: usize,
        role: Role,
        focused: bool,
        window: &mut Window,
        cx: &mut Context<V>,
        on_click: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) -> Option<Select1> + 'static,
    ) -> AnyElement {
        let inner = (self.hooks.render)(ix, window, cx);
        let (selection, selection_hover, text_muted, ring_color) = {
            let c = &cx.theme().colors;
            (c.selection, c.selection_hover, c.text_muted, c.focus_ring)
        };
        if (self.hooks.kind)(ix) == RowKind::Heading {
            return div()
                .id(("vile-list-cell", ix))
                .role(Role::Heading)
                .size_full()
                .text_color(text_muted)
                .child(inner)
                .into_any_element();
        }
        let selected = (self.hooks.is_selected)(ix);
        let disabled = (self.hooks.is_disabled)(ix);
        let ring = self.active == Some(ix) && focused;
        let entity = cx.entity().downgrade();
        let el = div()
            .id(("vile-list-cell", ix))
            .role(role)
            .aria_selected(selected)
            .size_full()
            .min_w_0()
            .when(selected, |d| d.bg(selection))
            .when(disabled, |d| d.opacity(0.5))
            .when(!disabled, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.bg(selection_hover))
                    .on_click(move |e, window, cx| {
                        let m = e.modifiers();
                        let cb = entity
                            .update(cx, |v, cx| on_click(v, ix, window, cx))
                            .ok()
                            .flatten();
                        if let Some(f) = cb {
                            f(ix, m, window, cx);
                        }
                    })
            })
            .child(inner);
        let el = focus_ring(el, ring_color);
        if ring {
            el.border_color(ring_color).into_any_element()
        } else {
            el.into_any_element()
        }
    }

    fn gutter(&self, cx: &App) -> AnyElement {
        let s = self.scroll.0.borrow();
        let vh = s.base_handle.bounds().size.height;
        let max = s.base_handle.max_offset().y.abs();
        let mut g = div().w(GUTTER).h_full().flex_none().relative();
        if max > px(0.) && vh > px(0.) {
            let thumb_h = (vh * (vh / (vh + max))).max(px(20.)).min(vh);
            let frac = (s.base_handle.offset().y.abs() / max).clamp(0., 1.);
            g = g.child(
                div()
                    .absolute()
                    .right(px(2.))
                    .w(px(6.))
                    .top((vh - thumb_h) * frac)
                    .h(thumb_h)
                    .rounded_full()
                    .bg(cx.theme().colors.border_strong),
            );
        }
        g.into_any_element()
    }
}

macro_rules! hook_builders {
    () => {
        /// Row height. Rows are uniform.
        pub fn row_height(mut self, h: Pixels) -> Self {
            self.core.row_height = h;
            self
        }
        /// Number of rows or items.
        pub fn count(mut self, n: usize) -> Self {
            self.core.count = n;
            self
        }
        /// Updates the item count.
        pub fn set_count(&mut self, n: usize, cx: &mut Context<Self>) {
            self.core.count = n;
            cx.notify();
        }
        /// Tells whether an index is an item or a heading.
        pub fn kind(mut self, f: impl Fn(usize) -> RowKind + 'static) -> Self {
            self.core.hooks.kind = Rc::new(f);
            self
        }
        /// Asks the caller whether an index is selected.
        pub fn is_selected(mut self, f: impl Fn(usize) -> bool + 'static) -> Self {
            self.core.hooks.is_selected = Rc::new(f);
            self
        }
        /// Asks the caller whether an index is disabled.
        pub fn is_disabled(mut self, f: impl Fn(usize) -> bool + 'static) -> Self {
            self.core.hooks.is_disabled = Rc::new(f);
            self
        }
        /// Keyboard navigation moved the active index.
        pub fn on_navigate(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
            self.core.hooks.on_navigate = Some(Rc::new(f));
            self
        }
        /// Enter pressed on the active index.
        pub fn on_activate(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
            self.core.hooks.on_activate = Some(Rc::new(f));
            self
        }
        /// Click, shift-click or cmd/ctrl-click on an index.
        pub fn on_select(
            mut self,
            f: impl Fn(usize, Modifiers, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.core.hooks.on_select = Some(Rc::new(f));
            self
        }
        /// The active (keyboard) index.
        pub fn active(&self) -> Option<usize> {
            self.core.active
        }
        /// Sets the active index without reporting it.
        pub fn set_active(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
            self.core.active = ix;
            cx.notify();
        }
        /// The scroll handle (tests and callers can read the offset).
        pub fn scroll_handle(&self) -> &UniformListScrollHandle {
            &self.core.scroll
        }
        fn clicked(
            &mut self,
            ix: usize,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> Option<Select1> {
            window.focus(&self.core.focus, cx);
            self.core.active = Some(ix);
            cx.notify();
            self.core.hooks.on_select.clone()
        }
    };
}

/// Vertical list with uniform row height and optional headings.
pub struct VirtualList {
    core: Core,
}

impl VirtualList {
    /// Creates a list. `render` builds the content of one index (item or heading).
    pub fn new(
        id: impl Into<ElementId>,
        render: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            core: Core {
                id: id.into(),
                count: 0,
                row_height: px(28.),
                hooks: Hooks::new(Rc::new(render)),
                focus: cx.focus_handle(),
                scroll: UniformListScrollHandle::new(),
                active: None,
            },
        }
    }

    hook_builders!();

    /// Keeps `ix` visible.
    pub fn scroll_to_reveal(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.core.reveal(ix, 1);
        cx.notify();
    }
}

impl Focusable for VirtualList {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.core.focus.clone()
    }
}

impl Render for VirtualList {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = uniform_list(
            self.core.id.clone(),
            self.core.count,
            cx.processor(move |this, range: Range<usize>, window, cx| {
                let focused = this.core.focus.contains_focused(window, cx);
                let h = this.core.row_height;
                range
                    .map(|ix| {
                        let c =
                            this.core
                                .cell(ix, Role::ListItem, focused, window, cx, Self::clicked);
                        div().h(h).w_full().child(c)
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.core.scroll)
        .flex_1()
        .min_w_0()
        .h_full();
        div()
            .id("vile-virtual-list")
            .role(Role::List)
            .track_focus(&self.core.focus)
            .size_full()
            .flex()
            .flex_row()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.core.key(ev, 1, window, cx) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            .child(rows)
            .child(self.core.gutter(cx))
    }
}

/// How a grid picks its column count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Columns {
    /// Exactly this many columns (at least 1).
    Fixed(usize),
    /// As many columns as fit, each at least `min_cell_width` wide.
    MinWidth(Pixels),
}

/// Fixed-column grid, built on `uniform_list` rows of cells.
pub struct VirtualGrid {
    core: Core,
    columns: Columns,
    gap: Pixels,
    width: Rc<Cell<Pixels>>,
}

impl VirtualGrid {
    /// Creates a grid. `render` builds the content of one cell.
    pub fn new(
        id: impl Into<ElementId>,
        render: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            core: Core {
                id: id.into(),
                count: 0,
                row_height: px(96.),
                hooks: Hooks::new(Rc::new(render)),
                focus: cx.focus_handle(),
                scroll: UniformListScrollHandle::new(),
                active: None,
            },
            columns: Columns::MinWidth(px(96.)),
            gap: px(0.),
            width: Rc::new(Cell::new(px(0.))),
        }
    }

    hook_builders!();

    /// Column rule.
    pub fn columns(mut self, c: Columns) -> Self {
        self.columns = c;
        self
    }

    /// Horizontal gap between cells (the row height already includes vertical spacing).
    pub fn gap(mut self, g: Pixels) -> Self {
        self.gap = g;
        self
    }

    /// Current column count.
    pub fn column_count(&self) -> usize {
        match self.columns {
            Columns::Fixed(n) => n.max(1),
            Columns::MinWidth(min) => {
                let w = self.width.get();
                if w <= px(0.) || min <= px(0.) {
                    return 1;
                }
                (((w + self.gap) / (min + self.gap)) as usize).max(1)
            }
        }
    }

    /// Keeps `ix` visible.
    pub fn scroll_to_reveal(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.core.reveal(ix, self.column_count());
        cx.notify();
    }
}

impl Focusable for VirtualGrid {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.core.focus.clone()
    }
}

impl Render for VirtualGrid {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cols = self.column_count();
        let rows = self.core.count.div_ceil(cols);
        let gap = self.gap;
        let list = uniform_list(
            self.core.id.clone(),
            rows,
            cx.processor(move |this, range: Range<usize>, window, cx| {
                let focused = this.core.focus.contains_focused(window, cx);
                let h = this.core.row_height;
                let count = this.core.count;
                range
                    .map(|r| {
                        let mut row = div().h(h).w_full().flex().flex_row().gap(gap);
                        for ix in r * cols..((r + 1) * cols) {
                            let cell = div().flex_1().min_w_0().h_full();
                            row = row.child(if ix < count {
                                cell.child(this.core.cell(
                                    ix,
                                    Role::GridCell,
                                    focused,
                                    window,
                                    cx,
                                    Self::clicked,
                                ))
                            } else {
                                cell
                            });
                        }
                        row
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.core.scroll)
        .flex_1()
        .min_w_0()
        .h_full();
        let width = self.width.clone();
        let entity = cx.entity().downgrade();
        let measure = canvas(
            move |bounds, window, cx| {
                let w = bounds.size.width;
                if (width.get() - w).abs() > px(0.5) {
                    width.set(w);
                    let entity = entity.clone();
                    window.defer(cx, move |_, cx| {
                        entity.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        div()
            .id("vile-virtual-grid")
            .role(Role::Grid)
            .track_focus(&self.core.focus)
            .size_full()
            .relative()
            .flex()
            .flex_row()
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                let cols = this.column_count();
                if this.core.key(ev, cols, window, cx) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .relative()
                    .child(measure)
                    .child(list),
            )
            .child(self.core.gutter(cx))
    }
}
