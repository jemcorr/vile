//! The layer bar (`LayerBar.svelte`) with the board heading around it (`App.svelte`): the layer
//! name, a rename button and the ribbon of layer tabs; the layer context menu; the rename dialog.
//!
//! Tabs are a roving tablist (the `Ribbon` focus region). Left, Right, Home and End move focus and
//! select the layer; ⌘R (`RenameLayer`, key context `Ribbon`) opens the rename dialog; ⌥Enter and
//! Shift-F10 open the layer menu under the tab; right-click opens it at the pointer. All of it
//! goes through model commands. The model owns the menu and the dialog (`sheets.menu`,
//! `sheets.rename`); [`LayerOverlays::sync`] mirrors them into the window's `OverlayStack`.
//!
//! [`Chrome`] holds the measured bounds the views share: the ribbon (the collapsed inspector pill
//! dodges it) and the inspector card (the board's reveal keeps keys out from under it).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Point, Render, Role,
    ScrollHandle, SharedString, Size, StatefulInteractiveElement, Styled, Subscription, WeakEntity,
    Window, canvas, div, point, prelude::*, px,
};
use vile_app_core::app::{AppModel, Command, KeyTarget, MenuKind};
use vile_app_core::focus::{NavKey, Orientation, RegionId, Roving1D};
use vile_app_core::registry::{COMMANDS, CommandId, KeyLike, layer_tab_name, shortcut_label};
use vile_ui::controls::{Button, ButtonVariant, Icon};
use vile_ui::focus::{RegionHost, focus_ring};
use vile_ui::overlay::{ContextMenu, DIALOG_WIDTH, MenuItem, OverlayId, OverlaySpec, OverlayStack};
use vile_ui::text_input::{TextInput, TextInputEvent};
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::{AppState, Shell};
use crate::menus::RunCommand;
use crate::startup::PLATFORM;

/// Longest layer name (`maxlength="100"` on the rename input).
pub const NAME_MAX: usize = 100;
/// Inset of the inspector card from the workspace edge (`--space-4`).
pub const INSET: f32 = 16.0;

/// Bounds measured while painting, shared by the layer bar, the inspector and the board. All in
/// window coordinates; an empty rectangle means "not shown".
#[derive(Default)]
pub struct Chrome {
    /// The ribbon of layer tabs (`.canvas-layer-switcher .layers`).
    pub ribbon: Cell<Bounds<Pixels>>,
    /// The inspector card, expanded or collapsed (the pill).
    pub card: Rc<Cell<Bounds<Pixels>>>,
    /// The floating picker bar.
    pub picker_bar: Cell<Option<Bounds<Pixels>>>,
    /// The open picker popup.
    pub picker_popup: Cell<Option<Bounds<Pixels>>>,
    /// The zoom controls in the board caption row.
    pub zoom_controls: Cell<Option<Bounds<Pixels>>>,
}

/// Where the collapsed inspector pill goes when the ribbon reaches it (`collapsedTop` in
/// `App.svelte`): the top offset inside the workspace, or `None` to stay on the first row.
/// `workspace` is the pill's positioning box, `pill` its size.
pub fn pill_top(
    workspace: Bounds<Pixels>,
    ribbon: Bounds<Pixels>,
    pill: Size<Pixels>,
) -> Option<f32> {
    if ribbon.size.width <= px(0.) || ribbon.size.height <= px(0.) {
        return None;
    }
    let f = |p: Pixels| f32::from(p);
    let ws_top = f(workspace.top());
    // Test the pill on its own row, so the result does not depend on where it is now.
    let row_top = ws_top + INSET;
    let row_bottom = row_top + f(pill.height);
    let pill_left = f(workspace.right()) - INSET - f(pill.width);
    let on_ribbon = f(ribbon.right()) > pill_left - 8.0
        && f(ribbon.top()) < row_bottom
        && f(ribbon.bottom()) > row_top;
    on_ribbon.then(|| f(ribbon.bottom()) - ws_top + 8.0)
}

