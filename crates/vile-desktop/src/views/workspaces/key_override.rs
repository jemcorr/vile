//! Key override workspace editor (`KeyOverrideEditor.svelte`).

use std::collections::HashMap;

use gpui::{
    AnyElement, App, FocusHandle, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div, prelude::*, px,
};
use vile_app_core::app::AppModel;
use vile_app_core::bits::{
    KEY_OVERRIDE_OPTION_BITS, KEY_OVERRIDE_OPTION_LABELS, KEY_OVERRIDE_OPTION_TITLES, MOD_BITS,
    MOD_LABELS, has_bit, lookup, toggle_bit,
};
use vile_app_core::slots::SlotKind;
use vile_session::dto::{KeyOverrideDto, OpDto};
use vile_ui::controls::Switch;
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::combo::field_props_for;
use super::field::render_field;
use crate::views::Shell;

/// Field paths used by the key override editor for slot `index`.
pub fn key_override_field_paths(index: usize) -> Vec<String> {
    vec![
        format!("key_override[{index}].trigger"),
        format!("key_override[{index}].replacement"),
    ]
}

fn apply_override(
    ko: KeyOverrideDto,
    done: String,
    shell: &WeakEntity<Shell>,
    window: &mut Window,
    cx: &mut App,
) {
    shell
        .update(cx, |s, cx| {
            s.apply_op(
                OpDto::SetKeyOverride {
                    index: ko.index,
                    trigger: ko.trigger,
                    replacement: ko.replacement,
                    layers: ko.layers,
                    trigger_mods: ko.trigger_mods,
                    negative_mod_mask: ko.negative_mod_mask,
                    suppressed_mods: ko.suppressed_mods,
                    options: ko.options,
                },
                &done,
                window,
                cx,
            );
        })
        .ok();
}

fn mod_chip_group(
    group_id: &'static str,
    title: &'static str,
    mask: u8,
    ko: &KeyOverrideDto,
    field_tag: &'static str,
    shell: &WeakEntity<Shell>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let (c, m) = (&theme.colors, &theme.metrics);
    let mut chips = div().flex().flex_row().flex_wrap().gap(px(6.));
    for (ix, bit) in MOD_BITS.iter().enumerate() {
        let on = has_bit(u32::from(mask), bit.bit);
        let label = lookup(MOD_LABELS, bit.name).unwrap_or(bit.name);
        let next_mask = toggle_bit(u32::from(mask), bit.bit) as u8;
        let mut updated = ko.clone();
        match field_tag {
            "trigger" => updated.trigger_mods = next_mask,
            "negative" => updated.negative_mod_mask = next_mask,
            _ => updated.suppressed_mods = next_mask,
        }
        let sh = shell.clone();
        let bit_name = bit.name;
        chips = chips.child(
            div()
                .id(SharedString::from(format!("{group_id}-{bit_name}-{ix}")))
                .debug_selector(move || format!("ko-{field_tag}-{bit_name}"))
                .role(Role::Button)
                .aria_selected(on)
                .px(m.space_2)
                .py(px(3.))
                .rounded(m.radius_control)
                .border_1()
                .border_color(if on { c.accent } else { c.border })
                .when(on, |d| d.bg(c.selection))
                .when(!on, |d| d.bg(c.control))
                .cursor_pointer()
                .text_size(m.font_size_xs)
                .text_color(if on { c.text } else { c.text_muted })
                .child(label)
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    apply_override(
                        updated.clone(),
                        format!(
                            "Updated key override {} {field_tag} modifiers",
                            updated.index
                        ),
                        &sh,
                        w,
                        cx,
                    );
                }),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(m.font_size_xs)
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(c.text_muted)
                .child(title),
        )
        .child(chips)
        .into_any_element()
}

