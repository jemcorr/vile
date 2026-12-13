//! The Layers and Modifiers builders of the picker popup (`Picker.svelte` `.builder`,
//! `Modifiers.svelte`). State and texts live in `vile_app_core::picker`; the preview keycode comes
//! from `Session::compose_keycode`.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Toggled, Window, canvas,
    div, prelude::*, px,
};
use vile_app_core::app::Command;
use vile_app_core::picker::{
    BUILD_LABEL, BuildKind, CHOOSE_TAP_KEY, MOD_TOGGLES, MODIFIERS_LABEL, ModSide, SIDE_LABEL,
    SIDE_TEXT, build_parts, build_target, kinds_for_category, layer_buttons, mod_side,
    preview_text, preview_title, set_mod_side, toggle_mod,
};
use vile_session::dto::KeycodeView;
use vile_ui::dnd::DraggableExt;
use vile_ui::focus::{RovingKey, roving_keys};
use vile_ui::theme::{ActiveTheme, Theme};
use vile_ui::tooltip::Tooltip;

use super::super::picker_tiles::{GhostChip, TileDrag};
use super::PickerView;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
type Edit = Rc<dyn Fn(&mut PickerView, &mut Window, &mut gpui::Context<PickerView>)>;
type Wrap<'a> = &'a dyn Fn(Edit) -> Act;

/// A small toggle button of the builder.
struct Chip {
    id: SharedString,
    label: SharedString,
    on: bool,
    role: Role,
    disabled: bool,
    title: Option<SharedString>,
    handle: Option<FocusHandle>,
    click: Act,
}

fn reveal_control() -> impl IntoElement {
    canvas(
        |bounds, window, _| window.request_autoscroll(bounds.dilate(px(2.))),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn chip(ch: Chip, theme: &Theme, reveal_focus: Option<&FocusHandle>) -> AnyElement {
    let (c, m) = (&theme.colors, &theme.metrics);
    let selector = ch.id.to_string();
    let on = ch.on;
    let mut el = div()
        .id(ElementId::Name(ch.id))
        .debug_selector(move || selector.clone())
        .role(ch.role)
        .aria_label(ch.label.clone())
        .aria_toggled(if ch.on { Toggled::True } else { Toggled::False })
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(30.))
        .min_w_0()
        .px(m.space_1)
        .py(m.space_1)
        .border_1()
        .rounded(m.radius_control)
        .text_size(m.font_size_xs)
        .line_height(px(12.))
        .text_color(c.text)
        .text_center()
        .border_color(if ch.on { c.accent } else { c.border_strong })
        .bg(if ch.on { c.selection } else { c.control })
        .child(ch.label);
    if ch.disabled {
        return el.opacity(0.45).cursor_not_allowed().into_any_element();
    }
    let click = ch.click;
    el = el
        .cursor_pointer()
        .hover(move |s| {
            s.bg(if on {
                c.selection_hover
            } else {
                c.control_hover
            })
        })
        .focus_visible(|s| s.border_color(c.focus_ring));
    el = match ch.handle {
        Some(h) => el
            .children((reveal_focus == Some(&h)).then(reveal_control))
            .track_focus(&h),
        None => el.focusable().tab_stop(true),
    };
    el = el.on_click(move |_, window, cx| {
        cx.stop_propagation();
        click(window, cx);
    });
    if let Some(title) = ch.title {
        el = el.tooltip(Tooltip::text(title));
    }
    el.into_any_element()
}

fn sync_handles(handles: &mut Vec<FocusHandle>, n: usize, cx: &mut gpui::Context<PickerView>) {
    while handles.len() < n {
        handles.push(cx.focus_handle());
    }
    handles.truncate(n);
}

fn nav_h(enabled: Vec<bool>) -> impl Fn(usize, RovingKey, usize) -> Option<usize> {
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
            i = (i + step).rem_euclid(len as isize);
            if enabled.get(i as usize).copied().unwrap_or(true) {
                return Some(i as usize);
            }
        }
        None
    }
}

fn nav_grid_5(enabled: Vec<bool>) -> impl Fn(usize, RovingKey, usize) -> Option<usize> {
    const COLS: usize = 5;
    move |cur, key, len| {
        let ok = |i: usize| enabled.get(i).copied().unwrap_or(false);
        let step: isize = match key {
            RovingKey::Left => -1,
            RovingKey::Right => 1,
            RovingKey::Up => -(COLS as isize),
            RovingKey::Down => COLS as isize,
            RovingKey::Home => return (0..len).find(|&i| ok(i)),
            RovingKey::End => return (0..len).rev().find(|&i| ok(i)),
        };
        let mut i = cur as isize + step;
        while i >= 0 && (i as usize) < len {
            if ok(i as usize) {
                return Some(i as usize);
            }
            i += step;
        }
        None
    }
}