/// An invisible element that records its bounds into `cell` while painting.
pub fn measure(cell: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    canvas(move |bounds, _, _| cell.set(bounds), |_, _, _, _| {})
        .absolute()
        .size_full()
}

/// The menu labels of `canvasMenuLabels` for the layer menu, with whether a divider precedes the
/// item (`data-menu-divider`). The order is the registry's (`COMMANDS`).
const MENU: [(CommandId, &str, bool); 10] = [
    (CommandId::RenameLayer, "Rename…", false),
    (CommandId::CopyLayer, "Copy layer", true),
    (CommandId::PasteLayer, "Paste layer", false),
    (CommandId::ClearLayer, "Clear layer", true),
    (CommandId::TransparentLayer, "Make layer transparent", false),
    (CommandId::SwapLayer, "Swap layer with…", false),
    (CommandId::MoveLayer, "Move layer to…", false),
    (CommandId::MirrorLeftToRight, "Mirror left to right", true),
    (CommandId::MirrorRightToLeft, "Mirror right to left", false),
    (CommandId::MirrorSwap, "Swap halves", false),
];

/// The heading and ribbon above the board.
pub struct LayerBar {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    regions: RegionHost<RegionId>,
    chrome: Rc<Chrome>,
    focus: FocusHandle,
    handles: Vec<FocusHandle>,
    tab_bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    scroll: ScrollHandle,
    active_layer: Option<usize>,
}

impl LayerBar {
    /// A layer bar over `state`. `focus` is the `Ribbon` region's handle.
    pub fn new(
        state: Entity<AppState>,
        shell: WeakEntity<Shell>,
        regions: RegionHost<RegionId>,
        focus: FocusHandle,
        chrome: Rc<Chrome>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            shell,
            regions,
            chrome,
            focus,
            handles: Vec::new(),
            tab_bounds: Rc::default(),
            scroll: ScrollHandle::new(),
            active_layer: None,
        }
    }

    /// The focus handle of layer `layer`'s tab, once rendered.
    pub fn tab_focus(&self, layer: usize) -> Option<FocusHandle> {
        self.handles.get(layer).cloned()
    }

    fn dispatch(&self, cmd: Command, window: &mut Window, cx: &mut App) {
        self.shell
            .update(cx, |s, cx| s.dispatch(cmd, window, cx))
            .ok();
    }

    fn open_menu(&self, layer: usize, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
        self.shell
            .update(cx, |s, cx| {
                s.layer_overlays.menu_at = Some(at);
                s.dispatch(Command::LayerMenu(layer), window, cx);
            })
            .ok();
    }

    fn open_menu_under(&self, layer: usize, window: &mut Window, cx: &mut App) {
        let at = self
            .tab_bounds
            .borrow()
            .get(layer)
            .map_or(point(px(8.), px(8.)), |b| b.bottom_left());
        self.open_menu(layer, at, window, cx);
    }

    fn key(&mut self, layer: usize, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let m = k.modifiers;
        let alt_enter = k.key == "enter" && m.alt && !m.platform && !m.control && !m.shift;
        let shift_f10 = k.key == "f10" && m.shift && !m.alt && !m.platform && !m.control;
        let menu_key = k.key == "menu" && !m.alt && !m.control && !m.platform;
        if alt_enter || shift_f10 || menu_key {
            cx.stop_propagation();
            self.open_menu_under(layer, window, cx);
            return;
        }
        let nav = match (m.modified(), k.key.as_str()) {
            (false, "left") => NavKey::Left,
            (false, "right") => NavKey::Right,
            (false, "home") => NavKey::Home,
            (false, "end") => NavKey::End,
            _ => return,
        };
        cx.stop_propagation();
        let mut roving = Roving1D::new(self.handles.len(), Orientation::Horizontal, false);
        roving.set_current(layer);
        if roving.handle(nav) {
            let to = roving.index();
            if let Some(h) = self.handles.get(to) {
                window.focus(h, cx);
            }
            self.dispatch(Command::SelectLayer(to), window, cx);
        }
    }
}

