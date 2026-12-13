//! The keycode picker: a floating category bar and one popup anchored to the active category
//! (`Picker.svelte`, styled by `canvas.css` `.floating-*`). State and rules live in
//! `vile_app_core::picker`; this view draws them and runs the model commands.
//!
//! The view sits in the shell's `picker-slot`, which covers the board area. Only the bar and the
//! popup take the pointer. The popup opens through the bar, through the model's `FindKeycode`
//! effect (⌘F) and through `ToggleBaseTarget`. The model hears about it as
//! `Command::KeycodePicker(open)` so Escape handling stays in order.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, ListAlignment, ListOffset, ListState,
    MouseDownEvent, ParentElement, Pixels, Render, Role, StatefulInteractiveElement, Styled,
    Subscription, WeakEntity, Window, canvas, div, list, prelude::*, px,
};
use vile_app_core::app::Command;
use vile_app_core::picker::{
    CATEGORY_BAR_LABEL, CLOSE_LABEL, CLOSE_TEXT, CLOSE_TITLE, EscapeOutcome, POPUP_LABEL,
    PickerCategory, PickerState, RESULTS_SECTION_LABEL, SEARCH_ALL_BUTTON, SEARCH_ANCHOR,
    SEARCH_BUTTON_LABEL, SEARCH_BUTTON_TITLE, SEARCH_INPUT_LABEL, SearchKey, categories,
};
use vile_session::dto::SearchHitDto;
use vile_ui::controls::{Button, ButtonVariant, Icon, IconElement};
use vile_ui::focus::{Roving, RovingKey, roving_keys};
use vile_ui::text_input::{TextInput, TextInputEvent};
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::layer_bar::Chrome;
use super::picker_tiles::{self as tiles, GAP, MIN_TILE_W, Row};
use super::{AppState, Shell};

pub use super::picker_tiles::TileDrag;

mod builder;

/// Popup width and height caps (`.floating-popup`, the settled 480×520).
const POPUP_W: f32 = 480.;
const POPUP_H: f32 = 520.;
const POPUP_PAD: f32 = 16.;
/// Bar clearance from the bottom edge and the sides (`.floating-picker-host`).
const HOST_BOTTOM: f32 = 38.;
const HOST_SIDE: f32 = 22.;
const MARGIN: f32 = 12.;
const SEARCH_LIMIT: usize = 4096;

/// Bottom inset for the feature editor's scrollport while the picker bar is present.
pub(crate) fn feature_clearance(bar_height: Option<Pixels>) -> Pixels {
    bar_height.map_or(px(128.), |height| height + px(HOST_BOTTOM + 8.))
}

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The picker view: bar, popup, search and tiles.
pub struct PickerView {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    fallback_focus: FocusHandle,
    chrome: Rc<Chrome>,
    ps: PickerState,
    input: Entity<TextInput>,
    _input_sub: Subscription,
    _observe: Subscription,
    popup_focus: FocusHandle,
    body_header_focus: FocusHandle,
    region_focus: FocusHandle,
    results_focus: FocusHandle,
    handles: Vec<FocusHandle>,
    roving: Roving,
    cats: Vec<PickerCategory>,
    cats_rev: Option<u64>,
    hits: Vec<SearchHitDto>,
    hits_key: Option<(String, u64)>,
    names: Vec<String>,
    row_of: Vec<usize>,
    rows: Rc<RefCell<Vec<Row>>>,
    layout_key: Option<(String, u64, bool, String, usize)>,
    list: ListState,
    highlight: Rc<Cell<usize>>,
    cols: Rc<Cell<usize>>,
    error: String,
    trigger: Option<FocusHandle>,
    return_focus: Option<FocusHandle>,
    host: Rc<Cell<Bounds<Pixels>>>,
    bar_bounds: Rc<Cell<Bounds<Pixels>>>,
    popup_bounds: Rc<Cell<Bounds<Pixels>>>,
    triggers: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    synced_open: bool,
    preview: Result<vile_session::dto::KeycodeView, String>,
    kind_menu: bool,
    close_focus: FocusHandle,
    last_popup_focus: Option<FocusHandle>,
    builder_kind_focus: FocusHandle,
    pub(super) builder_preview_focus: FocusHandle,
    pub(super) builder_tap_focus: FocusHandle,
    pub(super) builder_layer_handles: Vec<FocusHandle>,
    pub(super) builder_layer_roving: Roving,
    pub(super) builder_mod_handles: Vec<FocusHandle>,
    pub(super) builder_mod_roving: Roving,
    pub(super) builder_side_handles: Vec<FocusHandle>,
    pub(super) builder_side_roving: Roving,
}

