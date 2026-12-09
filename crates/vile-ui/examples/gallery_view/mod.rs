//! The gallery view, shared by the `gallery` example and `tests/visual.rs`.
#![allow(dead_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement, MouseButton,
    ParentElement, Pixels, Render, SharedString, Styled, Window, canvas, div, hsla, point,
    prelude::*, px,
};
use vile_ui::actions::KeyHint;
use vile_ui::controls::{
    Axis, Button, ButtonVariant, Chip, Disclosure, Icon, IconElement, Label, ResizeHandle,
    ResizeLimit, Segmented, Switch,
};
use vile_ui::list::{Columns, RowKind, VirtualGrid, VirtualList};
use vile_ui::overlay::{ContextMenu, MenuItem, OverlaySpec, OverlayStack};
use vile_ui::palette::{ArgSpec, PaletteItem, PaletteProvider, PaletteTexts, open_palette};
use vile_ui::progress::{Countdown, ProgressBar, ProgressStyle, Step, StepList, StepState};
use vile_ui::text_input::TextInput;
use vile_ui::theme::{
    ActiveTheme, Appearance, Metrics, SYSTEM_UI_FONT, Theme, ThemeColors, ThemeMode,
};
use vile_ui::toast::{Toast, ToastData};

/// A gallery section. The visual test renders one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Buttons,
    Icons,
    Controls,
    Panes,
    TextInputs,
    Lists,
    Progress,
    Toast,
    Overlays,
}

impl Section {
    pub const ALL: &'static [Section] = &[
        Section::Buttons,
        Section::Icons,
        Section::Controls,
        Section::Panes,
        Section::TextInputs,
        Section::Lists,
        Section::Progress,
        Section::Toast,
        Section::Overlays,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Section::Buttons => "buttons",
            Section::Icons => "icons",
            Section::Controls => "controls",
            Section::Panes => "panes",
            Section::TextInputs => "text-inputs",
            Section::Lists => "lists",
            Section::Progress => "progress",
            Section::Toast => "toast",
            Section::Overlays => "overlays",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Section::Buttons => "Buttons",
            Section::Icons => "Icons and labels",
            Section::Controls => "Switch, segmented, chip, disclosure",
            Section::Panes => "Resize handle",
            Section::TextInputs => "Text input",
            Section::Lists => "Virtual list and grid",
            Section::Progress => "Progress",
            Section::Toast => "Toast",
            Section::Overlays => "Overlays",
        }
    }
}

/// An overlay the gallery can open (the visual test opens them by code).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayDemo {
    Sheet,
    Dialog,
    Popover,
    Menu,
    Palette,
}

impl OverlayDemo {
    pub const ALL: &'static [OverlayDemo] = &[
        OverlayDemo::Sheet,
        OverlayDemo::Dialog,
        OverlayDemo::Popover,
        OverlayDemo::Menu,
        OverlayDemo::Palette,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            OverlayDemo::Sheet => "overlay-sheet",
            OverlayDemo::Dialog => "overlay-dialog",
            OverlayDemo::Popover => "overlay-popover",
            OverlayDemo::Menu => "overlay-menu",
            OverlayDemo::Palette => "overlay-palette",
        }
    }
}

