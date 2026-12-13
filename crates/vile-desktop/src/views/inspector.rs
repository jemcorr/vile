//! The key inspector, floating over Keymap and in its own feature editor column.
//!
//! The texts, labels and tooltips come from `vile_app_core::inspector`; edits go to the model as
//! [`Command`]s through the shell. The card width and the collapsed flag live in the model's
//! settings (`panel_side`, `inspector_collapsed`).

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, ElementId, Entity, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Pixels, Render, Role, SharedString, StatefulInteractiveElement,
    Styled, Subscription, Toggled, Transformation, WeakEntity, Window, canvas, div, prelude::*, px,
    radians, svg,
};
use vile_app_core::app::{Command, Effect};
use vile_app_core::inspector::{
    self as core, HoldOption, InspectorBody, InspectorLayerButton, InspectorModel, SlotSection,
    TapControls,
};
use vile_app_core::picker::{
    MIXED_TEXT, MOD_TOGGLES, ModSide, ModifiersView, Pressed, SIDE_LABEL, SIDE_TEXT, mod_pressed,
    mod_side, set_mod_side, toggle_mod,
};
use vile_session::dto::KeycodeView;
use vile_ui::controls::{Axis, Button, ButtonVariant, Icon, ResizeHandle, ResizeLimit};
use vile_ui::dnd::DropTargetExt;
use vile_ui::focus::{Roving, RovingKey, roving_keys};
use vile_ui::theme::{ActiveTheme, Theme};
use vile_ui::tooltip::Tooltip;

use super::layer_bar::{Chrome, measure, pill_top};
use super::{AppState, Shell};

/// Smallest card width (`min` of the resize handle in `App.svelte`).
pub const SIDE_MIN: f32 = 240.0;
/// Widest the card gets (`sideMax` in `App.svelte`).
pub const SIDE_CEILING: f32 = 320.0;
/// Width of the card by default (`INSPECTOR_WIDTH` in `App.svelte`).
pub const SIDE_DEFAULT: f32 = 280.0;
/// The gap between the card and the window edge (`--space-4`).
const INSET: f32 = 16.0;
/// Room kept clear below the card for the zoom controls and the category bar.
const BOTTOM_CLEAR: f32 = 56.0;

/// The widest card for a window `viewport` pixels wide: 320, but never wider than the window less
/// 2 x 16, and never under 240.
pub fn side_max(viewport: f32) -> f32 {
    SIDE_MIN.max(SIDE_CEILING.min(viewport - 2.0 * INSET))
}

/// The card width shown for the saved width `saved`: kept inside 240 and [`side_max`].
pub fn side_width(saved: f64, viewport: f32) -> f32 {
    (saved as f32).clamp(SIDE_MIN, side_max(viewport))
}