impl PickerView {
    /// A picker over `state`. `fallback_focus` (the board) gets focus when nothing else can.
    pub fn new(
        state: Entity<AppState>,
        shell: WeakEntity<Shell>,
        fallback_focus: FocusHandle,
        chrome: Rc<Chrome>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextInput::new("Search Basic", cx)
                .label(SEARCH_INPUT_LABEL)
                .escape_bubbles(false)
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Changed(q) => {
                    this.kind_menu = false;
                    this.ps.set_query(q);
                    cx.notify();
                }
                TextInputEvent::Submitted(_) => this.search_key("Enter", window, cx),
                TextInputEvent::Cancelled => this.escape(window, cx),
            },
        );
        let _observe = cx.observe(&state, |_, _, cx| cx.notify());
        let handles: Vec<FocusHandle> = (0..11).map(|_| cx.focus_handle()).collect();
        Self {
            roving: Roving::new(handles.clone()),
            handles,
            state,
            shell,
            fallback_focus,
            chrome,
            ps: PickerState::new(),
            input,
            _input_sub: sub,
            _observe,
            popup_focus: cx.focus_handle(),
            body_header_focus: cx.focus_handle(),
            region_focus: cx.focus_handle(),
            results_focus: cx.focus_handle().tab_index(1).tab_stop(true),
            cats: Vec::new(),
            cats_rev: None,
            hits: Vec::new(),
            hits_key: None,
            names: Vec::new(),
            row_of: Vec::new(),
            rows: Rc::new(RefCell::new(Vec::new())),
            layout_key: None,
            list: ListState::new(0, ListAlignment::Top, px(300.)),
            highlight: Rc::new(Cell::new(0)),
            cols: Rc::new(Cell::new(5)),
            error: String::new(),
            trigger: None,
            return_focus: None,
            host: Rc::default(),
            bar_bounds: Rc::default(),
            popup_bounds: Rc::default(),
            triggers: Rc::default(),
            synced_open: false,
            preview: Err(String::new()),
            kind_menu: false,
            close_focus: cx.focus_handle().tab_stop(true),
            last_popup_focus: None,
            builder_kind_focus: cx.focus_handle().tab_stop(true),
            builder_preview_focus: cx.focus_handle().tab_stop(true),
            builder_tap_focus: cx.focus_handle().tab_stop(true),
            builder_layer_handles: Vec::new(),
            builder_layer_roving: Roving::new(Vec::new()),
            builder_mod_handles: Vec::new(),
            builder_mod_roving: Roving::new(Vec::new()),
            builder_side_handles: Vec::new(),
            builder_side_roving: Roving::new(Vec::new()),
        }
    }

    /// The region's own handle (`.floating-picker-host`): the category bar.
    pub fn region_focus(&self) -> FocusHandle {
        self.region_focus.clone()
    }

    /// Where focus goes when ⌃Tab enters the region without a remembered element: the first
    /// bar button, the search button (`entryPoint` takes the first focusable element).
    pub fn entry_focus(&self) -> FocusHandle {
        self.handles[0].clone()
    }

    /// The popup is open.
    pub fn is_open(&self) -> bool {
        self.ps.open
    }

    /// The picker's own state.
    pub fn picker_state(&self) -> &PickerState {
        &self.ps
    }

    /// The search field's focus handle.
    pub fn search_focus(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    /// Focus handle for builder modifier toggle `i`.
    pub fn builder_mod_focus(&self, i: usize) -> Option<FocusHandle> {
        self.builder_mod_handles.get(i).cloned()
    }

    /// The tiles in screen order (names), as last laid out.
    pub fn tile_names(&self) -> &[String] {
        &self.names
    }

    /// Sets the search text as typing would.
    pub fn type_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.set_text(query, window, cx));
        self.ps.set_query(query);
        cx.notify();
    }

    /// A press on the category button `name` (or the search button, `"Search"`).
    pub fn show(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let ix = if name == SEARCH_ANCHOR {
            0
        } else {
            self.cats
                .iter()
                .position(|c| c.name == name)
                .map_or(1, |i| i + 1)
        };
        self.show_at(name, ix, window, cx);
    }

    fn show_at(&mut self, name: &str, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.kind_menu = false;
        self.return_focus = None;
        if self.ps.show(name) {
            self.trigger = self.handles.get(ix).cloned();
            self.reset_input(window, cx);
            let f = self.search_focus(cx);
            window.focus(&f, cx);
        }
        self.after_change(cx);
    }

    /// The find-keycode shortcut: opens the search, or closes it when it is the open view.
    pub fn find_keycode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.kind_menu = false;
        let active = window.focused(cx);
        let previous = self.return_focus.take();
        if self.ps.find_keycode() {
            self.restore_focus(window, cx);
            self.after_change(cx);
            return;
        }
        let inside = self.popup_focus.contains_focused(window, cx);
        self.trigger = self.handles.first().cloned();
        self.return_focus = if inside { previous } else { active };
        self.reset_input(window, cx);
        let f = self.search_focus(cx);
        window.focus(&f, cx);
        self.after_change(cx);
    }

    /// Opens the picker on the "Basic" category without toggling closed if it is already open.
    pub fn open_basic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.kind_menu = false;
        if self.ps.open && !self.ps.searching && self.ps.category == "Basic" {
            let f = self.search_focus(cx);
            window.focus(&f, cx);
            cx.notify();
            return;
        }
        self.show("Basic", window, cx);
    }

    fn reset_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = self.ps.placeholder();
        self.input.update(cx, |i, cx| {
            i.set_text("", window, cx);
            i.set_placeholder(placeholder, cx);
        });
    }

    fn after_change(&mut self, cx: &mut Context<Self>) {
        if !self.ps.open {
            self.popup_bounds.set(Bounds::default());
            self.chrome.picker_popup.set(None);
        }
        if self.synced_open != self.ps.open {
            self.synced_open = self.ps.open;
            let open = self.ps.open;
            // The model call has no effects; it may run while the shell is mid-update.
            self.state
                .update(cx, |s, _| s.model.dispatch(Command::KeycodePicker(open)));
        }
        cx.notify();
    }

    fn restore_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self
            .return_focus
            .take()
            .or_else(|| self.trigger.clone())
            .unwrap_or_else(|| self.fallback_focus.clone());
        window.focus(&target, cx);
    }

    /// Closes the popup and restores focus.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.kind_menu = false;
        self.ps.hide();
        self.restore_focus(window, cx);
        self.after_change(cx);
    }

    /// Escape: closes kind menu, else back to the search field from the results, else close.
    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ps.open && self.kind_menu {
            self.kind_menu = false;
            cx.notify();
            return;
        }
        let in_results = self.results_focus.is_focused(window);
        match self.ps.escape(in_results) {
            EscapeOutcome::Ignored => {}
            EscapeOutcome::FocusSearch => {
                let f = self.search_focus(cx);
                window.focus(&f, cx);
            }
            EscapeOutcome::Closed => {
                self.restore_focus(window, cx);
                self.after_change(cx);
            }
        }
    }

    fn outside_down(&mut self, at: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        if self.ps.open
            && !self.popup_bounds.get().contains(&at)
            && !self.bar_bounds.get().contains(&at)
        {
            self.kind_menu = false;
            self.ps.pointer_down_outside();
            self.after_change(cx);
        }
    }

    /// An arrow or Enter in the search field.
    pub fn search_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.ps.search_key(key, self.names.len()) {
            SearchKey::Ignored => {}
            SearchKey::Moved(i) => self.reveal(i, cx),
            SearchKey::Pick(i) => self.pick_index(i, window, cx),
        }
    }

    fn reveal(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(r) = self.row_of.get(i) {
            let row = r + 1;
            // A jump (for example End) can land outside the measured overdraw. In that case
            // anchor directly to the row and let the list measure it during the next layout.
            if self.list.item_is_below_viewport(row).is_none()
                && row > self.list.logical_scroll_top().item_ix
            {
                self.list.scroll_to(ListOffset {
                    item_ix: row,
                    offset_in_item: px(0.),
                });
            } else {
                self.list.scroll_to_reveal_item(row);
            }
        }
        cx.notify();
    }

    /// Chooses the tile at screen index `i`: assigns it, or sets the builder's tap key.
    pub fn pick_index(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.names.get(i).cloned() else {
            return;
        };
        let key = self.state.read(cx).model.session().keycode_view(&name);
        match key {
            Err(e) => self.error = e,
            Ok(key) => {
                self.error.clear();
                if self.ps.builder_base {
                    self.ps.apply_base_choice(key.code);
                    self.reset_input(window, cx);
                } else if let Some(shell) = self.shell.upgrade() {
                    shell.update(cx, |s, cx| s.dispatch(Command::Assign(key), window, cx));
                }
            }
        }
        cx.notify();
    }

    fn results_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.names.len();
        if n == 0 {
            return;
        }
        let cols = self.cols.get().max(1);
        let h = self.ps.highlight.min(n - 1);
        let next = match e.keystroke.key.as_str() {
            "left" => h.saturating_sub(1),
            "right" => (h + 1).min(n - 1),
            "up" => h.saturating_sub(cols),
            "down" => (h + cols).min(n - 1),
            "home" => 0,
            "end" => n - 1,
            "enter" | "space" => {
                self.pick_index(h, window, cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        self.ps.highlight = next;
        self.reveal(next, cx);
        cx.stop_propagation();
    }

    /// Reads hits, categories and rows for the current state.
    fn sync(&mut self, popup_w: f32, cx: &mut Context<Self>) {
        let state = self.state.clone();
        let model = &state.read(cx).model;
        let (Some(view), session) = (model.view(), model.session()) else {
            return;
        };
        let rev = view.revision;
        if self.cats_rev != Some(rev) {
            self.cats = categories(&session.search_keycodes("", SEARCH_LIMIT));
            self.cats_rev = Some(rev);
        }
        if !self.ps.open {
            return;
        }
        if self.ps.building() {
            self.compose_preview(cx);
        }
        let key = (self.ps.query.clone(), rev);
        if self.hits_key.as_ref() != Some(&key) {
            self.hits = session.search_keycodes(&self.ps.query, SEARCH_LIMIT);
            self.hits_key = Some(key);
        }
        let inner = popup_w - 2. * (POPUP_PAD + 1.);
        let cols = (((inner + GAP) / (MIN_TILE_W + GAP)) as usize).max(1);
        self.cols.set(cols);
        let lk = (
            self.ps.query.clone(),
            rev,
            self.ps.searching,
            self.ps.category.clone(),
            cols,
        );
        if self.layout_key.as_ref() != Some(&lk) {
            let scope_changed = self
                .layout_key
                .as_ref()
                .is_none_or(|o| o.0 != lk.0 || o.2 != lk.2 || o.3 != lk.3);
            let sections = self.ps.sections(&self.hits);
            let (rows, row_of) = tiles::layout(&sections, Some(view), cols);
            self.names = sections
                .iter()
                .flat_map(|s| s.hits.iter().map(|h| h.name.clone()))
                .collect();
            let old = self.list.item_count();
            *self.rows.borrow_mut() = rows;
            self.row_of = row_of;
            let new = self.rows.borrow().len();
            if scope_changed {
                self.list.reset(0);
                self.list.splice_focusable(
                    0..0,
                    std::iter::once(Some(self.body_header_focus.clone()))
                        .chain(std::iter::repeat_n(None, new)),
                );
            } else {
                self.list.splice(1..old, new);
            }
            self.layout_key = Some(lk);
        }
        self.highlight.set(self.ps.highlight);
    }
}

fn measure(cell: Rc<Cell<Bounds<Pixels>>>, this: WeakEntity<PickerView>) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            if cell.get() != bounds {
                cell.set(bounds);
                let this = this.clone();
                window.defer(cx, move |_, cx| {
                    this.update(cx, |_, cx| cx.notify()).ok();
                });
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

impl Render for PickerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (hidden, target, choosing_base) = {
            let m = &self.state.read(cx).model;
            (
                m.view().is_none() || (m.ui.canvas_panel && m.active_feature_path().is_empty()),
                m.target_label(),
                m.ui.base_target,
            )
        };
        if hidden {
            self.chrome.picker_bar.set(None);
            self.chrome.picker_popup.set(None);
            return div().into_any_element();
        }
        let bar_b = self.bar_bounds.get();
        let bar_bounds = (bar_b.size.width > px(0.) && bar_b.size.height > px(0.)).then_some(bar_b);
        let previous = self.chrome.picker_bar.replace(bar_bounds);
        if previous.map(|b| b.size.height) != bar_bounds.map(|b| b.size.height)
            && let Some(shell) = self.shell.upgrade()
        {
            let shell = shell.read(cx);
            let (board, workspaces) = (shell.board.clone(), shell.workspaces.clone());
            window.defer(cx, move |_, cx| {
                board.update(cx, |_, cx| cx.notify());
                workspaces.update(cx, |_, cx| cx.notify());
            });
        }
        if self.ps.open {
            let pop_b = self.popup_bounds.get();
            self.chrome
                .picker_popup
                .set((pop_b.size.width > px(0.) && pop_b.size.height > px(0.)).then_some(pop_b));
        } else {
            self.chrome.picker_popup.set(None);
        }
        let theme = cx.theme().clone();
        let (c, m) = (&theme.colors, &theme.metrics);
        let host = self.host.get();
        let host_w: f32 = host.size.width.into();
        let viewport_w = window.viewport_size().width;
        let host_side = if viewport_w <= px(1200.) {
            18.
        } else {
            HOST_SIDE
        };
        let popup_w = if host_w > 0. {
            (host_w - 2. * MARGIN).clamp(1., POPUP_W)
        } else {
            POPUP_W
        };
        self.sync(popup_w, cx);
        self.roving.sync(window);
        let this = cx.entity().downgrade();

        // The category bar.
        let open = self.ps.open;
        let anchor = self.ps.anchor.clone();
        let mut bar = div()
            .id("picker-bar")
            .debug_selector(|| "picker-bar".into())
            .track_focus(&self.region_focus)
            .role(Role::Group)
            .aria_label(CATEGORY_BAR_LABEL)
            .occlude()
            .relative()
            .flex()
            .flex_row()
            .flex_wrap()
            .min_w_0()
            .max_w_full()
            .items_center()
            .gap(m.space_1)
            .p(m.space_1)
            .bg(c.surface_raised)
            .border_1()
            .border_color(c.border_strong)
            .rounded(px(12.))
            .shadow_lg()
            .child(measure(self.bar_bounds.clone(), this.clone()));
        let button = |ix: usize, name: &str| {
            let active = open && anchor == name;
            let h = self.handles[ix].clone();
            let triggers = self.triggers.clone();
            let key = name.to_string();
            let n = name.to_string();
            let probe = canvas(
                move |bounds, _, _| {
                    triggers.borrow_mut().insert(key.clone(), bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full();
            div()
                .id(("picker-cat", ix))
                .debug_selector({
                    let n = n.clone();
                    move || format!("picker-cat-{n}")
                })
                .role(Role::Button)
                .aria_expanded(active)
                .relative()
                .track_focus(&h)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .min_h(px(34.))
                .px(px(7.))
                .rounded(m.radius_control)
                .border_1()
                .border_color(if active {
                    c.border_strong
                } else {
                    gpui::transparent_black()
                })
                .when(active, |d| d.bg(c.control))
                .text_size(if (px(900.)..=px(1200.)).contains(&viewport_w) {
                    m.font_size_xs
                } else {
                    m.font_size_sm
                })
                .text_color(if active || ix == 0 {
                    c.text
                } else {
                    c.text_muted
                })
                .cursor_pointer()
                .hover(|s| s.bg(c.control).text_color(c.text))
                .focus_visible(|s| s.border_color(c.focus_ring))
                .child(probe)
        };
        let search = button(0, SEARCH_ANCHOR)
            .aria_label(SEARCH_BUTTON_LABEL)
            .w(px(35.))
            .tooltip(Tooltip::text(SEARCH_BUTTON_TITLE))
            .child(IconElement::new(Icon::Search).size(px(16.)).color(c.text))
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.show_at(SEARCH_ANCHOR, 0, window, cx);
            }));
        bar = bar.child(search).child(
            div()
                .flex_none()
                .w(px(1.))
                .h(px(19.))
                .mx(px(4.))
                .bg(c.border_strong),
        );
        for (i, cat) in self.cats.iter().enumerate() {
            let ix = i + 1;
            if ix >= self.handles.len() {
                break;
            }
            let name = cat.name.clone();
            bar = bar.child(
                button(ix, &cat.name)
                    .aria_label(cat.short.clone())
                    .tooltip(Tooltip::text(cat.title.clone()))
                    .child(cat.short.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.show_at(&name, ix, window, cx);
                    })),
            );
        }
        let n_buttons = (self.cats.len() + 1).min(self.handles.len());
        self.roving.set_items(self.handles[..n_buttons].to_vec());
        let bar = roving_keys(bar, &self.roving, |cur, key, len| match key {
            RovingKey::Left => Some((cur + len - 1) % len),
            RovingKey::Right => Some((cur + 1) % len),
            RovingKey::Home => Some(0),
            RovingKey::End => len.checked_sub(1),
            _ => None,
        });

        let popup = open.then(|| self.popup(popup_w, &target, choosing_base, &theme, window, cx));
        if !open {
            self.last_popup_focus = None;
        }

        let outside = self.popup_bounds.clone();
        let bar_bounds = self.bar_bounds.clone();
        let host_probe = {
            let t = this.clone();
            canvas(
                {
                    let host = self.host.clone();
                    let t = t.clone();
                    move |bounds, window, cx| {
                        if host.get() != bounds {
                            host.set(bounds);
                            let t = t.clone();
                            window.defer(cx, move |_, cx| {
                                t.update(cx, |_, cx| cx.notify()).ok();
                            });
                        }
                    }
                },
                move |_, _, window, _| {
                    let t = t.clone();
                    let (outside, bar_bounds) = (outside.clone(), bar_bounds.clone());
                    window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            let _ = (&outside, &bar_bounds);
                            t.update(cx, |p, cx| p.outside_down(e.position, cx)).ok();
                        }
                    });
                },
            )
            .absolute()
            .size_full()
        };

        div()
            // No id, role or focus handle here: the root covers the board area and must not
            // take pointer events. Only the bar and the popup do.
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .child(host_probe)
            .child(
                div()
                    .absolute()
                    .left(px(host_side))
                    .right(px(host_side))
                    .bottom(px(HOST_BOTTOM))
                    .flex()
                    .justify_center()
                    .child(bar),
            )
            .children(popup)
            .into_any_element()
    }
}