fn colors(dark: bool) -> ThemeColors {
    let g = |l: f32| hsla(0.62, 0.08, l, 1.);
    let key = |h: f32| {
        if dark {
            hsla(h, 0.35, 0.3, 1.)
        } else {
            hsla(h, 0.55, 0.85, 1.)
        }
    };
    let (bg, surface, raised, sunken, control, hover, border, strong, text, muted, faint) = if dark
    {
        (
            g(0.11),
            g(0.14),
            g(0.17),
            g(0.08),
            g(0.2),
            g(0.25),
            g(0.22),
            g(0.34),
            g(0.9),
            g(0.65),
            g(0.5),
        )
    } else {
        (
            g(0.97),
            g(1.),
            g(0.94),
            g(0.92),
            g(0.96),
            g(0.9),
            g(0.88),
            g(0.72),
            g(0.12),
            g(0.4),
            g(0.55),
        )
    };
    let accent = hsla(0.58, 0.8, if dark { 0.65 } else { 0.45 }, 1.);
    ThemeColors {
        background: bg,
        surface,
        surface_raised: raised,
        surface_sunken: sunken,
        control,
        control_hover: hover,
        border,
        border_strong: strong,
        text,
        text_muted: muted,
        text_faint: faint,
        accent,
        accent_text: if dark { g(0.08) } else { g(1.) },
        focus_ring: accent,
        selection: accent.alpha(0.22),
        selection_hover: accent.alpha(0.32),
        danger: hsla(0.0, 0.7, 0.55, 1.),
        warning: hsla(0.1, 0.8, 0.5, 1.),
        success: hsla(0.38, 0.6, 0.45, 1.),
        scrim: hsla(0., 0., 0., 0.4),
        tooltip_bg: g(if dark { 0.3 } else { 0.15 }),
        tooltip_text: g(0.95),
        key_basic: key(0.6),
        key_modifier: key(0.1),
        key_mods: key(0.15),
        key_mod_tap: key(0.2),
        key_layer_tap: key(0.3),
        key_layer_mod: key(0.35),
        key_layer: key(0.4),
        key_one_shot_mod: key(0.5),
        key_tap_dance: key(0.7),
        key_macro: key(0.8),
        key_user: key(0.9),
        key_mouse: key(0.05),
        key_media: key(0.55),
        key_no: g(0.5),
        key_trns: g(0.6),
        key_other: g(0.7),
        key_text: text,
        key_border: strong,
        changed_marker: hsla(0.1, 0.8, 0.5, 1.),
    }
}

fn build(dark: bool) -> Theme {
    Theme {
        colors: colors(dark),
        metrics: Metrics::default(),
        ui_font: SYSTEM_UI_FONT.into(),
        appearance: if dark {
            Appearance::Dark
        } else {
            Appearance::Light
        },
    }
}

/// The gallery's own light and dark themes.
pub fn themes() -> (Theme, Theme) {
    (build(false), build(true))
}

const LONG_PATH: &str = "/Users/someone/Library/Application Support/vile/backups/very-long-keyboard-name-without-any-break/2026-12-09T10-11-12Z/layout-with-a-really-long-file-name-that-never-wraps.vil";

struct FakeProvider;

impl PaletteProvider for FakeProvider {
    fn items(&self, query: &str, _: &App) -> Vec<PaletteItem> {
        let all = vec![
            PaletteItem::new("save", "Save changes").hint(["cmd-s"]),
            PaletteItem::new("undo", "Undo").hint(["cmd-z"]),
            PaletteItem::new("write", "Write to keyboard").disabled("No keyboard is connected"),
            PaletteItem::new("goto", "Go to layer").needs_arg(ArgSpec::new(
                "Layer number",
                "0-9",
                |s| {
                    s.trim()
                        .parse::<u8>()
                        .map(|n| n.to_string())
                        .map_err(|_| SharedString::from("Not a number"))
                },
            )),
            PaletteItem::new("theme", "Toggle theme"),
        ];
        let q = query.to_lowercase();
        all.into_iter()
            .filter(|i| i.label.to_lowercase().contains(&q))
            .collect()
    }

    fn run(&mut self, _: &SharedString, _: Option<String>, _: &mut Window, _: &mut App) {}
}

pub struct Gallery {
    only: Option<Section>,
    stack: OverlayStack,
    switch_on: bool,
    segmented: usize,
    chips: Vec<SharedString>,
    disclosure: bool,
    pane: f32,
    input_plain: Entity<TextInput>,
    input_max: Entity<TextInput>,
    list: Entity<VirtualList>,
    grid: Entity<VirtualGrid>,
    toast: bool,
    trigger: Rc<Cell<Bounds<Pixels>>>,
    fallback: FocusHandle,
}