/// Renders the key override editor for slot `index`.
pub fn render_key_override_editor(
    handles: &HashMap<String, FocusHandle>,
    model: &AppModel,
    shell: &WeakEntity<Shell>,
    index: usize,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme().clone();
    let (c, m) = (&theme.colors, &theme.metrics);
    let view = model.view();
    let ko = view
        .and_then(|v| v.key_overrides.iter().find(|k| k.index == index))
        .cloned()
        .unwrap_or(KeyOverrideDto {
            index,
            trigger: "KC_NO".into(),
            replacement: "KC_NO".into(),
            layers: 0xffff,
            trigger_mods: 0,
            negative_mod_mask: 0,
            suppressed_mods: 0,
            options: 0,
        });
    let enabled =
        vile_app_core::slots::enabled_of(SlotKind::KeyOverride, ko.options).unwrap_or(true);
    let enabled_bit = KEY_OVERRIDE_OPTION_BITS
        .iter()
        .find(|b| b.name == "enabled")
        .map(|b| b.bit)
        .unwrap_or(7);

    let toggle = {
        let mut toggled = ko.clone();
        toggled.options = toggle_bit(u32::from(ko.options), enabled_bit) as u8;
        let sh = shell.clone();
        Switch::new("ko-enabled", "Enabled", enabled).on_toggle(move |next, w, cx| {
            let mut next_ko = toggled.clone();
            next_ko.options = if next {
                ko.options | (1 << enabled_bit)
            } else {
                ko.options & !(1 << enabled_bit)
            };
            apply_override(
                next_ko,
                format!(
                    "{} key override {index}",
                    if next { "Enabled" } else { "Disabled" }
                ),
                &sh,
                w,
                cx,
            );
        })
    };

    let trig_path = format!("key_override[{index}].trigger");
    let repl_path = format!("key_override[{index}].replacement");
    let trig_field = render_field(
        field_props_for(
            format!("ko-{index}-trigger"),
            trig_path.clone(),
            Some("Trigger key".into()),
            format!("Key override {index} trigger"),
            view,
            model,
            shell,
            handles.get(&trig_path).cloned().expect("ko trigger handle"),
        ),
        window,
        cx,
    );
    let repl_field = render_field(
        field_props_for(
            format!("ko-{index}-replacement"),
            repl_path.clone(),
            Some("Replacement key".into()),
            format!("Key override {index} replacement"),
            view,
            model,
            shell,
            handles
                .get(&repl_path)
                .cloned()
                .expect("ko replacement handle"),
        ),
        window,
        cx,
    );

    let layer_count = view.map(|v| v.layer_count).unwrap_or(0).min(16);
    let mut layer_chips = div().flex().flex_row().flex_wrap().gap(px(6.));
    for layer in 0..layer_count {
        let on = has_bit(u32::from(ko.layers), layer as u32);
        let mut next_ko = ko.clone();
        next_ko.layers = toggle_bit(u32::from(ko.layers), layer as u32) as u16;
        let sh = shell.clone();
        layer_chips = layer_chips.child(
            div()
                .id(("ko-layer", layer))
                .debug_selector(move || format!("ko-layer-{layer}"))
                .role(Role::Button)
                .aria_selected(on)
                .px(m.space_2)
                .py(px(3.))
                .rounded(m.radius_control)
                .border_1()
                .border_color(if on { c.accent } else { c.border })
                .when(on, |d| d.bg(c.selection))
                .when(!on, |d| d.bg(c.control))
                .cursor_pointer()
                .text_size(m.font_size_xs)
                .text_color(if on { c.text } else { c.text_muted })
                .child(format!("L{layer}"))
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    apply_override(
                        next_ko.clone(),
                        format!("Updated key override {index} layers"),
                        &sh,
                        w,
                        cx,
                    );
                }),
        );
    }

    let mut option_chips = div().flex().flex_row().flex_wrap().gap(px(6.));
    for (ix, bit) in KEY_OVERRIDE_OPTION_BITS
        .iter()
        .filter(|b| b.name != "enabled")
        .enumerate()
    {
        let on = has_bit(u32::from(ko.options), bit.bit);
        let label = lookup(KEY_OVERRIDE_OPTION_LABELS, bit.name).unwrap_or(bit.name);
        let tip = lookup(KEY_OVERRIDE_OPTION_TITLES, bit.name).unwrap_or("");
        let mut next_ko = ko.clone();
        next_ko.options = toggle_bit(u32::from(ko.options), bit.bit) as u8;
        let sh = shell.clone();
        let bit_name = bit.name;
        option_chips = option_chips.child(
            div()
                .id(("ko-opt", ix))
                .debug_selector(move || format!("ko-opt-{bit_name}"))
                .role(Role::Button)
                .aria_selected(on)
                .px(m.space_2)
                .py(px(3.))
                .rounded(m.radius_control)
                .border_1()
                .border_color(if on { c.accent } else { c.border })
                .when(on, |d| d.bg(c.selection))
                .when(!on, |d| d.bg(c.control))
                .cursor_pointer()
                .when(!tip.is_empty(), |d| d.tooltip(Tooltip::text(tip)))
                .text_size(m.font_size_xs)
                .text_color(if on { c.text } else { c.text_muted })
                .child(label)
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    apply_override(
                        next_ko.clone(),
                        format!("Updated key override {index} options"),
                        &sh,
                        w,
                        cx,
                    );
                }),
        );
    }

    div()
        .id("key-override-editor")
        .debug_selector(|| "key-override-editor".into())
        .flex()
        .flex_col()
        .gap(m.space_4)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(m.font_size_md)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(c.text)
                        .child(format!("Key override {index}")),
                )
                .child(div().debug_selector(|| "ko-enabled".into()).child(toggle)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(m.space_3)
                .child(trig_field)
                .child(repl_field),
        )
        .child(mod_chip_group(
            "ko-trig-mods",
            "Trigger modifiers",
            ko.trigger_mods,
            &ko,
            "trigger",
            shell,
            cx,
        ))
        .child(mod_chip_group(
            "ko-neg-mods",
            "Negative modifiers",
            ko.negative_mod_mask,
            &ko,
            "negative",
            shell,
            cx,
        ))
        .child(mod_chip_group(
            "ko-supp-mods",
            "Suppressed modifiers",
            ko.suppressed_mods,
            &ko,
            "suppressed",
            shell,
            cx,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(m.font_size_xs)
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(c.text_muted)
                        .child("Active layers"),
                )
                .child(layer_chips),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(m.font_size_xs)
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(c.text_muted)
                        .child("Options"),
                )
                .child(option_chips),
        )
        .into_any_element()
}
