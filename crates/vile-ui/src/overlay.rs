//! Overlays and modal layers.
//!
//! One [`OverlayStack`] per window hosts sheets (centred modal panels), dialogs (small modal
//! panels), popovers (anchored to a trigger's bounds) and context menus (at a point). Modal
//! kinds get a scrim. The root view calls [`OverlayStack::render`] and adds the result as its
//! last child.
//!
//! Rules:
//! - Escape closes the topmost overlay only.
//! - A mouse-down outside the topmost non-modal overlay closes it.
//! - A press and release on the scrim closes a modal overlay when the caller allows it. A press
//!   that starts inside the panel and is released on the scrim does not close it.
//! - Tab and Shift-Tab cycle inside the topmost modal overlay.
//! - Closing restores the focus the window had when the overlay opened. If that handle is gone,
//!   the caller's fallback handle gets focus.
//! - Panels are constrained to the available window area. Content scrolls inside the panel.
//!
//! Key handling (Escape, Tab, menu keys) runs on the focused panel, and `push` focuses the panel,
//! so keys work as long as focus stays inside the topmost overlay.
//!
//! Debug selectors (test builds only): `overlay-panel` and `overlay-scroll`. With several
//! overlays open, the topmost one is the one a lookup returns.
//!
//! ```ignore
//! let stack = OverlayStack::new();
//! stack.push(OverlaySpec::sheet(|_, _| div().child("Hello").into_any_element()), window, cx);
//! ```

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, App, Bounds, BoxShadow, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Pixels, Point, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, WeakFocusHandle, Window, anchored, deferred, div, point,
    px,
};

use gpui::prelude::FluentBuilder as _;

use crate::theme::ActiveTheme;
use crate::tooltip::Tooltip;

/// Space kept between a panel and the window edge.
pub const WINDOW_MARGIN: Pixels = px(24.);
/// Default sheet width. Clamped to the window.
pub const SHEET_WIDTH: Pixels = px(640.);
/// Default dialog width. Clamped to the window.
pub const DIALOG_WIDTH: Pixels = px(420.);
/// Distance from the window top to a top-right sheet (Svelte: `60px + space-2`).
pub const TOP_RIGHT_TOP: Pixels = px(68.);
/// Space kept below a top-right sheet (Svelte: `space-5`).
const TOP_RIGHT_BOTTOM: Pixels = px(24.);
/// Distance from the right edge for a top-right sheet in a window up to [`TOP_RIGHT_CONTENT`] wide.
pub const TOP_RIGHT_RIGHT: Pixels = px(24.);
/// Width of the content column: wider windows keep the sheet inside it.
pub const TOP_RIGHT_CONTENT: Pixels = px(1920.);
/// Windows at most this wide use [`TOP_RIGHT_NARROW_RIGHT`].
pub const TOP_RIGHT_NARROW: Pixels = px(760.);
/// Distance from the right edge in a narrow window.
pub const TOP_RIGHT_NARROW_RIGHT: Pixels = px(16.);
/// Space kept at each side of a top-right sheet (width is at most window minus twice this).
const TOP_RIGHT_SIDE: Pixels = px(16.);
/// Context menus keep a compact, consistent width and an 8px clearance when snapped.
const MENU_WIDTH: Pixels = px(246.);
const MENU_MARGIN: Pixels = px(8.);
const MENU_MAX_HEIGHT: Pixels = px(380.);
/// Gap between a popover and its trigger.
const POPOVER_GAP: Pixels = px(4.);
/// Smallest height budget a popover gets when neither side has room.
const MIN_POPOVER_HEIGHT: Pixels = px(120.);
/// Draw priority of the overlay layer. Above ordinary deferred content.
const LAYER_PRIORITY: usize = 1000;

type ContentFn = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
type CallbackFn = Rc<dyn Fn(&mut Window, &mut App)>;
type HintFn = Rc<dyn Fn() -> AnyElement>;
type CanCloseFn = Rc<dyn Fn(&App) -> bool>;

/// The kind of an overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    /// Centred modal panel with a scrim.
    Sheet,
    /// Small centred modal panel with a scrim.
    Dialog,
    /// Non-modal panel anchored to a trigger.
    Popover,
    /// Non-modal menu at a point.
    ContextMenu,
}