impl Gallery {
    /// `only`: render one section (the visual test), or all (the example).
    pub fn new(only: Option<Section>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let selected = Rc::new(Cell::new(3usize));
        let sel_read = selected.clone();
        let list = cx.new(|cx| {
            VirtualList::new(
                "gallery-list",
                |ix, _, cx| {
                    let c = cx.theme().colors.clone();
                    if ix % 50 == 0 {
                        Label::new(format!("Group {}", ix / 50))
                            .color(c.text_muted)
                            .into_any_element()
                    } else {
                        div()
                            .px(px(8.))
                            .child(Label::new(format!("Row {ix}")))
                            .into_any_element()
                    }
                },
                cx,
            )
            .count(200)
            .kind(|ix| {
                if ix % 50 == 0 {
                    RowKind::Heading
                } else {
                    RowKind::Item
                }
            })
            .is_disabled(|ix| ix % 7 == 0)
            .is_selected(move |ix| sel_read.get() == ix)
            .on_select(move |ix, _, window, _| {
                selected.set(ix);
                window.refresh();
            })
        });
        let grid = cx.new(|cx| {
            VirtualGrid::new(
                "gallery-grid",
                |ix, _, cx| {
                    let c = cx.theme().colors.clone();
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .bg(c.surface_raised)
                        .border_1()
                        .border_color(c.border)
                        .child(format!("{ix}"))
                        .into_any_element()
                },
                cx,
            )
            .count(200)
            .row_height(px(48.))
            .columns(Columns::MinWidth(px(64.)))
            .gap(px(6.))
        });
        Self {
            only,
            stack: OverlayStack::new(),
            switch_on: true,
            segmented: 1,
            chips: ["alpha", "beta", "gamma"].map(SharedString::from).to_vec(),
            disclosure: true,
            pane: 220.,
            input_plain: cx.new(|cx| TextInput::new("Type here", cx).label("Plain input")),
            input_max: cx.new(|cx| {
                TextInput::new("Max 8 characters", cx)
                    .max_len(8)
                    .initial_text("12345678")
                    .label("Limited input")
            }),
            list,
            grid,
            toast: true,
            trigger: Rc::default(),
            fallback: cx.focus_handle(),
        }
    }

    /// Opens an overlay demo on this gallery's stack.
    pub fn open(&mut self, demo: OverlayDemo, window: &mut Window, cx: &mut Context<Self>) {
        let stack = self.stack.clone();
        let fallback = self.fallback.clone();
        match demo {
            OverlayDemo::Sheet => {
                let host = stack.clone();
                let spec = OverlaySpec::sheet(move |_, cx| {
                    let c = cx.theme().colors.clone();
                    let host = host.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .p(px(16.))
                        .child(Label::new("Sheet with a long unbroken path"))
                        .child(div().text_color(c.text_muted).child(LONG_PATH))
                        .children((0..50).map(|i| {
                            div()
                                .py(px(4.))
                                .border_b_1()
                                .border_color(c.border)
                                .child(format!("Sheet row {i}"))
                        }))
                        .child(Button::new("sheet-close", "Close").on_click(
                            move |_, window, cx| {
                                host.close_top(window, cx);
                            },
                        ))
                        .into_any_element()
                })
                .close_on_scrim(true)
                .fallback_focus(fallback);
                stack.push(spec, window, cx);
            }
            OverlayDemo::Dialog => {
                let host = stack.clone();
                let spec = OverlaySpec::dialog(move |_, _| {
                    let host = host.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .p(px(16.))
                        .child("Discard unsaved changes?")
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(
                                    Button::new("dialog-ok", "Discard")
                                        .variant(ButtonVariant::Primary),
                                )
                                .child(Button::new("dialog-cancel", "Cancel").on_click(
                                    move |_, window, cx| {
                                        host.close_top(window, cx);
                                    },
                                )),
                        )
                        .into_any_element()
                })
                .close_on_scrim(true)
                .fallback_focus(fallback);
                stack.push(spec, window, cx);
            }
            OverlayDemo::Popover => {
                let spec = OverlaySpec::popover(self.trigger.get(), |_, cx| {
                    let c = cx.theme().colors.clone();
                    div()
                        .p(px(12.))
                        .w(px(220.))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child("Popover content")
                        .child(
                            div()
                                .text_color(c.text_muted)
                                .child("Anchored to its trigger."),
                        )
                        .into_any_element()
                })
                .fallback_focus(fallback);
                stack.push(spec, window, cx);
            }
            OverlayDemo::Menu => {
                let menu = ContextMenu::new()
                    .item(
                        MenuItem::new("Copy", |_, _| {})
                            .hint(|| KeyHint::new(["cmd-c"]).into_any_element()),
                    )
                    .item(
                        MenuItem::new("Paste", |_, _| {})
                            .hint(|| KeyHint::new(["cmd-v"]).into_any_element()),
                    )
                    .separator()
                    .item(MenuItem::new("Delete", |_, _| {}).disabled("Nothing is selected"));
                let spec = OverlaySpec::context_menu(point(px(300.), px(200.)), menu)
                    .fallback_focus(fallback);
                stack.push(spec, window, cx);
            }
            OverlayDemo::Palette => {
                let texts = PaletteTexts {
                    label: "Command palette".into(),
                    input_label: "Search commands".into(),
                    placeholder: "Search commands".into(),
                    empty: "No matching command".into(),
                    footer: "Enter runs the command".into(),
                    footer_keys: Some(vec!["enter".into()]),
                };
                open_palette(&stack, FakeProvider, texts, window, cx);
            }
        }
        cx.notify();
    }
}