impl Render for LayerBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (c, m) = (&theme.colors, &theme.metrics);
        let viewport_w = f32::from(window.viewport_size().width);
        let gap = if viewport_w <= 1100.0 {
            m.space_3
        } else {
            m.space_4
        };
        let (count, current, tabs, title, right_clear) = {
            let model = &self.state.read(cx).model;
            let view = model.view();
            let count = view.map_or(0, |v| v.layer_count);
            let current = model.ui.layer;
            let changed = model.changed_layers();
            let names = view.map(|v| &v.names);
            let tabs: Vec<(String, String, bool)> = (0..count)
                .map(|i| {
                    (
                        layer_tab_name(names, i),
                        model.layer_tab_title(i),
                        changed.contains(&i),
                    )
                })
                .collect();
            let title = names
                .and_then(|n| n.layers.get(&current))
                .filter(|n| !n.is_empty())
                .cloned()
                .unwrap_or_else(|| format!("Layer {current}"));
            let inspector_open = !model.ui.canvas_panel
                && model.ui.side_visible
                && !model.settings.inspector_collapsed;
            let right_clear = if inspector_open {
                px(super::inspector::side_width(
                    model.settings.panel_side,
                    viewport_w,
                )) - gap
            } else {
                px(0.)
            };
            (count, current, tabs, title, right_clear)
        };
        while self.handles.len() < count {
            self.handles.push(cx.focus_handle());
        }
        self.handles.truncate(count);
        self.tab_bounds
            .borrow_mut()
            .resize(count, Bounds::default());
        for (i, h) in self.handles.iter().enumerate() {
            let _ = h.clone().tab_stop(i == current);
        }
        let active_layer = (current < count).then_some(current);
        if self.active_layer != active_layer {
            if let Some(layer) = active_layer {
                self.scroll.scroll_to_item(layer);
            }
            self.active_layer = active_layer;
        }
        if let Some(h) = self.handles.get(current)
            && !self.focus.contains_focused(window, cx)
        {
            self.regions.remember(RegionId::Ribbon, h);
        }

        let this = cx.entity().downgrade();
        let items: Vec<AnyElement> = tabs
            .into_iter()
            .enumerate()
            .map(|(i, (name, tip, changed))| {
                let active = i == current;
                let index = i.to_string();
                let show_index = viewport_w > 1200.0 && i < 10;
                let bounds = self.tab_bounds.clone();
                let rec = Rc::new(Cell::new(Bounds::default()));
                let (click, menu, keys, actions) =
                    (this.clone(), this.clone(), this.clone(), this.clone());
                let tab = div()
                    .id(("layer-tab", i))
                    .debug_selector(move || format!("layer-tab-{i}"))
                    .role(Role::Tab)
                    .aria_label(SharedString::from(name.clone()))
                    .aria_selected(active)
                    .when(changed, |tab| tab.aria_description("Changed"))
                    .track_focus(&self.handles[i])
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .min_h(px(31.))
                    .px(if viewport_w < 760. { px(5.) } else { m.space_2 })
                    .py(m.space_1)
                    .rounded(m.radius_control)
                    .text_size(px(11.))
                    .cursor_pointer();
                let tab = focus_ring(tab, c.focus_ring);
                let tab = if active {
                    tab.bg(c.control)
                        .text_color(c.text)
                        .border_color(c.border_strong)
                        .shadow_sm()
                } else {
                    tab.text_color(c.text_muted)
                        .hover(|s| s.bg(c.control_hover).text_color(c.text))
                };
                tab.tooltip(Tooltip::text(tip))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        click
                            .update(cx, |b, cx| b.dispatch(Command::SelectLayer(i), window, cx))
                            .ok();
                    })
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        cx.stop_propagation();
                        let at = e.position;
                        menu.update(cx, |b, cx| b.open_menu(i, at, window, cx)).ok();
                    })
                    .on_key_down(move |e, window, cx| {
                        keys.update(cx, |b, cx| b.key(i, e, window, cx)).ok();
                    })
                    // The ribbon sits inside the board's key context: its `Board` bindings reach
                    // a tab. ⌥Enter opens the layer menu here, Enter selects like a click.
                    .on_action(move |a: &RunCommand, window, cx| match a.id {
                        CommandId::ContextMenu => {
                            actions
                                .update(cx, |b, cx| b.open_menu_under(i, window, cx))
                                .ok();
                        }
                        CommandId::EditKey => {
                            actions
                                .update(cx, |b, cx| b.dispatch(Command::SelectLayer(i), window, cx))
                                .ok();
                        }
                        _ => cx.propagate(),
                    })
                    .child(
                        div()
                            .debug_selector({
                                let name = name.clone();
                                move || format!("layer-tab-label-{i}-{name}")
                            })
                            .child(name),
                    )
                    .when(changed, |d| {
                        d.child(
                            div()
                                .debug_selector(move || format!("layer-tab-changed-{i}"))
                                .absolute()
                                .top(px(4.))
                                .right(px(4.))
                                .size(px(4.))
                                .rounded_full()
                                .bg(c.changed_marker),
                        )
                    })
                    .when(show_index, |d| {
                        d.child(
                            div()
                                .debug_selector(move || format!("layer-tab-index-{i}"))
                                .ml(px(6.))
                                .text_size(px(9.))
                                .text_color(c.text_muted)
                                .opacity(0.65)
                                .child(index),
                        )
                    })
                    .child(
                        canvas(
                            {
                                let rec = rec.clone();
                                move |b, _, _| rec.set(b)
                            },
                            move |_, _, _, _| {
                                if let Some(slot) = bounds.borrow_mut().get_mut(i) {
                                    *slot = rec.get();
                                }
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                    .into_any_element()
            })
            .collect();

        let rename = {
            let this = this.clone();
            Button::icon("layer-rename", Icon::Pencil, "Rename layer")
                .size(px(24.))
                .min_h(px(24.))
                .flex_none()
                .p_0()
                .text_color(c.text_muted)
                .tooltip("Rename layer")
                .on_click(move |_, window, cx| {
                    this.update(cx, |b, cx| {
                        let index = b.state.read(cx).model.ui.layer;
                        b.dispatch(
                            Command::OpenRename {
                                kind: "layer",
                                index,
                            },
                            window,
                            cx,
                        )
                    })
                    .ok();
                })
        };
        let heading = div()
            .flex_1()
            .min_w(px(100.))
            .child(
                div()
                    .text_size(m.font_size_xs)
                    .line_height(px(19.8))
                    .font_weight(gpui::FontWeight(550.))
                    .text_color(c.text_muted)
                    .child(format!("LAYER {current}")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .pt(px(3.))
                    .gap(if viewport_w < 760. { px(2.) } else { m.space_2 })
                    .child(
                        div()
                            .debug_selector(|| "layer-title".into())
                            .min_w_0()
                            .truncate()
                            .text_size(if viewport_w < 760. { px(18.) } else { px(20.) })
                            .line_height(px(24.))
                            .font_weight(gpui::FontWeight(550.))
                            .text_color(c.text)
                            .child(title),
                    )
                    .child(rename),
            );
        let chrome = self.chrome.clone();
        let ribbon = div()
            .id("layer-ribbon")
            .debug_selector(|| "layer-ribbon".into())
            .key_context("Ribbon")
            .track_focus(&self.focus)
            .role(Role::TabList)
            .aria_label("Layers")
            .relative()
            .min_w_0()
            .rounded(px(9.))
            .border_1()
            .border_color(c.border)
            .bg(c.surface_sunken)
            .child(
                canvas(
                    move |bounds, _, _| chrome.ribbon.set(bounds),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .id("layer-ribbon-scroll")
                    .flex()
                    .gap(m.space_1)
                    .p(m.space_1)
                    .overflow_x_scroll()
                    .track_scroll(&self.scroll)
                    .children(items),
            );
        let right_spacer = div().flex_1().min_w(right_clear);
        div()
            .id("layer-bar")
            .flex()
            .flex_row()
            .items_center()
            .gap(gap)
            .child(heading)
            .child(ribbon)
            .child(right_spacer)
    }
}

struct RenameOpen {
    id: OverlayId,
    _sub: Subscription,
}

/// The overlays the model's layer menu, choose-layer dialog and rename dialog map to.
#[derive(Default)]
pub struct LayerOverlays {
    /// Where the next layer menu opens (window px); set just before `Command::LayerMenu`.
    pub menu_at: Option<Point<Pixels>>,
    menu: Option<OverlayId>,
    layer_action: Option<OverlayId>,
    rename: Option<RenameOpen>,
}

impl LayerOverlays {
    /// Opens or closes the layer menu, choose-layer dialog and rename dialog to follow
    /// `sheets.menu`, `sheets.layer_action` and `sheets.rename`. `fallback` gets focus when an
    /// overlay closes and the previous focus is gone.
    pub fn sync(
        &mut self,
        overlays: &OverlayStack,
        state: &Entity<AppState>,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let (menu, layer_action, rename) = {
            let s = &state.read(cx).model.sheets;
            (
                s.menu == Some(MenuKind::Layer),
                s.layer_action,
                s.rename.clone(),
            )
        };
        let menu_open = self.menu.is_some_and(|id| overlays.contains(id));
        if menu && !menu_open {
            self.open_menu(overlays, state, fallback, window, cx);
        } else if !menu && let Some(id) = self.menu.take() {
            overlays.close(id, window, cx);
        }
        let action_open = self.layer_action.is_some_and(|id| overlays.contains(id));
        match layer_action {
            Some(action) if !action_open => {
                self.open_layer_action(overlays, state, action, fallback, window, cx);
            }
            None => {
                if let Some(id) = self.layer_action.take() {
                    overlays.close(id, window, cx);
                }
            }
            Some(_) => {}
        }
        let rename_open = self
            .rename
            .as_ref()
            .is_some_and(|r| overlays.contains(r.id));
        match rename {
            Some(r) if !rename_open => {
                self.open_rename(overlays, r.kind, r.index, &r.name, fallback, window, cx)
            }
            None => {
                if let Some(r) = self.rename.take() {
                    overlays.close(r.id, window, cx);
                }
            }
            Some(_) => {}
        }
    }

    fn open_menu(
        &mut self,
        overlays: &OverlayStack,
        state: &Entity<AppState>,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let shell = cx.entity().downgrade();
        let muted = cx.theme().colors.text_muted;
        let mut menu = ContextMenu::new();
        for entry in COMMANDS {
            let Some((_, label, divider)) = MENU.iter().find(|(id, _, _)| *id == entry.id) else {
                continue;
            };
            if *divider {
                menu = menu.separator();
            }
            let id = entry.id;
            let sh = shell.clone();
            let mut item = MenuItem::new(*label, move |window, cx| {
                sh.update(cx, |s, cx| s.dispatch(Command::Run(id), window, cx))
                    .ok();
            });
            let keys = shortcut_label(id, PLATFORM);
            if !keys.is_empty() {
                item = item.hint(move || {
                    div()
                        .text_color(muted)
                        .child(SharedString::from(keys.clone()))
                        .into_any_element()
                });
            }
            let reason = state.read(cx).model.reason(id);
            if !reason.is_empty() {
                item = item.disabled(reason);
            }
            menu = menu.item(item);
        }
        let sh = shell.clone();
        menu = menu.separator().item(
            MenuItem::new("Cancel", move |window, cx| {
                sh.update(cx, |s, cx| s.dispatch(Command::CloseMenu, window, cx))
                    .ok();
            })
            .hint(move || div().text_color(muted).child("Esc").into_any_element()),
        );
        let at = self.menu_at.take().unwrap_or(point(px(8.), px(8.)));
        let spec = OverlaySpec::context_menu(at, menu)
            .fallback_focus(fallback.clone())
            .on_close(close_hook(
                shell,
                |m| m.sheets.menu == Some(MenuKind::Layer),
                || Command::CloseMenu,
            ));
        self.menu = Some(overlays.push(spec, window, cx));
    }

    #[allow(clippy::too_many_arguments)]
    fn open_rename(
        &mut self,
        overlays: &OverlayStack,
        kind: &'static str,
        index: usize,
        name: &str,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let input = cx.new(|cx| {
            TextInput::new("", cx)
                .max_len(NAME_MAX)
                .form_style()
                .initial_text(name)
                .label("Name")
        });
        let sub = cx.subscribe_in(&input, window, |this, _, e: &TextInputEvent, window, cx| {
            if let TextInputEvent::Submitted(text) = e {
                this.dispatch(Command::RenameSubmit(text.clone()), window, cx);
            }
        });
        let shell = cx.entity().downgrade();
        let content = {
            let (input, shell) = (input.clone(), shell.clone());
            move |_: &mut Window, cx: &mut App| dialog(kind, index, &input, &shell, cx)
        };
        let spec = OverlaySpec::dialog(content)
            .width(px(320.))
            .viewport_margin(px(12.))
            .max_height_fraction(0.8)
            .dialog_chrome(px(12.), 1. / 3.)
            .close_on_scrim(true)
            .fallback_focus(fallback.clone())
            .on_close(close_hook(
                shell,
                |m| m.sheets.rename.is_some(),
                || Command::RenameCancel,
            ));
        let id = overlays.push(spec, window, cx);
        window.focus(&input.focus_handle(cx), cx);
        self.rename = Some(RenameOpen { id, _sub: sub });
    }

    fn open_layer_action(
        &mut self,
        overlays: &OverlayStack,
        state: &Entity<AppState>,
        action: CommandId,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let labels: Vec<String> = {
            let model = &state.read(cx).model;
            let count = model.view().map_or(0, |v| v.layer_count);
            let names = model.view().map(|v| &v.names);
            (0..count).map(|i| layer_tab_name(names, i)).collect()
        };
        let heading = if action == CommandId::SwapLayer {
            "Swap with layer"
        } else {
            "Move to layer"
        };
        let first_focus = cx.focus_handle().tab_stop(true);
        let shell = cx.entity().downgrade();
        let content = {
            let (first_focus, shell) = (first_focus.clone(), shell.clone());
            move |_: &mut Window, cx: &mut App| {
                choose_layer_dialog(heading, action, &labels, &first_focus, &shell, cx)
            }
        };
        let spec = OverlaySpec::dialog(content)
            .width(DIALOG_WIDTH)
            .close_on_scrim(true)
            .fallback_focus(fallback.clone())
            .on_close(close_hook(
                shell,
                |m| m.sheets.layer_action.is_some(),
                dismiss_layer_action,
            ));
        let id = overlays.push(spec, window, cx);
        window.focus(&first_focus, cx);
        self.layer_action = Some(id);
    }
}

fn dismiss_layer_action() -> Command {
    Command::Key {
        key: KeyLike {
            key: "Escape".into(),
            ctrl_key: false,
            meta_key: false,
            shift_key: false,
            alt_key: false,
        },
        target: KeyTarget::Control,
    }
}

fn choose_layer_dialog(
    heading: &'static str,
    action: CommandId,
    labels: &[String],
    first_focus: &FocusHandle,
    shell: &WeakEntity<Shell>,
    cx: &mut App,
) -> AnyElement {
    let theme = cx.theme().clone();
    let (c, m) = (&theme.colors, &theme.metrics);
    let buttons = labels.iter().enumerate().map(|(i, label)| {
        let sh = shell.clone();
        let mut btn = Button::new(("choose-layer", i), label.clone()).on_click(move |_, w, cx| {
            sh.update(cx, |s, cx| s.dispatch(Command::RunArg(action, i), w, cx))
                .ok();
        });
        if i == 0 {
            btn = btn.track_focus(first_focus);
        }
        div()
            .debug_selector(move || format!("choose-layer-{i}"))
            .child(btn)
    });
    let cancel = {
        let sh = shell.clone();
        Button::new("choose-layer-cancel", "Cancel")
            .variant(ButtonVariant::Ghost)
            .on_click(move |_, w, cx| {
                sh.update(cx, |s, cx| s.dispatch(dismiss_layer_action(), w, cx))
                    .ok();
            })
    };
    div()
        .id("choose-layer-dialog")
        .debug_selector(|| "choose-layer-dialog".into())
        .role(Role::Dialog)
        .aria_label("Choose layer")
        .flex()
        .flex_col()
        .gap(m.space_3)
        .p(m.space_4)
        .text_color(c.text)
        .child(
            div()
                .text_size(m.font_size_lg)
                .font_weight(gpui::FontWeight(550.))
                .child(heading),
        )
        .child(div().flex().flex_wrap().gap(m.space_2).children(buttons))
        .child(div().flex().justify_end().child(cancel))
        .into_any_element()
}

/// An overlay close hook that tells the model, unless the model already moved on. It runs after
/// the current update, so closing from inside the shell's own update does not re-enter it.
fn close_hook(
    shell: WeakEntity<Shell>,
    still_open: fn(&AppModel) -> bool,
    cmd: fn() -> Command,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        let shell = shell.clone();
        let handle = window.window_handle();
        cx.defer(move |cx| {
            handle
                .update(cx, |_, window, cx| {
                    shell
                        .update(cx, |s, cx| {
                            if still_open(&s.state.read(cx).model) {
                                s.dispatch(cmd(), window, cx);
                            }
                        })
                        .ok();
                })
                .ok();
        });
    }
}

