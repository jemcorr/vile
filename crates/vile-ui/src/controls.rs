//! Buttons, toggles and other controls.

// ===== Buttons, icons and labels (start) =====

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext, AssetSource, BoxShadow, ClickEvent, ElementId, Empty, Entity,
    FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, LineLayout, MouseButton,
    MouseUpEvent, Orientation, ParentElement, Pixels, Refineable, RenderOnce, Result, Role,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, TextAlign, TextStyle,
    Toggled, Transformation, Window, canvas, div, px, radians, svg,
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

/// Shapes a static, single-line ASCII label with custom letter spacing. Put its accessible
/// text on the containing heading or label, since the canvas only paints glyphs.
#[derive(IntoElement)]
pub struct TrackedLabel {
    text: SharedString,
    size: Pixels,
    weight: FontWeight,
    tracking: Pixels,
    leading: Option<f32>,
    suffix_color: Option<(usize, Hsla)>,
}

impl TrackedLabel {
    /// Uses the theme's system font and base line-height ratio.
    pub fn new(
        text: impl Into<SharedString>,
        size: Pixels,
        weight: FontWeight,
        tracking: Pixels,
    ) -> Self {
        Self {
            text: text.into(),
            size,
            weight,
            tracking,
            leading: None,
            suffix_color: None,
        }
    }

    /// Sets the line-height ratio.
    pub fn leading(mut self, leading: f32) -> Self {
        self.leading = Some(leading);
        self
    }

    /// Paints the last `len` ASCII characters in `color`.
    pub fn suffix_color(mut self, len: usize, color: Hsla) -> Self {
        self.suffix_color = Some((len, color));
        self
    }
}

impl RenderOnce for TrackedLabel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        debug_assert!(self.text.is_ascii() && !self.text.contains('\n'));
        let theme = cx.theme();
        let style = TextStyle {
            color: theme.colors.text,
            font_family: theme.ui_font.clone(),
            font_weight: self.weight,
            ..TextStyle::default()
        };
        let len = self.text.len();
        let mut runs = vec![style.to_run(len)];
        if let Some((suffix_len, color)) = self.suffix_color {
            let suffix_len = suffix_len.min(len);
            runs[0].len -= suffix_len;
            runs.push(gpui::TextRun {
                color,
                ..style.to_run(suffix_len)
            });
        }
        let mut line = window
            .text_system()
            .shape_line(self.text, self.size, &runs, None);
        let mut runs = line.runs.clone();
        for run in &mut runs {
            run.glyphs = std::mem::take(&mut run.glyphs)
                .into_vec()
                .into_iter()
                .map(|mut glyph| {
                    glyph.position.x += self.tracking * glyph.index as f32;
                    glyph
                })
                .collect();
        }
        let width = (line.width() + self.tracking * len as f32).max(px(0.));
        *line = Arc::new(LineLayout {
            font_size: line.font_size,
            width,
            ascent: line.ascent,
            descent: line.descent,
            len,
            runs,
        });
        let line_height = self.size * self.leading.unwrap_or(theme.metrics.line_height_base);
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let _ = line.paint(
                    bounds.origin,
                    line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            },
        )
        .w(width)
        .h(line_height)
        .flex_none()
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

