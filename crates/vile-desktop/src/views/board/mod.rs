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
//!
//! Zoom and pan follow `Keyboard.svelte`: the model's `board_zoom` setting picks the scale (the
//! capped fit, or an absolute scale), the view keeps the pan centre. Plain wheel pans when the
//! board is larger than the area; ⌘/ctrl-wheel and trackpad pinch zoom around the pointer; a
//! middle-button drag pans. Arrow moves (`RevealKey`) and zoom commands bring the cursor key into
//! view; pointer selection and pointer zoom never pan.

pub mod hit;
pub mod paint;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AccessibleAction, AnyView, Bounds, Context, DispatchPhase, Entity, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, PinchEvent, Pixels, Render, Role, ScrollEvent, SharedString,
    StatefulInteractiveElement, Styled, Subscription, TextRun, WeakEntity, Window, canvas, div,
    prelude::*, px,
};
use vile_app_core::app::{Command, KeyTarget, encoder_label, visible_encoder_paths};
use vile_app_core::geometry::{
    Box as VBox, FitCap, Point, REVEAL_MARGIN, RevealRect, Size, clamp_center, clamp_scale,
    empty_matrix_cells, fit_scale, reveal_shift, rotate, view_box_for, zoom_at,
};
use vile_app_core::registry::{CommandId, KeyLike, shortcut_label};
use vile_app_core::settings::{BoardView as ViewMode, BoardZoom};
use vile_session::dto::BoardKeyDto;
use vile_ui::controls::{Button, ButtonVariant, Disclosure, Icon, IconElement};
use vile_ui::dnd::DropTargetExt;
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::layer_bar::{Chrome, LayerBar};
use super::workspaces::combo::field_props_for;
use super::workspaces::field::{changed_dot, diff_has_field, render_plain_field};
use super::{AppState, Shell};
use crate::menus::RunCommand;
use crate::startup::PLATFORM;
use hit::{Gesture, U, painted_key};
use paint::{Scene, ViewTransform};

/// Horizontal inset shared by the board frame and the caption's positioning.
pub(super) fn board_inset(viewport_w: Pixels) -> Pixels {
    if viewport_w >= px(1500.) {
        px(45.)
    } else if viewport_w < px(900.) || viewport_w > px(1200.) {
        px(24.)
    } else {
        px(16.)
    }
}

/// The board view: pointer gesture, hover and the measured area.
pub struct BoardView {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    focus: FocusHandle,
    layer_bar: Entity<LayerBar>,
    chrome: Rc<Chrome>,
    /// The board area as last laid out (window coordinates).
    area: Rc<Cell<Bounds<Pixels>>>,
    fit_cap: FitCap,
    gesture: Option<Gesture>,
    drop: Option<String>,
    /// The painted key under the pointer.
    pub hover: Option<String>,
    /// Pan centre in SVG units; `None` is the content centre.
    center: Option<Point>,
    /// The content box the centre belongs to; a new one resets the centre.
    content: Option<VBox>,
    /// A middle-button pan: press position (window px), centre and scale at the press.
    pan: Option<(gpui::Point<Pixels>, Point, f64)>,
    /// The zoom setting last rendered, to reveal the cursor when a command changes it.
    shown_zoom: Option<BoardZoom>,
    /// The zoom the pointer set last (wheel, pinch); it does not reveal.
    pointer_zoom_to: Option<BoardZoom>,
    /// Whether the collapsible "Knobs" section below the board is expanded.
    knobs_open: bool,
    /// Focus handles keyed by encoder path (`encoder_layout[layer][i][dir]`), populated when open.
    knob_handles: HashMap<String, FocusHandle>,
    _observe: Subscription,
}