/// Width the feature workspace reserves for the inspector and its collapse toggle.
pub fn feature_inspector_width(saved: f64, viewport: f32, collapsed: bool) -> f32 {
    if collapsed {
        160.
    } else {
        side_width(saved, viewport)
    }
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
type Edit = Rc<dyn Fn(u8, &mut Window, &mut App)>;
type Run = Rc<dyn Fn(Command, &mut Window, &mut App)>;

struct Group {
    handles: Vec<FocusHandle>,
    roving: Roving,
}

/// The inspector card.
pub struct InspectorView {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    focus: FocusHandle,
    chrome: Rc<Chrome>,
    /// The workspace box (the inspector's absolute root), measured while painting.
    workspace: Rc<Cell<Bounds<Pixels>>>,
    /// The ribbon bounds the last render used for the pill's place.
    seen_ribbon: Rc<Cell<Bounds<Pixels>>>,
    groups: HashMap<String, Group>,
    open: HashMap<&'static str, bool>,
    hold_key: Option<(Vec<String>, bool)>,
    toggle_focus: FocusHandle,
    disabled_handles: HashMap<String, FocusHandle>,
    _observe: Subscription,
}

struct Choice {
    id: ElementId,
    selector: String,
    label: SharedString,
    role: Role,
    on: Option<bool>,
    mixed: bool,
    disabled: Option<SharedString>,
    title: Option<SharedString>,
    handle: Option<FocusHandle>,
    click: Option<Act>,
    style: ChoiceStyle,
    bounds: Option<Rc<Cell<Bounds<Pixels>>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChoiceStyle {
    Standard,
    TapAction,
    Segment,
    Modifier,
}

impl Choice {
    fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        let id: SharedString = id.into();
        Self {
            selector: id.to_string(),
            id: ElementId::Name(id),
            label: label.into(),
            role: Role::Button,
            on: None,
            mixed: false,
            disabled: None,
            title: None,
            handle: None,
            click: None,
            style: ChoiceStyle::Standard,
            bounds: None,
        }
    }
}

/// A small toggle button: `button` of the inspector in `canvas.css` (`.active` is the selected fill).
fn choice(ch: Choice, theme: &Theme) -> AnyElement {
    let (c, m) = (&theme.colors, &theme.metrics);
    let on = ch.on == Some(true);
    let big = ch.style == ChoiceStyle::TapAction;
    let segmented = matches!(ch.style, ChoiceStyle::Segment | ChoiceStyle::Modifier);
    let (bg, border, fg, hover_bg) = match (ch.style, on) {
        (ChoiceStyle::Segment, true) => (c.control, c.border_strong, c.text, c.control_hover),
        (ChoiceStyle::Modifier, true) => (
            c.selection,
            gpui::transparent_black(),
            c.text,
            c.selection_hover,
        ),
        (ChoiceStyle::Segment | ChoiceStyle::Modifier, false) => (
            gpui::transparent_black(),
            gpui::transparent_black(),
            c.text_muted,
            c.control_hover,
        ),
        (_, true) => (c.selection, c.accent, c.text, c.selection_hover),
        (ChoiceStyle::TapAction, false) => (c.key_layer, c.key_border, c.text, c.control_hover),
        (_, false) => (c.control, c.border_strong, c.text, c.control_hover),
    };
    let mut el = div()
        .id(ch.id)
        .debug_selector({
            let s = ch.selector;
            move || s.clone()
        })
        .role(ch.role)
        .aria_label(ch.label.clone())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .px(if big { m.space_3 } else { m.space_2 })
        .py(if big { m.space_2 } else { m.space_1 })
        .min_h(px(if big {
            49.
        } else if segmented {
            0.
        } else {
            27.
        }))
        .min_w(px(if big { 56. } else { 0. }))
        .border_1()
        .rounded(m.radius_control)
        .text_size(if big { m.font_size_xxl } else { px(10.) })
        .line_height(px(if big { 26.6 } else { 14. }))
        .text_color(fg)
        .border_color(border)
        .bg(bg)
        .child(ch.label)
        .when_some(ch.bounds, |el, bounds| el.relative().child(measure(bounds)));
    if let Some(on) = ch.on {
        el = el.aria_toggled(if ch.mixed {
            Toggled::Mixed
        } else if on {
            Toggled::True
        } else {
            Toggled::False
        });
    }
    if let Some(reason) = ch.disabled {
        return el
            .opacity(0.45)
            .cursor_not_allowed()
            .aria_description(reason.clone())
            .tooltip(Tooltip::text(reason))
            .into_any_element();
    }
    el = el
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .focus_visible(|s| s.border_color(c.focus_ring));
    el = match &ch.handle {
        Some(h) => el.track_focus(h),
        None => el.focusable().tab_stop(true),
    };
    if let Some(title) = ch.title {
        el = el.tooltip(Tooltip::text(title));
    }
    if let Some(click) = ch.click {
        el = el.on_click(move |_, window, cx| {
            cx.stop_propagation();
            click(window, cx);
        });
    }
    el.into_any_element()
}

fn muted_small(theme: &Theme, text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(theme.metrics.font_size_sm)
        .line_height(px(15.4))
        .text_color(theme.colors.text_muted)
        .child(text.into())
}

fn segmented_well(theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .self_start()
        .gap(theme.metrics.space_1)
        .p(theme.metrics.space_1)
        .rounded(px(9.))
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.surface_sunken)
}

/// Find the nearest button across the gap to the next rendered row.
fn adjacent_layer_button(
    bounds: &[Rc<Cell<Bounds<Pixels>>>],
    current: usize,
    direction: f32,
) -> Option<usize> {
    let from = bounds.get(current)?.get();
    let x = from.center().x;
    bounds
        .iter()
        .enumerate()
        .filter_map(|(i, bounds)| {
            let bounds = bounds.get();
            let dy = f32::from(bounds.top() - from.top()) * direction;
            let dx = f32::from(bounds.center().x - x).abs();
            (dy > 0. && bounds.size.width > px(0.)).then_some((i, dy, dx))
        })
        .min_by(|(_, ay, ax), (_, by, bx)| ay.total_cmp(by).then_with(|| ax.total_cmp(bx)))
        .map(|(i, _, _)| i)
}