impl OverlayKind {
    /// True for kinds that draw a scrim and trap focus.
    pub fn is_modal(self) -> bool {
        matches!(self, Self::Sheet | Self::Dialog)
    }
}

/// Identifies one open overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OverlayId(usize);

/// One row of a [`ContextMenu`].
#[derive(Clone)]
pub struct MenuItem {
    label: SharedString,
    hint: Option<HintFn>,
    disabled: Option<SharedString>,
    on_select: Option<CallbackFn>,
}

impl MenuItem {
    /// An enabled item. `on_select` runs after the menu has closed.
    pub fn new(
        label: impl Into<SharedString>,
        on_select: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            hint: None,
            disabled: None,
            on_select: Some(Rc::new(on_select)),
        }
    }

    /// Adds a key hint element at the end of the row. `make` runs on each render.
    pub fn hint(mut self, make: impl Fn() -> AnyElement + 'static) -> Self {
        self.hint = Some(Rc::new(make));
        self
    }

    /// Disables the item. `reason` shows as a tooltip.
    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }

    fn enabled(&self) -> bool {
        self.disabled.is_none()
    }
}

#[derive(Clone)]
enum MenuEntry {
    Item(MenuItem),
    Separator,
}

/// A list of items for a context menu.
#[derive(Clone, Default)]
pub struct ContextMenu {
    entries: Vec<MenuEntry>,
}

impl ContextMenu {
    /// An empty menu.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends an item.
    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(MenuEntry::Item(item));
        self
    }

    /// Appends a separator.
    pub fn separator(mut self) -> Self {
        self.entries.push(MenuEntry::Separator);
        self
    }

    fn item_at(&self, index: usize) -> Option<&MenuItem> {
        match self.entries.get(index) {
            Some(MenuEntry::Item(item)) => Some(item),
            _ => None,
        }
    }

    fn enabled_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match e {
                MenuEntry::Item(item) if item.enabled() => Some(i),
                _ => None,
            })
            .collect()
    }
}

#[derive(Clone)]
enum Body {
    Custom(ContentFn),
    Menu(Rc<ContextMenu>),
}

/// The top and right offsets of a top-right sheet in a window `viewport_width` wide: the sheet
/// stays 24px from the right edge of a content column at most 1920px wide, and 16px in a window
/// of 760px or less.
pub fn top_right_offsets(viewport_width: Pixels) -> (Pixels, Pixels) {
    let right = if viewport_width <= TOP_RIGHT_NARROW {
        TOP_RIGHT_NARROW_RIGHT
    } else {
        TOP_RIGHT_RIGHT.max((viewport_width - TOP_RIGHT_CONTENT) / 2. + TOP_RIGHT_RIGHT)
    };
    (TOP_RIGHT_TOP, right)
}

#[derive(Clone, Copy)]
enum Place {
    Centre,
    UpperCentre(f32),
    TopRight,
    Trigger(Bounds<Pixels>),
    Point(Point<Pixels>),
}

/// Describes an overlay to open with [`OverlayStack::push`].
#[derive(Clone)]
pub struct OverlaySpec {
    kind: OverlayKind,
    body: Body,
    place: Place,
    close_on_scrim: bool,
    can_close: Option<CanCloseFn>,
    width: Option<Pixels>,
    width_fraction: Option<f32>,
    height_fraction: Option<f32>,
    margin: Pixels,
    narrow_right_inset: Pixels,
    radius: Option<Pixels>,
    canvas_scrim_opacity: Option<f32>,
    on_close: Option<CallbackFn>,
    fallback_focus: Option<FocusHandle>,
}

impl OverlaySpec {
    fn new(kind: OverlayKind, body: Body, place: Place) -> Self {
        Self {
            kind,
            body,
            place,
            close_on_scrim: false,
            can_close: None,
            width: None,
            width_fraction: None,
            height_fraction: None,
            margin: WINDOW_MARGIN,
            narrow_right_inset: TOP_RIGHT_NARROW_RIGHT,
            radius: None,
            canvas_scrim_opacity: None,
            on_close: None,
            fallback_focus: None,
        }
    }

    /// A centred modal sheet. `content` runs on every render.
    pub fn sheet(content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        Self::new(
            OverlayKind::Sheet,
            Body::Custom(Rc::new(content)),
            Place::Centre,
        )
    }

