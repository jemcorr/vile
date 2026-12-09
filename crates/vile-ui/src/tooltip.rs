//! Tooltips.
//!
//! [`Tooltip`] is a view for gpui's `.tooltip(...)` on elements. GPUI owns the hover timing
//! (500 ms show delay by default, see `tooltip_show_delay` on `StatefulInteractiveElement`),
//! so nothing here measures time.
//!
//! ```ignore
//! div().id("x").tooltip(Tooltip::text("Undo"));
//! ```

use gpui::{
    AnyElement, AnyView, App, Context, IntoElement, ParentElement, Pixels, Render, SharedString,
    Styled, Window, div, prelude::*, px,
};

use crate::theme::ActiveTheme;

/// Maximum tooltip width. `canvas.css` styles no tooltip (the web app uses native `title`),
/// so this is the width of its widest compact label column (`.picker-head > span`, 280px).
pub const MAX_WIDTH: Pixels = px(280.);

type HintBuilder = Box<dyn Fn() -> AnyElement>;

/// A tooltip: wrapping text and an optional key hint.
pub struct Tooltip {
    text: SharedString,
    hint: Option<HintBuilder>,
}

impl Tooltip {
    /// A tooltip with `text`.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            hint: None,
        }
    }

    /// Adds a key hint element. `make` runs on each render, because elements are single use.
    pub fn key_hint(mut self, make: impl Fn() -> AnyElement + 'static) -> Self {
        self.hint = Some(Box::new(make));
        self
    }

    /// The tooltip text.
    pub fn text_str(&self) -> &str {
        &self.text
    }

    /// Whether the tooltip carries a key hint.
    pub fn has_key_hint(&self) -> bool {
        self.hint.is_some()
    }

    /// A builder for `.tooltip(...)` with plain text.
    pub fn text(
        text: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text: SharedString = text.into();
        move |_, cx| cx.new(|_| Tooltip::new(text.clone())).into()
    }

    /// A builder for `.tooltip(...)` with text and a key hint. `make_hint` runs per render.
    pub fn text_with_hint(
        text: impl Into<SharedString>,
        make_hint: impl Fn() -> AnyElement + Clone + 'static,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text: SharedString = text.into();
        move |_, cx| {
            let make_hint = make_hint.clone();
            cx.new(|_| Tooltip::new(text.clone()).key_hint(make_hint))
                .into()
        }
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let c = &theme.colors;
        let m = &theme.metrics;
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(m.space_2)
            .max_w(MAX_WIDTH)
            .px(m.space_2)
            .py(m.space_1)
            .rounded(m.radius_control)
            .border_1()
            .border_color(c.border_strong)
            .bg(c.tooltip_bg)
            .text_color(c.tooltip_text)
            .text_size(m.font_size_md)
            .child(div().min_w_0().child(self.text.clone()));
        if let Some(hint) = &self.hint {
            row = row.child(div().flex_none().child(hint()));
        }
        row
    }
}
