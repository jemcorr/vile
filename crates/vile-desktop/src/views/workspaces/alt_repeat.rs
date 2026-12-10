//! Alt repeat key workspace editor (`AltRepeatEditor.svelte`).

use std::collections::HashMap;

use gpui::{
    AnyElement, App, FocusHandle, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, WeakEntity, Window, div, prelude::*, px,
};
use vile_app_core::app::AppModel;
use vile_app_core::bits::{
    ALT_REPEAT_OPTION_BITS, ALT_REPEAT_OPTION_LABELS, ALT_REPEAT_OPTION_TITLES, MOD_BITS,
    MOD_LABELS, has_bit, lookup, toggle_bit,
};
use vile_app_core::slots::SlotKind;
use vile_session::dto::{AltRepeatDto, OpDto};
use vile_ui::controls::Switch;
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::combo::field_props_for;
use super::field::render_field;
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
    let enabled = vile_app_core::slots::enabled_of(SlotKind::AltRepeat, ar.options).unwrap_or(true);
    let enabled_bit = ALT_REPEAT_OPTION_BITS
        .iter()
        .find(|b| b.name == "enabled")
        .map(|b| b.bit)
        .unwrap_or(3);

    let toggle = {
        let cur = ar.clone();
        let sh = shell.clone();
        Switch::new("ar-enabled", "Enabled", enabled).on_toggle(move |next, w, cx| {
            let mut next_ar = cur.clone();
            next_ar.options = if next {
                cur.options | (1 << enabled_bit)
            } else {
                cur.options & !(1 << enabled_bit)
            };
            apply_alt_repeat(
                next_ar,
                format!(
                    "{} alt repeat key {index}",
                    if next { "Enabled" } else { "Disabled" }
                ),
                &sh,
                w,
                cx,
            );
        })
    };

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

    let mut mods_chips = div().flex().flex_row().flex_wrap().gap(px(6.));
    for (ix, bit) in MOD_BITS.iter().enumerate() {
        let on = has_bit(u32::from(ar.allowed_mods), bit.bit);
        let label = lookup(MOD_LABELS, bit.name).unwrap_or(bit.name);
        let mut next_ar = ar.clone();
        next_ar.allowed_mods = toggle_bit(u32::from(ar.allowed_mods), bit.bit) as u8;
        let sh = shell.clone();
        let bit_name = bit.name;
        mods_chips = mods_chips.child(
            div()
                .id(("ar-mod", ix))
                .debug_selector(move || format!("ar-mod-{bit_name}"))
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

    let mut option_chips = div().flex().flex_row().flex_wrap().gap(px(6.));
    for (ix, bit) in ALT_REPEAT_OPTION_BITS
        .iter()
        .filter(|b| b.name != "enabled")
        .enumerate()
    {
        let on = has_bit(u32::from(ar.options), bit.bit);
        let label = lookup(ALT_REPEAT_OPTION_LABELS, bit.name).unwrap_or(bit.name);
        let tip = lookup(ALT_REPEAT_OPTION_TITLES, bit.name).unwrap_or("");
        let mut next_ar = ar.clone();
        next_ar.options = toggle_bit(u32::from(ar.options), bit.bit) as u8;
        let sh = shell.clone();
        let bit_name = bit.name;
        option_chips = option_chips.child(
            div()
                .id(("ar-opt", ix))
                .debug_selector(move || format!("ar-opt-{bit_name}"))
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
                    apply_alt_repeat(
                        next_ar.clone(),
                        format!("Updated alt repeat {index} options"),
                        &sh,
                        w,
                        cx,
                    );
                }),
        );
    }

    div()
        .id("alt-repeat-editor")
        .debug_selector(|| "alt-repeat-editor".into())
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
                        .child(format!("Alt repeat key {index}")),
                )
                .child(div().debug_selector(|| "ar-enabled".into()).child(toggle)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(m.space_3)
                .child(key_field)
                .child(alt_field),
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
                        .child("Allowed modifiers"),
                )
                .child(mods_chips),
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
