//! Buttons, toggles and other controls.

// ===== Buttons, icons and labels (start) =====

use std::borrow::Cow;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AssetSource, ClickEvent, ElementId, FocusHandle, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Result, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, svg,
};

use crate::theme::ActiveTheme;
use crate::tooltip::Tooltip;

macro_rules! icons {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        /// An icon from `Icon.svelte`. Files live in `assets/icons/<name>.svg`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon {
            $(
                #[allow(missing_docs)]
                $variant,
            )+
        }

        impl Icon {
            /// Every icon.
            pub const ALL: &'static [Icon] = &[$(Icon::$variant),+];

            /// The file stem, as in `Icon.svelte`.
            pub fn name(self) -> &'static str {
                match self { $(Icon::$variant => $name),+ }
            }

            /// The asset path served by [`Assets`], for example `icons/undo.svg`.
            pub fn path(self) -> &'static str {
                match self { $(Icon::$variant => concat!("icons/", $name, ".svg")),+ }
            }

            /// The embedded SVG source.
            pub fn svg(self) -> &'static str {
                match self {
                    $(Icon::$variant => include_str!(concat!("../assets/icons/", $name, ".svg"))),+
                }
            }
        }
    };
}

icons! {
    Undo => "undo",
    Redo => "redo",
    Keyboard => "keyboard",
    Chevron => "chevron",
    Close => "close",
    Pencil => "pencil",
    Plus => "plus",
    Minus => "minus",
    Search => "search",
    Sliders => "sliders",
    Sun => "sun",
    Moon => "moon",
    File => "file",
    Command => "command",
    Half => "half",
    Grip => "grip",
}

/// Serves the embedded icon files. Pass it to `Application::with_assets`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(Icon::ALL
            .iter()
            .find(|icon| icon.path() == path)
            .map(|icon| Cow::Borrowed(icon.svg().as_bytes())))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let dir = path.trim_end_matches('/');
        if dir.is_empty() || dir == "icons" {
            Ok(Icon::ALL
                .iter()
                .map(|icon| SharedString::from(icon.path()))
                .collect())
        } else {
            Ok(Vec::new())
        }
    }
}

/// Draws an [`Icon`] at a size, in a colour. Defaults: 16px (as `Icon.svelte`), theme text colour.
#[derive(IntoElement)]
pub struct IconElement {
    icon: Icon,
    size: Pixels,
    color: Option<Hsla>,
}

impl IconElement {
    /// An icon element.
    pub fn new(icon: Icon) -> Self {
        Self {
            icon,
            size: px(16.),
            color: None,
        }
    }

    /// Sets the width and height.
    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.size = size.into();
        self
    }

    /// Sets the colour (the SVG `currentColor`).
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl RenderOnce for IconElement {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color.unwrap_or(cx.theme().colors.text);
        svg()
            .path(self.icon.path())
            .size(self.size)
            .flex_none()
            .text_color(color)
    }
}

/// Single-line text that ends in an ellipsis when the parent is too narrow.
#[derive(IntoElement)]
pub struct Label {
    text: SharedString,
    color: Option<Hsla>,
}

impl Label {
    /// A label with the caller's text.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            color: None,
        }
    }

    /// Sets the text colour.
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl RenderOnce for Label {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut el = div()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(self.text);
        if let Some(color) = self.color {
            el = el.text_color(color);
        }
        el
    }
}

/// Button look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    /// Filled with the text colour (`.save-button`).
    Primary,
    /// Control fill and strong border (plain `button`).
    #[default]
    Secondary,
    /// No fill or border, muted text (`.quiet-button`, `.command-button`).
    Ghost,
    /// Square 30px, no fill or border (`.icon-button`).
    Icon,
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A button. Enter and Space activate it while focused (GPUI synthesises the click).
/// A disabled button takes no click and no focus, and shows its reason as a tooltip.
///
/// Accessibility: role `Button`; the accessible name is `aria_label` or else the label.
/// GPUI at this rev has no `aria-disabled`, so the reason is the accessible description.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    variant: ButtonVariant,
    label: Option<SharedString>,
    aria_label: Option<SharedString>,
    icon: Option<Icon>,
    key_hint: Option<AnyElement>,
    disabled: Option<SharedString>,
    tooltip: Option<SharedString>,
    on_click: Option<ClickHandler>,
    focus_handle: Option<FocusHandle>,
}