impl PickerView {
    /// The preview keycode of the builder as last composed.
    pub fn builder_preview(&self) -> Option<&KeycodeView> {
        self.preview.as_ref().ok()
    }

    /// Composes the preview for the current builder state.
    pub(super) fn compose_preview(&mut self, cx: &App) {
        let ps = &self.ps;
        let parts = build_parts(ps.build_kind, ps.layer, ps.mods, ps.tap);
        let model = &self.state.read(cx).model;
        self.preview = model.session().compose_keycode(parts);
    }

    /// Sets the builder kind, layer and modifiers (screenshots).
    pub fn set_build_state(
        &mut self,
        kind: BuildKind,
        layer: u8,
        mods: u8,
        cx: &mut gpui::Context<Self>,
    ) {
        self.ps.build_kind = kind;
        self.ps.layer = layer;
        self.ps.mods = mods;
        cx.notify();
    }

    /// Picks the builder kind.
    pub fn set_build_kind(&mut self, kind: BuildKind, cx: &mut gpui::Context<Self>) {
        self.ps.build_kind = kind;
        self.kind_menu = false;
        cx.notify();
    }

    /// The builder block, drawn while `PickerState::building`.
    pub(super) fn builder(
        &mut self,
        reveal_focus: Option<&FocusHandle>,
        window: &Window,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let (c, m) = (&theme.colors, &theme.metrics);
        let kind = self.ps.build_kind;
        let this = cx.entity().downgrade();
        let act = |f: Edit| {
            let this = this.clone();
            let a: Act = Rc::new(move |window, cx| {
                let f = f.clone();
                this.update(cx, |p, cx| f(p, window, cx)).ok();
            });
            a
        };
        let view = self.state.read(cx).model.view().cloned();
        let Some(view) = view else {
            return div().into_any_element();
        };

        // The kind selector (a select in the Svelte app).
        let kinds = kinds_for_category(&self.ps.category);
        let selector = div()
            .id("builder-kind")
            .debug_selector(|| "builder-kind".into())
            .role(Role::ComboBox)
            .aria_label(BUILD_LABEL)
            .aria_expanded(self.kind_menu)
            .track_focus(&self.builder_kind_focus)
            .relative()
            .children((reveal_focus == Some(&self.builder_kind_focus)).then(reveal_control))
            .flex()
            .items_center()
            .gap(m.space_2)
            .px(m.space_2)
            .py(m.space_1)
            .max_w(px(270.))
            .border_1()
            .border_color(c.border_strong)
            .rounded(m.radius_control)
            .bg(c.control)
            .text_size(m.font_size_xs)
            .text_color(c.text)
            .cursor_pointer()
            .focus_visible(|s| s.border_color(c.focus_ring))
            .child(div().text_color(c.text_muted).child(BUILD_LABEL))
            .child(div().flex_1().child(kind.label()))
            .child("▾")
            .on_click(cx.listener(|p, _, _, cx| {
                p.kind_menu = !p.kind_menu;
                cx.notify();
            }))
            .on_key_down(cx.listener({
                let kinds = kinds.to_vec();
                move |p, e: &KeyDownEvent, _, cx| {
                    let step: isize = match e.keystroke.key.as_str() {
                        "down" => 1,
                        "up" => -1,
                        _ => return,
                    };
                    let at = kinds
                        .iter()
                        .position(|k| *k == p.ps.build_kind)
                        .unwrap_or(0);
                    let next = (at as isize + step).clamp(0, kinds.len() as isize - 1) as usize;
                    p.set_build_kind(kinds[next], cx);
                    cx.stop_propagation();
                }
            }));
        let mut root = div()
            .id("picker-builder")
            .debug_selector(|| "picker-builder".into())
            .role(Role::Group)
            .aria_label(build_target(kind, &view, self.ps.layer as usize))
            .flex_none()
            .flex()
            .flex_col()
            .gap(m.space_2)
            .pt(m.space_3)
            .pb(m.space_2)
            .child(selector);
        if self.kind_menu {
            let mut menu = div()
                .id("builder-kind-menu")
                .debug_selector(|| "builder-kind-menu".into())
                .role(Role::ListBox)
                .flex()
                .flex_col()
                .max_w(px(270.))
                .border_1()
                .border_color(c.border_strong)
                .rounded(m.radius_control)
                .bg(c.surface_sunken)
                .p(m.space_1);
            for k in kinds {
                let k = *k;
                let on = k == kind;
                menu = menu.child(
                    div()
                        .id(ElementId::Name(format!("builder-kind-{}", k.id()).into()))
                        .debug_selector(move || format!("builder-kind-{}", k.id()))
                        .role(Role::ListBoxOption)
                        .aria_label(k.label())
                        .aria_toggled(if on { Toggled::True } else { Toggled::False })
                        .px(m.space_2)
                        .py(m.space_1)
                        .rounded(m.radius_control)
                        .text_size(m.font_size_xs)
                        .text_color(c.text)
                        .when(on, |d| d.bg(c.selection))
                        .cursor_pointer()
                        .hover(|s| s.bg(c.control_hover))
                        .child(k.label())
                        .on_click(cx.listener(move |p, _, _, cx| p.set_build_kind(k, cx))),
                );
            }
            root = root.child(menu);
        }

        if kind.uses_layer() {
            let buttons = layer_buttons(kind, &view, self.ps.layer as usize);
            sync_handles(&mut self.builder_layer_handles, buttons.len(), cx);
            self.builder_layer_roving
                .set_items(self.builder_layer_handles.clone());
            self.builder_layer_roving.sync(window);
            let enabled: Vec<bool> = buttons.iter().map(|b| !b.disabled).collect();
            let mut grid = div()
                .id("builder-layers")
                .role(Role::Group)
                .flex()
                .flex_col()
                .gap(m.space_1)
                .w_full();
            grid = roving_keys(grid, &self.builder_layer_roving, nav_grid_5(enabled));
            for (row_ix, chunk) in buttons.chunks(5).enumerate() {
                let mut row = div().flex().flex_row().gap(m.space_1).w_full();
                for (col_ix, b) in chunk.iter().enumerate() {
                    let i = b.index;
                    let idx = row_ix * 5 + col_ix;
                    let handle = (!b.disabled)
                        .then(|| self.builder_layer_handles.get(idx).cloned())
                        .flatten();
                    row = row.child(div().flex_1().min_w_0().child(chip(
                        Chip {
                            id: format!("builder-layer-{i}").into(),
                            label: b.label.clone().into(),
                            on: b.active,
                            role: Role::Button,
                            disabled: b.disabled,
                            title: None,
                            handle,
                            click: act(Rc::new(move |p, _, cx| {
                                p.ps.layer = i as u8;
                                cx.notify();
                            })),
                        },
                        &theme,
                        reveal_focus,
                    )));
                }
                for _ in chunk.len()..5 {
                    row = row.child(div().flex_1().min_w_0());
                }
                grid = grid.child(row);
            }
            root = root.child(grid);
        }

        if kind.uses_mods() {
            root = root.child(self.mod_toggles(&theme, &act, reveal_focus, window, cx));
        }

        if kind.uses_tap() {
            root = root.child(div().flex().child(chip(
                Chip {
                    id: "builder-tap".into(),
                    label: CHOOSE_TAP_KEY.into(),
                    on: self.ps.builder_base,
                    role: Role::Button,
                    disabled: false,
                    title: None,
                    handle: Some(self.builder_tap_focus.clone()),
                    click: act(Rc::new(|p, window, cx| {
                        p.kind_menu = false;
                        p.ps.toggle_builder_base();
                        p.reset_input(window, cx);
                        cx.notify();
                    })),
                },
                &theme,
                reveal_focus,
            )));
        }

        match &self.preview {
            Ok(preview) => {
                root = root.child(self.preview_tile(preview, kind, &theme, reveal_focus, cx))
            }
            Err(e) => {
                root = root.child(
                    div()
                        .id("builder-error")
                        .role(Role::Alert)
                        .text_color(c.danger)
                        .child(e.clone()),
                );
            }
        }
        root.into_any_element()
    }

