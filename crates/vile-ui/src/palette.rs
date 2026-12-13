//! Command palette widget.
//!
//! [`Palette`] is a generic, provider-driven palette. The app implements [`PaletteProvider`]
//! (ordering, scoring, disabled reasons and running all live there). The widget owns only
//! the interaction: a [`TextInput`] on top, a [`VirtualList`] below and a footer line.
//!
//! Behaviour, after `app/src/components/Palette.svelte`:
//! - Typing re-queries the provider and resets the active row to the first.
//! - Up/Down move the active row while focus stays in the input. Disabled rows stay
//!   reachable. Enter on one runs nothing and shows its reason as a notice. Moving the active
//!   row clears the notice.
//! - Enter on an enabled item with [`PaletteItem::needs_arg`] switches to argument entry:
//!   the prompt line and placeholder change, Enter validates, an error shows inline, and
//!   Escape returns to the list with the old query.
//! - Escape in list mode emits [`PaletteEvent::Dismissed`]. Running an item emits
//!   [`PaletteEvent::Ran`]. The widget never closes itself: [`open_palette`] closes its
//!   overlay on both events; other hosts must do the same.
//!
//! All text comes from the caller ([`PaletteTexts`], [`PaletteItem`], [`ArgSpec`]).
//!
//! Requires [`crate::text_input::bind_keys`] (Enter and Escape reach the palette through the
//! input's actions). The input is created with `escape_bubbles(false)`, so Escape never
//! reaches the overlay stack a second time.
//!
//! GPUI facts (rev 322df1c): `Role` is accesskit's. The list is never focused, so the
//! palette tracks the active row itself and mirrors it with `VirtualList::set_active`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px,
};

use crate::actions::KeyHint;
use crate::list::VirtualList;
use crate::overlay::{OverlayId, OverlaySpec, OverlayStack};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::ActiveTheme;

/// Palette width.
pub const PALETTE_WIDTH: gpui::Pixels = px(560.);
const ROW_HEIGHT: gpui::Pixels = px(30.);
const HEIGHT_FRACTION: f32 = 0.7;
// Reserve the input, footer, gaps, and padding within the palette's 70% height limit.
const PALETTE_CHROME: f32 = 96.;

/// Validates and normalises argument text. `Ok` carries the value passed to `run`; `Err`
/// carries the message shown inline.
pub type Validate = Rc<dyn Fn(&str) -> Result<String, SharedString>>;

/// Argument entry for an item.
#[derive(Clone)]
pub struct ArgSpec {
    /// Line shown above the input while entering the argument.
    pub prompt: SharedString,
    /// Input placeholder while entering the argument.
    pub placeholder: SharedString,
    /// Checks the typed text.
    pub validate: Validate,
}

impl ArgSpec {
    /// Builds a spec from plain closures.
    pub fn new(
        prompt: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        validate: impl Fn(&str) -> Result<String, SharedString> + 'static,
    ) -> Self {
        Self {
            prompt: prompt.into(),
            placeholder: placeholder.into(),
            validate: Rc::new(validate),
        }
    }
}

/// One row, in the order the provider wants it shown.
#[derive(Clone)]
pub struct PaletteItem {
    pub id: SharedString,
    pub label: SharedString,
    /// GPUI keystroke strings for a [`KeyHint`].
    pub hint: Option<Vec<String>>,
    /// When set, the item cannot run and the reason shows inline.
    pub disabled_reason: Option<SharedString>,
    /// When set, running the item first asks for an argument.
    pub needs_arg: Option<ArgSpec>,
}

impl PaletteItem {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint: None,
            disabled_reason: None,
            needs_arg: None,
        }
    }

    pub fn hint<S: Into<String>>(mut self, keystrokes: impl IntoIterator<Item = S>) -> Self {
        self.hint = Some(keystrokes.into_iter().map(Into::into).collect());
        self
    }

    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled_reason = Some(reason.into());
        self
    }

    pub fn needs_arg(mut self, spec: ArgSpec) -> Self {
        self.needs_arg = Some(spec);
        self
    }
}