impl BoardView {
    /// A board over `state`, dispatching through `shell`, focused through `focus`.
    pub fn new(
        state: Entity<AppState>,
        shell: WeakEntity<Shell>,
        focus: FocusHandle,
        layer_bar: Entity<LayerBar>,
        chrome: Rc<Chrome>,
        cx: &mut Context<Self>,
    ) -> Self {
        let _observe = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            shell,
            focus,
            layer_bar,
            chrome,
            area: Rc::new(Cell::new(Bounds::default())),
            fit_cap: paint::fit_cap(px(0.)),
            gesture: None,
            drop: None,
            hover: None,
            center: None,
            content: None,
            pan: None,
            shown_zoom: None,
            pointer_zoom_to: None,
            knobs_open: false,
            knob_handles: HashMap::new(),
            _observe,
        }
    }

    /// Expands or collapses the "Knobs" section below the board.
    pub fn set_knobs_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.knobs_open != open {
            self.knobs_open = open;
            cx.notify();
        }
    }

    fn ensure_knob_handles(&mut self, paths: &[String], cx: &mut Context<Self>) {
        self.knob_handles.retain(|p, _| paths.contains(p));
        for p in paths {
            self.knob_handles
                .entry(p.clone())
                .or_insert_with(|| cx.focus_handle());
        }
    }

    fn keys(&self, cx: &gpui::App) -> Vec<BoardKeyDto> {
        paint::board_keys(&self.state.read(cx).model)
    }

    fn frame(&self, cx: &gpui::App) -> Frame {
        let a = self.area.get();
        let size = Size {
            w: f64::from(f32::from(a.size.width)),
            h: f64::from(f32::from(a.size.height)),
        };
        let content = paint::content(&self.keys(cx));
        let fit_s = fit_scale(content, size, self.fit_cap);
        let zoom = self.state.read(cx).model.settings.board_zoom;
        let s = match zoom {
            BoardZoom::Fit => fit_s,
            BoardZoom::Scale(z) => clamp_scale(z),
        };
        let centre = Point {
            x: content.x + content.w / 2.0,
            y: content.y + content.h / 2.0,
        };
        let center = match self.center {
            Some(c) if self.content == Some(content) => c,
            _ => centre,
        };
        let c = clamp_center(center, content, size, s, PAN_MARGIN);
        Frame {
            content,
            size,
            fit_s,
            s,
            c,
            zoom,
        }
    }

    /// The current SVG-to-area transform: the capped fit, or the zoomed and panned view box.
    pub fn view_transform(&self, cx: &gpui::App) -> ViewTransform {
        let f = self.frame(cx);
        if !f.live() {
            return ViewTransform::fit(f.content, f.size, self.fit_cap);
        }
        ViewTransform::view_box(view_box_for(f.c, f.size, f.s), f.s)
    }

    fn set_center(&mut self, c: Point, f: &Frame, cx: &mut Context<Self>) {
        self.content = Some(f.content);
        self.center = Some(c);
        cx.notify();
    }

    /// Brings key `id` fully into view, [`REVEAL_MARGIN`] px clear of the area's edges, when
    /// zoomed past fit (`revealCursor`). A key that cannot fit is centred.
    pub fn reveal(&mut self, id: &str, cx: &mut Context<Self>) {
        let f = self.frame(cx);
        if f.zoom == BoardZoom::Fit || !f.live() || id.is_empty() {
            return;
        }
        let keys = self.keys(cx);
        let Some(key) = keys.iter().find(|k| k.id == id) else {
            return;
        };
        let b = key_box(key);
        let to_x = |x: f64| f.size.w / 2.0 + (x - f.c.x) * f.s;
        let to_y = |y: f64| f.size.h / 2.0 + (y - f.c.y) * f.s;
        // The inspector card, picker bar, popup and zoom controls float over the board
        // (`boardOccluders`): area-local rectangles.
        let o = self.area.get().origin;
        let to_rect = |b: Bounds<Pixels>| {
            (b.size.width > px(0.) && b.size.height > px(0.)).then(|| RevealRect {
                l: f64::from(f32::from(b.left() - o.x)),
                t: f64::from(f32::from(b.top() - o.y)),
                r: f64::from(f32::from(b.right() - o.x)),
                b: f64::from(f32::from(b.bottom() - o.y)),
            })
        };
        let occluders: Vec<RevealRect> = [
            Some(self.chrome.card.get()),
            self.chrome.picker_bar.get(),
            self.chrome.picker_popup.get(),
            self.chrome.zoom_controls.get(),
        ]
        .into_iter()
        .flatten()
        .filter_map(to_rect)
        .collect();
        let shift = reveal_shift(
            RevealRect {
                l: to_x(b.l),
                t: to_y(b.t),
                r: to_x(b.r),
                b: to_y(b.b),
            },
            RevealRect {
                l: 0.0,
                t: 0.0,
                r: f.size.w,
                b: f.size.h,
            },
            &occluders,
            REVEAL_MARGIN,
        );
        if shift.dx == 0.0 && shift.dy == 0.0 {
            return;
        }
        let c = Point {
            x: f.c.x - shift.dx / f.s,
            y: f.c.y - shift.dy / f.s,
        };
        self.set_center(clamp_center(c, f.content, f.size, f.s, PAN_MARGIN), &f, cx);
    }

    /// Zooms to `s1` keeping the point under `pos` (window px) in place, and stores the zoom.
    fn zoom_around(
        &mut self,
        pos: gpui::Point<Pixels>,
        s1: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let f = self.frame(cx);
        if !f.live() {
            return;
        }
        let u = self.units(pos, cx);
        let p = Point {
            x: u.x * U,
            y: u.y * U,
        };
        self.set_center(zoom_at(f.c, p, f.s, s1), &f, cx);
        let zoom = BoardZoom::Scale(s1);
        self.pointer_zoom_to = Some(zoom);
        self.dispatch(Command::SetBoardZoom(zoom), window, cx);
    }

    fn wheel(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let f = self.frame(cx);
        if !f.live() {
            return;
        }
        // GPUI deltas point the content's way; the DOM's point the view's way.
        let d = e.delta.pixel_delta(window.line_height());
        let (dx, dy) = (-f64::from(f32::from(d.x)), -f64::from(f32::from(d.y)));
        if e.modifiers.control || e.modifiers.platform {
            cx.stop_propagation();
            let d = dy.clamp(-50.0, 50.0);
            self.zoom_around(e.position, clamp_scale(f.s * (-d * 0.01).exp()), window, cx);
        } else if f.s > f.fit_s + 1e-6 {
            cx.stop_propagation();
            let c = Point {
                x: f.c.x + dx / f.s,
                y: f.c.y + dy / f.s,
            };
            self.set_center(clamp_center(c, f.content, f.size, f.s, PAN_MARGIN), &f, cx);
        }
    }

    fn pinch(&mut self, e: &PinchEvent, window: &mut Window, cx: &mut Context<Self>) {
        let f = self.frame(cx);
        if !f.live() {
            return;
        }
        cx.stop_propagation();
        let s1 = clamp_scale(f.s * (1.0 + f64::from(e.delta)));
        self.zoom_around(e.position, s1, window, cx);
    }

    fn pan_down(&mut self, e: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let f = self.frame(cx);
        if f.live() {
            self.pan = Some((e.position, f.c, f.s));
            cx.stop_propagation();
        }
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
        let toggle = m.shift
            || if cfg!(target_os = "macos") {
                m.platform
            } else {
                m.control
            };
        self.gesture = Some(Gesture::press(&self.keys(cx), p, toggle));
        cx.stop_propagation();
        cx.notify();
    }

    /// The board is locked for edits while a combo is being edited or an operation runs.
    fn locked(&self, cx: &gpui::App) -> bool {
        let m = &self.state.read(cx).model;
        m.ui.combo_editing.is_some() || m.busy()
    }

    /// Opens the key menu for `id` with its top-left corner at `at` (window px).
    fn open_menu(
        &self,
        id: String,
        at: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shell
            .update(cx, |s, cx| {
                s.key_menu.at = Some(at);
                s.dispatch(Command::MenuKey(id), window, cx);
            })
            .ok();
    }

    /// Right click on a key (`oncontextmenu`).
    fn context_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        cx.stop_propagation();
        if self.locked(cx) {
            return;
        }
        let p = self.units(e.position, cx);
        if let Some(id) = painted_key(&self.keys(cx), p) {
            self.open_menu(id, e.position, window, cx);
        }
    }

    /// The window position of the bottom-left corner of key `id` (where the keyboard opens the
    /// menu: `rect.left`, `rect.bottom`).
    pub fn key_anchor(&self, id: &str, cx: &gpui::App) -> Option<gpui::Point<Pixels>> {
        let keys = self.keys(cx);
        let b = key_box(keys.iter().find(|k| k.id == id)?);
        let v = self.view_transform(cx);
        let o = self.area.get().origin;
        Some(gpui::point(
            o.x + px((v.offset.x + b.l * v.scale) as f32),
            o.y + px((v.offset.y + b.b * v.scale) as f32),
        ))
    }

    /// Space clicks the cursor key, Enter edits it; Alt+Enter, Shift+F10 and Menu open its menu.
    fn key_chords(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        let m = k.modifiers;
        let cursor = self.state.read(cx).model.ui.cursor.clone();
        if cursor.is_empty() {
            return false;
        }
        let plain = !(m.control || m.platform || m.function);
        if k.key == "space" && plain && !m.alt {
            self.dispatch(
                Command::ClickKey {
                    id: cursor,
                    toggle: m.shift,
                },
                window,
                cx,
            );
            return true;
        }
        if k.key == "enter" && plain && !m.alt && !m.shift {
            if !self.locked(cx) {
                self.dispatch(Command::EditKey(cursor), window, cx);
            }
            return true;
        }
        let menu = (k.key == "enter" && plain && m.alt)
            || (k.key == "f10" && m.shift && !m.alt && !m.control && !m.platform)
            || k.key == "menu";
        if !menu {
            return false;
        }
        if !self.locked(cx)
            && let Some(at) = self.key_anchor(&cursor, cx)
        {
            self.open_menu(cursor, at, window, cx);
        }
        true
    }

    fn moved(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some((start, from, s)) = self.pan {
            let f = self.frame(cx);
            let c = Point {
                x: from.x - f64::from(f32::from(e.position.x - start.x)) / s,
                y: from.y - f64::from(f32::from(e.position.y - start.y)) / s,
            };
            self.set_center(clamp_center(c, f.content, f.size, s, PAN_MARGIN), &f, cx);
            return;
        }
        let p = self.units(e.position, cx);
        let keys = self.keys(cx);
        if let Some(g) = &mut self.gesture {
            let drop = g.move_to(&keys, p);
            self.drop = if self.locked(cx) { None } else { drop };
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
        let locked = self.locked(cx);
        let edit = (!g.moved && !locked && e.click_count >= 2)
            .then(|| g.key.clone())
            .flatten();
        if let Some(cmd) = g.release(&keys, p, e.modifiers.alt) {
            let moved_edit = !matches!(cmd, Command::ClickKey { .. } | Command::BlankClick);
            if !(locked && moved_edit) {
                self.dispatch(cmd, window, cx);
            }
        }
        if let Some(id) = edit {
            self.dispatch(Command::EditKey(id), window, cx);
        }
        cx.notify();
    }

    /// Ends a gesture without a command (Escape, `cancel`).
    pub fn cancel(&mut self, cx: &mut Context<Self>) -> bool {
        self.drop = None;
        self.pan = None;
        let had = self.gesture.take().is_some();
        if had {
            cx.notify();
        }
        had
    }
}