/// Paints a keyboard focus ring inside the control without changing its bounds.
pub fn focus_ring(style: StyleRefinement, color: Hsla) -> StyleRefinement {
    style.border_color(color).shadow(vec![
        BoxShadow::new(px(0.), px(0.), color)
            .spread_radius(px(2.))
            .inset(),
    ])
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A button. Enter and Space activate it while focused (GPUI synthesises the click).
/// A disabled button takes no click and no focus, and shows its reason as a tooltip.
///
/// Accessibility: role `Button`; the accessible name is `aria_label` or else the label.
/// GPUI at this rev has no `aria-disabled` setter: a disabled button marks its own AccessKit node
/// disabled through `a11y_synthetic_children`, and the reason is the accessible description.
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
    pressed: Option<bool>,
    compact: bool,
    style: StyleRefinement,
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
            pressed: None,
            compact: false,
            style: StyleRefinement::default(),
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

    /// Sets the accessible on/off state of a toggle button.
    pub fn pressed(mut self, pressed: bool) -> Self {
        self.pressed = Some(pressed);
        self
    }

    /// Uses the small control height and typography.
    pub fn compact(mut self) -> Self {
        self.compact = true;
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

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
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
        if self.compact {
            el = el
                .min_h(m.control_height_sm)
                .text_size(m.font_size_sm)
                .px(m.space_2)
                .py_0();
        }
        el.style().refine(&self.style);
        el = el.focus_visible(|s| focus_ring(s, c.focus_ring));
        if let Some(pressed) = self.pressed {
            el = el.aria_toggled(if pressed {
                Toggled::True
            } else {
                Toggled::False
            });
        }

        if let Some(icon) = self.icon {
            let color = self.style.text.color.unwrap_or(fg);
            el = el.child(IconElement::new(icon).color(color));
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
                .a11y_synthetic_children(|b| b.parent_node().set_disabled())
                .tooltip(Tooltip::text(reason))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
            el = el.on_click(move |event, window, cx| {
                cx.stop_propagation();
                handler(event, window, cx);
            });
        }
        el.into_any_element()
    }
}

// ===== Buttons, icons and labels (end) =====

// ===== Switch, segmented, chip, disclosure, resize (start) =====

type ValueHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type IndexHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type ActionHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type DeltaHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// A two-state switch. A click, Enter or Space reports the next state to `on_toggle`.
/// A disabled switch takes no click and no focus, and shows its reason as a tooltip.
///
/// Accessibility: role `Switch`; the accessible name is the label; `aria_toggled` carries the state.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    label: SharedString,
    disabled: Option<SharedString>,
    on_toggle: Option<ValueHandler>,
}

impl Switch {
    /// A switch in state `on`, named `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            label: label.into(),
            disabled: None,
            on_toggle: None,
        }
    }

    /// Disables the switch. `reason` becomes its tooltip and accessible description.
    pub fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }

    /// Sets the handler. It receives the next state (`!on`).
    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let c = &theme.colors;
        let m = &theme.metrics;
        let on = self.on;
        let track_h = px(18.);
        let knob = px(14.);
        let track = div()
            .relative()
            .flex_none()
            .w(px(32.))
            .h(track_h)
            .rounded(track_h)
            .border_1()
            .border_color(if on { c.accent } else { c.border_strong })
            .bg(if on { c.accent } else { c.surface_sunken })
            .child(
                div()
                    .absolute()
                    .top(px(1.))
                    .left(if on { px(15.) } else { px(1.) })
                    .size(knob)
                    .rounded(knob)
                    .bg(c.surface_raised),
            );

        let mut el = div()
            .id(self.id)
            .role(Role::Switch)
            .aria_label(self.label.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .flex()
            .flex_row()
            .items_center()
            .gap(m.space_2)
            .min_h(m.control_height)
            .text_size(m.font_size_md)
            .text_color(c.text)
            .border_1()
            .border_color(c.control.alpha(0.))
            .rounded(m.radius_control)
            .child(track)
            .child(Label::new(self.label));

        if let Some(reason) = self.disabled {
            return el
                .opacity(0.36)
                .cursor_not_allowed()
                .aria_description(reason.clone())
                .a11y_synthetic_children(|b| b.parent_node().set_disabled())
                .tooltip(Tooltip::text(reason))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .into_any_element();
        }
        el = el
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .focus_visible(|s| s.border_color(c.focus_ring));
        if let Some(handler) = self.on_toggle {
            el = el.on_click(move |_, window, cx| {
                cx.stop_propagation();
                handler(!on, window, cx);
            });
        }
        el.into_any_element()
    }
}