/// What the app supplies. Ordering and scoring are the provider's job.
pub trait PaletteProvider: 'static {
    /// The rows for `query`, in display order. Called on open, on every query change and on
    /// [`Palette::refresh`].
    fn items(&self, query: &str, cx: &App) -> Vec<PaletteItem>;
    /// Runs an enabled item. `arg` is the validated argument for items with `needs_arg`.
    fn run(&mut self, id: &SharedString, arg: Option<String>, window: &mut Window, cx: &mut App);
}

/// Caller-supplied text.
#[derive(Clone, Default)]
pub struct PaletteTexts {
    /// Accessible name of the dialog.
    pub label: SharedString,
    /// Accessible name of the input.
    pub input_label: SharedString,
    /// Input placeholder in list mode.
    pub placeholder: SharedString,
    /// Shown instead of the list when no item matches.
    pub empty: SharedString,
    /// Footer line.
    pub footer: SharedString,
    /// Optional key caps shown after the footer text.
    pub footer_keys: Option<Vec<String>>,
}

/// Events the palette emits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteEvent {
    /// An item ran (after `PaletteProvider::run` returned).
    Ran {
        id: SharedString,
        arg: Option<String>,
    },
    /// Escape in list mode.
    Dismissed,
}

/// Which stage the palette is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteMode {
    List,
    Arg,
}

struct ArgState {
    item: PaletteItem,
    saved_query: String,
    saved_active: usize,
    error: Option<SharedString>,
}