    /// A modal sheet anchored to the top-right, below the toolbar, with a transparent scrim.
    /// Offsets come from [`top_right_offsets`]. `content` runs on every render.
    pub fn sheet_top_right(
        content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self::new(
            OverlayKind::Sheet,
            Body::Custom(Rc::new(content)),
            Place::TopRight,
        )
    }

    /// A small centred modal dialog. `content` runs on every render.
    pub fn dialog(content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        Self::new(
            OverlayKind::Dialog,
            Body::Custom(Rc::new(content)),
            Place::Centre,
        )
    }

    /// A popover below `trigger` (above when there is no room below).
    pub fn popover(
        trigger: Bounds<Pixels>,
        content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self::new(
            OverlayKind::Popover,
            Body::Custom(Rc::new(content)),
            Place::Trigger(trigger),
        )
    }

    /// A context menu with its top-left corner at `at` (window coordinates).
    pub fn context_menu(at: Point<Pixels>, menu: ContextMenu) -> Self {
        Self::new(
            OverlayKind::ContextMenu,
            Body::Menu(Rc::new(menu)),
            Place::Point(at),
        )
        .viewport_margin(MENU_MARGIN)
    }

    /// Lets a press and release on the scrim close a sheet or dialog. Default: off.
    pub fn close_on_scrim(mut self, allow: bool) -> Self {
        self.close_on_scrim = allow;
        self
    }

    /// Prevents closing via Escape or scrim click while the predicate returns `false`.
    pub fn can_close(mut self, allow: impl Fn(&App) -> bool + 'static) -> Self {
        self.can_close = Some(Rc::new(allow));
        self
    }

    /// Overrides the panel width. It is still clamped to the window.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// Limits the panel width to a fraction of the viewport width.
    pub fn max_width_fraction(mut self, fraction: f32) -> Self {
        self.width_fraction = Some(fraction.clamp(0., 1.));
        self
    }

    /// Limits the panel height to a fraction of the viewport height.
    pub fn max_height_fraction(mut self, fraction: f32) -> Self {
        self.height_fraction = Some(fraction.clamp(0., 1.));
        self
    }

    /// Overrides the window clearance for a centred or anchored panel.
    pub fn viewport_margin(mut self, margin: Pixels) -> Self {
        self.margin = margin;
        self
    }

    /// Horizontally centres a modal with its top at a fraction of the viewport height.
    pub fn top_fraction(mut self, fraction: f32) -> Self {
        debug_assert!(self.kind.is_modal());
        self.place = Place::UpperCentre(fraction.clamp(0., 1.));
        self
    }

    /// Sets the right clearance of a top-right sheet in windows at most 760px wide.
    pub fn narrow_top_right_inset(mut self, inset: Pixels) -> Self {
        self.narrow_right_inset = inset;
        self
    }

    /// Overrides the panel's corner radius.
    pub fn panel_radius(mut self, radius: Pixels) -> Self {
        self.radius = Some(radius);
        self
    }

    /// Gives a dialog the canvas background and key border with a black scrim at this opacity.
    pub fn dialog_chrome(mut self, radius: Pixels, scrim_opacity: f32) -> Self {
        self.radius = Some(radius);
        self.canvas_scrim_opacity = Some(scrim_opacity);
        self
    }

    /// Runs after the overlay has closed, whatever the cause.
    pub fn on_close(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(f));
        self
    }

    /// Gets focus on close when the handle focused at open time is gone.
    pub fn fallback_focus(mut self, handle: FocusHandle) -> Self {
        self.fallback_focus = Some(handle);
        self
    }
}

#[derive(Clone)]
struct Entry {
    id: OverlayId,
    spec: OverlaySpec,
    panel: FocusHandle,
    start: FocusHandle,
    end: FocusHandle,
    restore: Option<WeakFocusHandle>,
    pressed_scrim: Rc<Cell<bool>>,
    selected: Rc<Cell<Option<usize>>>,
}

#[derive(Default)]
struct Inner {
    next_id: usize,
    entries: Vec<Entry>,
    /// Position of the last press that an outside-click close consumed. The scrim below the
    /// closed overlay must not treat that same press as the start of its own click.
    consumed_press: Option<Point<Pixels>>,
}

/// The overlay stack of one window. Clones share state.
#[derive(Clone, Default)]
pub struct OverlayStack {
    inner: Rc<RefCell<Inner>>,
}