/// A row of mutually exclusive options. Left and Right move the selection and wrap at the ends
/// while the group has focus. A click on an option selects it.
///
/// Accessibility: role `RadioGroup` (optional `aria_label`); each option has role `RadioButton`,
/// its label as the name and `aria_toggled` for the selected one.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    options: Vec<(SharedString, SharedString)>,
    selected: usize,
    aria_label: Option<SharedString>,
    on_select: Option<IndexHandler>,
    focus_handle: Option<FocusHandle>,
}

impl Segmented {
    /// Options as `(label, value)`. `value` must be unique: it becomes the option's element id.
    pub fn new(
        id: impl Into<ElementId>,
        options: Vec<(SharedString, SharedString)>,
        selected: usize,
    ) -> Self {
        Self {
            id: id.into(),
            options,
            selected,
            aria_label: None,
            on_select: None,
            focus_handle: None,
        }
    }

    /// Sets the accessible name of the group.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// Sets the handler. It receives the index of the newly selected option.
    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Uses the caller's focus handle for the group (its tab stop and index apply).
    pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let c = &theme.colors;
        let m = &theme.metrics;
        let count = self.options.len();
        let selected = self.selected;
        let handler = self.on_select;

        let mut group = div()
            .id(self.id)
            .role(Role::RadioGroup)
            .flex()
            .flex_row()
            .items_center()
            .gap(m.space_1)
            .p(m.space_1)
            .bg(c.surface_sunken)
            .border_1()
            .border_color(c.border)
            .rounded(m.radius_control)
            .focus_visible(|s| s.border_color(c.focus_ring));
        if let Some(label) = self.aria_label {
            group = group.aria_label(label);
        }
        group = match &self.focus_handle {
            Some(handle) => group.track_focus(handle),
            None => group.focusable().tab_stop(true),
        };
        if let Some(handler) = handler.clone() {
            group = group.on_key_down(move |event, window, cx| {
                let step: isize = match event.keystroke.key.as_str() {
                    "left" => -1,
                    "right" => 1,
                    _ => return,
                };
                if count == 0 {
                    return;
                }
                cx.stop_propagation();
                let next = (selected as isize + step).rem_euclid(count as isize) as usize;
                handler(next, window, cx);
            });
        }

        for (index, (label, value)) in self.options.into_iter().enumerate() {
            let is_on = index == selected;
            let mut option = div()
                .id(ElementId::Name(value))
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
                .flex_none()
                .px(m.space_3)
                .py(m.space_1)
                .rounded(m.radius_control)
                .border_1()
                .border_color(if is_on {
                    c.border_strong
                } else {
                    c.control.alpha(0.)
                })
                .bg(if is_on {
                    c.control
                } else {
                    c.control.alpha(0.)
                })
                .text_size(m.font_size_sm)
                .text_color(if is_on { c.text } else { c.text_muted })
                .cursor_pointer()
                .child(Label::new(label));
            if let Some(handler) = handler.clone() {
                option = option.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    handler(index, window, cx);
                });
            }
            group = group.child(option);
        }
        group
    }
}

/// A small read-only tag, optionally tinted and removable. The remove control is a
/// `Button`-style icon with the caller's `aria_label`.
///
/// Accessibility: the chip has no role; the remove control has role `Button`.
#[derive(IntoElement)]
pub struct Chip {
    id: ElementId,
    label: SharedString,
    tint: Option<Hsla>,
    remove: Option<(SharedString, ActionHandler)>,
}

impl Chip {
    /// A chip with `label`. `id` must be unique among siblings (the remove control derives from it).
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            tint: None,
            remove: None,
        }
    }

    /// Tints the chip. The fill is the tint at low alpha; the border is the tint at higher alpha.
    pub fn tint(mut self, tint: Hsla) -> Self {
        self.tint = Some(tint);
        self
    }

    /// Makes the chip removable. `aria_label` names the remove control.
    pub fn removable(
        mut self,
        aria_label: impl Into<SharedString>,
        on_remove: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.remove = Some((aria_label.into(), Rc::new(on_remove)));
        self
    }
}

