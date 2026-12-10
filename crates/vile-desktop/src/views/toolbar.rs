//! The document toolbar (`<header class="toolbar">` in `App.svelte`).
//!
//! [`ToolbarState`] is computed from the model alone, so tests read exactly what the toolbar
//! shows. The texts are copied from `App.svelte`.

use gpui::{
    Context, Entity, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, div, prelude::*, px,
};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::changes::{change_count, change_groups};
use vile_app_core::registry::{
    CommandId, find_shortcut, format_shortcut, gpui_keystroke, platform_of,
};
use vile_app_core::settings::{ThemeMode, next_theme_mode};
use vile_ui::actions::KeyHint;
use vile_ui::controls::{Button, ButtonVariant, Icon, IconElement, Label};
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::{AppState, Shell};
use crate::startup::PLATFORM;

/// A toolbar button: its tooltip, and the reason it is disabled ("" when enabled).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ButtonState {
    /// Hover text while enabled.
    pub tooltip: String,
    /// Why it is disabled, or "".
    pub reason: String,
}

impl ButtonState {
    /// The button can be pressed.
    pub fn enabled(&self) -> bool {
        self.reason.is_empty()
    }
}

/// Everything the toolbar shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolbarState {
    /// The file name tag.
    pub file_name: String,
    /// "Read from keyboard" or "Vial layout".
    pub doc_type: String,
    /// Metadata tooltip when the active view came from a keyboard read.
    pub keyboard_title: Option<String>,
    /// Undo.
    pub undo: ButtonState,
    /// Redo.
    pub redo: ButtonState,
    /// The changes count text.
    pub count_text: String,
    /// The changes count hover text.
    pub count_title: String,
    /// Unsaved edits exist (the status dot).
    pub dirty: bool,
    /// Review & save.
    pub save: ButtonState,
    /// The theme button's label.
    pub theme_label: String,
    /// The theme button's icon.
    pub theme_icon: Icon,
    /// The theme the button switches to.
    pub theme_next: CommandId,
}

/// The toolbar's state for `model`.
pub fn state(model: &AppModel) -> ToolbarState {
    let view = model.view();
    let keyboard_name = model.keyboard_name();
    let file_name = view
        .and_then(|v| v.path.as_deref())
        .and_then(|p| p.rsplit(['/', '\\']).next())
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if view.is_some_and(|v| v.keyboard.is_some()) {
                keyboard_name.clone()
            } else {
                "No layout open".into()
            }
        });
    let doc_type = if view.is_some_and(|v| v.path.is_none() && v.keyboard.is_some()) {
        "Read from keyboard"
    } else {
        "Vial layout"
    };
    let keyboard_title = view.and_then(|v| v.keyboard.as_ref()).map(|k| {
        let product = k
            .product
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("keyboard");
        let mins = k.read_at_ms / 60_000;
        let hour = (mins % 1440) / 60;
        let min = mins % 60;
        format!(
            "Read from {product} ({}) at {hour:02}:{min:02}: {} read requests in {:.1} s. Nothing was written to it.",
            k.path,
            k.requests,
            k.duration_ms as f64 / 1000.0
        )
    });
    let total = view.map_or(0, |v| change_count(&change_groups(v)));
    let dirty = view.is_some_and(|v| v.dirty);
    let base = view.map_or("", |v| v.diff_base.as_str());
    let count_title = match base {
        "device" if total > 0 => format!(
            "Differences from {keyboard_name} as last read. {} Click to review.",
            if dirty {
                "Some edits are not saved yet."
            } else {
                ""
            }
        ),
        "device" => format!(
            "Matches {keyboard_name} as last read.{}",
            if dirty { " Not saved yet." } else { "" }
        ),
        "git" if total > 0 => format!(
            "Changes since the last Git commit. {} Click to review.",
            if dirty {
                "Some are not saved yet."
            } else {
                "All of them are saved."
            }
        ),
        "git" => format!(
            "Matches the last Git commit.{}",
            if dirty { " Not saved yet." } else { "" }
        ),
        _ if total > 0 => "Changes since the last save. Click to review.".into(),
        _ => "Nothing changed since the last save.".into(),
    };
    let button = |id: CommandId, tooltip: String| ButtonState {
        tooltip,
        reason: model.reason(id).to_string(),
    };
    let sc = |id| format_shortcut(id, PLATFORM);
    let mode = model.settings.theme;
    let (theme_label, theme_icon) = match mode {
        ThemeMode::System => ("Theme: system (click for light)", Icon::Half),
        ThemeMode::Light => ("Theme: light (click for dark)", Icon::Sun),
        ThemeMode::Dark => ("Theme: dark (click for system)", Icon::Moon),
    };
    let theme_next = match next_theme_mode(mode) {
        ThemeMode::System => CommandId::ThemeSystem,
        ThemeMode::Light => CommandId::ThemeLight,
        ThemeMode::Dark => CommandId::ThemeDark,
    };
    ToolbarState {
        file_name,
        doc_type: doc_type.into(),
        keyboard_title,
        undo: button(CommandId::Undo, format!("Undo · {}", sc(CommandId::Undo))),
        redo: button(CommandId::Redo, format!("Redo · {}", sc(CommandId::Redo))),
        count_text: model.count_text(),
        count_title,
        dirty,
        save: button(
            CommandId::Save,
            format!("Review the changes, then save · {}", sc(CommandId::Save)),
        ),
        theme_label: theme_label.into(),
        theme_icon,
        theme_next,
    }
}