/// Left and Right (and Home and End) move over the enabled items; `wrap` closes the ring.
fn nav_h(enabled: Vec<bool>, wrap: bool) -> impl Fn(usize, RovingKey, usize) -> Option<usize> {
    move |cur, key, len| {
        let step: isize = match key {
            RovingKey::Left => -1,
            RovingKey::Right => 1,
            RovingKey::Home => {
                return (0..len).find(|i| enabled.get(*i).copied().unwrap_or(true));
            }
            RovingKey::End => {
                return (0..len)
                    .rev()
                    .find(|i| enabled.get(*i).copied().unwrap_or(true));
            }
            _ => return None,
        };
        let mut i = cur as isize;
        for _ in 0..len {
            i += step;
            if wrap {
                i = i.rem_euclid(len as isize);
            } else if i < 0 || i >= len as isize {
                return None;
            }
            if enabled.get(i as usize).copied().unwrap_or(true) {
                return Some(i as usize);
            }
        }
        None
    }
}

impl InspectorView {
    /// An inspector over `state`, dispatching through `shell`. `focus` is the region's handle.
    pub fn new(
        state: Entity<AppState>,
        shell: WeakEntity<Shell>,
        focus: FocusHandle,
        chrome: Rc<Chrome>,
        cx: &mut Context<Self>,
    ) -> Self {
        let _observe = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            shell,
            focus,
            chrome,
            workspace: Rc::default(),
            seen_ribbon: Rc::default(),
            groups: HashMap::new(),
            open: HashMap::new(),
            hold_key: None,
            toggle_focus: cx.focus_handle().tab_stop(true),
            disabled_handles: HashMap::new(),
            _observe,
        }
    }

    /// Where focus goes when ⌃Tab enters the inspector region (`entryPoint`).
    /// Both collapsed and expanded cards enter at the collapse toggle (the first focusable control).
    pub fn entry_focus(&self) -> FocusHandle {
        self.toggle_focus.clone()
    }

    /// The selected keys, as the inspector shows them.
    fn keys(&self, cx: &App) -> Vec<KeycodeView> {
        let model = &self.state.read(cx).model;
        let Some(view) = model.view() else {
            return Vec::new();
        };
        model
            .selected_paths()
            .iter()
            .filter_map(|p| view.keycodes.get(p).cloned())
            .collect()
    }

    /// What the card shows for the selection, or `None` when no key is inspected.
    pub fn inspected(&self, cx: &App) -> Option<InspectorModel> {
        let keys = self.keys(cx);
        if keys.is_empty() {
            return None;
        }
        let model = &self.state.read(cx).model;
        let view = model.view()?;
        Some(core::inspect(
            &keys,
            view.layer_count,
            model.ui.base_target,
            Some(view),
        ))
    }

    /// Index of the focused item of the group `name`.
    pub fn focused_item(&self, name: &str, window: &Window) -> Option<usize> {
        self.groups.get(name)?.roving.focused_index(window)
    }

    /// Focuses item `index` of the group `name`.
    pub fn focus_item(&self, name: &str, index: usize, window: &mut Window, cx: &mut App) -> bool {
        self.groups
            .get(name)
            .is_some_and(|g| g.roving.focus_index(index, window, cx))
    }

    /// Index of the item of group `name` that holds the tab stop.
    pub fn tab_stop(&self, name: &str) -> Option<usize> {
        self.groups.get(name).map(|g| g.roving.active())
    }

    /// Items in the group `name`.
    pub fn group_len(&self, name: &str) -> usize {
        self.groups.get(name).map_or(0, |g| g.roving.len())
    }

    /// Opens or closes a section: "hold", "wrap" or "details".
    pub fn set_open(&mut self, key: &'static str, open: bool, cx: &mut Context<Self>) {
        self.open.insert(key, open);
        cx.notify();
    }

    fn run(&self) -> Run {
        let shell = self.shell.clone();
        Rc::new(move |cmd, window, cx| {
            shell.update(cx, |s, cx| s.dispatch(cmd, window, cx)).ok();
        })
    }

    /// Sets the card width in memory (`panelSizes.side`). [`Self::commit_side`] saves it.
    /// Writes the settings file, at the end of a resize.
    fn commit_side(&self, window: &mut Window, cx: &mut App) {
        self.shell
            .update(cx, |s, cx| {
                s.run_effects(vec![Effect::SaveSettings], window, cx)
            })
            .ok();
    }

    fn set_side(&self, value: f32, window: &mut Window, cx: &mut App) {
        let state = self.state.clone();
        let viewport = f32::from(window.viewport_size().width);
        let value = f64::from(value.clamp(SIDE_MIN, side_max(viewport)));
        state.update(cx, |s, cx| {
            if s.model.settings.panel_side != value {
                s.model.settings.panel_side = value;
                cx.notify();
            }
        });
    }

    /// Persistent focus handles for the group `name` with `n` items; the roving tab stop is synced.
    fn group(&mut self, name: &str, n: usize, window: &Window, cx: &mut Context<Self>) -> Roving {
        let g = self
            .groups
            .entry(name.to_string())
            .or_insert_with(|| Group {
                handles: Vec::new(),
                roving: Roving::new(Vec::new()),
            });
        while g.handles.len() < n {
            g.handles.push(cx.focus_handle());
        }
        g.handles.truncate(n);
        g.roving.set_items(g.handles.clone());
        g.roving.sync(window);
        g.roving.clone()
    }

    fn handle(&self, name: &str, i: usize) -> Option<FocusHandle> {
        self.groups.get(name)?.handles.get(i).cloned()
    }

    fn is_open(&self, key: &'static str, default: bool) -> bool {
        self.open.get(key).copied().unwrap_or(default)
    }

    fn disclosure(
        &self,
        key: &'static str,
        label: &'static str,
        default: bool,
        cx: &mut Context<Self>,
    ) -> (bool, AnyElement) {
        let open = self.is_open(key, default);
        let this = cx.entity().downgrade();
        let c = cx.theme().colors.clone();
        let row = div()
            .id(key)
            .role(Role::Button)
            .aria_label(label)
            .aria_expanded(open)
            .focusable()
            .tab_stop(true)
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .rounded(px(4.))
            .hover(|s| s.bg(c.control_hover))
            .focus_visible(|s| s.bg(c.control_hover).text_color(c.focus_ring))
            .text_size(px(11.))
            .line_height(px(15.4))
            .text_color(c.text_muted)
            .child(if open { "▾" } else { "▸" })
            .child(label)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                this.update(cx, |v, cx| {
                    let now = v.is_open(key, default);
                    v.open.insert(key, !now);
                    cx.notify();
                })
                .ok();
            });
        (open, row.into_any_element())
    }

    /// The `Modifiers.svelte` control for `view`; `on_change` gets the new value.
    fn modifiers(
        &mut self,
        name: &'static str,
        view: &ModifiersView,
        on_change: Edit,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let toggles = format!("{name}-toggles");
        let sides = format!("{name}-sides");
        let tr = self.group(&toggles, MOD_TOGGLES.len(), window, cx);
        let sr = self.group(&sides, 2, window, cx);
        let mut group = segmented_well(&theme)
            .id(ElementId::Name(format!("{name}-group").into()))
            .debug_selector({
                let s = format!("{name}-group");
                move || s.clone()
            })
            .role(Role::Group)
            .aria_label(view.group_label().to_string());
        if view.group_focusable() {
            let handle = self
                .disabled_handles
                .entry(name.to_string())
                .or_insert_with(|| cx.focus_handle().tab_stop(true));
            group = group.track_focus(handle);
        }
        let enabled = vec![!view.disabled; MOD_TOGGLES.len()];
        let mut group = roving_keys(group, &tr, nav_h(enabled, true));
        for (i, (bit, text)) in MOD_TOGGLES.iter().enumerate() {
            let pressed = mod_pressed(view.value, *bit);
            let mut ch = Choice::new(format!("{name}-{text}"), *text);
            ch.style = ChoiceStyle::Modifier;
            ch.on = Some(pressed == Pressed::On);
            ch.mixed = pressed == Pressed::Mixed;
            if view.disabled {
                ch.disabled = Some(view.reason.clone().into());
            } else {
                ch.handle = self.handle(&toggles, i);
                let (value, bit, f) = (view.value, *bit, on_change.clone());
                ch.click = Some(Rc::new(move |w, cx| f(toggle_mod(value, bit), w, cx)));
            }
            group = group.child(choice(ch, &theme));
        }
        let side_now = mod_side(view.value);
        let mut side_group = segmented_well(&theme)
            .id(ElementId::Name(format!("{name}-side-group").into()))
            .role(Role::RadioGroup)
            .aria_label(SIDE_LABEL);
        side_group = roving_keys(side_group, &sr, nav_h(vec![!view.disabled; 2], true));
        for (i, side) in ModSide::ALL.into_iter().enumerate() {
            let mut ch = Choice::new(format!("{name}-side-{}", side.id()), side.name());
            ch.style = ChoiceStyle::Segment;
            ch.role = Role::RadioButton;
            ch.on = Some(side_now == side);
            ch.title = Some(side.title().into());
            if view.disabled {
                ch.disabled = Some(view.reason.clone().into());
            } else {
                ch.handle = self.handle(&sides, i);
                let (value, f) = (view.value, on_change.clone());
                ch.click = Some(Rc::new(move |w, cx| f(set_mod_side(value, side), w, cx)));
            }
            side_group = side_group.child(choice(ch, &theme));
        }
        let mut root = div()
            .id(ElementId::Name(format!("{name}-mods").into()))
            .flex()
            .flex_col()
            .gap(theme.metrics.space_1)
            .w_full();
        if let Some(line) = view.reason_line() {
            root = root.child(muted_small(&theme, line.to_string()));
        }
        if view.show_mixed() {
            root = root.child(muted_small(&theme, MIXED_TEXT));
        }
        root.child(group)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.metrics.space_2)
                    .child(muted_small(&theme, SIDE_TEXT))
                    .child(side_group),
            )
            .into_any_element()
    }

    fn layer_buttons(
        &mut self,
        name: &'static str,
        label: &'static str,
        buttons: &[InspectorLayerButton],
        on_pick: Edit,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let roving = self.group(name, buttons.len(), window, cx);
        let bounds: Vec<_> = buttons.iter().map(|_| Rc::default()).collect();
        let mut grid = div()
            .id(ElementId::Name(format!("{name}-grid").into()))
            .role(Role::Group)
            .aria_label(label)
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(theme.metrics.space_1);
        let navigation_bounds = bounds.clone();
        grid = roving_keys(grid, &roving, move |cur, key, len| match key {
            RovingKey::Left => cur.checked_sub(1),
            RovingKey::Right => (cur + 1 < len).then_some(cur + 1),
            RovingKey::Up => adjacent_layer_button(&navigation_bounds, cur, -1.),
            RovingKey::Down => adjacent_layer_button(&navigation_bounds, cur, 1.),
            RovingKey::Home => Some(0),
            RovingKey::End => len.checked_sub(1),
        });
        for (i, b) in buttons.iter().enumerate() {
            let mut ch = Choice::new(format!("{name}-{}", b.index), b.label.clone());
            ch.bounds = Some(bounds[i].clone());
            ch.on = Some(b.pressed);
            ch.handle = self.handle(name, i);
            let (index, f) = (b.index as u8, on_pick.clone());
            ch.click = Some(Rc::new(move |w, cx| f(index, w, cx)));
            grid = grid.child(choice(ch, &theme));
        }
        grid.into_any_element()
    }

    fn slot(&self, slot: &SlotSection, theme: &Theme, run: &Run) -> AnyElement {
        let (c, m) = (&theme.colors, &theme.metrics);
        let run = run.clone();
        div()
            .flex()
            .flex_row()
            .items_baseline()
            .gap(m.space_2)
            .child(
                div()
                    .id("slot-contents")
                    .debug_selector(|| "slot-contents".into())
                    .flex_1()
                    .min_w_0()
                    .text_size(m.font_size_md)
                    .text_color(if slot.empty { c.text_muted } else { c.text })
                    .child(slot.text.clone()),
            )
            .child(
                div().debug_selector(|| "slot-edit".into()).child(
                    Button::new("slot-edit", core::EDIT_BUTTON)
                        .variant(ButtonVariant::Ghost)
                        .aria_label(slot.edit_label.clone())
                        .tooltip(slot.edit_title.clone())
                        .on_click(move |_, window, cx| {
                            run(Command::OpenInspectedSlot, window, cx);
                        }),
                ),
            )
            .into_any_element()
    }

    fn tap_section(
        &mut self,
        t: &TapControls,
        base_view: Option<&KeycodeView>,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (c, m) = (&theme.colors, &theme.metrics);
        let run = self.run();
        let mut out = Vec::new();

        let base_text = core::base_button_text(base_view, t.base);
        let tap_button = {
            let drop_run = run.clone();
            let run = run.clone();
            let mut ch = Choice::new("tap-action", base_text);
            ch.on = Some(t.choosing);
            ch.style = ChoiceStyle::TapAction;
            ch.title = Some(core::base_button_title(base_view).into());
            ch.click = Some(Rc::new(move |w, cx| run(Command::ToggleBaseTarget, w, cx)));
            // WP3.5a: a picker tile dropped here sets the base (`drop_patch`).
            div()
                .id("tap-drop")
                .debug_selector(|| "tap-drop".into())
                .flex()
                .child(choice(ch, theme))
                .drop_target::<super::picker::TileDrag>(
                    |t| t.code.is_some(),
                    move |t, _, window, cx| {
                        if let Some(patch) = core::drop_patch(t.code) {
                            drop_run(Command::Patch(patch), window, cx);
                        }
                    },
                    gpui::StyleRefinement::default()
                        .border_2()
                        .border_color(c.accent)
                        .rounded(px(7.)),
                )
        };
        out.push(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(muted_small(theme, core::TAP_ACTION_LABEL))
                .child(tap_button)
                .child(muted_small(theme, core::base_caption(base_view)))
                .into_any_element(),
        );

        let hold_key = (self.state.read(cx).model.selected_paths(), t.hold_open);
        if self.hold_key.as_ref() != Some(&hold_key) {
            self.hold_key = Some(hold_key);
            self.open.insert("hold", t.hold_open);
        }
        let (open, header) = self.disclosure("hold", core::HOLD_SUMMARY, t.hold_open, cx);
        let mut hold = div()
            .flex()
            .flex_col()
            .gap(m.space_3)
            .pt(m.space_4)
            .border_t_1()
            .border_color(c.border)
            .child(
                div()
                    .debug_selector(|| "hold-disclosure".into())
                    .child(header),
            );
        if open {
            let roving = self.group("hold", t.hold_options.len(), window, cx);
            let enabled: Vec<bool> = t.hold_options.iter().map(|o| !o.disabled).collect();
            let mut radios = segmented_well(theme)
                .id("hold-group")
                .role(Role::RadioGroup)
                .aria_label(core::HOLD_GROUP_LABEL);
            radios = roving_keys(radios, &roving, nav_h(enabled, true));
            for (i, o) in t.hold_options.iter().enumerate() {
                radios = radios.child(self.hold_radio(i, o, &run, theme));
            }
            hold = hold.child(radios);
            if let Some(mods) = &t.hold_mods {
                let run = run.clone();
                let f: Edit =
                    Rc::new(move |v, w, cx| run(Command::Patch(core::hold_mods_patch(v)), w, cx));
                hold = hold.child(self.modifiers("hold-mods", mods, f, window, cx));
            }
            if let Some(layers) = &t.hold_layers {
                let run = run.clone();
                let f: Edit =
                    Rc::new(move |l, w, cx| run(Command::Patch(core::hold_layer_patch(l)), w, cx));
                hold = hold.child(self.layer_buttons(
                    "hold-layer",
                    core::HOLD_LAYER_LABEL,
                    layers,
                    f,
                    window,
                    cx,
                ));
            }
        }
        out.push(hold.into_any_element());

        let (open, header) = self.disclosure("wrap", core::TAP_MODIFIER_SUMMARY, false, cx);
        let mut wrap = div()
            .flex()
            .flex_col()
            .gap(m.space_3)
            .pt(m.space_4)
            .border_t_1()
            .border_color(c.border)
            .child(header);
        if open {
            let run = run.clone();
            let f: Edit = Rc::new(move |v, w, cx| run(Command::Patch(core::wrap_patch(v)), w, cx));
            wrap = wrap.child(self.modifiers("wrap-mods", &t.wrap, f, window, cx));
        }
        out.push(wrap.into_any_element());
        out
    }

    fn hold_radio(&self, i: usize, o: &HoldOption, run: &Run, theme: &Theme) -> AnyElement {
        let mut ch = Choice::new(format!("hold-{}", o.kind), o.name);
        ch.style = ChoiceStyle::Segment;
        ch.role = Role::RadioButton;
        ch.on = Some(o.checked);
        if o.disabled {
            ch.disabled = Some(o.title.into());
        } else {
            ch.title = Some(o.title.into());
            ch.handle = self.handle("hold", i);
            let (run, kind) = (run.clone(), o.kind);
            ch.click = Some(Rc::new(move |w, cx| {
                run(Command::Patch(core::hold_patch(kind)), w, cx)
            }));
        }
        choice(ch, theme)
    }

    fn body(
        &mut self,
        m: &InspectorModel,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let run = self.run();
        let note = |text: &'static str| {
            div()
                .text_size(theme.metrics.font_size_md)
                .child(text)
                .into_any_element()
        };
        let mut out = Vec::new();
        match &m.body {
            InspectorBody::Taps(t) => {
                let base_view = core::base_lookup_wire(t.base)
                    .and_then(|w| self.state.read(cx).model.session().keycode_view(&w).ok());
                out.extend(self.tap_section(t, base_view.as_ref(), theme, window, cx));
            }
            InspectorBody::Mods(mods) => {
                let f: Edit =
                    Rc::new(move |v, w, cx| run(Command::Patch(core::mods_patch(v)), w, cx));
                out.push(self.modifiers("mods", mods, f, window, cx));
            }
            InspectorBody::Raw => out.push(note(core::RAW_NOTE)),
            InspectorBody::MixedKinds => out.push(note(core::MIXED_KINDS_NOTE)),
            InspectorBody::Empty => {}
        }
        if let Some(layers) = &m.layers {
            let run = self.run();
            let f: Edit = Rc::new(move |l, w, cx| run(Command::Patch(core::layer_patch(l)), w, cx));
            out.push(self.layer_buttons("layer", core::LAYER_GROUP_LABEL, layers, f, window, cx));
        }
        if let Some((wire, tooltip)) = &m.details {
            let (open, header) =
                self.disclosure("details", core::KEYCODE_DETAILS_SUMMARY, false, cx);
            let mut d = div()
                .flex()
                .flex_col()
                .gap(theme.metrics.space_2)
                .pt(theme.metrics.space_4)
                .border_t_1()
                .border_color(theme.colors.border)
                .child(header);
            if open {
                d = d
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_size(theme.metrics.font_size_xs)
                            .text_color(theme.colors.text_muted)
                            .child(wire.clone()),
                    )
                    .child(muted_small(theme, tooltip.clone()));
            }
            out.push(d.into_any_element());
        }
        out
    }
}

