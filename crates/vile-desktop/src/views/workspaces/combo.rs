//! Combo editor: four triggers, output key, board trigger-picking toggle, rename button, and
//! trigger mini board (`ComboEditor.svelte`).

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, FocusHandle, IntoElement, ParentElement, Styled, WeakEntity, Window, div,
    prelude::*, px,
};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::slots::combo_board;
use vile_session::dto::ViewModel;
use vile_ui::controls::{Button, ButtonVariant};
use vile_ui::theme::ActiveTheme;

use super::field::{FieldProps, FieldSize, diff_has_field, render_field};
use super::mini_board::{MiniBoardProps, render_mini_board};
use crate::views::Shell;

/// Field paths used by the combo editor for slot `index`.
pub fn combo_field_paths(index: usize) -> Vec<String> {
    (0..5)
        .map(|slot| format!("combo[{index}][{slot}]"))
        .collect()
}

/// Renders the editor for combo slot `index`.
#[allow(clippy::too_many_arguments)]
pub fn render_combo_editor(
    handles: &HashMap<String, FocusHandle>,
    model: &AppModel,
    shell: &WeakEntity<Shell>,
    index: usize,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let view: Option<&ViewModel> = model.view();
    let theme = cx.theme().clone();
    let (c, m) = (&theme.colors, &theme.metrics);
    let name = view
        .and_then(|v| v.names.combos.get(&index))
        .filter(|n| !n.is_empty())
        .cloned();
    let picking_this = model.ui.combo_editing == Some(index);

    let rename_btn = {
        let sh = shell.clone();
        Button::new("combo-rename", "Rename")
            .variant(ButtonVariant::Ghost)
            .on_click(move |_, window, cx| {
                sh.update(cx, |s, cx| {
                    s.dispatch(
                        Command::OpenRename {
                            kind: "combo",
                            index,
                        },
                        window,
                        cx,
                    );
                })
                .ok();
            })
    };

    let triggers_btn = {
        let sh = shell.clone();
        Button::new(
            "combo-pick-triggers",
            if picking_this {
                "Finish board triggers"
            } else {
                "Choose triggers on board"
            },
        )
        .variant(ButtonVariant::Secondary)
        .pressed(picking_this)
        .on_click(move |_, window, cx| {
            sh.update(cx, |s, cx| {
                s.dispatch(Command::ToggleTriggers(index), window, cx);
            })
            .ok();
        })
    };

    let combo = view.and_then(|v| v.combos.iter().find(|c| c.index == index));
    let triggers_summary = combo
        .map(|c| {
            let parts: Vec<String> = c
                .keys
                .iter()
                .enumerate()
                .filter(|(_, k)| k.as_str() != "KC_NO")
                .map(|(i, k)| {
                    view.and_then(|v| v.keycodes.get(&format!("combo[{index}][{i}]")))
                        .map(|kv| kv.label.replace('\n', " "))
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| k.clone())
                })
                .collect();
            if parts.is_empty() {
                "No triggers".to_string()
            } else {
                parts.join(" + ")
            }
        })
        .unwrap_or_else(|| "No triggers".to_string());
    let output_summary = combo
        .map(|c| {
            let out = c.output_label.replace('\n', " ");
            if out.is_empty() {
                "No output".to_string()
            } else {
                out
            }
        })
        .unwrap_or_else(|| "No output".to_string());

    let mut keycap_row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap(m.space_3);
    for slot in 0..4 {
        let path = format!("combo[{index}][{slot}]");
        let handle = handles
            .get(&path)
            .cloned()
            .expect("pre-allocated field handle");
        let props = field_props_for(
            format!("combo-{index}-trigger-{slot}"),
            path,
            Some(format!("Trigger {}", slot + 1)),
            format!("Combo {index} trigger {}", slot + 1),
            view,
            model,
            shell,
            handle,
        );
        keycap_row = keycap_row.child(render_field(props, window, cx));
    }

    let output_path = format!("combo[{index}][4]");
    let output_handle = handles
        .get(&output_path)
        .cloned()
        .expect("pre-allocated field handle");
    let output_field = render_field(
        field_props_for(
            format!("combo-{index}-output"),
            output_path,
            Some("Output".into()),
            format!("Combo {index} output"),
            view,
            model,
            shell,
            output_handle,
        ),
        window,
        cx,
    );
    keycap_row = keycap_row
        .child(
            div()
                .mt(px(18.))
                .line_height(px(24.))
                .text_size(px(18.))
                .text_color(c.text_muted)
                .child("→"),
        )
        .child(output_field);

    let mini = {
        let data = combo_board(view, index);
        let board = view.and_then(|v| v.board.as_ref());
        render_mini_board(
            MiniBoardProps {
                id_prefix: "combo-mini-board",
                view,
                board,
                data: &data,
                layers: &[],
                on_layer: Rc::new(|_, _, _| {}),
                min_keys_height: 120.,
            },
            cx,
        )
    };

    let title_block = div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .text_size(m.font_size_xl)
                .line_height(px(22.4))
                .font_weight(gpui::FontWeight(550.))
                .text_color(c.text)
                .child(format!("Combo {index}")),
        )
        .when_some(name, |d, n| {
            d.child(
                div()
                    .text_size(m.font_size_base)
                    .line_height(px(18.2))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(c.text_muted)
                    .child(n),
            )
        });

    let top = div()
        .flex()
        .flex_row()
        .items_start()
        .justify_between()
        .gap(m.space_4)
        .child(title_block)
        .child(
            div()
                .debug_selector(|| "combo-rename".into())
                .child(rename_btn),
        );

    div()
        .id("combo-editor")
        .debug_selector(|| "combo-editor".into())
        .flex()
        .flex_col()
        .flex_grow(1.)
        .flex_shrink_0()
        .child(top.mb(m.space_2))
        .child(
            div()
                .mb(m.space_4)
                .text_size(m.font_size_md)
                .line_height(px(16.8))
                .text_color(c.text_muted)
                .child(format!("{triggers_summary} → {output_summary}")),
        )
        .child(
            div().flex().flex_row().mb(m.space_4).child(
                div()
                    .debug_selector(|| "combo-pick-triggers".into())
                    .child(triggers_btn),
            ),
        )
        .child(keycap_row)
        .child(mini)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn field_props_for(
    id: String,
    path: String,
    label: Option<String>,
    aria_label: String,
    view: Option<&ViewModel>,
    model: &AppModel,
    shell: &WeakEntity<Shell>,
    focus_handle: FocusHandle,
) -> FieldProps {
    let key = view.and_then(|v| v.keycodes.get(&path)).cloned();
    let previous_key = view.and_then(|v| v.baseline.keycodes.get(&path)).cloned();
    let active = model.field_active(&path);
    let changed = diff_has_field(view, &path);

    let sel_shell = shell.clone();
    let sel_path = path.clone();
    let edit_shell = shell.clone();
    let edit_path = path.clone();
    let clr_shell = shell.clone();
    let clr_path = path.clone();
    let drop_shell = shell.clone();
    let drop_path = path.clone();

    FieldProps {
        id,
        path,
        label,
        aria_label,
        key,
        previous_key,
        active,
        changed,
        size: FieldSize::Md,
        hint: None,
        focus_handle,
        on_select: Rc::new(move |window, cx| {
            sel_shell
                .update(cx, |s, cx| {
                    s.dispatch(Command::SelectField(sel_path.clone()), window, cx);
                })
                .ok();
        }),
        on_edit: Rc::new(move |window, cx| {
            edit_shell
                .update(cx, |s, cx| {
                    s.dispatch(Command::EditField(edit_path.clone()), window, cx);
                })
                .ok();
        }),
        on_clear: Rc::new(move |window, cx| {
            clr_shell
                .update(cx, |s, cx| {
                    s.dispatch(Command::ClearField(clr_path.clone()), window, cx);
                })
                .ok();
        }),
        on_drop_wire: Rc::new(move |wire, window, cx| {
            drop_shell
                .update(cx, |s, cx| {
                    let kv = s.model(cx).session().keycode_view(&wire).ok();
                    s.dispatch(Command::SelectField(drop_path.clone()), window, cx);
                    if let Some(key) = kv {
                        s.dispatch(Command::Assign(key), window, cx);
                    }
                })
                .ok();
        }),
    }
}