impl OverlayStack {
    /// An empty stack.
    pub fn new() -> Self {
        Self::default()
    }

    /// True while a sheet or dialog is open. Use it to block global actions.
    pub fn modal_open(&self) -> bool {
        self.inner
            .borrow()
            .entries
            .iter()
            .any(|e| e.spec.kind.is_modal())
    }

    /// Number of open overlays.
    pub fn len(&self) -> usize {
        self.inner.borrow().entries.len()
    }

    /// True when no overlay is open.
    pub fn is_empty(&self) -> bool {
        self.inner.borrow().entries.is_empty()
    }

    /// The topmost overlay.
    pub fn top(&self) -> Option<OverlayId> {
        self.inner.borrow().entries.last().map(|e| e.id)
    }

    /// True when `id` is open.
    pub fn contains(&self, id: OverlayId) -> bool {
        self.inner.borrow().entries.iter().any(|e| e.id == id)
    }

    /// Opens an overlay on top of the stack and moves focus into it.
    pub fn push(&self, spec: OverlaySpec, window: &mut Window, cx: &mut App) -> OverlayId {
        let panel = cx.focus_handle();
        let entry_id;
        {
            let mut inner = self.inner.borrow_mut();
            entry_id = OverlayId(inner.next_id);
            inner.next_id += 1;
            let selected = match &spec.body {
                Body::Menu(menu) => menu.enabled_indices().first().copied(),
                Body::Custom(_) => None,
            };
            inner.entries.push(Entry {
                id: entry_id,
                restore: window.focused(cx).map(|h| h.downgrade()),
                spec,
                panel: panel.clone(),
                start: cx.focus_handle().tab_stop(true),
                end: cx.focus_handle().tab_stop(true),
                pressed_scrim: Rc::new(Cell::new(false)),
                selected: Rc::new(Cell::new(selected)),
            });
        }
        window.focus(&panel, cx);
        window.refresh();
        entry_id
    }

    /// Closes `id` and restores focus when it was the topmost overlay. Returns false when `id`
    /// is not open.
    pub fn close(&self, id: OverlayId, window: &mut Window, cx: &mut App) -> bool {
        let removed = {
            let mut inner = self.inner.borrow_mut();
            let Some(pos) = inner.entries.iter().position(|e| e.id == id) else {
                return false;
            };
            let was_top = pos + 1 == inner.entries.len();
            (inner.entries.remove(pos), was_top)
        };
        let (entry, was_top) = removed;
        if was_top {
            let target = entry
                .restore
                .as_ref()
                .and_then(|w| w.upgrade())
                .or_else(|| entry.spec.fallback_focus.clone());
            if let Some(target) = target {
                window.focus(&target, cx);
            }
        }
        window.refresh();
        if let Some(on_close) = entry.spec.on_close.clone() {
            on_close(window, cx);
        }
        true
    }

    /// Closes the topmost overlay. Returns false when the stack is empty.
    pub fn close_top(&self, window: &mut Window, cx: &mut App) -> bool {
        match self.top() {
            Some(id) => self.close(id, window, cx),
            None => false,
        }
    }

    fn entry(&self, id: OverlayId) -> Option<Entry> {
        self.inner
            .borrow()
            .entries
            .iter()
            .find(|e| e.id == id)
            .cloned()
    }

    fn top_entry(&self) -> Option<Entry> {
        self.inner.borrow().entries.last().cloned()
    }

    /// Builds the overlay layer. Add it as the last child of the window's root view.
    pub fn render(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        let entries: Vec<Entry> = self.inner.borrow().entries.clone();
        if entries.is_empty() {
            return div().into_any_element();
        }
        let viewport = window.viewport_size();
        let mut layer = div().absolute().top_0().left_0().size_full();
        for entry in entries {
            layer = layer.child(self.render_entry(&entry, viewport, window, cx));
        }
        deferred(layer)
            .with_priority(LAYER_PRIORITY)
            .into_any_element()
    }