impl RenderOnce for Chip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let c = &theme.colors;
        let m = &theme.metrics;
        let (bg, border) = match self.tint {
            Some(tint) => (tint.alpha(0.16), tint.alpha(0.6)),
            None => (c.control, c.border),
        };
        let mut el = div()
            .id(self.id.clone())
            .flex()
            .flex_row()
            .items_center()
            .gap(m.space_1)
            .px(m.space_2)
            .py(m.space_1)
            .rounded(m.radius_control)
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_size(m.font_size_sm)
            .text_color(c.text)
            .child(Label::new(self.label));

        if let Some((aria_label, on_remove)) = self.remove {
            let remove = div()
                .id((self.id, "remove"))
                .role(Role::Button)
                .aria_label(aria_label)
                .flex_none()
                .p(m.space_1)
                .rounded(m.radius_control)
                .cursor_pointer()
                .hover(|s| s.bg(c.control_hover))
                .focusable()
                .tab_stop(true)
                .focus_visible(|s| s.border_color(c.focus_ring))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    on_remove(window, cx);
                })
                .child(
                    IconElement::new(Icon::Close)
                        .size(px(12.))
                        .color(c.text_muted),
                );
            el = el.child(remove);
        }
        el
    }
}

/// A button that shows or hides content. The chevron points down when open and right when closed.
///
/// Accessibility: role `Button`; the name is the label; `aria_expanded` carries the state.
#[derive(IntoElement)]
pub struct Disclosure {
    id: ElementId,
    open: bool,
    label: SharedString,
    on_toggle: Option<ValueHandler>,
}

impl Disclosure {
    /// A disclosure in state `open`, named `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, open: bool) -> Self {
        Self {
            id: id.into(),
            open,
            label: label.into(),
            on_toggle: None,
        }
    }

    /// Sets the handler. It receives the next state (`!open`).
    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Disclosure {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let c = &theme.colors;
        let m = &theme.metrics;
        let open = self.open;
        let angle = if open {
            0.
        } else {
            -std::f32::consts::FRAC_PI_2
        };
        let chevron = svg()
            .path(Icon::Chevron.path())
            .size(px(16.))
            .flex_none()
            .text_color(c.text_muted)
            .with_transformation(Transformation::rotate(radians(angle)));

        let mut el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.label.clone())
            .aria_expanded(open)
            .flex()
            .flex_row()
            .items_center()
            .gap(m.space_1)
            .min_h(m.control_height)
            .px(m.space_2)
            .py(m.space_1)
            .border_1()
            .border_color(c.control.alpha(0.))
            .rounded(m.radius_control)
            .text_size(m.font_size_md)
            .text_color(c.text)
            .cursor_pointer()
            .hover(|s| s.bg(c.control_hover))
            .focusable()
            .tab_stop(true)
            .focus_visible(|s| s.border_color(c.focus_ring))
            .child(chevron)
            .child(Label::new(self.label));
        if let Some(handler) = self.on_toggle {
            el = el.on_click(move |_, window, cx| {
                cx.stop_propagation();
                handler(!open, window, cx);
            });
        }
        el
    }
}

/// Pixels moved by one arrow key press on a `ResizeHandle`.
pub const RESIZE_KEY_STEP: f32 = 10.;
/// Pixels moved by one Shift+arrow key press on a `ResizeHandle`.
pub const RESIZE_KEY_STEP_SHIFT: f32 = 40.;

/// Which way the handle runs. `Vertical` is a vertical line that moves horizontally (Left and
/// Right adjust it); `Horizontal` is a horizontal line that moves vertically (Up and Down).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// A vertical line between two columns: Left grows, Right shrinks.
    Vertical,
    /// A horizontal line between two rows: Up grows, Down shrinks.
    Horizontal,
}