impl Render for InspectorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (c, m) = (&theme.colors, &theme.metrics);
        let (feature, hidden, collapsed, saved, selected) = {
            let model = &self.state.read(cx).model;
            (
                model.ui.canvas_panel,
                (model.ui.canvas_panel && model.active_feature_path().is_empty())
                    || !model.ui.side_visible,
                model.settings.inspector_collapsed,
                model.settings.panel_side,
                model.ui.selection.len(),
            )
        };
        if feature || hidden {
            self.chrome.card.set(Bounds::default());
        }
        if hidden {
            return div().into_any_element();
        }
        let run = self.run();
        let viewport = f32::from(window.viewport_size().width);
        let width = side_width(saved, viewport);

        let label = if collapsed {
            "Show inspector"
        } else {
            "Hide inspector"
        };
        let toggle = {
            let run = run.clone();
            let shell = self.shell.clone();
            div()
                .id("inspector-toggle")
                .debug_selector(|| "inspector-toggle".into())
                .role(Role::Button)
                .aria_label(label)
                .aria_expanded(!collapsed)
                .track_focus(&self.toggle_focus)
                .tooltip(Tooltip::text(label))
                .size(px(23.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(gpui::transparent_black())
                .rounded(m.radius_control)
                .hover(|s| s.bg(c.control_hover))
                .focus_visible(|s| s.border_color(c.focus_ring))
                .cursor_pointer()
                .opacity(0.7)
                .child(
                    svg()
                        .path(Icon::Chevron.path())
                        .text_color(c.text)
                        .size(px(14.))
                        .when(collapsed, |icon| {
                            icon.with_transformation(Transformation::rotate(radians(
                                std::f32::consts::PI,
                            )))
                        }),
                )
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    if feature {
                        shell
                            .update(cx, |shell, cx| {
                                shell.state.update(cx, |state, _| {
                                    let collapsed = &mut state.model.settings.inspector_collapsed;
                                    *collapsed = !*collapsed;
                                });
                                shell.after(vec![Effect::SaveSettings], window, cx);
                            })
                            .ok();
                    } else {
                        run(
                            Command::Run(vile_app_core::registry::CommandId::ToggleInspector),
                            window,
                            cx,
                        );
                    }
                })
        };
        let (heading, inline_toggle) = if feature && !collapsed {
            (None, Some(toggle))
        } else {
            let row = div()
                .flex()
                .items_center()
                .justify_between()
                .gap(m.space_3)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(m.space_3)
                        .child(
                            div()
                                .text_size(m.font_size_xs)
                                .font_weight(gpui::FontWeight(550.))
                                .text_color(c.text_muted)
                                .child("KEY INSPECTOR"),
                        )
                        .when(!feature && collapsed && selected > 0, |d| {
                            d.child(muted_small(&theme, format!("{selected} selected")))
                        }),
                )
                .child(toggle);
            (Some(row), None)
        };

        let mut card = div()
            .id("inspector-card")
            .debug_selector(|| "inspector-card".into())
            .track_focus(&self.focus)
            .role(Role::Group)
            .aria_label(core::INSPECTOR_LABEL)
            .occlude()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .max_h_full()
            .when(!feature, |d| d.child(measure(self.chrome.card.clone())))
            .bg(c.surface)
            .border_1()
            .border_color(if feature { c.border } else { c.border_strong })
            .text_size(m.font_size_md)
            .text_color(c.text);
        if collapsed {
            card = card
                .px(m.space_3)
                .py(m.space_2)
                .rounded(px(999.))
                .children(heading);
        } else {
            card = card
                .when(feature, |d| d.w_full())
                .when(!feature, |d| d.w(px(width)))
                .rounded(px(if feature { 12. } else { 10. }));
            let contents = div()
                .id("inspector-contents")
                .flex()
                .flex_col()
                .min_h_0()
                .p(m.space_4)
                .gap(px(14.))
                .overflow_y_scroll()
                .children(heading);
            let contents = match self.inspected(cx) {
                None => contents.children(inline_toggle).child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.2))
                        .text_color(c.text_muted)
                        .child(
                            "Select a key on the board to edit its tap action, modifiers and hold behavior.",
                        ),
                ),
                Some(im) => {
                    let h2 = div()
                        .id("inspector-heading")
                        .debug_selector(|| "inspector-heading".into())
                        .text_size(px(17.))
                        .font_weight(gpui::FontWeight(550.))
                        .line_height(px(23.8))
                        .min_w_0()
                        .max_w(px(235.))
                        .child(im.heading.clone());
                    let h2 = match im.heading_title.clone() {
                        Some(t) => h2.tooltip(Tooltip::text(t)).into_any_element(),
                        None => h2.into_any_element(),
                    };
                    let title = div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(m.space_2)
                        .child(h2)
                        .children(inline_toggle);
                    let mut col = div().flex().flex_col().gap(m.space_4).child(title);
                    if let Some(slot) = &im.slot {
                        col = col.child(self.slot(slot, &theme, &run));
                    }
                    for el in self.body(&im, &theme, window, cx) {
                        col = col.child(el);
                    }
                    contents.child(col)
                }
            };
            card = card.child(contents);
        }

        let this = cx.entity().downgrade();
        let handle = (!collapsed).then(|| {
            let drag = this.clone();
            let reset = this.clone();
            let limit = this.clone();
            let commit = this.clone();
            div()
                .absolute()
                .occlude()
                .top(px(-1.))
                .bottom(px(-1.))
                .left(px(-5.))
                .w(px(8.))
                .debug_selector(|| "inspector-resize".into())
                .child(
                    ResizeHandle::new("inspector-resize", Axis::Vertical, "Resize inspector")
                        .quiet(true)
                        .on_drag(move |delta, window, cx| {
                            drag.update(cx, |v, cx| {
                                let viewport = f32::from(window.viewport_size().width);
                                let now = side_width(
                                    v.state.read(cx).model.settings.panel_side,
                                    viewport,
                                );
                                v.set_side(now + delta, window, cx);
                            })
                            .ok();
                        })
                        .on_reset(move |window, cx| {
                            reset
                                .update(cx, |v, cx| v.set_side(SIDE_DEFAULT, window, cx))
                                .ok();
                        })
                        .on_commit(move |window, cx| {
                            commit.update(cx, |v, cx| v.commit_side(window, cx)).ok();
                        })
                        .on_limit(move |which, window, cx| {
                            limit
                                .update(cx, |v, cx| {
                                    let to = match which {
                                        ResizeLimit::Min => SIDE_MIN,
                                        ResizeLimit::Max => {
                                            side_max(f32::from(window.viewport_size().width))
                                        }
                                    };
                                    v.set_side(to, window, cx)
                                })
                                .ok();
                        }),
                )
        });
        let card = card.children(handle);

        if feature {
            return div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .items_end()
                .child(card)
                .into_any_element();
        }

        let ribbon = self.chrome.ribbon.get();
        self.seen_ribbon.set(ribbon);
        let pill = (collapsed)
            .then(|| pill_top(self.workspace.get(), ribbon, self.chrome.card.get().size))
            .flatten();
        let (ws, seen, chrome, this) = (
            self.workspace.clone(),
            self.seen_ribbon.clone(),
            self.chrome.clone(),
            cx.entity().downgrade(),
        );
        // The ribbon and the workspace are measured while painting: lay out again when they moved.
        let watch = canvas(
            move |bounds, _, cx| {
                let moved = ws.replace(bounds) != bounds || seen.get() != chrome.ribbon.get();
                if moved {
                    let this = this.clone();
                    cx.defer(move |cx| {
                        this.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .child(watch)
            .pt(px(pill.unwrap_or(INSET)))
            .pr(px(INSET))
            .pb(px(BOTTOM_CLEAR))
            .flex()
            .flex_col()
            .items_end()
            .child(card)
            .into_any_element()
    }
}
