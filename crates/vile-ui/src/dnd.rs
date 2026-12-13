//! Drag and drop.
//!
//! Generic over the payload type. The caller supplies the dragged value, the
//! ghost content, the chip labels and the accept rules; this module owns no
//! product text and knows no vile types.
//!
//! GPUI facts this relies on (rev 322df1c):
//! - GPUI starts a drag after the pointer moves more than 2 px (fixed
//!   constant). This module adds no threshold of its own: a press that moves
//!   2 px or less stays a click.
//! - Alt/Option and Escape are handled by the ghost view, which GPUI draws at
//!   the window root, outside the focus dispatch path.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, BoxShadow, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Pixels, Point, Render, SharedString, StatefulInteractiveElement, StyleRefinement, Styled,
    Window, div, prelude::*, px,
};

use crate::theme::Theme;

/// What a drop does. `Copy` while Alt/Option is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragMode {
    Move,
    Copy,
}

impl DragMode {
    fn from_alt(alt: bool) -> Self {
        if alt { Self::Copy } else { Self::Move }
    }
}

/// The value stored as GPUI's active drag.
pub struct DragPayload<T> {
    value: T,
    mode: Rc<Cell<DragMode>>,
}

impl<T> DragPayload<T> {
    /// The caller's value.
    pub fn value(&self) -> &T {
        &self.value
    }

    /// The mode as last seen by the ghost.
    pub fn mode(&self) -> DragMode {
        self.mode.get()
    }
}

/// View GPUI draws next to the pointer during a drag.
pub struct DragGhost {
    content: Rc<dyn Fn() -> AnyElement>,
    label: Rc<dyn Fn(DragMode) -> SharedString>,
    mode: Rc<Cell<DragMode>>,
    cursor_offset: Point<Pixels>,
    framed: bool,
    _escape: gpui::Subscription,
}

impl DragGhost {
    /// The current mode.
    pub fn mode(&self) -> DragMode {
        self.mode.get()
    }

    /// The chip text for the current mode. Empty means no chip is drawn.
    pub fn chip_label(&self) -> SharedString {
        (self.label)(self.mode.get())
    }

    /// Wraps a plain label and its chip together in the standard text preview frame.
    pub fn frame_label(&mut self) {
        self.framed = true;
    }

    fn set_mode(&mut self, mode: DragMode, cx: &mut Context<Self>) {
        if self.mode.get() != mode {
            self.mode.set(mode);
            cx.notify();
        }
    }
}

impl Render for DragGhost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.set_mode(DragMode::from_alt(window.modifiers().alt), cx);
        // GPUI has no global modifiers observer and the ghost is not on the
        // key dispatch path, so redraw every frame while the drag lives to
        // pick up Alt changes. The loop ends when the ghost is dropped.
        window.request_animation_frame();
        let chip = self.chip_label();
        let colors = cx.try_global::<Theme>().map(|theme| &theme.colors);
        let (background, text, accent, changed) = colors.map_or(
            (gpui::black(), gpui::white(), gpui::white(), gpui::white()),
            |c| (c.background, c.text, c.accent, c.changed_marker),
        );
        let chip_bg = background.blend(match self.mode.get() {
            DragMode::Move => accent.alpha(0.24),
            DragMode::Copy => changed.alpha(0.26),
        });
        let viewport = window.viewport_size();
        let pointer = window.mouse_position();
        // GPUI anchors the ghost at the drag origin relative to the pointer.
        // Offset that origin so the preview sits beside the pointer and stays in the viewport.
        let left = (pointer.x + px(14.))
            .min(viewport.width - px(348.))
            .max(px(8.));
        let top = (pointer.y + px(14.))
            .min(viewport.height - px(56.))
            .max(px(8.));
        let offset = self.cursor_offset - pointer;
        let preview = div()
            .debug_selector(|| "drag-preview".into())
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .max_w((viewport.width - px(16.)).clamp(px(0.), px(340.)))
            .when(self.framed, |d| {
                d.min_h(px(34.))
                    .px(px(9.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(accent)
                    .bg(background)
                    .text_color(text)
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(5.), gpui::black().alpha(1. / 3.))
                            .blur_radius(px(18.)),
                    ])
            })
            .child((self.content)())
            // An empty chip text draws no chip.
            .when(!chip.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .text_size(px(10.))
                        .line_height(px(14.))
                        .font_weight(gpui::FontWeight(650.))
                        .bg(chip_bg)
                        .text_color(text)
                        .child(chip),
                )
            });
        div()
            .relative()
            .child(preview.absolute().left(left + offset.x).top(top + offset.y))
    }
}

