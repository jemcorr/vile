//! Alt repeat key workspace editor (`AltRepeatEditor.svelte`).

use std::collections::HashMap;

use gpui::{
    AnyElement, App, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, WeakEntity, Window, div, px,
};
use vile_app_core::app::AppModel;
use vile_app_core::bits::{
    ALT_REPEAT_OPTION_BITS, ALT_REPEAT_OPTION_LABELS, ALT_REPEAT_OPTION_TITLES, MOD_BITS,
    MOD_LABELS, has_bit, lookup, toggle_bit,
};
use vile_session::dto::{AltRepeatDto, OpDto};
use vile_ui::theme::ActiveTheme;

use super::combo::field_props_for;
use super::field::{
    checkbox_chip, keycode_pair, option_switch_row, render_field, toggle_columns, toggle_group,
};
use crate::views::Shell;

/// Field paths used by the alt repeat editor for slot `index`.
pub fn alt_repeat_field_paths(index: usize) -> Vec<String> {
    vec![
        format!("alt_repeat_key[{index}].keycode"),
        format!("alt_repeat_key[{index}].alt_keycode"),
    ]
}

fn apply_alt_repeat(
    ar: AltRepeatDto,
    done: String,
    shell: &WeakEntity<Shell>,
    window: &mut Window,
    cx: &mut App,
) {
    shell
        .update(cx, |s, cx| {
            s.apply_op(
                OpDto::SetAltRepeat {
                    index: ar.index,
                    keycode: ar.keycode,
                    alt_keycode: ar.alt_keycode,
                    allowed_mods: ar.allowed_mods,
                    options: ar.options,
                },
                &done,
                window,
                cx,
            );
        })
        .ok();
}

/// Renders the alt-repeat editor for slot `index`.
pub fn render_alt_repeat_editor(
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
    let ar = view
        .and_then(|v| v.alt_repeat_keys.iter().find(|k| k.index == index))
        .cloned()
        .unwrap_or(AltRepeatDto {
            index,
            keycode: "KC_NO".into(),
            alt_keycode: "KC_NO".into(),
            allowed_mods: 0,
            options: 0,
        });

    let key_path = format!("alt_repeat_key[{index}].keycode");
    let alt_path = format!("alt_repeat_key[{index}].alt_keycode");
    let key_field = render_field(
        field_props_for(
            format!("ar-{index}-keycode"),
            key_path.clone(),
            Some("Key".into()),
            format!("Alt repeat {index} key"),
            view,
            model,
            shell,
            handles.get(&key_path).cloned().expect("ar key handle"),
        ),
        window,
        cx,
    );
    let alt_field = render_field(
        field_props_for(
            format!("ar-{index}-alt"),
            alt_path.clone(),
            Some("Alternate".into()),
            format!("Alt repeat {index} alternate"),
            view,
            model,
            shell,
            handles.get(&alt_path).cloned().expect("ar alt handle"),
        ),
        window,
        cx,
    );

    let mut mods_chips = div().grid().grid_cols(4).gap(m.space_2);
    for (ix, bit) in MOD_BITS.iter().enumerate() {
        let on = has_bit(u32::from(ar.allowed_mods), bit.bit);
        let label = lookup(MOD_LABELS, bit.name).unwrap_or(bit.name);
        let mut next_ar = ar.clone();
        next_ar.allowed_mods = toggle_bit(u32::from(ar.allowed_mods), bit.bit) as u8;
        let sh = shell.clone();
        let bit_name = bit.name;
        mods_chips = mods_chips.child(
            checkbox_chip(("ar-mod", ix), label, on, cx)
                .debug_selector(move || format!("ar-mod-{bit_name}"))
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    apply_alt_repeat(
                        next_ar.clone(),
                        format!("Updated alt repeat {index} allowed modifiers"),
                        &sh,
                        w,
                        cx,
                    );
                }),
        );
    }

    let mut option_rows = div().flex().flex_col().gap(m.space_2);
    for (ix, bit) in ALT_REPEAT_OPTION_BITS.iter().enumerate() {
        let on = has_bit(u32::from(ar.options), bit.bit);
        let label = lookup(ALT_REPEAT_OPTION_LABELS, bit.name).unwrap_or(bit.name);
        let tip = lookup(ALT_REPEAT_OPTION_TITLES, bit.name).unwrap_or("");
        let mut next_ar = ar.clone();
        next_ar.options = toggle_bit(u32::from(ar.options), bit.bit) as u8;
        let sh = shell.clone();
        let bit_name = bit.name;
        let row_selector: &'static str = match bit_name {
            "enabled" => "ar-opt-enabled",
            "default_to_this_alt_key" => "ar-opt-default_to_this_alt_key",
            "bidirectional" => "ar-opt-bidirectional",
            "ignore_mod_handedness" => "ar-opt-ignore_mod_handedness",
            _ => Box::leak(format!("ar-opt-{bit_name}").into_boxed_str()),
        };
        let track_sel = (bit_name == "enabled").then_some("ar-enabled");
        option_rows = option_rows.child(option_switch_row(
            ("ar-opt", ix).into(),
            row_selector,
            track_sel,
            label,
            tip,
            on,
            move |w, cx| {
                apply_alt_repeat(
                    next_ar.clone(),
                    format!("Updated alt repeat {index} options"),
                    &sh,
                    w,
                    cx,
                );
            },
            cx,
        ));
    }

    div()
        .id("alt-repeat-editor")
        .debug_selector(|| "alt-repeat-editor".into())
        .flex()
        .flex_col()
        .gap(m.space_4)
        .child(
            div()
                .text_size(m.font_size_xl)
                .line_height(px(22.))
                .font_weight(gpui::FontWeight(550.))
                .text_color(c.text)
                .child(format!("Alt repeat {index}")),
        )
        .child(keycode_pair(key_field, alt_field, cx))
        .child(toggle_columns(
            toggle_group("Allowed modifiers", mods_chips, cx),
            toggle_group("Options", option_rows, cx),
            cx,
        ))
        .into_any_element()
}
