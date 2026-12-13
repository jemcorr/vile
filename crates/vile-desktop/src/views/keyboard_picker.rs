//! Keyboard picker modal dialog (`KeyboardPicker.svelte`), opened by Open from keyboard,
//! Compare with keyboard, or Write to keyboard when choosing among connected keyboards.

use std::collections::{HashMap, HashSet};

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled, WeakEntity,
    Window, div, prelude::*, px,
};
use vile_app_core::app::{Command, DevicePicker, PickerMode};
use vile_session::dto::DeviceDto;
use vile_ui::controls::{Button, ButtonVariant};
use vile_ui::overlay::{OverlayId, OverlaySpec, OverlayStack};
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::keycode_dialog::close_hook;
use super::{AppState, Shell};

const WIDTH: f32 = 520.0;

/// Dialog heading (`title` in `KeyboardPicker.svelte`).
pub fn title(mode: PickerMode) -> &'static str {
    match mode {
        PickerMode::Open => "Open from keyboard",
        PickerMode::Compare => "Compare with keyboard",
        PickerMode::Apply => "Write to keyboard",
    }
}

/// Primary row button label (`action` in `KeyboardPicker.svelte`).
pub fn action_label(mode: PickerMode) -> &'static str {
    match mode {
        PickerMode::Open => "Open",
        PickerMode::Compare => "Compare",
        PickerMode::Apply => "Review",
    }
}

/// Explanatory lead text above the list.
pub fn lead_text(mode: PickerMode) -> &'static str {
    if mode == PickerMode::Apply {
        "vile reads the keyboard and shows the plan. Nothing is written until you approve it. Close Vial first."
    } else {
        "vile reads the keyboard twice and sends it no change. Close Vial first."
    }
}

/// Why `d` cannot be picked in `mode` against an open document with `uid`, if any.
pub fn refusal(d: &DeviceDto, mode: PickerMode, uid: Option<&str>) -> Option<String> {
    if let Some(err) = d.error.as_deref().filter(|e| !e.is_empty()) {
        return Some(format!("Can't read: {err}"));
    }
    if mode != PickerMode::Open
        && let Some(want) = uid
        && d.uid.as_deref() != Some(want)
    {
        return Some(format!(
            "Not this layout's keyboard (UID {})",
            d.uid.as_deref().unwrap_or("")
        ));
    }
    None
}

