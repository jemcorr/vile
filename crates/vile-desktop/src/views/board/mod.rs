//! The board: the current layer's keys, painted in one canvas pass and fitted to the area
//! (`Keyboard.svelte`). Pointer gestures run through [`hit::Gesture`] and become model
//! [`Command`]s; plain navigation keys (arrows, Home, End, digits, Escape) go to the model as
//! [`Command::Key`] with target `Board`. Registry shortcuts reach the model through `RunCommand`
//! key bindings instead.
//!
//! Each key also gets an empty, upright element at its rotated centre (`key-<id>` debug selector).
//! It is the key's accessibility node (role `Button`, the `Keyboard.svelte` `aria-label`, the
//! selection as `selected`) and carries the hover tooltip (the Svelte `<title>`, from
//! `AppModel::key_hover`). It is not focusable: the board is one Tab stop and arrows move the
//! cursor through the model.

pub mod hit;
pub mod paint;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AccessibleAction, AnyView, Bounds, Context, DispatchPhase, Entity, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Render, Role, SharedString, StatefulInteractiveElement,
    Styled, Subscription, WeakEntity, Window, canvas, div, prelude::*, px,
};
use vile_app_core::app::{Command, KeyTarget};
use vile_app_core::geometry::{Point, Size, rotate};
use vile_app_core::registry::KeyLike;
use vile_session::dto::BoardKeyDto;
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::{AppState, Shell};
use hit::{Gesture, U, painted_key};
use paint::{Scene, ViewTransform};

/// The board view: pointer gesture, hover and the measured area.
pub struct BoardView {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    focus: FocusHandle,
    /// The board area as last laid out (window coordinates).
    area: Rc<Cell<Bounds<Pixels>>>,
    gesture: Option<Gesture>,
    drop: Option<String>,
    /// The painted key under the pointer.
    pub hover: Option<String>,
    _observe: Subscription,
}

impl BoardView {
    /// A board over `state`, dispatching through `shell`, focused through `focus`.
    pub fn new(
        state: Entity<AppState>,
        shell: WeakEntity<Shell>,
        focus: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let _observe = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            shell,
            focus,
            area: Rc::new(Cell::new(Bounds::default())),
            gesture: None,
            drop: None,
            hover: None,
            _observe,
        }
    }

    fn keys(&self, cx: &gpui::App) -> Vec<BoardKeyDto> {
        paint::board_keys(&self.state.read(cx).model)
    }

    /// The current SVG-to-area transform (the fit until WP3.2b adds zoom and pan).
    pub fn view_transform(&self, cx: &gpui::App) -> ViewTransform {
        let a = self.area.get();
        let area = Size {
            w: f64::from(f32::from(a.size.width)),
            h: f64::from(f32::from(a.size.height)),
        };
        ViewTransform::fit(paint::content(&self.keys(cx)), area)
    }

    fn units(&self, p: gpui::Point<Pixels>, cx: &gpui::App) -> Point {
        let o = self.area.get().origin;
        self.view_transform(cx).to_units(Point {
            x: f64::from(f32::from(p.x - o.x)),
            y: f64::from(f32::from(p.y - o.y)),
        })
    }

    fn dispatch(&self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        self.shell
            .update(cx, |s, cx| s.dispatch(cmd, window, cx))
            .ok();
    }

    fn down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.units(e.position, cx);
        let m = e.modifiers;
        window.focus(&self.focus, cx);
        self.gesture = Some(Gesture::press(&self.keys(cx), p, m.shift || m.platform));
        cx.stop_propagation();
        cx.notify();
    }

    fn moved(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let p = self.units(e.position, cx);
        let keys = self.keys(cx);
        if let Some(g) = &mut self.gesture {
            self.drop = g.move_to(&keys, p);
            cx.notify();
            return;
        }
        let hover = self
            .area
            .get()
            .contains(&e.position)
            .then(|| painted_key(&keys, p))
            .flatten();
        if hover != self.hover {
            self.hover = hover;
            cx.notify();
        }
    }

    fn up(&mut self, e: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.gesture.take() else {
            return;
        };
        self.drop = None;
        let p = self.units(e.position, cx);
        let keys = self.keys(cx);
        let edit = (!g.moved && e.click_count >= 2)
            .then(|| g.key.clone())
            .flatten();
        if let Some(cmd) = g.release(&keys, p, e.modifiers.alt) {
            self.dispatch(cmd, window, cx);
        }
        if let Some(id) = edit {
            self.dispatch(Command::EditKey(id), window, cx);
        }
        cx.notify();
    }

    /// Ends a gesture without a command (Escape, `cancel`).
    pub fn cancel(&mut self, cx: &mut Context<Self>) -> bool {
        self.drop = None;
        let had = self.gesture.take().is_some();
        if had {
            cx.notify();
        }
        had
    }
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