#[derive(Default)]
struct ResizeDragState {
    last: Option<f32>,
    moved: bool,
}

#[derive(Clone)]
struct ResizeDrag(ElementId);

fn along(axis: Axis, position: gpui::Point<Pixels>) -> f32 {
    match axis {
        Axis::Vertical => f32::from(position.x),
        Axis::Horizontal => f32::from(position.y),
    }
}

type LimitHandler = Rc<dyn Fn(ResizeLimit, &mut Window, &mut App)>;

/// The size limit Home or End asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeLimit {
    Min,
    Max,
}

/// A splitter between two panes. Dragging, or Arrow keys while focused, call `on_drag` with
/// the size change in pixels: positive grows the pane on the leading side (left or top), negative
/// shrinks it. Arrow keys move by `RESIZE_KEY_STEP` (Shift: `RESIZE_KEY_STEP_SHIFT`). A double
/// click calls `on_reset`. Home and End call `on_limit` with the minimum or the maximum (steps and
/// keys from `ResizeHandle.svelte`). The caller clamps and stores the size.
///
/// Accessibility: role `Splitter` with the caller's `aria_label` and `aria_orientation`.
#[derive(IntoElement)]
pub struct ResizeHandle {
    id: ElementId,
    axis: Axis,
    label: SharedString,
    quiet: bool,
    on_drag: Option<DeltaHandler>,
    on_reset: Option<ActionHandler>,
    on_limit: Option<LimitHandler>,
    on_commit: Option<ActionHandler>,
    focus_handle: Option<FocusHandle>,
}

impl ResizeHandle {
    /// A handle on `axis`. `label` names it for assistive technology.
    pub fn new(id: impl Into<ElementId>, axis: Axis, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            axis,
            label: label.into(),
            quiet: false,
            on_drag: None,
            on_reset: None,
            on_limit: None,
            on_commit: None,
            focus_handle: None,
        }
    }

    /// Hides the idle divider line, showing the accent line only on hover, focus, or drag.
    pub fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }

    /// Sets the size-change handler, called with pixels (see the type docs for the sign).
    pub fn on_drag(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_drag = Some(Rc::new(handler));
        self
    }

    /// Sets the Home (`Min`) and End (`Max`) handler.
    pub fn on_limit(
        mut self,
        handler: impl Fn(ResizeLimit, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_limit = Some(Rc::new(handler));
        self
    }

    /// Sets the double-click handler (reset to the initial size).
    pub fn on_reset(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reset = Some(Rc::new(handler));
        self
    }

    /// Sets the end-of-change handler. It runs on mouse up after a drag that moved the handle,
    /// and after each key step, Home, End and double-click reset (after `on_drag`, `on_limit`
    /// or `on_reset`). Use it to persist the size.
    pub fn on_commit(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_commit = Some(Rc::new(handler));
        self
    }

    /// Uses the caller's focus handle (its tab stop and index apply).
    pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }
}

