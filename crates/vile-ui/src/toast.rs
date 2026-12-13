//! Toast host: one short message with an optional action and a dismiss button.
//!
//! The caller decides what the toast says and when it hides. This widget takes plain data
//! and callbacks, and renders nothing focusable while `visible` is false.
//!
//! Placement: [`Toast`] is a plain box. Put it in an overlay anchored to the bottom-right
//! corner of the window, with `space_5` (24px) from each edge.
//!
//! ```ignore
//! Toast::new("toast", ToastData::new("Saved", "Dismiss message"))
//!     .visible(show)
//!     .on_dismiss(|_, _| {});
//! ```

use std::rc::Rc;

use gpui::{
    App, ClickEvent, ElementId, Empty, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::controls::Button;
use crate::theme::ActiveTheme;
use crate::tooltip::Tooltip;

/// Maximum toast width: the old web toast's `min(420px, …)`.
pub const MAX_WIDTH: Pixels = px(420.);

type ActionHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type DismissHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The text and options of one toast. The caller builds it.
pub struct ToastData {
    /// The message, shown in full and wrapped to [`MAX_WIDTH`].
    pub text: SharedString,
    /// Hover text for the message, for example the full error detail.
    pub detail: Option<SharedString>,
    /// True for an error: role `Alert` and the theme's `danger` accent.
    pub error: bool,
    /// An optional action button: its label and its handler.
    pub action: Option<(SharedString, ActionHandler)>,
    /// The accessible label of the dismiss button, from the caller.
    pub dismiss_label: SharedString,
    /// Shows the dismiss button. The app sets it for errors and sticky messages.
    pub dismissible: bool,
}

impl ToastData {
    /// A normal (not error) toast with `text`, no action and no detail.
    pub fn new(text: impl Into<SharedString>, dismiss_label: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            detail: None,
            error: false,
            action: None,
            dismiss_label: dismiss_label.into(),
            dismissible: false,
        }
    }

    /// Shows or hides the dismiss button.
    pub fn dismissible(mut self, dismissible: bool) -> Self {
        self.dismissible = dismissible;
        self
    }

    /// Sets the hover text.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Marks the toast as an error.
    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    /// Adds an action button. `handler` runs when it is clicked.
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Rc::new(handler)));
        self
    }
}

/// The toast element. Build it each frame from the caller's state.
#[derive(IntoElement)]
pub struct Toast {
    id: ElementId,
    data: ToastData,
    visible: bool,
    on_dismiss: Option<DismissHandler>,
}

impl Toast {
    /// A toast with `data`. It is hidden until [`Toast::visible`] is set.
    pub fn new(id: impl Into<ElementId>, data: ToastData) -> Self {
        Self {
            id: id.into(),
            data,
            visible: false,
            on_dismiss: None,
        }
    }

    /// Shows or hides the toast. A hidden toast renders no focusable children.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Sets the handler for the dismiss button.
    pub fn on_dismiss(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Toast {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !self.visible {
            return Empty.into_any_element();
        }
        let theme = cx.theme();
        let c = &theme.colors;
        let m = &theme.metrics;
        let width = (window.viewport_size().width - m.space_5 * 2.).min(MAX_WIDTH);

        let mut message = div()
            .id((self.id.clone(), "message"))
            .min_w_0()
            .flex_1()
            .text_color(c.text_muted)
            .child(self.data.text.clone());
        if let Some(detail) = self.data.detail.clone() {
            message = message.tooltip(Tooltip::text(detail));
        }

        let mut el = div()
            .id(self.id.clone())
            .role(if self.data.error {
                Role::Alert
            } else {
                Role::Status
            })
            .max_w(width.max(px(0.)))
            .flex()
            .flex_row()
            .items_center()
            .gap(m.space_3)
            .px(m.space_3)
            .py(m.space_2)
            .bg(c.surface_raised)
            .border_1()
            .border_color(c.border_strong)
            .rounded(px(10.))
            .text_size(m.font_size_md)
            .child(message);

        if let Some((label, handler)) = self.data.action {
            let action = Button::new((self.id.clone(), "action"), label)
                .text_size(m.font_size_sm)
                .py(px(2.))
                .text_color(c.focus_ring)
                .on_click(move |_, window, cx| handler(window, cx));
            el = el.child(
                div()
                    .flex_none()
                    .debug_selector(|| "toast-action".into())
                    .child(action),
            );
        }

        if self.data.dismissible {
            let mut dismiss = Button::new((self.id.clone(), "dismiss"), "Dismiss")
                .aria_label(self.data.dismiss_label)
                .text_size(m.font_size_sm)
                .py(px(2.));
            if let Some(handler) = self.on_dismiss {
                dismiss = dismiss.on_click(move |event, window, cx| handler(event, window, cx));
            }
            el = el.child(
                div()
                    .flex_none()
                    .debug_selector(|| "toast-dismiss".into())
                    .child(dismiss),
            );
        }

        el.into_any_element()
    }
}