    fn mod_toggles(
        &mut self,
        theme: &Theme,
        act: Wrap<'_>,
        reveal_focus: Option<&FocusHandle>,
        window: &Window,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let (c, m) = (&theme.colors, &theme.metrics);
        let value = Some(self.ps.mods);
        sync_handles(&mut self.builder_mod_handles, MOD_TOGGLES.len(), cx);
        self.builder_mod_roving
            .set_items(self.builder_mod_handles.clone());
        self.builder_mod_roving.sync(window);
        let mut toggles = div()
            .id("builder-mods")
            .role(Role::Group)
            .aria_label(MODIFIERS_LABEL)
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(m.space_1);
        toggles = roving_keys(
            toggles,
            &self.builder_mod_roving,
            nav_h(vec![true; MOD_TOGGLES.len()]),
        );
        for (i, &(bit, text)) in MOD_TOGGLES.iter().enumerate() {
            let on = self.ps.mods & bit != 0;
            toggles = toggles.child(chip(
                Chip {
                    id: format!("builder-mod-{text}").into(),
                    label: text.into(),
                    on,
                    role: Role::Button,
                    disabled: false,
                    title: None,
                    handle: self.builder_mod_handles.get(i).cloned(),
                    click: act(Rc::new(move |p, _, cx| {
                        p.ps.mods = toggle_mod(Some(p.ps.mods), bit);
                        cx.notify();
                    })),
                },
                theme,
                reveal_focus,
            ));
        }
        let now = mod_side(value);
        sync_handles(&mut self.builder_side_handles, ModSide::ALL.len(), cx);
        self.builder_side_roving
            .set_items(self.builder_side_handles.clone());
        self.builder_side_roving.sync(window);
        let mut sides = div()
            .id("builder-side")
            .role(Role::RadioGroup)
            .aria_label(SIDE_LABEL)
            .flex()
            .gap(m.space_1);
        sides = roving_keys(
            sides,
            &self.builder_side_roving,
            nav_h(vec![true; ModSide::ALL.len()]),
        );
        for (i, side) in ModSide::ALL.into_iter().enumerate() {
            sides = sides.child(chip(
                Chip {
                    id: format!("builder-side-{}", side.id()).into(),
                    label: side.name().into(),
                    on: now == side,
                    role: Role::RadioButton,
                    disabled: false,
                    title: Some(side.title().into()),
                    handle: self.builder_side_handles.get(i).cloned(),
                    click: act(Rc::new(move |p, _, cx| {
                        p.ps.mods = set_mod_side(Some(p.ps.mods), side);
                        cx.notify();
                    })),
                },
                theme,
                reveal_focus,
            ));
        }
        let small = |t: &'static str| {
            div()
                .text_size(m.font_size_sm)
                .text_color(c.text_muted)
                .child(t)
        };
        div()
            .flex()
            .flex_col()
            .gap(m.space_1)
            .w_full()
            .child(toggles)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(m.space_2)
                    .child(small(SIDE_TEXT))
                    .child(sides),
            )
            .into_any_element()
    }

    fn preview_tile(
        &self,
        preview: &KeycodeView,
        kind: BuildKind,
        theme: &Theme,
        reveal_focus: Option<&FocusHandle>,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let (c, m) = (&theme.colors, &theme.metrics);
        let drag = TileDrag {
            wire: preview.wire.clone(),
            code: Some(preview.code),
            label: preview.label.clone(),
        };
        let key = preview.clone();
        let key_kbd = preview.clone();
        div()
            .id("builder-preview")
            .debug_selector(|| "builder-preview".into())
            .role(Role::Button)
            .aria_label(preview_text(preview))
            .track_focus(&self.builder_preview_focus)
            .relative()
            .children((reveal_focus == Some(&self.builder_preview_focus)).then(reveal_control))
            .focus_visible(|s| s.border_color(c.focus_ring))
            .w(px(130.))
            .min_h(px(47.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(3.))
            .px(m.space_1)
            .overflow_hidden()
            .rounded(px(7.))
            .bg(c.control)
            .border_1()
            .border_b_2()
            .border_color(c.border_strong)
            .cursor_pointer()
            .hover(|s| s.bg(c.control_hover))
            .tooltip(Tooltip::text(preview_title(preview)))
            .child(
                div()
                    .max_w_full()
                    .text_center()
                    .text_size(px(13.))
                    .text_color(c.key_text)
                    .child(preview_text(preview)),
            )
            .child(
                div()
                    .text_size(px(9.))
                    .text_color(c.text_muted)
                    .child(kind.summary()),
            )
            .on_click(cx.listener(move |p, _, window, cx| {
                if let Some(shell) = p.shell.upgrade() {
                    let key = key.clone();
                    shell.update(cx, |s, cx| s.dispatch(Command::Assign(key), window, cx));
                }
            }))
            .on_key_down(cx.listener(move |p, e: &KeyDownEvent, window, cx| {
                let m = e.keystroke.modifiers;
                if !m.modified()
                    && matches!(e.keystroke.key.as_str(), "enter" | "space")
                    && let Some(shell) = p.shell.upgrade()
                {
                    cx.stop_propagation();
                    let key = key_kbd.clone();
                    shell.update(cx, |s, cx| s.dispatch(Command::Assign(key), window, cx));
                }
            }))
            .draggable(
                drag,
                |d| GhostChip(d.clone()).into_any_element(),
                |_| SharedString::default(),
            )
            .into_any_element()
    }
}
