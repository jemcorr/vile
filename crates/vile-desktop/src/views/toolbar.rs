//! The document toolbar (`<header class="toolbar">` in `App.svelte`).
//!
//! [`ToolbarState`] is computed from the model alone, so tests read exactly what the toolbar
//! shows. The texts are copied from `App.svelte`.

use gpui::{
    Context, Entity, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::*, px,
};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::changes::{change_count, change_groups};
use vile_app_core::modes::{ChangeJump, Panel};
use vile_app_core::registry::{
    CommandId, find_shortcut, format_shortcut, gpui_keystroke, platform_of,
};
use vile_app_core::settings::{BoardView, ThemeMode, next_theme_mode};
use vile_ui::controls::{
    Button, ButtonVariant, Icon, IconElement, Label, TrackedLabel, focus_ring,
};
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
    /// Whether the active document defines a board to switch between keyboard and matrix views.
    pub has_board: bool,
    /// Active board geometry mode.
    pub board_view: BoardView,
    /// Total changes against the comparison base.
    pub total: usize,
    /// Active macro draft slot (`M{n}`), if any editor holds a draft.
    pub macro_draft: Option<usize>,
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
        has_board: view.is_some_and(|v| v.board.is_some()),
        board_view: model.settings.board_view,
        total,
        macro_draft: model.ui.draft_macro.filter(|_| model.has_drafts()),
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