/// UIDs shared by two or more readable keyboards (`sharedUids` in `KeyboardPicker.svelte`).
pub fn shared_uids(devices: &[DeviceDto]) -> HashSet<&str> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for d in devices {
        if d.error.as_deref().is_none_or(str::is_empty)
            && let Some(uid) = d.uid.as_deref().filter(|u| !u.is_empty())
        {
            *counts.entry(uid).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .filter_map(|(uid, n)| (n > 1).then_some(uid))
        .collect()
}

/// Compact metadata line: optional UID prefix, `vid:pid`, and path.
pub fn device_meta(d: &DeviceDto) -> String {
    let uid = d
        .uid
        .as_deref()
        .filter(|u| !u.is_empty())
        .map(|u| format!("UID {u} · "))
        .unwrap_or_default();
    format!("{uid}{:04x}:{:04x} · {}", d.vendor_id, d.product_id, d.path)
}

/// The keyboard picker view rendered inside an overlay dialog.
pub struct KeyboardPickerView {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    focus: FocusHandle,
}

impl KeyboardPickerView {
    fn new(state: Entity<AppState>, shell: WeakEntity<Shell>, cx: &mut Context<Self>) -> Self {
        Self {
            state,
            shell,
            focus: cx.focus_handle(),
        }
    }

    fn dispatch(&self, cmd: Command, window: &mut Window, cx: &mut App) {
        self.shell
            .update(cx, |s, cx| s.dispatch(cmd, window, cx))
            .ok();
    }

    fn render_body(
        &self,
        picker: &DevicePicker,
        busy: bool,
        uid: Option<&str>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let c = &cx.theme().colors;
        let m = &cx.theme().metrics;

        match &picker.devices {
            None => div()
                .id("keyboard-picker-loading")
                .debug_selector(|| "keyboard-picker-loading".into())
                .text_color(c.text_muted)
                .child("Looking for keyboards…")
                .into_any_element(),
            Some(Err(list_err)) => div()
                .id("keyboard-picker-list-error")
                .debug_selector(|| "keyboard-picker-list-error".into())
                .role(Role::Alert)
                .text_color(c.danger)
                .child(format!("Can't list keyboards: {list_err}"))
                .into_any_element(),
            Some(Ok(devices)) if devices.is_empty() => div()
                .id("keyboard-picker-empty")
                .debug_selector(|| "keyboard-picker-empty".into())
                .flex()
                .flex_col()
                .gap(m.space_1)
                .py(m.space_3)
                .child(div().child("No Vial keyboard found."))
                .child(div().text_color(c.text_muted).child(
                    "Connect it with a data cable. vile lists keyboards that run Vial firmware.",
                ))
                .into_any_element(),
            Some(Ok(devices)) => {
                let shared = shared_uids(devices);
                let action = action_label(picker.mode);
                let mut list = div()
                    .id("keyboard-picker-list")
                    .aria_label("Keyboards")
                    .flex()
                    .flex_col()
                    .gap(m.space_2);

                for (i, d) in devices.iter().enumerate() {
                    let why = refusal(d, picker.mode, uid);
                    let shared_note =
                        d.uid.as_deref().filter(|u| shared.contains(u)).map(
                            |_| "Another connected keyboard has this UID. Pick by connection.",
                        );
                    let note = why.clone().or_else(|| shared_note.map(str::to_string));
                    let product = d
                        .product
                        .as_deref()
                        .filter(|p| !p.is_empty())
                        .unwrap_or("Unnamed keyboard")
                        .to_string();
                    let name_color = if why.is_some() { c.text_muted } else { c.text };

                    let mut meta = div()
                        .id(("keyboard-picker-meta", i))
                        .font_family("Menlo")
                        .text_size(m.font_size_md)
                        .text_color(c.text_muted)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(device_meta(d));
                    if let Some(serial) = d.serial.as_deref().filter(|s| !s.is_empty()) {
                        meta = meta.tooltip(Tooltip::text(SharedString::from(serial.to_string())));
                    }

                    let mut text = div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .font_weight(FontWeight(550.))
                                .text_color(name_color)
                                .child(product.clone()),
                        )
                        .child(meta);
                    if let Some(note_text) = note {
                        text = text.child(
                            div()
                                .text_size(m.font_size_md)
                                .text_color(c.text_muted)
                                .child(note_text),
                        );
                    }

                    let mut row = div()
                        .id(("keyboard-picker-row", i))
                        .debug_selector(move || format!("keyboard-picker-row-{i}"))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(m.space_3)
                        .p(m.space_3)
                        .border_1()
                        .border_color(c.border)
                        .rounded(m.radius_control)
                        .child(text);

                    if why.is_none() {
                        let pick_device = d.clone();
                        let pick_shell = self.shell.clone();
                        let aria = format!(
                            "{action} {} at {}",
                            d.product
                                .as_deref()
                                .filter(|p| !p.is_empty())
                                .unwrap_or("keyboard"),
                            d.path
                        );
                        row = row.child(
                            div()
                                .debug_selector(move || format!("keyboard-picker-pick-{i}"))
                                .child(
                                    Button::new(("keyboard-picker-pick", i), action)
                                        .variant(ButtonVariant::Primary)
                                        .aria_label(aria)
                                        .disabled_when(busy, "Working…")
                                        .on_click(move |_, window, cx| {
                                            pick_shell
                                                .update(cx, |s, cx| {
                                                    s.dispatch(
                                                        Command::PickDevice(pick_device.clone()),
                                                        window,
                                                        cx,
                                                    )
                                                })
                                                .ok();
                                        }),
                                ),
                        );
                    }
                    list = list.child(row);
                }
                list.into_any_element()
            }
        }
    }
}