/// The GPUI keystrokes of a command's displayed shortcut, for a key hint.
pub fn hint_keys(id: CommandId) -> Vec<String> {
    let p = platform_of(PLATFORM);
    find_shortcut(id)
        .and_then(|s| s.combos(p).first())
        .map(|c| vec![gpui_keystroke(c, p)])
        .unwrap_or_default()
}

fn run(
    id: CommandId,
    cx: &mut Context<Shell>,
) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    let shell = cx.entity().downgrade();
    move |_, window, cx| {
        shell
            .update(cx, |s, cx| s.dispatch(Command::Run(id), window, cx))
            .ok();
    }
}

/// The toolbar element.
pub fn render(app: &Entity<AppState>, cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    let s = state(&app.read(cx).model);
    let c = cx.theme().colors.clone();
    let m = cx.theme().metrics.clone();
    let shell = cx.entity().downgrade();
    let open_changes =
        move |_: &gpui::ClickEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
            shell
                .update(cx, |s, cx| s.dispatch(Command::OpenChanges, window, cx))
                .ok();
        };
    let shell = cx.entity().downgrade();
    let palette = move |_: &gpui::ClickEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
        shell
            .update(cx, |s, cx| {
                s.dispatch(Command::Menu(CommandId::Palette), window, cx)
            })
            .ok();
    };
    let hint = |id| {
        KeyHint::new(hint_keys(id))
            .text_color(c.text_muted)
            .border_color(c.border)
    };
    div()
        .id("toolbar")
        .role(Role::Toolbar)
        .aria_label("Document")
        .flex()
        .flex_row()
        .items_center()
        .gap(m.space_2)
        .px(m.space_3)
        .py(m.space_2)
        .border_b_1()
        .border_color(c.border)
        .bg(c.surface)
        .child(
            div()
                .flex()
                .flex_row()
                .child(div().font_weight(gpui::FontWeight::BOLD).child("vile"))
                .child(div().text_color(c.accent).child(".")),
        )
        .child(
            div()
                .id("document-title")
                .flex()
                .flex_row()
                .items_center()
                .gap(m.space_1)
                .when_some(s.keyboard_title.clone(), |d, t| d.tooltip(Tooltip::text(t)))
                .child(IconElement::new(Icon::File).color(c.text_muted))
                .child(Label::new(s.file_name.clone()))
                .child(Label::new(s.doc_type.clone()).color(c.text_muted)),
        )
        .child(
            Button::icon("undo", Icon::Undo, "Undo")
                .tooltip(s.undo.tooltip.clone())
                .disabled_when(!s.undo.enabled(), s.undo.reason.clone())
                .on_click(run(CommandId::Undo, cx)),
        )
        .child(
            Button::icon("redo", Icon::Redo, "Redo")
                .tooltip(s.redo.tooltip.clone())
                .disabled_when(!s.redo.enabled(), s.redo.reason.clone())
                .on_click(run(CommandId::Redo, cx)),
        )
        .child(
            div()
                .id("toolbar-spacer")
                .debug_selector(|| "toolbar-spacer".into())
                .flex_1()
                .h_full(),
        )
        .child(
            Button::new("commands", "Commands")
                .variant(ButtonVariant::Ghost)
                .leading_icon(Icon::Command)
                .key_hint(hint(CommandId::Palette))
                .on_click(palette),
        )
        .child(
            Button::icon("theme", s.theme_icon, s.theme_label.clone())
                .tooltip(s.theme_label.clone())
                .on_click(run(s.theme_next, cx)),
        )
        .child(
            div()
                .id("changes")
                .role(Role::Button)
                .aria_label(s.count_text.clone())
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(m.space_2)
                .min_h(m.control_height)
                .px(m.space_2)
                .py(m.space_1)
                .border_1()
                .border_color(gpui::transparent_black())
                .rounded(m.radius_control)
                .text_color(c.text)
                .text_size(m.font_size_md)
                .cursor_pointer()
                .hover(move |st| st.bg(c.control))
                .focusable()
                .tab_stop(true)
                .focus_visible(move |st| st.border_color(c.focus_ring))
                .tooltip(Tooltip::text(s.count_title.clone()))
                .on_click(move |e, w, cx| {
                    cx.stop_propagation();
                    open_changes(e, w, cx);
                })
                .child(
                    div()
                        .debug_selector(|| "changes-dot".into())
                        .size(px(5.))
                        .rounded_full()
                        .bg(if s.dirty {
                            c.changed_marker
                        } else {
                            c.text_faint
                        }),
                )
                .child(Label::new(s.count_text.clone())),
        )
        .child(
            Button::new("save", "Review & save")
                .variant(ButtonVariant::Primary)
                .tooltip(s.save.tooltip.clone())
                .key_hint(hint(CommandId::Save))
                .disabled_when(!s.save.enabled(), s.save.reason.clone())
                .on_click(run(CommandId::Save, cx)),
        )
}