/// A key's hover tooltip: `vile_ui`'s text tooltip inside a wrapper whose debug selector
/// (`key-tooltip:<text>`) lets tests see which text is showing.
struct KeyTip {
    text: SharedString,
    inner: AnyView,
}

impl Render for KeyTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let text = self.text.clone();
        div()
            .debug_selector(move || format!("key-tooltip:{text}"))
            .child(self.inner.clone())
    }
}

fn key_tooltip(text: SharedString) -> impl Fn(&mut Window, &mut gpui::App) -> AnyView + 'static {
    let build = Tooltip::text(text.clone());
    move |window, cx| {
        let inner = build(window, cx);
        let text = text.clone();
        cx.new(|_| KeyTip { text, inner }).into()
    }
}

/// The temporary layer switcher; WP3.3 replaces it with the layer bar.
fn layer_tabs(
    app: &Entity<AppState>,
    shell: &WeakEntity<Shell>,
    cx: &mut Context<BoardView>,
) -> impl IntoElement + use<> {
    let model = &app.read(cx).model;
    let (layer_count, current) = (model.view().map_or(0, |v| v.layer_count), model.ui.layer);
    let c = cx.theme().colors.clone();
    let tabs: Vec<_> = (0..layer_count)
        .map(|i| {
            let active = i == current;
            let shell = shell.clone();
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
                .on_click(move |_, window, cx| {
                    shell
                        .update(cx, |s, cx| s.dispatch(Command::SelectLayer(i), window, cx))
                        .ok();
                })
        })
        .collect();
    div().flex().gap_2().children(tabs)
}

impl Render for BoardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let board_keys = self.keys(cx);
        let view = self.view_transform(cx);
        let keys = paint::keys(&self.state.read(cx).model, &board_keys);
        let shell = self.shell.clone();
        // Upright accessibility and tooltip elements at each key's rotated centre.
        let markers: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(i, k)| {
                let model = &self.state.read(cx).model;
                let label = paint::key_aria_label(model, &k.key);
                let hover = model.key_hover(&k.key.id);
                let key = &k.key;
                let c = view.to_px(rotate(
                    key,
                    Point {
                        x: key.x + key.w / 2.0,
                        y: key.y + key.h / 2.0,
                    },
                ));
                let (w, h) = (
                    key.w * U * view.scale - 4.0 * view.scale,
                    key.h * U * view.scale - 4.0 * view.scale,
                );
                let id = key.id.clone();
                let half = 2.0 * view.scale;
                let (shell, click_id) = (shell.clone(), key.id.clone());
                div()
                    .id(("key", i))
                    .debug_selector(move || format!("key-{id}"))
                    .role(Role::Button)
                    .aria_label(label)
                    .aria_selected(k.selected)
                    .when(!hover.is_empty(), |d| d.tooltip(key_tooltip(hover.into())))
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                        let cmd = Command::ClickKey {
                            id: click_id.clone(),
                            toggle: false,
                        };
                        shell.update(cx, |s, cx| s.dispatch(cmd, window, cx)).ok();
                    })
                    .absolute()
                    .left(px((c.x + half - w / 2.0) as f32))
                    .top(px((c.y + half - h / 2.0) as f32))
                    .w(px(w as f32))
                    .h(px(h as f32))
            })
            .collect();
        let scene = Scene {
            keys,
            view,
            colors: cx.theme().colors.clone(),
            focused: self.focus.is_focused(window),
            drop: self.drop.clone(),
            marquee: self.gesture.as_ref().and_then(Gesture::marquee),
        };
        let area = self.area.clone();
        let this = cx.entity().downgrade();
        let painter = canvas(
            move |bounds, _, cx| {
                let old = area.replace(bounds);
                if old.size != bounds.size {
                    // The fit depends on the area: lay out again with the new size.
                    let this = this.clone();
                    cx.defer(move |cx| {
                        this.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
                this
            },
            move |bounds, this, window, cx| {
                scene.paint(bounds, window, cx);
                // Pointer capture: moves and the release reach the board wherever they happen.
                let t = this.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        t.update(cx, |b, cx| b.moved(e, cx)).ok();
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                        this.update(cx, |b, cx| b.up(e, window, cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .size_full();
        div()
            .id("board")
            .key_context("Board")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && this.cancel(cx) {
                    cx.stop_propagation();
                    return;
                }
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
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .child(layer_tabs(&self.state, &self.shell, cx))
            .child(
                div()
                    .id("board-canvas")
                    .debug_selector(|| "board-canvas".into())
                    .relative()
                    .flex_1()
                    .min_h(px(120.))
                    .when(self.hover.is_some(), |d| d.cursor_pointer())
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
                    .child(painter)
                    .children(markers),
            )
    }
}