impl Focusable for Gallery {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.fallback.clone()
    }
}

fn heading(text: &'static str, cx: &App) -> impl IntoElement {
    let c = &cx.theme().colors;
    div()
        .mt(px(24.))
        .pb(px(6.))
        .border_b_1()
        .border_color(c.border)
        .text_size(px(16.))
        .text_color(c.text)
        .child(text)
}

fn row() -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(10.))
}

fn caption(text: &'static str, cx: &App) -> impl IntoElement {
    div()
        .text_size(px(11.))
        .text_color(cx.theme().colors.text_muted)
        .child(text)
}

impl Gallery {
    fn buttons(&self, cx: &App) -> AnyElement {
        let hint = || KeyHint::new(["cmd-s"]);
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(Section::Buttons.title(), cx))
            .child(
                row()
                    .child(Button::new("b-primary", "Primary").variant(ButtonVariant::Primary))
                    .child(Button::new("b-secondary", "Secondary"))
                    .child(Button::new("b-ghost", "Ghost").variant(ButtonVariant::Ghost))
                    .child(
                        Button::new("b-lead", "Leading icon")
                            .leading_icon(Icon::Plus)
                            .tooltip("A tooltip"),
                    )
                    .child(
                        Button::new("b-hint", "Save")
                            .variant(ButtonVariant::Primary)
                            .key_hint(hint()),
                    ),
            )
            .child(caption("Disabled, with a reason tooltip on hover", cx))
            .child(
                row()
                    .child(
                        Button::new("d-primary", "Primary")
                            .variant(ButtonVariant::Primary)
                            .disabled("Reason: nothing to save"),
                    )
                    .child(Button::new("d-secondary", "Secondary").disabled("Reason: locked"))
                    .child(
                        Button::new("d-ghost", "Ghost")
                            .variant(ButtonVariant::Ghost)
                            .disabled("Reason: offline"),
                    ),
            )
            .child(caption("Icon buttons", cx))
            .child(
                row()
                    .child(Button::icon("i-plus", Icon::Plus, "Add").tooltip("Add"))
                    .child(Button::icon("i-search", Icon::Search, "Search"))
                    .child(
                        Button::icon("i-sun", Icon::Sun, "Light").disabled("Reason: forced theme"),
                    ),
            )
            .child(caption("Key hints", cx))
            .child(
                row()
                    .child(KeyHint::new(["cmd-shift-s"]))
                    .child(KeyHint::new(["ctrl-k", "ctrl-s"]).mac(false))
                    .child(KeyHint::new(["enter"])),
            )
            .into_any_element()
    }

    fn icons(&self, cx: &App) -> AnyElement {
        let c = cx.theme().colors.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(Section::Icons.title(), cx))
            .child(row().gap(px(18.)).children(Icon::ALL.iter().map(|icon| {
                div()
                    .w(px(72.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .child(IconElement::new(*icon).size(px(24.)))
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(c.text_muted)
                            .child(icon.name()),
                    )
            })))
            .child(caption("Labels truncate with an ellipsis", cx))
            .child(
                div()
                    .w(px(180.))
                    .p(px(6.))
                    .border_1()
                    .border_color(c.border)
                    .child(Label::new("A label that is much too long for its box")),
            )
            .child(
                div()
                    .w(px(260.))
                    .p(px(6.))
                    .border_1()
                    .border_color(c.border)
                    .child(Label::new(LONG_PATH)),
            )
            .into_any_element()
    }

    fn controls(&self, me: &Entity<Self>, cx: &App) -> AnyElement {
        let c = cx.theme().colors.clone();
        let (m1, m2, m3, m4, m5) = (me.clone(), me.clone(), me.clone(), me.clone(), me.clone());
        let chips = self.chips.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(Section::Controls.title(), cx))
            .child(
                row()
                    .gap(px(24.))
                    .child(Switch::new("sw-on", "Switch", self.switch_on).on_toggle(
                        move |on, _, cx| {
                            m1.update(cx, |t, cx| {
                                t.switch_on = on;
                                cx.notify();
                            });
                        },
                    ))
                    .child(Switch::new("sw-off", "Off switch", false))
                    .child(
                        Switch::new("sw-dis", "Disabled switch", true)
                            .disabled("Reason: managed by policy"),
                    ),
            )
            .child(
                Segmented::new(
                    "seg",
                    ["One", "Two", "Three"]
                        .map(|s| (SharedString::from(s), SharedString::from(s)))
                        .to_vec(),
                    self.segmented,
                )
                .aria_label("Segmented demo")
                .on_select(move |ix, _, cx| {
                    m2.update(cx, |t, cx| {
                        t.segmented = ix;
                        cx.notify();
                    });
                }),
            )
            .child(
                row()
                    .children(chips.iter().enumerate().map(|(i, label)| {
                        let me = m3.clone();
                        let tints = [c.accent, c.success, c.warning];
                        Chip::new(format!("chip-{label}"), label.clone())
                            .tint(tints[i % 3])
                            .removable(format!("Remove {label}"), move |_, cx| {
                                me.update(cx, |t, cx| {
                                    t.chips.remove(i.min(t.chips.len().saturating_sub(1)));
                                    cx.notify();
                                });
                            })
                    }))
                    .child(Chip::new("chip-plain", "Plain chip")),
            )
            .child(
                Disclosure::new("disc", "Disclosure", self.disclosure).on_toggle(
                    move |open, _, cx| {
                        m4.update(cx, |t, cx| {
                            t.disclosure = open;
                            cx.notify();
                        });
                    },
                ),
            )
            .children(
                self.disclosure
                    .then(|| div().pl(px(24.)).child("Disclosed content")),
            )
            .child(
                Button::new("reset-chips", "Reset chips").on_click(move |_, _, cx| {
                    m5.update(cx, |t, cx| {
                        t.chips = ["alpha", "beta", "gamma"].map(SharedString::from).to_vec();
                        cx.notify();
                    });
                }),
            )
            .into_any_element()
    }

    fn panes(&self, me: &Entity<Self>, cx: &App) -> AnyElement {
        let c = cx.theme().colors.clone();
        let (m1, m2, m3) = (me.clone(), me.clone(), me.clone());
        let pane = |label: &'static str| {
            div()
                .size_full()
                .p(px(8.))
                .bg(c.surface_sunken)
                .child(label)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(Section::Panes.title(), cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .h(px(120.))
                    .border_1()
                    .border_color(c.border)
                    .child(div().w(px(self.pane)).h_full().child(pane("Left pane")))
                    .child(
                        ResizeHandle::new("gallery-resize", Axis::Vertical, "Resize panes")
                            .on_drag(move |d, _, cx| {
                                m1.update(cx, |t, cx| {
                                    t.pane = (t.pane + d).clamp(80., 600.);
                                    cx.notify();
                                });
                            })
                            .on_reset(move |_, cx| {
                                m2.update(cx, |t, cx| {
                                    t.pane = 220.;
                                    cx.notify();
                                });
                            })
                            .on_limit(move |lim, _, cx| {
                                m3.update(cx, |t, cx| {
                                    t.pane = match lim {
                                        ResizeLimit::Min => 80.,
                                        ResizeLimit::Max => 600.,
                                    };
                                    cx.notify();
                                });
                            }),
                    )
                    .child(div().flex_1().h_full().child(pane("Right pane"))),
            )
            .into_any_element()
    }

    fn text_inputs(&self, cx: &App) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(Section::TextInputs.title(), cx))
            .child(div().w(px(320.)).child(self.input_plain.clone()))
            .child(div().w(px(320.)).child(self.input_max.clone()))
            .into_any_element()
    }

    fn lists(&self, cx: &App) -> AnyElement {
        let c = cx.theme().colors.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(Section::Lists.title(), cx))
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .child(
                        div()
                            .w(px(300.))
                            .h(px(260.))
                            .border_1()
                            .border_color(c.border)
                            .child(self.list.clone()),
                    )
                    .child(
                        div()
                            .w(px(420.))
                            .h(px(260.))
                            .border_1()
                            .border_color(c.border)
                            .child(self.grid.clone()),
                    ),
            )
            .into_any_element()
    }

    fn progress(&self, cx: &App) -> AnyElement {
        let c = cx.theme().colors.clone();
        let style = ProgressStyle {
            track: c.surface_sunken,
            fill: c.accent,
            text: c.text,
            muted: c.text_muted,
            alert: c.danger,
        };
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(Section::Progress.title(), cx))
            .child(
                div()
                    .w(px(360.))
                    .child(ProgressBar::new(0.42).label("Writing 42%").style(style)),
            )
            .child(
                div().w(px(360.)).child(
                    StepList::new(vec![
                        Step::new("Prepare", StepState::Done),
                        Step::new("Erase", StepState::Running).detail("Block 3 of 8"),
                        Step::new("Write", StepState::Pending),
                        Step::new("Verify", StepState::Failed).detail("Mismatch"),
                    ])
                    .style(style),
                ),
            )
            .child(
                div()
                    .w(px(360.))
                    .child(Countdown::new(Duration::from_secs(95), "Reverting in").style(style)),
            )
            .into_any_element()
    }

    fn toast(&self, me: &Entity<Self>, cx: &App) -> AnyElement {
        let (m1, m2) = (me.clone(), me.clone());
        let data = ToastData::new("Layout saved", "Dismiss message")
            .detail("Backup written next to the file")
            .action("Undo", |_, _| {});
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(Section::Toast.title(), cx))
            .child(
                Button::new("toast-show", "Show toast").on_click(move |_, _, cx| {
                    m1.update(cx, |t, cx| {
                        t.toast = true;
                        cx.notify();
                    });
                }),
            )
            .child(
                Toast::new("gallery-toast", data)
                    .visible(self.toast)
                    .on_dismiss(move |_, _, cx| {
                        m2.update(cx, |t, cx| {
                            t.toast = false;
                            cx.notify();
                        });
                    }),
            )
            .into_any_element()
    }

    fn overlays(&self, me: &Entity<Self>, cx: &App) -> AnyElement {
        let button = |id: &'static str, label: &'static str, demo: OverlayDemo| {
            let me = me.clone();
            Button::new(id, label).on_click(move |_, window, cx| {
                me.update(cx, |t, cx| t.open(demo, window, cx));
            })
        };
        let cell = self.trigger.clone();
        let popover = div()
            .relative()
            .child(button("open-popover", "Popover", OverlayDemo::Popover))
            .child(
                canvas(move |bounds, _, _| cell.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            );
        let me2 = me.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(Section::Overlays.title(), cx))
            .child(
                row()
                    .child(button("open-sheet", "Sheet", OverlayDemo::Sheet))
                    .child(button("open-dialog", "Dialog", OverlayDemo::Dialog))
                    .child(popover)
                    .child(button("open-menu", "Context menu", OverlayDemo::Menu))
                    .child(button("open-palette", "Palette", OverlayDemo::Palette)),
            )
            .child(
                div()
                    .h(px(60.))
                    .w(px(320.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(cx.theme().colors.border_strong)
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        let at = e.position;
                        me2.update(cx, |t, cx| {
                            let menu = ContextMenu::new()
                                .item(MenuItem::new("Inspect", |_, _| {}))
                                .item(MenuItem::new("Copy", |_, _| {}));
                            t.stack
                                .push(OverlaySpec::context_menu(at, menu), window, cx);
                        });
                    })
                    .child("Right-click here for a context menu"),
            )
            .into_any_element()
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let c = theme.colors.clone();
        let me = cx.entity();
        let mode_ix = match vile_ui::theme::mode(cx) {
            ThemeMode::Light => 0,
            ThemeMode::Dark => 1,
            ThemeMode::System => 2,
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(8.))
            .bg(c.surface_raised)
            .border_b_1()
            .border_color(c.border)
            .child(div().text_size(px(16.)).child("vile-ui gallery"))
            .child(
                Segmented::new(
                    "theme-mode",
                    [("Light", "light"), ("Dark", "dark"), ("System", "system")]
                        .map(|(a, b)| (SharedString::from(a), SharedString::from(b)))
                        .to_vec(),
                    mode_ix,
                )
                .aria_label("Theme")
                .on_select(|ix, _, cx| {
                    let mode = [ThemeMode::Light, ThemeMode::Dark, ThemeMode::System][ix];
                    vile_ui::theme::set_mode(cx, mode);
                }),
            );
        let wants = |s: Section| self.only.is_none() || self.only == Some(s);
        let mut page = div()
            .id("gallery-page")
            .flex_1()
            .overflow_y_scroll()
            .px(px(24.))
            .pb(px(48.))
            .flex()
            .flex_col();
        if wants(Section::Buttons) {
            page = page.child(self.buttons(cx));
        }
        if wants(Section::Icons) {
            page = page.child(self.icons(cx));
        }
        if wants(Section::Controls) {
            page = page.child(self.controls(&me, cx));
        }
        if wants(Section::Panes) {
            page = page.child(self.panes(&me, cx));
        }
        if wants(Section::TextInputs) {
            page = page.child(self.text_inputs(cx));
        }
        if wants(Section::Lists) {
            page = page.child(self.lists(cx));
        }
        if wants(Section::Progress) {
            page = page.child(self.progress(cx));
        }
        if wants(Section::Toast) {
            page = page.child(self.toast(&me, cx));
        }
        if wants(Section::Overlays) {
            page = page.child(self.overlays(&me, cx));
        }
        div()
            .id("gallery-root")
            .track_focus(&self.fallback)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family(theme.ui_font.clone())
            .text_size(theme.metrics.font_size_base)
            .text_color(c.text)
            .bg(c.background)
            .child(header)
            .child(page)
            .child(self.stack.render(window, cx))
    }
}