/// The palette view.
pub struct Palette {
    provider: Box<dyn PaletteProvider>,
    texts: PaletteTexts,
    input: Entity<TextInput>,
    list: Entity<VirtualList>,
    items: Rc<RefCell<Vec<PaletteItem>>>,
    active: Rc<Cell<usize>>,
    query: String,
    notice: Option<SharedString>,
    arg: Option<ArgState>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Palette {
    pub fn new(
        provider: impl PaletteProvider,
        texts: PaletteTexts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextInput::new(texts.placeholder.clone(), cx)
                .escape_bubbles(false)
                .label(texts.input_label.clone())
        });
        let items: Rc<RefCell<Vec<PaletteItem>>> = Rc::default();
        let active: Rc<Cell<usize>> = Rc::default();
        let me = cx.weak_entity();
        let list = {
            let (render_items, sel_active) = (items.clone(), active.clone());
            cx.new(|cx| {
                VirtualList::new(
                    "vile-palette-list",
                    move |ix, _, cx| render_row(&render_items, ix, cx),
                    cx,
                )
                .row_height(ROW_HEIGHT)
                .is_selected(move |ix| sel_active.get() == ix)
                .on_select(move |ix, _, window, cx| {
                    me.update(cx, |p, cx| p.clicked(ix, window, cx)).ok();
                })
            })
        };
        let sub = cx.subscribe_in(&input, window, Self::on_input);
        let mut this = Self {
            provider: Box::new(provider),
            texts,
            input,
            list,
            items,
            active,
            query: String::new(),
            notice: None,
            arg: None,
            _subs: vec![sub],
        };
        this.requery(cx);
        this
    }

    /// The input's focus handle (the overlay host focuses it).
    pub fn input_focus(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    pub fn mode(&self) -> PaletteMode {
        if self.arg.is_some() {
            PaletteMode::Arg
        } else {
            PaletteMode::List
        }
    }

    /// The list-mode query.
    pub fn query(&self) -> &str {
        match &self.arg {
            Some(a) => &a.saved_query,
            None => &self.query,
        }
    }

    pub fn item_ids(&self) -> Vec<SharedString> {
        self.items.borrow().iter().map(|i| i.id.clone()).collect()
    }

    /// The active row, `None` when the list is empty.
    pub fn active(&self) -> Option<usize> {
        (!self.items.borrow().is_empty()).then(|| self.active.get())
    }

    /// The notice shown after Enter or a click on a disabled row.
    pub fn notice(&self) -> Option<&SharedString> {
        self.notice.as_ref()
    }

    /// The argument validation error.
    pub fn error(&self) -> Option<&SharedString> {
        self.arg.as_ref().and_then(|a| a.error.as_ref())
    }

    /// Re-queries the provider with the current query, keeping the active row in range.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.arg.is_none() {
            let keep = self.active.get();
            self.requery(cx);
            self.set_active(keep, cx);
        }
    }

    fn requery(&mut self, cx: &mut Context<Self>) {
        let items = self.provider.items(&self.query, cx);
        let n = items.len();
        *self.items.borrow_mut() = items;
        self.list.update(cx, |l, cx| l.set_count(n, cx));
        self.set_active(0, cx);
    }

    fn set_active(&mut self, ix: usize, cx: &mut Context<Self>) {
        let n = self.items.borrow().len();
        let ix = ix.min(n.saturating_sub(1));
        self.active.set(ix);
        self.list.update(cx, |l, cx| {
            if n == 0 {
                l.set_active(None, cx);
            } else {
                l.set_active(Some(ix), cx);
                l.scroll_to_reveal(ix, cx);
            }
        });
        cx.notify();
    }

    fn on_input(
        &mut self,
        _: &Entity<TextInput>,
        ev: &TextInputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            TextInputEvent::Changed(text) => {
                if let Some(a) = &mut self.arg {
                    a.error = None;
                    cx.notify();
                } else {
                    self.query = text.clone();
                    self.notice = None;
                    self.requery(cx);
                }
            }
            TextInputEvent::Submitted(text) => {
                if self.arg.is_some() {
                    self.submit_arg(text, window, cx);
                } else {
                    self.choose(self.active.get(), window, cx);
                }
            }
            TextInputEvent::Cancelled => {
                if self.arg.is_some() {
                    self.leave_arg(window, cx);
                } else {
                    cx.emit(PaletteEvent::Dismissed);
                }
            }
        }
    }

    fn clicked(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.input.read(cx).focus_handle(cx), cx);
        if self.arg.is_some() {
            return;
        }
        self.set_active(ix, cx);
        self.choose(ix, window, cx);
    }

    fn choose(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.items.borrow().get(ix).cloned() else {
            return;
        };
        if let Some(reason) = item.disabled_reason.clone() {
            self.notice = Some(reason);
            cx.notify();
            return;
        }
        match item.needs_arg.clone() {
            None => self.run(item.id, None, window, cx),
            Some(spec) => {
                self.arg = Some(ArgState {
                    item,
                    saved_query: self.query.clone(),
                    saved_active: self.active.get(),
                    error: None,
                });
                self.notice = None;
                self.input.update(cx, |i, cx| {
                    i.set_text("", window, cx);
                    i.set_placeholder(spec.placeholder, cx);
                });
                cx.notify();
            }
        }
    }

    fn submit_arg(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = &mut self.arg else { return };
        let validate = state.item.needs_arg.as_ref().map(|s| s.validate.clone());
        let id = state.item.id.clone();
        let Some(validate) = validate else { return };
        match validate(text) {
            Ok(value) => self.run(id, Some(value), window, cx),
            Err(e) => {
                state.error = Some(e);
                cx.notify();
            }
        }
    }

    fn leave_arg(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.arg.take() else { return };
        self.query = state.saved_query;
        let (text, placeholder) = (self.query.clone(), self.texts.placeholder.clone());
        self.input.update(cx, |i, cx| {
            i.set_text(&text, window, cx);
            i.set_placeholder(placeholder, cx);
        });
        self.requery(cx);
        self.set_active(state.saved_active, cx);
    }

    fn run(
        &mut self,
        id: SharedString,
        arg: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.provider.run(&id, arg.clone(), window, cx);
        cx.emit(PaletteEvent::Ran { id, arg });
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let m = ev.keystroke.modifiers;
        if self.arg.is_some() || m.control || m.alt || m.platform || m.function {
            return;
        }
        let n = self.items.borrow().len();
        let cur = self.active.get();
        let next = match ev.keystroke.key.as_str() {
            "down" => (cur + 1).min(n.saturating_sub(1)),
            "up" => cur.saturating_sub(1),
            _ => return,
        };
        self.notice = None;
        self.set_active(next, cx);
        cx.stop_propagation();
    }
}