/// The toolbar element. `vim_badge` is shown as a pill left of the changes count.
pub fn render(
    app: &Entity<AppState>,
    viewport_w: f32,
    vim_badge: Option<SharedString>,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let s = state(&app.read(cx).model);
    let narrow_header = viewport_w > 0.0 && viewport_w <= 1200.0;
    let condensed = viewport_w > 0.0 && viewport_w < 900.0;
    let compact_actions = viewport_w > 0.0 && viewport_w <= 1000.0;
    let short_labels = viewport_w > 0.0 && viewport_w <= 760.0;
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
    let jump_draft = s.macro_draft.map(|index| {
        let shell = cx.entity().downgrade();
        move |_: &gpui::ClickEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
            shell
                .update(cx, |s, cx| {
                    s.dispatch(
                        Command::Jump(ChangeJump::Slot {
                            panel: Panel::Macros,
                            index,
                        }),
                        window,
                        cx,
                    )
                })
                .ok();
        }
    });
    let changes_label = if short_labels {
        s.total.to_string()
    } else {
        s.count_text.clone()
    };
    let save_label = if short_labels {
        "Save"
    } else {
        "Review & save"
    };
    let mut header = div()
        .id("toolbar")
        .debug_selector(|| "toolbar".into())
        .role(Role::Toolbar)
        .aria_label("Document")
        .flex()
        .flex_row()
        .items_center()
        .h(px(60.))
        .gap(m.space_2)
        .px(m.space_5)
        .border_b_1()
        .border_color(c.border)
        .bg(c.surface_raised)
        .child(
            div()
                .id("brand")
                .role(Role::Label)
                .aria_label("vile.")
                .flex_none()
                .mr(if narrow_header { m.space_3 } else { px(20.) })
                .child(
                    TrackedLabel::new(
                        "vile.",
                        m.font_size_display,
                        gpui::FontWeight::BOLD,
                        px(-1.7),
                    )
                    .leading(1.)
                    .suffix_color(1, c.text_muted),
                ),
        )
        .child(
            div()
                .id("document-title")
                .min_w_0()
                .flex()
                .flex_row()
                .items_baseline()
                .gap(m.space_2)
                .tooltip(Tooltip::text(
                    s.keyboard_title
                        .clone()
                        .unwrap_or_else(|| s.file_name.clone()),
                ))
                .child(
                    div()
                        .self_center()
                        .flex_none()
                        .child(IconElement::new(Icon::File).color(c.text_muted)),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_size(if condensed { px(12.) } else { px(13.) })
                        .font_weight(gpui::FontWeight(550.))
                        .child(Label::new(s.file_name.clone())),
                )
                .when(!narrow_header, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .ml(px(7.))
                            .text_size(m.font_size_sm)
                            .text_color(c.text_muted)
                            .child(Label::new(s.doc_type.clone()).color(c.text_muted)),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .flex_none()
                .gap(m.space_1)
                .ml(if narrow_header { m.space_2 } else { px(18.) })
                .pl(m.space_4)
                .border_l_1()
                .border_color(c.border_strong)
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
                ),
        );
    if let (Some(idx), Some(on_draft)) = (s.macro_draft, jump_draft) {
        header = header.child(
            div()
                .flex_none()
                .debug_selector(|| "macro-draft-pill".into())
                .child(
                    Button::new(
                        "macro-draft-pill",
                        if short_labels {
                            format!("Draft M{idx}")
                        } else {
                            format!("Macro draft M{idx}")
                        },
                    )
                    .variant(ButtonVariant::Ghost)
                    .border_color(c.border_strong)
                    .text_color(c.changed_marker)
                    .tooltip(format!("Open macro M{idx} to apply or discard the draft"))
                    .on_click(on_draft),
                ),
        );
    }
    let commands_btn = if compact_actions {
        Button::icon("commands", Icon::Command, "Commands").tooltip(format!(
            "Commands · {}",
            format_shortcut(CommandId::Palette, PLATFORM)
        ))
    } else {
        Button::new("commands", "Commands")
            .variant(ButtonVariant::Ghost)
            .leading_icon(Icon::Command)
            .key_hint(
                div()
                    .ml(px(5.))
                    .p(m.space_1)
                    .rounded(px(4.))
                    .bg(c.control)
                    .text_size(px(10.))
                    .text_color(c.text_muted)
                    .child(format_shortcut(CommandId::Palette, PLATFORM)),
            )
    }
    .on_click(palette);
    let save_btn = Button::new("save", save_label)
        .variant(ButtonVariant::Primary)
        .tooltip(s.save.tooltip.clone())
        .disabled_when(!s.save.enabled(), s.save.reason.clone())
        .on_click(run(CommandId::Save, cx));
    let save_btn = if compact_actions {
        save_btn
    } else {
        save_btn.key_hint(
            div()
                .ml(px(5.))
                .text_size(px(10.))
                .child(format_shortcut(CommandId::Save, PLATFORM)),
        )
    };
    let tail = header
        .child(
            div()
                .id("toolbar-spacer")
                .debug_selector(|| "toolbar-spacer".into())
                .flex_1()
                .min_w_0()
                .h_full(),
        )
        .child(div().flex_none().child(commands_btn));
    let tail = {
        let keyboard_active = s.board_view == BoardView::Keyboard;
        let matrix_active = s.board_view == BoardView::Matrix;
        tail.child(
            div()
                .id("board-view-toggle")
                .debug_selector(|| "board-view-toggle".into())
                .role(Role::Group)
                .aria_label("Board view")
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(m.space_1)
                .p(m.space_1)
                .rounded(px(9.))
                .border_1()
                .border_color(c.border)
                .bg(c.surface_sunken)
                .child(
                    div().debug_selector(|| "board-view-keyboard".into()).child(
                        Button::new("board-view-keyboard", "Keyboard")
                            .pressed(keyboard_active)
                            .variant(if keyboard_active {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .text_size(m.font_size_sm)
                            .px(m.space_3)
                            .tooltip("Physical layout from the definition")
                            .on_click(run(CommandId::ViewKeyboard, cx)),
                    ),
                )
                .child(
                    div().debug_selector(|| "board-view-matrix".into()).child(
                        Button::new("board-view-matrix", "Matrix")
                            .pressed(matrix_active)
                            .variant(if matrix_active {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .text_size(m.font_size_sm)
                            .px(m.space_3)
                            .tooltip("Electrical rows and columns, as stored in the .vil file")
                            .on_click(run(CommandId::ViewMatrix, cx)),
                    ),
                ),
        )
    };
    tail.when(!condensed, |d| {
        d.child(
            div().flex_none().child(
                Button::icon("theme", s.theme_icon, s.theme_label.clone())
                    .tooltip(s.theme_label.clone())
                    .on_click(run(s.theme_next, cx)),
            ),
        )
    })
    .when_some(vim_badge, |d, badge| {
        let title = if badge == "VISUAL" {
            "Vim visual mode: motions grow the selection. Esc leaves."
        } else {
            "Vim: waiting for the next key. Esc cancels."
        };
        d.child(
            div()
                .id("vim-badge")
                .debug_selector(|| "vim-badge".into())
                .flex_none()
                .px(m.space_2)
                .rounded(m.radius_control)
                .bg(c.control)
                .text_size(m.font_size_sm)
                .text_color(c.text_muted)
                .tooltip(Tooltip::text(title))
                .child(badge),
        )
    })
    .child(
        div()
            .id("changes")
            .role(Role::Button)
            .aria_label(s.count_text.clone())
            .ml(px(5.))
            .flex_none()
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
            .focus_visible(move |st| focus_ring(st, c.focus_ring))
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
                        c.text_muted
                    }),
            )
            .child(Label::new(changes_label)),
    )
    .child(
        div()
            .flex_none()
            .debug_selector(|| "save".into())
            .child(save_btn),
    )
}