/// Renders every section and overlay in light and dark to PNGs in `dir`.
///
/// `VisualTestAppContext` needs the macOS main thread, and libtest runs tests on a spawned
/// thread. So this runs from the example's `main` (`gallery --screenshots <dir>`), and
/// `tests/visual.rs` starts that process.
#[cfg(target_os = "macos")]
pub fn write_screenshots(dir: &std::path::Path) {
    use gpui::{AnyWindowHandle, AppContext as _, VisualTestAppContext, size};
    use std::sync::Arc;

    fn shoot(
        cx: &mut VisualTestAppContext,
        only: Option<Section>,
        demo: Option<OverlayDemo>,
        path: std::path::PathBuf,
    ) {
        let window = cx
            .open_offscreen_window(size(px(1200.), px(900.)), |window, cx| {
                cx.new(|cx| Gallery::new(only, window, cx))
            })
            .expect("open window");
        let any: AnyWindowHandle = window.into();
        cx.run_until_parked();
        // The first capture lays the page out, so the popover trigger has bounds.
        cx.capture_screenshot(any).expect("layout capture");
        if let Some(demo) = demo {
            let view: Entity<Gallery> = window.root(cx).expect("root view");
            cx.update_window(any, |_, window, cx| {
                view.update(cx, |g, cx| g.open(demo, window, cx));
            })
            .expect("open overlay");
            cx.run_until_parked();
        }
        let image = cx.capture_screenshot(any).expect("capture");
        image.save(&path).expect("write png");
        println!("wrote {}", path.display());
        cx.update_window(any, |_, window, _| window.remove_window())
            .expect("close window");
        cx.run_until_parked();
    }

    std::fs::create_dir_all(dir).expect("create output dir");
    let platform = gpui_platform::current_platform(false);
    let mut cx =
        VisualTestAppContext::with_asset_source(platform, Arc::new(vile_ui::controls::Assets));
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = themes();
        vile_ui::theme::init(cx, light, dark, ThemeMode::Light);
    });
    for (mode, name) in [(ThemeMode::Light, "light"), (ThemeMode::Dark, "dark")] {
        cx.update(|cx| vile_ui::theme::set_mode(cx, mode));
        for section in Section::ALL {
            shoot(
                &mut cx,
                Some(*section),
                None,
                dir.join(format!("{}-{name}.png", section.slug())),
            );
        }
        for demo in OverlayDemo::ALL {
            shoot(
                &mut cx,
                Some(Section::Overlays),
                Some(*demo),
                dir.join(format!("{}-{name}.png", demo.slug())),
            );
        }
    }
}