/// The rename dialog (`aria-label="Name item"` in `App.svelte`).
fn dialog(
    kind: &'static str,
    index: usize,
    input: &Entity<TextInput>,
    shell: &WeakEntity<Shell>,
    cx: &mut App,
) -> AnyElement {
    let theme = cx.theme().clone();
    let (c, m) = (&theme.colors, &theme.metrics);
    let apply = {
        let (input, shell) = (input.clone(), shell.clone());
        Button::new("rename-apply", "Apply").on_click(move |_, window, cx| {
            let text = input.read(cx).text().to_string();
            shell
                .update(cx, |s, cx| {
                    s.dispatch(Command::RenameSubmit(text), window, cx)
                })
                .ok();
        })
    };
    let cancel = {
        let shell = shell.clone();
        Button::new("rename-cancel", "Cancel").on_click(move |_, window, cx| {
            shell
                .update(cx, |s, cx| s.dispatch(Command::RenameCancel, window, cx))
                .ok();
        })
    };
    let closer = shell.clone();
    div()
        .id("rename-dialog")
        .debug_selector(|| "rename-dialog".into())
        .role(Role::Dialog)
        .aria_label("Name item")
        .flex()
        .flex_col()
        .gap(m.space_3)
        .p(m.space_5)
        .text_color(c.text)
        // The shortcut that opened a layer rename closes it.
        .on_key_down(move |e, window, cx| {
            let k = &e.keystroke;
            let primary = if cfg!(target_os = "macos") {
                k.modifiers.platform && !k.modifiers.control
            } else {
                k.modifiers.control && !k.modifiers.platform
            };
            if kind == "layer" && k.key == "r" && primary && !k.modifiers.alt && !k.modifiers.shift
            {
                cx.stop_propagation();
                closer
                    .update(cx, |s, cx| s.dispatch(Command::RenameCancel, window, cx))
                    .ok();
            }
        })
        .child(
            div()
                .text_size(px(18.))
                .line_height(px(25.2))
                .font_weight(gpui::FontWeight(700.))
                .child(format!("Name {kind} {index}")),
        )
        .child(input.clone())
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(5.))
                .mb(m.space_2)
                .child(apply)
                .child(cancel),
        )
        .into_any_element()
}