impl Button {
    /// A button with a text label.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            variant: ButtonVariant::Secondary,
            label: Some(label.into()),
            aria_label: None,
            icon: None,
            key_hint: None,
            disabled: None,
            tooltip: None,
            on_click: None,
            focus_handle: None,
        }
    }

    /// An icon-only button. `aria_label` names it for assistive technology.
    pub fn icon(id: impl Into<ElementId>, icon: Icon, aria_label: impl Into<SharedString>) -> Self {
        Self {
            label: None,
            icon: Some(icon),
            aria_label: Some(aria_label.into()),
            variant: ButtonVariant::Icon,
            ..Self::new(id, "")
        }
    }

    /// Sets the variant.
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Adds a leading icon.
    pub fn leading_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Sets the accessible name, when it should differ from the label.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// Adds a key hint after the label, for example from `actions::KeyHint`.
    pub fn key_hint(mut self, hint: impl IntoElement) -> Self {
        self.key_hint = Some(hint.into_any_element());
        self
    }

    /// Disables the button. `reason` becomes its tooltip.
    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }

    /// Disables the button with `reason` when `disabled` is true.
    pub fn disabled_when(self, disabled: bool, reason: impl Into<SharedString>) -> Self {
        if disabled {
            self.disabled(reason)
        } else {
            self
        }
    }

    /// Sets the tooltip shown while enabled.
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// Sets the click handler.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Uses the caller's focus handle (its tab stop and index apply). Without it the button
    /// gets its own tab stop.
    pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let c = &theme.colors;
        let m = &theme.metrics;
        let (bg, fg, border, hover_bg) = match self.variant {
            ButtonVariant::Primary => (c.text, c.accent_text, c.text.alpha(0.), c.text),
            ButtonVariant::Secondary => (c.control, c.text, c.border_strong, c.control_hover),
            ButtonVariant::Ghost => (
                c.control.alpha(0.),
                c.text_muted,
                c.control.alpha(0.),
                c.control_hover,
            ),
            ButtonVariant::Icon => (
                c.control.alpha(0.),
                c.text,
                c.control.alpha(0.),
                c.control_hover,
            ),
        };
        let name = self
            .aria_label
            .clone()
            .or_else(|| self.label.clone())
            .unwrap_or_default();

        let mut el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(name)
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(m.space_2)
            .min_h(m.control_height)
            .border_1()
            .border_color(border)
            .rounded(m.radius_control)
            .bg(bg)
            .text_color(fg)
            .text_size(m.font_size_md);
        el = match self.variant {
            ButtonVariant::Primary => el.px(m.space_3).py(m.space_2).font_weight(FontWeight(550.)),
            ButtonVariant::Icon => el.w(m.control_height).h(m.control_height).p(m.space_1),
            _ => el.px(m.space_2).py(m.space_1),
        };
        el = el.focus_visible(|s| s.border_color(c.focus_ring));

        if let Some(icon) = self.icon {
            el = el.child(IconElement::new(icon).color(fg));
        }
        if let Some(label) = self.label.filter(|l| !l.is_empty()) {
            el = el.child(Label::new(label));
        }
        if let Some(hint) = self.key_hint {
            let hint = div().flex_none().child(hint);
            el = el.child(if self.variant == ButtonVariant::Primary {
                hint.opacity(0.65)
            } else {
                hint
            });
        }

        if let Some(reason) = self.disabled {
            return el
                .opacity(0.36)
                .cursor_not_allowed()
                .aria_description(reason.clone())
                .tooltip(Tooltip::text(reason))
                .into_any_element();
        }
        el = el.cursor_pointer();
        el = if self.variant == ButtonVariant::Primary {
            el.hover(|s| s.opacity(0.86))
        } else {
            el.hover(move |s| s.bg(hover_bg))
        };
        el = match &self.focus_handle {
            Some(handle) => el.track_focus(handle),
            None => el.focusable().tab_stop(true),
        };
        if let Some(text) = self.tooltip {
            el = el.tooltip(Tooltip::text(text));
        }
        if let Some(handler) = self.on_click {
            el = el.on_click(move |event, window, cx| handler(event, window, cx));
        }
        el.into_any_element()
    }
}

// ===== Buttons, icons and labels (end) =====