fn render_row(items: &Rc<RefCell<Vec<PaletteItem>>>, ix: usize, cx: &mut App) -> gpui::AnyElement {
    let items = items.borrow();
    let Some(item) = items.get(ix) else {
        return div().into_any_element();
    };
    let (text, muted, border) = {
        let c = &cx.theme().colors;
        (c.text, c.text_muted, c.border)
    };
    let disabled = item.disabled_reason.is_some();
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_2()
        .h_full()
        .w_full()
        .min_w_0()
        .text_color(if disabled { muted } else { text })
        .child(div().flex_none().truncate().child(item.label.clone()))
        .when_some(item.disabled_reason.clone(), |d, reason| {
            d.child(
                div()
                    .flex_initial()
                    .max_w_1_2()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(muted)
                    .child(reason),
            )
        })
        .when_some(item.hint.clone(), |d, keys| {
            d.child(
                div()
                    .flex_none()
                    .ml_auto()
                    .child(KeyHint::new(keys).text_color(muted).border_color(border)),
            )
        })
        .into_any_element()
}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input_focus(cx)
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (muted, danger, border) = {
            let c = &cx.theme().colors;
            (c.text_muted, c.danger, c.border)
        };
        let gap = cx.theme().metrics.space_2;
        let empty = self.items.borrow().is_empty();
        let mut root = div()
            .id("vile-palette")
            .role(Role::Dialog)
            .aria_label(self.texts.label.clone())
            .on_key_down(cx.listener(|this, ev, window, cx| this.on_key(ev, window, cx)))
            .w(PALETTE_WIDTH)
            .max_w_full()
            .flex()
            .flex_col()
            .gap(gap)
            .p(cx.theme().metrics.space_3)
            .when_some(self.arg.as_ref(), |d, a| {
                let prompt = a
                    .item
                    .needs_arg
                    .as_ref()
                    .map(|s| s.prompt.clone())
                    .unwrap_or_default();
                d.child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(prompt))
            })
            .child(self.input.clone());
        if let Some(a) = &self.arg {
            if let Some(e) = a.error.clone() {
                root = root.child(
                    div()
                        .id("vile-palette-error")
                        .role(Role::Alert)
                        .text_color(danger)
                        .child(e),
                );
            }
            return root;
        }
        if let Some(n) = self.notice.clone() {
            root = root.child(
                div()
                    .id("vile-palette-notice")
                    .role(Role::Alert)
                    .text_color(danger)
                    .child(n),
            );
        }
        root = if empty {
            root.child(
                div()
                    .px_2()
                    .text_color(muted)
                    .child(self.texts.empty.clone()),
            )
        } else {
            let notice_height = if self.notice.is_some() {
                f32::from(ROW_HEIGHT)
            } else {
                0.
            };
            let available = f32::from(window.viewport_size().height) * HEIGHT_FRACTION
                - PALETTE_CHROME
                - notice_height;
            let visible = (available / f32::from(ROW_HEIGHT)).floor().max(1.);
            let rows = (self.items.borrow().len() as f32).min(visible);
            root.child(
                div()
                    .debug_selector(|| "palette-rows".into())
                    .h(ROW_HEIGHT * rows)
                    .child(self.list.clone()),
            )
        };
        root.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .text_xs()
                .text_color(muted)
                .child(self.texts.footer.clone())
                .when_some(self.texts.footer_keys.clone(), |d, keys| {
                    d.child(KeyHint::new(keys).text_color(muted).border_color(border))
                }),
        )
    }
}

/// Opens a palette as a dialog on `stack` and closes it when the palette runs an item or is
/// dismissed. Focus moves to the input. Returns the overlay id and the view.
pub fn open_palette(
    stack: &OverlayStack,
    provider: impl PaletteProvider,
    texts: PaletteTexts,
    window: &mut Window,
    cx: &mut App,
) -> (OverlayId, Entity<Palette>) {
    let palette = cx.new(|cx| Palette::new(provider, texts, window, cx));
    let view = palette.clone();
    let spec = OverlaySpec::dialog(move |_, _| view.clone().into_any_element())
        .width(PALETTE_WIDTH)
        .viewport_margin(px(0.))
        .max_width_fraction(0.9)
        .max_height_fraction(HEIGHT_FRACTION)
        .top_fraction(0.1)
        .dialog_chrome(px(8.), 0.12);
    let id = stack.push(spec, window, cx);
    let handle = palette.read(cx).input_focus(cx);
    window.focus(&handle, cx);
    let host = stack.clone();
    window
        .subscribe(&palette, cx, move |_, _: &PaletteEvent, window, cx| {
            host.close(id, window, cx);
        })
        .detach();
    (id, palette)
}