    fn render_entry(
        &self,
        entry: &Entry,
        viewport: gpui::Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let spec = &entry.spec;
        let margin = spec.margin;
        let top_right = matches!(spec.place, Place::TopRight);
        let mut max_w = viewport.width - if top_right { TOP_RIGHT_SIDE } else { margin } * 2.;
        let mut max_h = viewport.height - margin * 2.;
        let height = viewport.height;
        let (top, right) = match spec.place {
            Place::Centre => (px(0.), px(0.)),
            Place::UpperCentre(fraction) => {
                let top = height * fraction;
                max_h = height - top - margin;
                (top, px(0.))
            }
            Place::TopRight => {
                max_h = height - TOP_RIGHT_TOP - TOP_RIGHT_BOTTOM;
                let (top, right) = top_right_offsets(viewport.width);
                if viewport.width <= TOP_RIGHT_NARROW {
                    (top, spec.narrow_right_inset)
                } else {
                    (top, right)
                }
            }
            Place::Trigger(trigger) => {
                let below = height - trigger.bottom() - margin;
                let above = trigger.top() - margin;
                let room = below.max(above) - POPOVER_GAP;
                max_h = max_h.min(room.max(MIN_POPOVER_HEIGHT));
                (px(0.), px(0.))
            }
            Place::Point(_) => {
                max_h = max_h.min(MENU_MAX_HEIGHT);
                (px(0.), px(0.))
            }
        };
        if let Some(fraction) = spec.width_fraction {
            max_w = max_w.min(viewport.width * fraction);
        }
        if let Some(fraction) = spec.height_fraction {
            max_h = max_h.min(height * fraction);
        }
        let body = match &entry.spec.body {
            Body::Custom(content) => content(window, cx),
            Body::Menu(menu) => self.render_menu(entry, menu, cx),
        };
        let panel = self.panel(entry, body, max_w.max(px(0.)), max_h.max(px(0.)), cx);
        let n = entry.id.0;
        match entry.spec.place {
            Place::Centre | Place::UpperCentre(_) | Place::TopRight => {
                let scrim = if top_right {
                    gpui::transparent_black()
                } else if let Some(opacity) = spec.canvas_scrim_opacity {
                    gpui::black().alpha(opacity)
                } else {
                    cx.theme().colors.scrim
                };
                let centred = matches!(spec.place, Place::Centre);
                let id = entry.id;
                let pressed = entry.pressed_scrim.clone();
                let allow = entry.spec.close_on_scrim;
                let can_close = entry.spec.can_close.clone();
                let down_pressed = pressed.clone();
                let down_stack = self.clone();
                let stack = self.clone();
                div()
                    .id(("vile-overlay-scrim", n))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .when(centred, |d| d.items_center())
                    .when(!centred, |d| d.items_start().pt(top))
                    .when(!top_right, |d| d.justify_center())
                    .when(top_right, |d| d.justify_end().pr(right))
                    .bg(scrim)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, move |event, _, _| {
                        let consumed = down_stack.inner.borrow_mut().consumed_press.take();
                        down_pressed.set(consumed != Some(event.position));
                    })
                    .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                        let was_pressed = pressed.replace(false);
                        let guard_ok = can_close.as_ref().is_none_or(|f| f(cx));
                        if was_pressed && allow && guard_ok && stack.top() == Some(id) {
                            stack.close(id, window, cx);
                        }
                    })
                    .child(panel)
                    .into_any_element()
            }
            Place::Trigger(trigger) => anchored()
                .anchor(Anchor::TopLeft)
                .attach(trigger, Anchor::BottomLeft)
                .offset(point(px(0.), POPOVER_GAP))
                .snap_to_window_with_margin(margin)
                .child(panel)
                .into_any_element(),
            Place::Point(at) => anchored()
                .anchor(Anchor::TopLeft)
                .position(at)
                .snap_to_window_with_margin(margin)
                .child(panel)
                .into_any_element(),
        }
    }

    fn panel(
        &self,
        entry: &Entry,
        body: AnyElement,
        max_w: Pixels,
        max_h: Pixels,
        cx: &mut App,
    ) -> Stateful<gpui::Div> {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let canvas = entry.spec.canvas_scrim_opacity.is_some();
        let n = entry.id.0;
        let id = entry.id;
        let kind = entry.spec.kind;
        let radius = entry.spec.radius.unwrap_or_else(|| match kind {
            OverlayKind::ContextMenu => px(10.),
            _ => theme.metrics.radius_panel,
        });
        let (shadow_y, shadow_blur, shadow_opacity) = match entry.spec.place {
            Place::UpperCentre(_) => (8., 24., 0.2),
            Place::TopRight => (12., 30., 4. / 15.),
            Place::Point(_) => (8., 28., 1. / 3.),
            _ => (16., 60., 4. / 15.),
        };
        let default_width = match kind {
            OverlayKind::Sheet => Some(SHEET_WIDTH),
            OverlayKind::Dialog => Some(DIALOG_WIDTH),
            OverlayKind::ContextMenu => Some(MENU_WIDTH),
            OverlayKind::Popover => None,
        };
        let mut panel = div()
            .id(("vile-overlay-panel", n))
            .debug_selector(|| "overlay-panel".into())
            .track_focus(&entry.panel)
            .on_key_down({
                let stack = self.clone();
                move |event, window, cx| {
                    if stack.handle_key(event, window, cx) {
                        cx.stop_propagation();
                    }
                }
            })
            .occlude()
            .flex()
            .flex_col()
            .max_w(max_w)
            .max_h(max_h)
            .bg(if canvas {
                colors.background
            } else {
                colors.surface_raised
            })
            .border_1()
            .border_color(if canvas {
                colors.key_border
            } else {
                colors.border_strong
            })
            .rounded(radius)
            .shadow(vec![
                BoxShadow::new(px(0.), px(shadow_y), gpui::black().alpha(shadow_opacity))
                    .blur_radius(px(shadow_blur)),
            ])
            .overflow_hidden()
            .text_color(colors.text);
        if let Some(width) = entry.spec.width.or(default_width) {
            panel = panel.w(width.min(max_w));
        }
        let stack = self.clone();
        let pressed = entry.pressed_scrim.clone();
        let pressed_up = entry.pressed_scrim.clone();
        panel = panel
            .on_mouse_down(MouseButton::Left, move |_, _, _| pressed.set(false))
            .on_mouse_up(MouseButton::Left, move |_, _, _| pressed_up.set(false));
        if !kind.is_modal() {
            panel = panel.on_mouse_down_out(move |event, window, cx| {
                if stack.top() == Some(id) {
                    stack.inner.borrow_mut().consumed_press = Some(event.position);
                    stack.close(id, window, cx);
                }
            });
        }
        panel
            .child(div().size_0().track_focus(&entry.start))
            .child(
                div()
                    .id(("vile-overlay-scroll", n))
                    .debug_selector(|| "overlay-scroll".into())
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .child(div().min_w_0().max_w_full().child(body)),
            )
            .child(div().size_0().track_focus(&entry.end))
    }

    fn render_menu(&self, entry: &Entry, menu: &Rc<ContextMenu>, cx: &mut App) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let space = theme.metrics.space_2;
        let selected = entry.selected.get();
        let mut list = div()
            .id(("vile-context-menu", entry.id.0))
            .role(Role::Menu)
            .flex()
            .flex_col()
            .gap(px(1.))
            .p(theme.metrics.space_1)
            .text_size(px(12.))
            .line_height(px(16.8));
        for (ix, menu_entry) in menu.entries.iter().enumerate() {
            let item = match menu_entry {
                MenuEntry::Separator => {
                    list = list.child(
                        div()
                            .h(px(1.))
                            .my(px(2.))
                            .mx(px(5.))
                            .bg(colors.border_strong),
                    );
                    continue;
                }
                MenuEntry::Item(item) => item,
            };
            let enabled = item.enabled();
            let is_selected = enabled && selected == Some(ix);
            let mut row = div()
                .id(("vile-menu-item", entry.id.0 * 10_000 + ix))
                .role(Role::MenuItem)
                .aria_label(item.label.clone())
                .flex()
                .items_center()
                .gap(theme.metrics.space_4)
                .min_h(px(29.))
                .px(space)
                .py(theme.metrics.space_1)
                .rounded(px(5.))
                .text_color(if enabled {
                    colors.text
                } else {
                    colors.text_muted
                })
                .child(div().min_w_0().truncate().child(item.label.clone()));
            if let Some(reason) = &item.disabled {
                row = row
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(colors.text_muted)
                            .child(reason.clone()),
                    )
                    .aria_description(reason.clone())
                    .a11y_synthetic_children(|b| b.parent_node().set_disabled())
                    .tooltip(Tooltip::text(reason.clone()));
            }
            if let Some(hint) = &item.hint {
                row = row.child(
                    div()
                        .flex_none()
                        .ml_auto()
                        .whitespace_nowrap()
                        .text_size(px(10.))
                        .text_color(colors.text_muted)
                        .child(hint()),
                );
            }
            if is_selected {
                row = row.bg(colors.selection);
            }
            if enabled {
                let stack = self.clone();
                let id = entry.id;
                let hover_cell = entry.selected.clone();
                row = row
                    .hover(|s| s.bg(colors.selection_hover))
                    .on_hover(move |hovered, window, _| {
                        if *hovered && hover_cell.get() != Some(ix) {
                            hover_cell.set(Some(ix));
                            window.refresh();
                        }
                    })
                    .on_click(move |_, window, cx| stack.select_menu_item(id, ix, window, cx));
            }
            list = list.child(row);
        }
        list.into_any_element()
    }

    /// Closes the menu, then runs the item's callback.
    fn select_menu_item(&self, id: OverlayId, index: usize, window: &mut Window, cx: &mut App) {
        let Some(entry) = self.entry(id) else { return };
        let Body::Menu(menu) = &entry.spec.body else {
            return;
        };
        let Some(item) = menu.item_at(index) else {
            return;
        };
        if !item.enabled() {
            return;
        }
        let on_select = item.on_select.clone();
        self.close(id, window, cx);
        if let Some(on_select) = on_select {
            on_select(window, cx);
        }
    }

    /// Window-level key handling. Returns true when the key was consumed.
    fn handle_key(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
        let Some(top) = self.top_entry() else {
            return false;
        };
        let mods = &event.keystroke.modifiers;
        let plain = !(mods.control || mods.alt || mods.platform || mods.function);
        if !plain {
            return false;
        }
        match event.keystroke.key.as_str() {
            "escape" if !mods.shift => {
                if top.spec.can_close.as_ref().is_none_or(|f| f(cx)) {
                    self.close(top.id, window, cx);
                }
                true
            }
            "tab" if top.spec.kind.is_modal() => {
                trap_tab(&top, mods.shift, window, cx);
                true
            }
            key => match &top.spec.body {
                Body::Menu(menu) if !mods.shift => self.menu_key(&top, menu, key, window, cx),
                _ => false,
            },
        }
    }

    fn menu_key(
        &self,
        entry: &Entry,
        menu: &Rc<ContextMenu>,
        key: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let enabled = menu.enabled_indices();
        let current = entry.selected.get();
        let pos = current.and_then(|c| enabled.iter().position(|&i| i == c));
        let next = match key {
            "down" => match pos {
                Some(p) => enabled.get((p + 1) % enabled.len().max(1)).copied(),
                None => enabled.first().copied(),
            },
            "up" => match pos {
                Some(p) => enabled
                    .get((p + enabled.len().max(1) - 1) % enabled.len().max(1))
                    .copied(),
                None => enabled.last().copied(),
            },
            "home" => enabled.first().copied(),
            "end" => enabled.last().copied(),
            "enter" => {
                if let Some(index) = current {
                    self.select_menu_item(entry.id, index, window, cx);
                }
                return true;
            }
            _ => return false,
        };
        entry.selected.set(next);
        window.refresh();
        true
    }
}

/// Moves focus to the next or previous tab stop inside the panel, wrapping at the ends.
/// Two zero-size tab stops (sentinels) bracket the panel content; landing on one means the
/// next stop would leave the panel, so focus jumps to the other end.
fn trap_tab(entry: &Entry, reverse: bool, window: &mut Window, cx: &mut App) {
    let inside = entry.panel.contains_focused(window, cx) && !entry.panel.is_focused(window);
    let step = |window: &mut Window, cx: &mut App| {
        if reverse {
            window.focus_prev(cx)
        } else {
            window.focus_next(cx)
        }
    };
    if inside {
        step(window, cx);
    } else if reverse {
        window.focus(&entry.end, cx);
        step(window, cx);
    } else {
        window.focus(&entry.start, cx);
        step(window, cx);
    }
    if !reverse && entry.end.is_focused(window) {
        window.focus(&entry.start, cx);
        step(window, cx);
    } else if reverse && entry.start.is_focused(window) {
        window.focus(&entry.end, cx);
        step(window, cx);
    }
    if entry.start.is_focused(window) || entry.end.is_focused(window) {
        // No real tab stop inside: keep focus on the panel.
        window.focus(&entry.panel, cx);
    }
}
