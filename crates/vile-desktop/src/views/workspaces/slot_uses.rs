//! Reverse-lookup row showing every board key, knob, and feature slot using a macro or tap
//! dance (`SlotUses.svelte`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, Role,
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

fn field_label(field: &str) -> String {
    if let Some(action) = field
        .strip_prefix("action")
        .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
    {
        return format!("Action {action}");
    }
    let label = match field {
        "trigger1" => "Trigger 1",
        "trigger2" => "Trigger 2",
        "trigger3" => "Trigger 3",
        "trigger4" => "Trigger 4",
        "output" => "Output",
        "tap" => "Tap",
        "hold" => "Hold",
        "doubleTap" => "Double tap",
        "tapHold" => "Tap and hold",
        "trigger" => "Trigger",
        "replacement" => "Replacement",
        "key" => "Key",
        "alternate" => "Alternate",
        _ => field,
    };
    label.into()
}

fn title_case_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn key_name<'a>(view: &'a ViewModel, layer: usize, key_id: &'a str) -> &'a str {
    if let Some(name) = view
        .board
        .as_ref()
        .and_then(|b| b.keys.iter().find(|k| k.id == key_id))
        .and_then(|k| k.name.as_deref())
        .filter(|n| !n.is_empty())
    {
        return name;
    }
    if layer != 0
        && let Some(base) = view
            .layers
            .first()
            .and_then(|cells| cells.iter().find(|cell| cell.id == key_id))
        && !matches!(base.kind.as_str(), "no" | "trns" | "macro" | "tapDance")
    {
        return &base.label;
    }
    key_id
}

/// Builds the chip text, hover title, and jump target for one slot use.
pub fn describe_use(view: &ViewModel, u: &SlotUseDto) -> UseChip {
    match &u.place {
        PlaceDto::Key { layer, key_id } => {
            let name = key_name(view, *layer, key_id);
            let layer_name = view
                .names
                .layers
                .get(layer)
                .filter(|name| !name.is_empty())
                .map_or_else(String::new, |name| format!(" ({name})"));
            UseChip {
                label: format!("Layer {layer} · {name}"),
                title: format!("Layer {layer}{layer_name}, key {key_id}. Show it"),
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
            let direction = if *clockwise { "↻" } else { "↺" };
            let label = format!("Layer {layer} · knob {num} {direction}");
            UseChip {
                title: format!("{label}. Show it"),
                label,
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
            let label = format!("{family} {index} · {}", field_label(field));
            UseChip {
                title: format!("{label}. Show it"),
                label,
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
    pub overflow: Option<UseChip>,
    pub total: usize,
}

/// Builds visible chips and an overflow chip that opens the first hidden use.
pub fn build_slot_uses(view: Option<&ViewModel>, kind: SlotKind, index: usize) -> SlotUsesData {
    let Some(view) = view else {
        return SlotUsesData {
            visible: Vec::new(),
            overflow: None,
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
    let overflow = uses.get(USES_LIMIT).map(|u| {
        let next = describe_use(view, u);
        let hidden = total - USES_LIMIT;
        UseChip {
            label: format!("+{hidden}"),
            title: format!("Show the next of the {hidden} more: {}", next.label),
            jump: next.jump,
        }
    });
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
            .flex()
            .mt(m.space_2)
            .child(
                div()
                    .id("slot-uses-empty")
                    .debug_selector(|| "slot-uses-empty".into())
                    .text_size(m.font_size_md)
                    .text_color(c.text_muted)
                    .tooltip(Tooltip::text(
                        "No key, knob, combo, tap dance, override or macro plays this slot",
                    ))
                    .child("Unused"),
            )
            .into_any_element();
    }

    let mut row = div()
        .id("slot-uses")
        .debug_selector(|| "slot-uses".into())
        .mt(m.space_2)
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(m.space_2)
        .child(
            div()
                .text_size(m.font_size_md)
                .text_color(c.text_muted)
                .child("Used by"),
        );
    for (ix, chip) in data.visible.into_iter().enumerate() {
        row = row.child(render_use_chip(
            ("slot-use-chip", ix).into(),
            || format!("slot-use-chip-{ix}"),
            chip,
            on_jump.clone(),
            cx,
        ));
    }
    if let Some(chip) = data.overflow {
        row = row.child(render_use_chip(
            "slot-uses-overflow".into(),
            || "slot-uses-overflow".into(),
            chip,
            on_jump,
            cx,
        ));
    }

    row.into_any_element()
}

fn render_use_chip(
    id: ElementId,
    debug_selector: impl FnOnce() -> String,
    chip: UseChip,
    on_jump: JumpFn,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let (c, m) = (&theme.colors, &theme.metrics);
    let element = div()
        .id(id)
        .debug_selector(debug_selector)
        .flex()
        .items_center()
        .min_h(m.control_height_sm)
        .px(m.space_2)
        .rounded(px(6.))
        .border_1()
        .border_color(c.border_strong)
        .text_size(m.font_size_md)
        .text_color(c.text)
        .tooltip(Tooltip::text(chip.title.clone()))
        .child(chip.label);
    if let Some(target) = chip.jump {
        return element
            .role(Role::Button)
            .aria_label(chip.title)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .hover(|s| s.bg(c.control_hover))
            .focus_visible(|s| s.bg(c.control_hover).border_color(c.focus_ring))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                on_jump(target.clone(), window, cx);
            })
            .into_any_element();
    }
    element.into_any_element()
}