/// Makes an element a drag source.
pub trait DraggableExt: StatefulInteractiveElement + Sized {
    /// Starts a drag of `value`. `ghost` builds the preview content and
    /// `label` gives the chip text for each mode.
    fn draggable<T: Clone + 'static>(
        self,
        value: T,
        ghost: impl Fn(&T) -> AnyElement + 'static,
        label: impl Fn(DragMode) -> SharedString + 'static,
    ) -> Self {
        self.draggable_with(value, ghost, label, |_, _| {})
    }

    /// Like [`Self::draggable`], and calls `on_ghost` with the ghost entity
    /// when a drag starts (GPUI offers no public access to the active drag).
    fn draggable_with<T: Clone + 'static>(
        self,
        value: T,
        ghost: impl Fn(&T) -> AnyElement + 'static,
        label: impl Fn(DragMode) -> SharedString + 'static,
        on_ghost: impl Fn(&Entity<DragGhost>, &mut App) + 'static,
    ) -> Self {
        let mode = Rc::new(Cell::new(DragMode::Move));
        let payload = DragPayload {
            value,
            mode: mode.clone(),
        };
        let label: Rc<dyn Fn(DragMode) -> SharedString> = Rc::new(label);
        let ghost = Rc::new(ghost);
        self.on_drag(
            payload,
            move |payload: &DragPayload<T>, cursor_offset, window, cx| {
                let value = payload.value.clone();
                let ghost = ghost.clone();
                payload.mode.set(DragMode::from_alt(window.modifiers().alt));
                // The ghost is not on the key dispatch path, so Escape goes
                // through a global interceptor that lives as long as the ghost.
                let escape = cx.intercept_keystrokes(|event, window, cx| {
                    if event.keystroke.key == "escape" && cx.stop_active_drag(window) {
                        cx.stop_propagation();
                    }
                });
                let ghost_view = DragGhost {
                    _escape: escape,
                    content: Rc::new(move || ghost(&value)),
                    label: label.clone(),
                    mode: payload.mode.clone(),
                    cursor_offset,
                    framed: false,
                };
                let entity = cx.new(|_| ghost_view);
                on_ghost(&entity, cx);
                entity
            },
        )
    }
}

impl<E: StatefulInteractiveElement + Sized> DraggableExt for E {}

/// Makes an element a drop target.
pub trait DropTargetExt: InteractiveElement + Styled + Sized {
    /// Accepts drags of `T` for which `accept` is true. Only accepted drags
    /// show `hover_style`, and only they reach `on_drop`.
    fn drop_target<T: 'static>(
        self,
        accept: impl Fn(&T) -> bool + 'static,
        on_drop: impl Fn(&T, DragMode, &mut Window, &mut App) + 'static,
        hover_style: StyleRefinement,
    ) -> Self {
        let accept = Rc::new(accept);
        self.drag_over::<DragPayload<T>>({
            let accept = accept.clone();
            move |style, payload, _, _| {
                if accept(&payload.value) {
                    let mut style = style;
                    style.refine(&hover_style);
                    style
                } else {
                    style
                }
            }
        })
        .can_drop(move |any, _, _| {
            any.downcast_ref::<DragPayload<T>>()
                .is_some_and(|payload| accept(&payload.value))
        })
        .on_drop(move |payload: &DragPayload<T>, window, cx| {
            let mode = DragMode::from_alt(window.modifiers().alt);
            on_drop(&payload.value, mode, window, cx);
        })
    }
}

impl<E: InteractiveElement + Styled + Sized> DropTargetExt for E {}
