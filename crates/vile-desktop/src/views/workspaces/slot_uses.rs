//! Reverse-lookup row showing every board key, knob, and feature slot using a macro or tap
//! dance (`SlotUses.svelte`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use vile_app_core::modes::ChangeJump;
use vile_app_core::slot_menu::nouns;
use vile_app_core::slots::{SlotKind, panel_of, uses_of};
use vile_session::dto::{PlaceDto, SlotUseDto, ViewModel};
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

/// Maximum visible chips before folding the remainder into `+N` (`LIMIT` in `SlotUses.svelte`).
pub const USES_LIMIT: usize = 8;

/// Callback invoked when a use chip is activated (`Command::Jump`).
pub type JumpFn = Rc<dyn Fn(ChangeJump, &mut Window, &mut App)>;

/// Pure display descriptor derived for one [`SlotUseDto`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseChip {
    pub label: String,
    pub title: String,
    pub jump: Option<ChangeJump>,
}

fn field_label(field: &str) -> &str {
    match field {
        "trigger" | "key" | "keys" => "trigger",
        "output" => "output",
        "onTap" | "on_tap" => "tap",
        "onHold" | "on_hold" => "hold",
        "onDoubleTap" | "on_double_tap" => "double tap",
        "onTapHold" | "on_tap_hold" => "tap & hold",
        "replacement" => "replacement",
        "alternate" | "altKeycode" | "alt_keycode" => "alternate",
        "keycode" => "keycode",
        "action" | "actions" => "action",
        _ => field,
    }
}

fn title_case_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn key_name<'a>(view: &'a ViewModel, key_id: &'a str) -> &'a str {
    view.board
        .as_ref()
        .and_then(|b| b.keys.iter().find(|k| k.id == key_id))
        .and_then(|k| k.name.as_deref())
        .filter(|n| !n.is_empty())
        .unwrap_or(key_id)
}

/// Builds the chip text, hover title, and jump target for one slot use.
pub fn describe_use(view: &ViewModel, u: &SlotUseDto) -> UseChip {
    match &u.place {
        PlaceDto::Key { layer, key_id } => {
            let name = key_name(view, key_id);
            UseChip {
                label: format!("L{layer} · {name}"),
                title: format!("Key {name} on layer {layer}"),
                jump: Some(ChangeJump::Keys {
                    layer: *layer,
                    key_ids: vec![key_id.clone()],
                }),
            }
        }
        PlaceDto::Knob {
            layer,
            knob,
            clockwise,
        } => {
            let num = knob + 1;
            let short = if *clockwise { "CW" } else { "CCW" };
            let long = if *clockwise {
                "clockwise"
            } else {
                "counterclockwise"
            };
            UseChip {
                label: format!("L{layer} · Knob {num} {short}"),
                title: format!("Knob {num} {long} on layer {layer}"),
                jump: Some(ChangeJump::Layer { layer: *layer }),
            }
        }
        PlaceDto::Slot {
            feature,
            index,
            field,
        } => {
            let kind = SlotKind::from_id(feature);
            let family = kind
                .map(|k| title_case_first(nouns(k).0))
                .unwrap_or_else(|| feature.clone());
            let f_label = field_label(field);
            UseChip {
                label: format!("{family} {index} · {f_label}"),
                title: format!("{family} {index}, {f_label}"),
                jump: kind.map(|k| ChangeJump::Slot {
                    panel: panel_of(k),
                    index: *index,
                }),
            }
        }
    }
}

/// Summary data built from `uses_of(Some(view), kind, index)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotUsesData {
    pub visible: Vec<UseChip>,
    pub overflow: usize,
    pub total: usize,
}

/// Builds visible chips (up to [`USES_LIMIT`]) and overflow count for `kind[index]`.
pub fn build_slot_uses(view: Option<&ViewModel>, kind: SlotKind, index: usize) -> SlotUsesData {
    let Some(view) = view else {
        return SlotUsesData {
            visible: Vec::new(),
            overflow: 0,
            total: 0,
        };
    };
    let uses = uses_of(Some(view), kind, index);
    let total = uses.len();
    let visible: Vec<UseChip> = uses
        .iter()
        .take(USES_LIMIT)
        .map(|u| describe_use(view, u))
        .collect();
    let overflow = total.saturating_sub(USES_LIMIT);
    SlotUsesData {
        visible,
        overflow,
        total,
    }
}

/// Renders the `Unused` or `Used by ...` chips row (`SlotUses.svelte`).
pub fn render_slot_uses(
    view: Option<&ViewModel>,
    kind: SlotKind,
    index: usize,
    on_jump: JumpFn,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let (c, m) = (&theme.colors, &theme.metrics);
    let data = build_slot_uses(view, kind, index);

    if data.total == 0 {
        return div()
            .id("slot-uses-empty")
            .debug_selector(|| "slot-uses-empty".into())
            .text_size(m.font_size_xs)
            .text_color(c.text_muted)
            .child("Unused")
            .into_any_element();
    }

    let mut chips = div()
        .id("slot-uses-chips")
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.));
    for (ix, chip) in data.visible.into_iter().enumerate() {
        let on_jump = on_jump.clone();
        let jump = chip.jump.clone();
        chips = chips.child(
            div()
                .id(("slot-use-chip", ix))
                .debug_selector(move || format!("slot-use-chip-{ix}"))
                .role(Role::Button)
                .aria_label(chip.title.clone())
                .px(m.space_2)
                .py(px(3.))
                .rounded(m.radius_control)
                .border_1()
                .border_color(c.border)
                .bg(c.control)
                .cursor_pointer()
                .hover(|s| s.bg(c.control_hover).border_color(c.border_strong))
                .tooltip(Tooltip::text(chip.title))
                .text_size(m.font_size_xs)
                .text_color(c.text)
                .child(chip.label)
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    if let Some(target) = &jump {
                        on_jump(target.clone(), window, cx);
                    }
                }),
        );
    }
    if data.overflow > 0 {
        let rest = data.overflow;
        chips = chips.child(
            div()
                .id("slot-uses-overflow")
                .debug_selector(|| "slot-uses-overflow".into())
                .px(m.space_2)
                .py(px(3.))
                .rounded(m.radius_control)
                .border_1()
                .border_color(c.border)
                .bg(c.surface_sunken)
                .text_size(m.font_size_xs)
                .text_color(c.text_muted)
                .child(SharedString::from(format!("+{rest}"))),
        );
    }

    div()
        .id("slot-uses")
        .debug_selector(|| "slot-uses".into())
        .flex()
        .flex_col()
        .gap(m.space_2)
        .child(
            div()
                .text_size(m.font_size_xs)
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(c.text_muted)
                .child("Used by"),
        )
        .child(chips)
        .into_any_element()
}