/// How far (px) the content edge may move inside the area when panned (`clampCenter`'s default).
const PAN_MARGIN: f64 = 24.0;

/// The resolved zoom and pan of one layout.
struct Frame {
    content: VBox,
    size: Size,
    fit_s: f64,
    s: f64,
    c: Point,
    zoom: BoardZoom,
}

impl Frame {
    fn live(&self) -> bool {
        self.s > 0.0 && self.size.w > 0.0 && self.size.h > 0.0
    }
}

/// Left, top, right, bottom edges in SVG units.
struct Edges4 {
    l: f64,
    t: f64,
    r: f64,
    b: f64,
}

/// The key's painted outline (rotated, with its secondary part) as a box in SVG units (`keyBox`).
fn key_box(key: &BoardKeyDto) -> Edges4 {
    let mut parts = vec![(key.x, key.y, key.w, key.h)];
    if let Some(s) = &key.secondary {
        parts.push((key.x + s.x, key.y + s.y, s.w, s.h));
    }
    let pts: Vec<Point> = parts
        .iter()
        .flat_map(|&(x, y, w, h)| {
            [(x, y), (x + w, y), (x, y + h), (x + w, y + h)]
                .map(|(x, y)| rotate(key, Point { x, y }))
        })
        .collect();
    let fold = |f: fn(f64, f64) -> f64, init: f64, g: fn(&Point) -> f64| {
        pts.iter().map(g).fold(init, f) * U
    };
    Edges4 {
        l: fold(f64::min, f64::INFINITY, |p| p.x),
        t: fold(f64::min, f64::INFINITY, |p| p.y),
        r: fold(f64::max, f64::NEG_INFINITY, |p| p.x),
        b: fold(f64::max, f64::NEG_INFINITY, |p| p.y),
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

impl Render for BoardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport_w = window.viewport_size().width;
        self.fit_cap = paint::fit_cap(viewport_w);
        let board_keys = self.keys(cx);
        let content = paint::content(&board_keys);
        if self.content != Some(content) {
            self.content = Some(content);
            self.center = None;
        }
        let zoom = self.state.read(cx).model.settings.board_zoom;
        if zoom == BoardZoom::Fit {
            self.center = None;
        }
        if let Some(prev) = self.shown_zoom
            && prev != zoom
            && self.pointer_zoom_to != Some(zoom)
        {
            let cursor = self.state.read(cx).model.ui.cursor.clone();
            self.reveal(&cursor, cx);
        }
        self.shown_zoom = Some(zoom);
        self.pointer_zoom_to = None;
        let frame = self.frame(cx);
        let scale = if frame.s > 0.0 { frame.s } else { 1.0 };
        if (self.state.read(cx).model.ui.board_scale - scale).abs() > 1e-9 {
            let state = self.state.clone();
            cx.defer(move |cx| {
                state.update(cx, |s, _| s.model.dispatch(Command::BoardScale(scale)));
            });
        }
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
                let drop_shell = shell.clone();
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
                    // WP3.5a: a picker tile dropped on the key assigns its keycode.
                    .drop_target::<crate::views::picker::TileDrag>(
                        |_| true,
                        {
                            let (shell, id) = (drop_shell, key.id.clone());
                            move |tile, _, window, cx| {
                                let cmd = Command::DropKeycode {
                                    id: id.clone(),
                                    wire: tile.wire.clone(),
                                };
                                shell.update(cx, |s, cx| s.dispatch(cmd, window, cx)).ok();
                            }
                        },
                        gpui::StyleRefinement::default()
                            .border_2()
                            .border_color(cx.theme().colors.accent)
                            .rounded(px(6.)),
                    )
                    // WP3.5a end.
                    .absolute()
                    .left(px((c.x + half - w / 2.0) as f32))
                    .top(px((c.y + half - h / 2.0) as f32))
                    .w(px(w as f32))
                    .h(px(h as f32))
            })
            .collect();
        let (overlays, is_matrix, matrix_empties) = {
            let model = &self.state.read(cx).model;
            let overlays = if model.ui.show_combos
                && model.settings.board_view == ViewMode::Keyboard
                && let Some(v) = model.view()
                && let Some(cells) = v.layers.get(model.ui.layer)
            {
                vile_app_core::slots::combo_overlays(&v.combos, cells, &board_keys)
            } else {
                Vec::new()
            };
            let is_matrix = model.settings.board_view == ViewMode::Matrix;
            let matrix_empties = if is_matrix {
                empty_matrix_cells(&board_keys)
            } else {
                Vec::new()
            };
            (overlays, is_matrix, matrix_empties)
        };
        let scene = Scene {
            keys,
            view,
            colors: cx.theme().colors.clone(),
            focused: self.focus.is_focused(window),
            drop: self.drop.clone(),
            marquee: self.gesture.as_ref().and_then(Gesture::marquee),
            combo_overlays: overlays.clone(),
            matrix: is_matrix,
            matrix_empties,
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
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    match e.button {
                        MouseButton::Left => {
                            this.update(cx, |b, cx| b.up(e, window, cx)).ok();
                        }
                        MouseButton::Middle => {
                            this.update(cx, |b, _| b.pan = None).ok();
                        }
                        _ => {}
                    }
                });
            },
        )
        .absolute()
        .size_full();
        let (legend_label, legend_title) = {
            let model = &self.state.read(cx).model;
            let base = model.view().map(|v| v.diff_base.as_str()).unwrap_or("disk");
            match base {
                "device" => (
                    "Differs from keyboard",
                    format!(
                        "A dot marks what differs from {} as last read.",
                        model.keyboard_name()
                    ),
                ),
                "git" => (
                    "Changed since commit",
                    format!(
                        "A dot marks what differs from {} in the last Git commit.",
                        model.file_name()
                    ),
                ),
                _ => (
                    "Changed since save",
                    format!(
                        "A dot marks what differs from {} as last saved.",
                        model.file_name()
                    ),
                ),
            }
        };
        let c = cx.theme().colors.clone();
        let m = cx.theme().metrics.clone();
        // The reference viewport ends above the 24px board padding and 45px keyboard inset.
        // Add room for the picker when its category bar wraps on small windows.
        let picker_clearance = if viewport_w < px(900.) {
            self.chrome
                .picker_bar
                .get()
                .map_or(px(0.), |bar| (bar.size.height - px(44.)).max(px(0.)))
        } else {
            px(0.)
        };
        let combo_editing = self.state.read(cx).model.ui.combo_editing;
        let badge_font = window.text_style().font();
        let overlay_pills: Vec<_> = overlays
            .iter()
            .map(|ov| {
                let pt = view.to_px(Point { x: ov.cx, y: ov.cy });
                let label: SharedString = ov
                    .label
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .into();
                let s = view.scale as f32;
                let font_size = px(11. * s);
                let run = TextRun {
                    len: label.len(),
                    font: badge_font.clone(),
                    color: c.text,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let text_width = window
                    .text_system()
                    .shape_line(label.clone(), font_size, &[run], None)
                    .width;
                let width = (text_width + px(12. * s)).max(px(44. * s));
                let height = px(22. * s);
                let index = ov.index;
                div()
                    .id(("combo-overlay", index))
                    .debug_selector(move || format!("combo-overlay-{index}"))
                    .absolute()
                    .left(px(pt.x as f32) - width / 2.)
                    .top(px(pt.y as f32) - height / 2.)
                    .w(width)
                    .h(height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6. * s))
                    .bg(c.selection)
                    .text_size(font_size)
                    .line_height(px(14. * s))
                    .text_color(c.text)
                    .whitespace_nowrap()
                    .child(label)
            })
            .collect();
        let sh_done = self.shell.clone();
        let combo_banner = combo_editing.map(|idx| {
            div()
                .id("combo-editing-banner")
                .debug_selector(|| "combo-editing-banner".into())
                .flex()
                .flex_row()
                .items_center()
                .gap(m.space_3)
                .px(m.space_3)
                .py(m.space_2)
                .rounded(m.radius_control)
                .border_1()
                .border_color(c.accent)
                .bg(c.surface_raised)
                .child(
                    div()
                        .text_size(m.font_size_sm)
                        .text_color(c.text)
                        .child(format!(
                            "Editing combo {idx} triggers — click keys on the board to add or remove."
                        )),
                )
                .child(
                    div().debug_selector(|| "combo-editing-done".into()).child(
                        Button::new("combo-editing-done", "Done")
                            .variant(ButtonVariant::Primary)
                            .on_click(move |_, window, cx| {
                                sh_done
                                    .update(cx, |s, cx| s.dispatch(Command::FinishTriggers, window, cx))
                                    .ok();
                            }),
                    ),
                )
        });
        let toggle_key = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl"
        };
        let pct = (scale * 100.0).round() as u32;
        let zoom_level = if zoom == BoardZoom::Fit {
            "Fit".to_string()
        } else {
            format!("{pct}%")
        };
        let zoom_out_tip = format!(
            "Zoom out · {}",
            shortcut_label(CommandId::ZoomOut, PLATFORM)
        );
        let zoom_fit_tip = format!(
            "Fit to window · {}",
            shortcut_label(CommandId::ZoomFit, PLATFORM)
        );
        let zoom_in_tip = format!("Zoom in · {}", shortcut_label(CommandId::ZoomIn, PLATFORM));
        let zoom_chrome = self.chrome.clone();
        let (sh_out, sh_fit, sh_in) = (self.shell.clone(), self.shell.clone(), self.shell.clone());
        let zoom_out_disabled = scale <= 0.25 + 0.001;
        let zoom_in_disabled = scale >= 4.0 - 0.001;
        let zoom_icon_btn = |id: &'static str,
                             icon: Icon,
                             aria: &'static str,
                             tip: String,
                             disabled: bool,
                             sh: WeakEntity<Shell>,
                             cmd: CommandId| {
            let mut btn = div()
                .id(id)
                .debug_selector(move || id.into())
                .role(Role::Button)
                .aria_label(aria)
                .flex()
                .items_center()
                .justify_center()
                .w(px(30.))
                .h(px(20.))
                .rounded(px(6.))
                .text_color(c.text_muted)
                .tooltip(Tooltip::text(tip))
                .child(IconElement::new(icon).size(px(14.)).color(c.text_muted));
            if disabled {
                btn = btn.opacity(0.36);
            } else {
                btn = btn
                    .cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .hover(move |st| st.bg(c.control_hover).text_color(c.text))
                    .focus_visible(move |st| st.border_1().border_color(c.focus_ring))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        sh.update(cx, |s, cx| s.dispatch(Command::Run(cmd), window, cx))
                            .ok();
                    });
            }
            btn
        };
        let caption = div()
            .id("board-caption")
            .debug_selector(|| "board-caption".into())
            .absolute()
            .bottom(px(10.))
            .left(px(28.) - board_inset(viewport_w))
            .right(px(28.) - board_inset(viewport_w))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(m.space_4)
            .text_size(px(10.))
            .text_color(c.text_muted)
            .child(
                div()
                    .id("board-legend")
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(m.space_2)
                    .whitespace_nowrap()
                    .tooltip(Tooltip::text(legend_title))
                    .child(div().size(px(4.)).rounded_full().bg(c.changed_marker))
                    .child(legend_label),
            )
            .when(viewport_w > px(1000.), |d| {
                d.child(
                    div()
                        .ml_auto()
                        .text_size(if viewport_w <= px(1200.) { px(9.) } else { px(10.) })
                        .child(format!(
                            "Shift- or {toggle_key}-click to add or remove · Double-click to type a keycode"
                        )),
                )
            })
            .child(
                div()
                    .id("zoom-controls")
                    .debug_selector(|| "zoom-controls".into())
                    .role(Role::Group)
                    .aria_label("Zoom")
                    .flex_none()
                    .relative()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.))
                    .ml(m.space_3)
                    .p(px(1.))
                    .bg(c.surface_sunken)
                    .border_1()
                    .border_color(c.border)
                    .rounded(px(8.))
                    .child(zoom_icon_btn(
                        "zoom-out",
                        Icon::Minus,
                        "Zoom out",
                        zoom_out_tip,
                        zoom_out_disabled,
                        sh_out,
                        CommandId::ZoomOut,
                    ))
                    .child(
                        div()
                            .id("zoom-level")
                            .debug_selector(|| "zoom-level".into())
                            .role(Role::Button)
                            .aria_label(format!("Zoom {pct}%. Fit to window"))
                            .tooltip(Tooltip::text(zoom_fit_tip))
                            .flex()
                            .items_center()
                            .justify_center()
                            .min_w(px(44.))
                            .h(px(20.))
                            .px(m.space_2)
                            .rounded(px(6.))
                            .text_size(px(11.))
                            .text_color(c.text_muted)
                            .cursor_pointer()
                            .focusable()
                            .tab_stop(true)
                            .hover(move |st| st.bg(c.control_hover).text_color(c.text))
                            .focus_visible(move |st| st.border_1().border_color(c.focus_ring))
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                sh_fit
                                    .update(cx, |s, cx| {
                                        s.dispatch(Command::Run(CommandId::ZoomFit), window, cx)
                                    })
                                    .ok();
                            })
                            .child(zoom_level),
                    )
                    .child(zoom_icon_btn(
                        "zoom-in",
                        Icon::Plus,
                        "Zoom in",
                        zoom_in_tip,
                        zoom_in_disabled,
                        sh_in,
                        CommandId::ZoomIn,
                    ))
                    .child(
                        canvas(
                            move |bounds, _, _| zoom_chrome.zoom_controls.set(Some(bounds)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    ),
            );
        let knobs = {
            let (encoder_paths, has_encoder_selection) = {
                let model = &self.state.read(cx).model;
                match model.view() {
                    None => (Vec::new(), true),
                    Some(v) => {
                        let paths = visible_encoder_paths(v, model.ui.layer);
                        let has_sel = v
                            .board
                            .as_ref()
                            .and_then(|b| b.encoder_indices.as_ref())
                            .is_some();
                        (paths, has_sel)
                    }
                }
            };
            if encoder_paths.is_empty() {
                None
            } else {
                if self.knobs_open {
                    self.ensure_knob_handles(&encoder_paths, cx);
                }
                let model = &self.state.read(cx).model;
                let view_dto = model.view();
                let knobs_dirty = encoder_paths.iter().any(|p| diff_has_field(view_dto, p));
                let this = cx.entity().downgrade();
                let sh = self.shell.clone();
                let disclosure = Disclosure::new("knobs-disclosure", "Knobs", self.knobs_open)
                    .on_toggle(move |next, window, cx| {
                        this.update(cx, |b, cx| {
                            b.knobs_open = next;
                            cx.notify();
                        })
                        .ok();
                        if !next {
                            sh.update(cx, |s, cx| {
                                s.dispatch(Command::ClearEncoderTarget, window, cx)
                            })
                            .ok();
                        }
                    });
                let mut section = div()
                    .id("board-knobs")
                    .debug_selector(|| "board-knobs".into())
                    .flex()
                    .flex_col()
                    .gap(m.space_2)
                    .pt(m.space_2)
                    .when(self.knobs_open, |d| d.pb(px(52.)))
                    .border_t_1()
                    .border_color(c.border)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(m.space_2)
                            .child(
                                div()
                                    .debug_selector(|| "knobs-disclosure".into())
                                    .child(disclosure),
                            )
                            .when(knobs_dirty, |d| {
                                d.child(
                                    div()
                                        .debug_selector(|| "knobs-changed-dot".into())
                                        .child(changed_dot(c.changed_marker, 6.)),
                                )
                            }),
                    );
                if self.knobs_open {
                    if !has_encoder_selection {
                        section = section.child(
                            div()
                                .debug_selector(|| "knobs-missing-def".into())
                                .text_size(m.font_size_sm)
                                .text_color(c.text_muted)
                                .child("No knob selection in keyboard definition; showing all encoder paths."),
                        );
                    }
                    let mut fields_row = div()
                        .id("knobs-fields")
                        .debug_selector(|| "knobs-fields".into())
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(m.space_2);
                    for (i, path) in encoder_paths.into_iter().enumerate() {
                        if let Some(handle) = self.knob_handles.get(&path).cloned() {
                            let label = encoder_label(&path);
                            let props = field_props_for(
                                format!("knob-field-{i}"),
                                path,
                                Some(label.clone()),
                                label,
                                view_dto,
                                model,
                                &self.shell,
                                handle,
                            );
                            fields_row = fields_row.child(
                                div()
                                    .w(px(290.))
                                    .child(render_plain_field(props, window, cx)),
                            );
                        }
                    }
                    section = section.child(fields_row);
                }
                Some(section)
            }
        };
        div()
            .id("board")
            .key_context("Board")
            .track_focus(&self.focus)
            // Enter and Alt+Enter are registry shortcuts bound to `RunCommand` in the `Board`
            // context; on a board key they edit it or open its menu.
            .on_action(cx.listener(|this, a: &RunCommand, window, cx| {
                let cursor = this.state.read(cx).model.ui.cursor.clone();
                match a.id {
                    CommandId::EditKey if !cursor.is_empty() => {
                        this.dispatch(Command::EditKey(cursor), window, cx)
                    }
                    CommandId::ContextMenu if !cursor.is_empty() => {
                        if !this.locked(cx)
                            && let Some(at) = this.key_anchor(&cursor, cx)
                        {
                            this.open_menu(cursor, at, window, cx);
                        }
                    }
                    _ => cx.propagate(),
                }
            }))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && this.cancel(cx) {
                    cx.stop_propagation();
                    return;
                }
                if e.keystroke.key == "escape"
                    && this
                        .shell
                        .upgrade()
                        .is_some_and(|s| s.read(cx).picker.read(cx).is_open())
                {
                    return;
                }
                if this.key_chords(e, window, cx) {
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
            .min_w_0()
            .relative()
            .flex()
            .flex_col()
            .pb(px(69.) + picker_clearance)
            .child(self.layer_bar.clone())
            .children(combo_banner)
            .child(
                div()
                    .id("board-canvas")
                    .debug_selector(|| "board-canvas".into())
                    .relative()
                    .flex_1()
                    .min_h(px(120.))
                    .when(self.hover.is_some(), |d| d.cursor_pointer())
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::context_down))
                    .on_mouse_down(MouseButton::Middle, cx.listener(Self::pan_down))
                    .on_scroll(cx.listener(Self::wheel))
                    .on_pinch(cx.listener(Self::pinch))
                    .overflow_hidden()
                    .child(painter)
                    .children(markers)
                    .children(overlay_pills),
            )
            .children(knobs)
            .child(caption)
    }
}