impl Focusable for KeyboardPickerView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for KeyboardPickerView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (picker, busy, uid) = {
            let m = &self.state.read(cx).model;
            (
                m.sheets.picker.clone(),
                m.busy(),
                m.view().map(|v| v.uid.clone()),
            )
        };
        let Some(picker) = picker else {
            return div().into_any_element();
        };

        let heading = title(picker.mode);
        let lead = lead_text(picker.mode);
        let body = self.render_body(&picker, busy, uid.as_deref(), cx);
        let c = &cx.theme().colors;
        let m = &cx.theme().metrics;
        let listing = picker.devices.is_none();

        let refresh_entity = cx.entity().downgrade();
        let cancel_entity = cx.entity().downgrade();

        div()
            .id("keyboard-picker-dialog")
            .debug_selector(|| "keyboard-picker-dialog".into())
            .role(Role::Dialog)
            .aria_label(heading)
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .gap(m.space_3)
            .p(m.space_5)
            .text_color(c.text)
            .child(
                div()
                    .text_size(px(19.))
                    .font_weight(FontWeight(550.))
                    .child(heading),
            )
            .child(div().text_color(c.text_muted).child(lead))
            .when(!picker.error.is_empty(), |d| {
                d.child(
                    div()
                        .id("keyboard-picker-error")
                        .debug_selector(|| "keyboard-picker-error".into())
                        .role(Role::Alert)
                        .text_color(c.danger)
                        .child(picker.error.clone()),
                )
            })
            .child(body)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(m.space_2)
                    .child(
                        div()
                            .debug_selector(|| "keyboard-picker-refresh".into())
                            .child(
                                Button::new("keyboard-picker-refresh", "Refresh list")
                                    .disabled_when(busy || listing, "Refreshing…")
                                    .on_click(move |_, window, cx| {
                                        refresh_entity
                                            .update(cx, |v, cx| {
                                                v.dispatch(Command::RefreshPicker, window, cx)
                                            })
                                            .ok();
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| "keyboard-picker-cancel".into())
                            .child(Button::new("keyboard-picker-cancel", "Cancel").on_click(
                                move |_, window, cx| {
                                    cancel_entity
                                        .update(cx, |v, cx| {
                                            v.dispatch(Command::ClosePicker, window, cx)
                                        })
                                        .ok();
                                },
                            )),
                    ),
            )
            .into_any_element()
    }
}

/// Overlay controller mirroring `model.sheets.picker`.
#[derive(Default)]
pub struct KeyboardPickerOverlay {
    open: Option<(OverlayId, Entity<KeyboardPickerView>)>,
}

impl KeyboardPickerOverlay {
    /// Opens or closes the keyboard picker overlay to match `model.sheets.picker`.
    pub fn sync(
        &mut self,
        overlays: &OverlayStack,
        state: &Entity<AppState>,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let showing = state.read(cx).model.sheets.picker.is_some();
        let is_open = self
            .open
            .as_ref()
            .is_some_and(|(id, _)| overlays.contains(*id));
        if showing && !is_open {
            self.open = None;
            let shell = cx.entity().downgrade();
            let view = cx.new(|cx| KeyboardPickerView::new(state.clone(), shell.clone(), cx));
            let content = {
                let view = view.clone();
                move |_: &mut Window, _: &mut App| view.clone().into_any_element()
            };
            let spec = OverlaySpec::dialog(content)
                .width(px(WIDTH))
                .viewport_margin(px(12.))
                .max_height_fraction(0.8)
                .panel_radius(px(14.))
                .close_on_scrim(false)
                .fallback_focus(fallback.clone())
                .on_close(close_hook(
                    shell,
                    |m| m.sheets.picker.is_some(),
                    || Command::ClosePicker,
                ));
            let id = overlays.push(spec, window, cx);
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
            self.open = Some((id, view));
        } else if !showing && let Some((id, _)) = self.open.take() {
            overlays.close(id, window, cx);
        }
    }
}
