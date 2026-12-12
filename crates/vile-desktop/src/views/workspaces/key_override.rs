//! Key override workspace editor (`KeyOverrideEditor.svelte`).

use std::collections::HashMap;

use gpui::{
    AnyElement, App, Div, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div, px,
};
use vile_app_core::app::AppModel;
use vile_app_core::bits::{
    KEY_OVERRIDE_OPTION_BITS, KEY_OVERRIDE_OPTION_LABELS, KEY_OVERRIDE_OPTION_TITLES, MOD_BITS,
    MOD_LABELS, has_bit, lookup, toggle_bit,
};
use vile_session::dto::{KeyOverrideDto, OpDto};
use vile_ui::theme::ActiveTheme;

use super::combo::field_props_for;
use super::field::{
    checkbox_chip, keycode_pair, option_switch_row, render_field, toggle_columns, toggle_group,
};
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
) -> Div {
    let mut chips = div().grid().grid_cols(4).gap(cx.theme().metrics.space_2);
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
            checkbox_chip(
                SharedString::from(format!("{group_id}-{bit_name}-{ix}")),
                label,
                on,
                cx,
            )
            .debug_selector(move || format!("ko-{field_tag}-{bit_name}"))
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

    toggle_group(title, chips, cx)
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

    let trig_path = format!("key_override[{index}].trigger");
    let repl_path = format!("key_override[{index}].replacement");
    let trig_field = render_field(
        field_props_for(
            format!("ko-{index}-trigger"),
            trig_path.clone(),
            Some("Trigger".into()),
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
            Some("Replace".into()),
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
    let mut layer_chips = div().grid().grid_cols(5).gap(m.space_2);
    for layer in 0..layer_count {
        let on = has_bit(u32::from(ko.layers), layer as u32);
        let mut next_ko = ko.clone();
        next_ko.layers = toggle_bit(u32::from(ko.layers), layer as u32) as u16;
        let sh = shell.clone();
        layer_chips = layer_chips.child(
            checkbox_chip(("ko-layer", layer), format!("L{layer}"), on, cx)
                .debug_selector(move || format!("ko-layer-{layer}"))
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

    let mut option_rows = div().flex().flex_col().gap(m.space_2);
    for (ix, bit) in KEY_OVERRIDE_OPTION_BITS.iter().enumerate() {
        let on = has_bit(u32::from(ko.options), bit.bit);
        let label = lookup(KEY_OVERRIDE_OPTION_LABELS, bit.name).unwrap_or(bit.name);
        let tip = lookup(KEY_OVERRIDE_OPTION_TITLES, bit.name).unwrap_or("");
        let mut next_ko = ko.clone();
        next_ko.options = toggle_bit(u32::from(ko.options), bit.bit) as u8;
        let sh = shell.clone();
        let bit_name = bit.name;
        let row_selector: &'static str = match bit_name {
            "enabled" => "ko-opt-enabled",
            "activate_on_key_down" => "ko-opt-activate_on_key_down",
            "activate_on_mod_down" => "ko-opt-activate_on_mod_down",
            "activate_on_excluded_up" => "ko-opt-activate_on_excluded_up",
            "no_reregister" => "ko-opt-no_reregister",
            "no_unregister_on_other_key_down" => "ko-opt-no_unregister_on_other_key_down",
            "one_mod" => "ko-opt-one_mod",
            _ => Box::leak(format!("ko-opt-{bit_name}").into_boxed_str()),
        };
        let track_sel = (bit_name == "enabled").then_some("ko-enabled");
        option_rows = option_rows.child(option_switch_row(
            ("ko-opt", ix).into(),
            row_selector,
            track_sel,
            label,
            tip,
            on,
            move |w, cx| {
                apply_override(
                    next_ko.clone(),
                    format!("Updated key override {index} options"),
                    &sh,
                    w,
                    cx,
                );
            },
            cx,
        ));
    }

    let left_col = div()
        .flex()
        .flex_col()
        .gap(m.space_4)
        .child(toggle_group("Layers", layer_chips, cx))
        .child(mod_chip_group(
            "ko-trig-mods",
            "Trigger mods",
            ko.trigger_mods,
            &ko,
            "trigger",
            shell,
            cx,
        ))
        .child(mod_chip_group(
            "ko-neg-mods",
            "Negative mods",
            ko.negative_mod_mask,
            &ko,
            "negative",
            shell,
            cx,
        ))
        .child(mod_chip_group(
            "ko-supp-mods",
            "Suppress mods",
            ko.suppressed_mods,
            &ko,
            "suppressed",
            shell,
            cx,
        ));

    div()
        .id("key-override-editor")
        .debug_selector(|| "key-override-editor".into())
        .flex()
        .flex_col()
        .gap(m.space_4)
        .child(
            div()
                .text_size(m.font_size_xl)
                .line_height(px(22.))
                .font_weight(gpui::FontWeight(550.))
                .text_color(c.text)
                .child(format!("Key override {index}")),
        )
        .child(keycode_pair(trig_field, repl_field, cx))
        .child(toggle_columns(
            left_col,
            toggle_group("Options", option_rows, cx),
            cx,
        ))
        .into_any_element()
}