impl RenderOnce for ResizeHandle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let axis = self.axis;
        let id = self.id.clone();
        let state = window.use_keyed_state((self.id.clone(), "resize"), cx, |_, _| {
            ResizeDragState::default()
        });
        let c = cx.theme().colors.clone();
        let orientation = match axis {
            Axis::Vertical => Orientation::Vertical,
            Axis::Horizontal => Orientation::Horizontal,
        };

        // The visible line is inset 3px from the 8px hit area, as in `ResizeHandle.svelte`.
        let idle = if self.quiet {
            gpui::transparent_black()
        } else {
            c.border
        };
        let line = div()
            .absolute()
            .bg(idle)
            .group_hover("resize-handle", |s| s.bg(c.accent));
        let line = match axis {
            Axis::Vertical => line.top_0().bottom_0().left(px(3.)).right(px(3.)),
            Axis::Horizontal => line.left_0().right_0().top(px(3.)).bottom(px(3.)),
        };
        let base = div()
            .id(self.id)
            .group("resize-handle")
            .role(Role::Splitter)
            .aria_label(self.label)
            .aria_orientation(orientation)
            .relative()
            .flex_none();
        let mut el = match axis {
            Axis::Vertical => base.w(px(8.)).h_full().cursor_col_resize(),
            Axis::Horizontal => base.h(px(8.)).w_full().cursor_row_resize(),
        }
        .child(line)
        .focus_visible(|s| s.bg(c.focus_ring.alpha(0.25)));

        el = match &self.focus_handle {
            Some(handle) => el.track_focus(handle),
            None => el.focusable().tab_stop(true),
        };

        let on_drag = self.on_drag.clone();
        let on_reset = self.on_reset.clone();
        let on_commit = self.on_commit.clone();
        let drag_state = state.clone();
        let commit_reset = on_commit.clone();
        el = el.on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if event.click_count == 2 {
                drag_state.update(cx, |s, _| s.last = None);
                if let Some(reset) = &on_reset {
                    reset(window, cx);
                }
                if let Some(commit) = &commit_reset {
                    commit(window, cx);
                }
                return;
            }
            let start = along(axis, event.position);
            drag_state.update(cx, |s, _| {
                s.last = Some(start);
                s.moved = false;
            });
        });
        el = el.on_drag(ResizeDrag(id.clone()), |_, _, _, cx| cx.new(|_| Empty));
        let move_state = state.clone();
        let move_handler = self.on_drag.clone();
        el = el.on_drag_move::<ResizeDrag>(move |event, window, cx| {
            if event.drag(cx).0 != id {
                return;
            }
            let position = along(axis, event.event.position);
            let delta = move_state.update(cx, |s, _| {
                let delta = s.last.map(|last| last - position).unwrap_or(0.);
                s.last = Some(position);
                s.moved |= delta != 0.;
                delta
            });
            if let Some(handler) = move_handler.as_ref().filter(|_| delta != 0.) {
                handler(delta, window, cx);
            }
        });
        let up = |state: Entity<ResizeDragState>, commit: Option<ActionHandler>| {
            move |_: &MouseUpEvent, window: &mut Window, cx: &mut App| {
                let moved = state.update(cx, |s, _| std::mem::take(&mut s.moved));
                if moved && let Some(commit) = &commit {
                    commit(window, cx);
                }
            }
        };
        el = el
            .on_mouse_up(MouseButton::Left, up(state.clone(), on_commit.clone()))
            .on_mouse_up_out(MouseButton::Left, up(state.clone(), on_commit.clone()));
        let on_limit = self.on_limit.clone();
        let commit_key = on_commit;
        el = el.on_key_down(move |event, window, cx| {
            let limit = match event.keystroke.key.as_str() {
                "home" => Some(ResizeLimit::Min),
                "end" => Some(ResizeLimit::Max),
                _ => None,
            };
            if let Some(limit) = limit {
                cx.stop_propagation();
                if let Some(handler) = &on_limit {
                    handler(limit, window, cx);
                }
                if let Some(commit) = &commit_key {
                    commit(window, cx);
                }
                return;
            }
            let direction = match (axis, event.keystroke.key.as_str()) {
                (Axis::Vertical, "left") | (Axis::Horizontal, "up") => 1.,
                (Axis::Vertical, "right") | (Axis::Horizontal, "down") => -1.,
                _ => return,
            };
            let step = if event.keystroke.modifiers.shift {
                RESIZE_KEY_STEP_SHIFT
            } else {
                RESIZE_KEY_STEP
            };
            cx.stop_propagation();
            if let Some(handler) = &on_drag {
                handler(direction * step, window, cx);
            }
            if let Some(commit) = &commit_key {
                commit(window, cx);
            }
        });
        el
    }
}

// ===== Switch, segmented, chip, disclosure, resize (end) =====