impl PickerView {
    fn popup(
        &mut self,
        width: f32,
        target: &str,
        choosing_base: bool,
        theme: &vile_ui::theme::Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (c, m) = (&theme.colors, &theme.metrics);
        let host = self.host.get();
        let trig = self.triggers.borrow().get(&self.ps.anchor).copied();
        let host_w: f32 = host.size.width.into();
        let (left, bottom, height) = match trig {
            Some(t) if host_w > 0. => {
                let cx_in_host: f32 = (t.center().x - host.origin.x).into();
                let left = (cx_in_host - width / 2.)
                    .min(host_w - MARGIN - width)
                    .max(MARGIN);
                let top_in_host: f32 = (t.origin.y - host.origin.y).into();
                let host_h: f32 = host.size.height.into();
                let bottom = host_h - top_in_host + MARGIN;
                (left, bottom, POPUP_H.min(top_in_host - 2. * MARGIN).max(0.))
            }
            _ => (MARGIN, HOST_BOTTOM + 60., POPUP_H),
        };
        let this = cx.entity().downgrade();
        let hint = self.ps.target_text(choosing_base, target);
        let focus = window.focused(cx);
        let reveal_focus = (focus != self.last_popup_focus)
            .then(|| focus.clone())
            .flatten();
        self.last_popup_focus = focus;

        let head = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .mb(px(12.))
            .child(
                div()
                    .id("picker-title")
                    .role(Role::Heading)
                    .text_size(m.font_size_lg)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(self.ps.popup_title()),
            )
            .child(
                div()
                    .id("picker-close")
                    .debug_selector(|| "picker-close".into())
                    .role(Role::Button)
                    .aria_label(CLOSE_LABEL)
                    .tooltip(Tooltip::text(CLOSE_TITLE))
                    .track_focus(&self.close_focus)
                    .focus_visible(|s| s.border_color(c.focus_ring))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded(m.radius_control)
                    .text_size(m.font_size_xxl)
                    .text_color(c.text_muted)
                    .cursor_pointer()
                    .hover(|s| s.bg(c.control))
                    .child(CLOSE_TEXT)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
                    .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                        let m = e.keystroke.modifiers;
                        if !m.modified() && matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            this.close(window, cx);
                        }
                    })),
            );

        let input = div()
            .debug_selector(|| "picker-search".into())
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let key = match e.keystroke.key.as_str() {
                    "down" => "ArrowDown",
                    "up" => "ArrowUp",
                    _ => return,
                };
                this.search_key(key, window, cx);
                cx.stop_propagation();
            }))
            .child(self.input.clone());

        let pick: Pick = {
            let this = this.clone();
            Rc::new(move |i, window, cx| {
                this.update(cx, |p, cx| p.pick_index(i, window, cx)).ok();
            })
        };
        let (rows, highlight, cols) =
            (self.rows.clone(), self.highlight.clone(), self.cols.clone());
        let results = list(self.list.clone(), {
            let this = this.clone();
            move |ix, window, cx| {
                let Some(row) = ix.checked_sub(1) else {
                    return this
                        .update(cx, |p, cx| p.body_header(reveal_focus.as_ref(), window, cx))
                        .unwrap_or_else(|_| div().into_any_element());
                };
                match rows.borrow().get(row) {
                    Some(Row::Heading(name)) => tiles::heading(name, cx),
                    Some(Row::Tiles(cells)) => {
                        tiles::tile_row(cells, cols.get(), highlight.get(), &pick, cx)
                    }
                    None => div().into_any_element(),
                }
            }
        })
        .size_full();

        div()
            .id("picker-popup")
            .debug_selector(|| "picker-popup".into())
            .role(Role::Group)
            .aria_label(POPUP_LABEL)
            .key_context("PickerPopup")
            .tab_group()
            .track_focus(&self.popup_focus)
            .occlude()
            .absolute()
            .left(px(left))
            .bottom(px(bottom))
            .w(px(width))
            .h(px(height))
            .p(px(POPUP_PAD))
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(c.surface_raised)
            .border_1()
            .border_color(c.border_strong)
            .rounded(px(14.))
            .shadow_lg()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let modifiers = e.keystroke.modifiers;
                match e.keystroke.key.as_str() {
                    "escape" => this.escape(window, cx),
                    "tab" if !modifiers.control && !modifiers.alt && !modifiers.platform => {
                        if modifiers.shift {
                            window.focus_prev(cx);
                        } else {
                            window.focus_next(cx);
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(measure(self.popup_bounds.clone(), this.clone()))
            .child(head)
            .child(input)
            .child(
                div()
                    .mt(px(9.))
                    .text_size(m.font_size_xs)
                    .text_color(c.text_muted)
                    .child(hint),
            )
            .child(
                div()
                    .id("picker-results")
                    .debug_selector(|| "picker-results".into())
                    .role(Role::List)
                    .aria_label(RESULTS_SECTION_LABEL)
                    .track_focus(&self.results_focus)
                    .flex_1()
                    .min_h_0()
                    .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                        if this.results_focus.is_focused(window) {
                            this.results_key(e, window, cx);
                        }
                    }))
                    .child(results),
            )
            .into_any_element()
    }

    // The body's first list item contains the controls above the result rows. Keeping it in
    // the list lets a wheel gesture move continuously from builder controls to the last tile.
    fn body_header(
        &mut self,
        reveal_focus: Option<&FocusHandle>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let (c, m) = (&theme.colors, &theme.metrics);
        let visible = self.names.len();
        let count = self.ps.count_line(false, visible);
        let empty = self.ps.empty_notice(false, !self.error.is_empty(), visible);
        let mut col = div()
            .id("picker-body-header")
            .track_focus(&self.body_header_focus)
            .w_full()
            .flex()
            .flex_col();
        if self.ps.building() {
            col = col.child(self.builder(reveal_focus, window, cx));
        }
        if !self.error.is_empty() {
            col = col.child(
                div()
                    .id("picker-error")
                    .role(Role::Alert)
                    .text_color(c.danger)
                    .child(self.error.clone()),
            );
        }
        col = col.child(
            div()
                .id("picker-count")
                .role(Role::Status)
                .mt(px(8.))
                .mb(px(11.))
                .text_size(m.font_size_xs)
                .text_color(c.text_muted)
                .child(count),
        );
        if let Some(e) = empty {
            let mut line = div()
                .flex()
                .flex_wrap()
                .items_center()
                .mb(px(8.))
                .text_size(m.font_size_sm)
                .child(e.text);
            if e.offer_search_all {
                line = line.child(
                    Button::new("picker-search-all", SEARCH_ALL_BUTTON)
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ps.search_all();
                            let p = this.ps.placeholder();
                            this.input.update(cx, |i, cx| i.set_placeholder(p, cx));
                            cx.notify();
                        })),
                );
            }
            col = col.child(line);
        }
        col.into_any_element()
    }
}
