//! Feature workspaces (`Panel::Combos`, `Macros`, `TapDances`, `KeyOverrides`, `AltRepeat`):
//! two-column slot list on the left, dedicated slot editor on the right.

pub mod alt_repeat;
pub mod combo;
pub mod field;
pub mod key_override;
pub mod macro_editor;
pub mod mini_board;
pub mod slot_list;
pub mod slot_uses;
pub mod tap_dance;

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, Role, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, div,
    prelude::*, px,
};
use vile_app_core::app::{Command, ToastAction};
use vile_app_core::changes::{SlotSection, changed_slots};
use vile_app_core::modes::Panel;
use vile_app_core::registry::platform_of;
use vile_app_core::slot_menu::{SlotMenuId, duplicate_targets, nouns, paste_targets};
use vile_app_core::slots::{
    SlotKind, alt_repeat_set, alt_repeat_text, combo_set, combo_text, current_labels, enabled_of,
    first_use_jump, flat, key_override_set, key_override_text, macro_set, macro_text,
    tap_dance_set, tap_dance_text, uses_of, uses_phrase,
};
use vile_session::dto::{ClipboardDto, OpDto, ViewModel};
use vile_ui::controls::TrackedLabel;
use vile_ui::overlay::OverlaySpec;
use vile_ui::theme::ActiveTheme;

use super::inspector::{InspectorView, feature_inspector_width};
use super::picker;
use super::shell::APP_MAX_WIDTH;
use super::{AppState, Shell};
use crate::startup::PLATFORM;
use slot_list::{FeatureSlotList, SlotItem, SlotListHooks};

/// Workspace panels in display order matching `Workspace2..Workspace6`.
pub const PANELS: [Panel; 5] = [
    Panel::Combos,
    Panel::Macros,
    Panel::TapDances,
    Panel::KeyOverrides,
    Panel::AltRepeat,
];

fn panel_meta(panel: Panel) -> (SlotKind, SlotSection, &'static str, &'static str) {
    match panel {
        Panel::Combos => (
            SlotKind::Combo,
            SlotSection::Combo,
            "Combos",
            "Press several keys together to send a different key.",
        ),
        Panel::Macros => (
            SlotKind::Macro,
            SlotSection::Macro,
            "Macros",
            "Send a sequence of keys or text from one key.",
        ),
        Panel::TapDances => (
            SlotKind::TapDance,
            SlotSection::TapDance,
            "Tap dances",
            "Give one key different actions for tap, hold and double tap.",
        ),
        Panel::KeyOverrides => (
            SlotKind::KeyOverride,
            SlotSection::KeyOverride,
            "Key overrides",
            "Replace a key when it's pressed with certain modifiers.",
        ),
        Panel::AltRepeat => (
            SlotKind::AltRepeat,
            SlotSection::AltRepeatKey,
            "Alt repeat",
            "Choose what the Alt Repeat key sends after each key.",
        ),
    }
}

/// Builds the list of [`SlotItem`] summaries for `panel`.
pub fn build_slot_items(panel: Panel, view: Option<&ViewModel>) -> Vec<SlotItem> {
    let Some(view) = view else {
        return Vec::new();
    };
    let (_, section, _, _) = panel_meta(panel);
    let changed = changed_slots(Some(view));
    let dirty_indices = changed.get(&section);
    let label = current_labels(Some(view));

    match panel {
        Panel::Combos => view
            .combos
            .iter()
            .map(|c| {
                let name = view.names.combos.get(&c.index).map(String::as_str);
                SlotItem {
                    index: c.index,
                    title: flat(&combo_text(c, &label, name)),
                    empty: !combo_set(c),
                    disabled: false,
                    changed: dirty_indices.is_some_and(|s| s.contains(&c.index)),
                }
            })
            .collect(),
        Panel::Macros => view
            .macros
            .iter()
            .map(|m| {
                let name = view.names.macros.get(&m.index).map(String::as_str);
                SlotItem {
                    index: m.index,
                    title: flat(&macro_text(m, &label, name)),
                    empty: !macro_set(m),
                    disabled: false,
                    changed: dirty_indices.is_some_and(|s| s.contains(&m.index)),
                }
            })
            .collect(),
        Panel::TapDances => view
            .tap_dances
            .iter()
            .map(|td| SlotItem {
                index: td.index,
                title: flat(&tap_dance_text(td, &label, true)),
                empty: !tap_dance_set(td),
                disabled: false,
                changed: dirty_indices.is_some_and(|s| s.contains(&td.index)),
            })
            .collect(),
        Panel::KeyOverrides => view
            .key_overrides
            .iter()
            .map(|ko| SlotItem {
                index: ko.index,
                title: flat(&key_override_text(ko, &label)),
                empty: !key_override_set(ko),
                disabled: !enabled_of(SlotKind::KeyOverride, ko.options).unwrap_or(true),
                changed: dirty_indices.is_some_and(|s| s.contains(&ko.index)),
            })
            .collect(),
        Panel::AltRepeat => view
            .alt_repeat_keys
            .iter()
            .map(|ar| SlotItem {
                index: ar.index,
                title: flat(&alt_repeat_text(ar, &label)),
                empty: !alt_repeat_set(ar),
                disabled: !enabled_of(SlotKind::AltRepeat, ar.options).unwrap_or(true),
                changed: dirty_indices.is_some_and(|s| s.contains(&ar.index)),
            })
            .collect(),
    }
}

type SyncKey = (Panel, Option<u64>, usize, Option<ClipboardDto>, bool);

/// Hosts the active feature panel (`WorkspacesView`).
pub struct WorkspacesView {
    state: Entity<AppState>,
    shell: WeakEntity<Shell>,
    slots_focus: FocusHandle,
    editor_focus: FocusHandle,
    editor_placeholder_focus: FocusHandle,
    inspector: Entity<InspectorView>,
    field_focuses: HashMap<String, FocusHandle>,
    slot_lists: HashMap<Panel, Entity<FeatureSlotList>>,
    active_slots: HashMap<Panel, usize>,
    generation: u64,
    last_sync: Option<SyncKey>,
    macro_editor: Entity<macro_editor::MacroEditorView>,
    tap_dance_editor: Entity<tap_dance::TapDanceEditorView>,
    _observe: Subscription,
}

impl WorkspacesView {
    /// Creates the feature workspace container.
    pub fn new(
        state: Entity<AppState>,
        shell: WeakEntity<Shell>,
        slots_focus: FocusHandle,
        editor_focus: FocusHandle,
        inspector: Entity<InspectorView>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut slot_lists = HashMap::new();
        let mut active_slots = HashMap::new();
        let this_weak = cx.entity().downgrade();

        for panel in PANELS {
            let (kind, _, _, _) = panel_meta(panel);
            let st = state.clone();
            let sh = shell.clone();
            let wv = this_weak.clone();

            let hooks = SlotListHooks {
                on_select: {
                    let wv = wv.clone();
                    let sh = sh.clone();
                    Rc::new(move |index, creating_new, window, cx| {
                        let accepted = wv
                            .update(cx, |this, cx| {
                                if !this.select_from_list(panel, index, window, cx) {
                                    return false;
                                }
                                if creating_new && panel != Panel::Combos {
                                    this.focus_editor(window, cx);
                                }
                                true
                            })
                            .unwrap_or(false);
                        if !accepted {
                            return;
                        }
                        sh.update(cx, |s, cx| {
                            s.state.update(cx, |st, _| {
                                let ui = &mut st.model.ui;
                                ui.inspector_paths.clear();
                                ui.base_target = false;
                                ui.combo_editing = None;
                            });
                            if creating_new && panel == Panel::Combos {
                                s.dispatch(Command::ToggleTriggers(index), window, cx);
                            } else if creating_new
                                && let Some(path) = first_field_path(panel, index)
                            {
                                s.dispatch(Command::SelectField(path), window, cx);
                            } else {
                                s.after(Vec::new(), window, cx);
                            }
                        })
                        .ok();
                    })
                },
                on_enter: {
                    let wv = wv.clone();
                    Rc::new(move |index, window, cx| {
                        wv.update(cx, |this, cx| {
                            if this.select_from_list(panel, index, window, cx) {
                                this.focus_editor(window, cx);
                            }
                        })
                        .ok();
                    })
                },
                on_action: {
                    let st = st.clone();
                    let sh = sh.clone();
                    Rc::new(move |action, targets, window, cx| {
                        Self::run_slot_action(panel, action, &targets, &st, &sh, window, cx);
                    })
                },
                on_swap: {
                    let sh = sh.clone();
                    Rc::new(move |a, b, window, cx| {
                        let (kind, _, _, _) = panel_meta(panel);
                        let (singular, _) = nouns(kind);
                        sh.update(cx, |s, cx| {
                            s.apply_op(
                                OpDto::SwapFeatureSlots {
                                    kind: kind.id().into(),
                                    a,
                                    b,
                                },
                                &format!("Swapped {singular} {a} and {b}"),
                                window,
                                cx,
                            );
                        })
                        .ok();
                    })
                },
                on_copy_to: {
                    let sh = sh.clone();
                    Rc::new(move |from, to, window, cx| {
                        let (kind, _, _, _) = panel_meta(panel);
                        let (singular, _) = nouns(kind);
                        sh.update(cx, |s, cx| {
                            s.apply_op(
                                OpDto::CopyFeatureSlotsTo {
                                    kind: kind.id().into(),
                                    from,
                                    to: to.clone(),
                                },
                                &format!(
                                    "Copied {singular} to slot {}",
                                    to.first().copied().unwrap_or(0)
                                ),
                                window,
                                cx,
                            );
                        })
                        .ok();
                    })
                },
                on_blocked: {
                    let sh = sh.clone();
                    Rc::new(move |msg, window, cx| {
                        sh.update(cx, |s, cx| {
                            let fx = s
                                .state
                                .update(cx, |st, _| st.model.notify(msg, false, None, "", false));
                            s.run_effects(fx, window, cx);
                            s.sync_toast(window, cx);
                        })
                        .ok();
                    })
                },
                on_reason: {
                    let sh = sh.clone();
                    Rc::new(move |msg, window, cx| {
                        let text = msg.to_string();
                        sh.update(cx, |s, cx| {
                            let fx = s
                                .state
                                .update(cx, |st, _| st.model.notify(text, false, None, "", false));
                            s.run_effects(fx, window, cx);
                            s.sync_toast(window, cx);
                        })
                        .ok();
                    })
                },
                open_menu: {
                    let sh = sh.clone();
                    Rc::new(move |at, menu, fallback, window, cx| {
                        let fb = fallback.clone();
                        sh.update(cx, |s, cx| {
                            let spec = OverlaySpec::context_menu(at, menu).fallback_focus(fb);
                            s.overlays.push(spec, window, cx);
                        })
                        .ok();
                    })
                },
            };

            let list = cx.new(|cx| {
                FeatureSlotList::new(kind, platform_of(PLATFORM), slots_focus.clone(), hooks, cx)
            });
            slot_lists.insert(panel, list);
            active_slots.insert(panel, 0);
        }

        let macro_editor = {
            let (st, sh) = (state.clone(), shell.clone());
            cx.new(|cx| macro_editor::MacroEditorView::new(st, sh, cx))
        };
        let tap_dance_editor = {
            let (st, sh) = (state.clone(), shell.clone());
            cx.new(|cx| tap_dance::TapDanceEditorView::new(st, sh, cx))
        };

        let _observe = cx.observe(&state, |this, _, cx| {
            this.sync_from_model(cx);
        });

        let generation = state.read(cx).model.ui.generation;
        let mut view = Self {
            state,
            shell,
            slots_focus,
            editor_focus,
            editor_placeholder_focus: cx.focus_handle(),
            inspector,
            field_focuses: HashMap::new(),
            slot_lists,
            active_slots,
            generation,
            last_sync: None,
            macro_editor,
            tap_dance_editor,
            _observe,
        };
        view.sync_from_model(cx);
        view
    }

    /// Focus handle registered for `RegionId::Slots`.
    pub fn slots_focus(&self) -> FocusHandle {
        self.slots_focus.clone()
    }

    /// Focus handle registered for `RegionId::Editor`.
    pub fn editor_focus(&self) -> FocusHandle {
        self.editor_focus.clone()
    }

    /// Entry focus inside `RegionId::Slots` (active slot cell, else first slot).
    pub fn slots_entry_focus(&self, panel: Panel, cx: &App) -> Option<FocusHandle> {
        self.slot_lists
            .get(&panel)
            .and_then(|list| list.read(cx).entry_focus())
    }

    /// Ensures focus handles exist for every field path in `paths`.
    pub fn ensure_field_handles(&mut self, paths: &[String], cx: &mut Context<Self>) {
        for p in paths {
            self.field_focuses
                .entry(p.clone())
                .or_insert_with(|| cx.focus_handle());
        }
    }

    /// Entry focus inside `RegionId::Editor`.
    pub fn editor_entry_focus(&self, cx: &App) -> Option<FocusHandle> {
        let model = &self.state.read(cx).model;
        let panel = model.ui.panel;
        let idx = self.active_slot(panel);
        match panel {
            Panel::Macros => Some(self.macro_editor.read(cx).entry_focus()),
            Panel::TapDances => Some(self.tap_dance_editor.read(cx).entry_focus()),
            _ => first_field_path(panel, idx)
                .and_then(|path| self.field_focuses.get(&path))
                .or(Some(&self.editor_placeholder_focus))
                .cloned(),
        }
    }

    /// Macro editor child entity.
    pub fn macro_editor(&self) -> &Entity<macro_editor::MacroEditorView> {
        &self.macro_editor
    }

    /// Tap dance editor child entity.
    pub fn tap_dance_editor(&self) -> &Entity<tap_dance::TapDanceEditorView> {
        &self.tap_dance_editor
    }

    /// Moves focus into the current panel's editor.
    pub fn focus_editor(&self, window: &mut Window, cx: &mut App) {
        if let Some(h) = self.editor_entry_focus(cx) {
            window.focus(&h, cx);
        }
    }

    /// Selects and focuses slot `index` in `panel`.
    pub fn focus_slot(
        &mut self,
        panel: Panel,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_slot(panel, index, cx);
        self.sync_from_model(cx);
        if let Some(list) = self.slot_lists.get(&panel) {
            list.update(cx, |l, cx| {
                l.set_selected(index, cx);
                if let Some(h) = l.slot_focus(index) {
                    window.focus(h, cx);
                }
            });
        }
    }

    /// Selects every slot in the active panel's list.
    pub fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let panel = self.state.read(cx).model.ui.panel;
        if let Some(list) = self.slot_lists.get(&panel) {
            list.update(cx, |l, cx| l.select_all(window, cx));
        }
    }

    /// Active slot index for `panel`.
    pub fn active_slot(&self, panel: Panel) -> usize {
        self.active_slots.get(&panel).copied().unwrap_or(0)
    }

    /// Slot list entity for `panel`.
    pub fn slot_list(&self, panel: Panel) -> Option<&Entity<FeatureSlotList>> {
        self.slot_lists.get(&panel)
    }

    fn select_from_list(
        &mut self,
        panel: Panel,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if panel == Panel::Macros
            && !self
                .macro_editor
                .update(cx, |m, cx| m.select_slot(index, window, cx))
        {
            // List hooks run while the list is borrowed. Restore focus and selection afterward.
            cx.defer_in(window, move |this, window, cx| {
                this.focus_slot(panel, this.active_slot(panel), window, cx);
            });
            return false;
        }
        self.select_slot(panel, index, cx);
        true
    }

    fn select_slot(&mut self, panel: Panel, index: usize, cx: &mut Context<Self>) {
        self.active_slots.insert(panel, index);
        if matches!(
            panel,
            Panel::Combos | Panel::KeyOverrides | Panel::AltRepeat
        ) && let Some(path) = first_field_path(panel, index)
        {
            self.field_focuses
                .entry(path)
                .or_insert_with(|| cx.focus_handle());
        }
        if panel == Panel::TapDances {
            self.tap_dance_editor
                .update(cx, |t, cx| t.sync_from_model(index, cx));
        }
        self.last_sync = None;
        cx.notify();
    }

    fn sync_from_model(&mut self, cx: &mut Context<Self>) {
        let generation = self.state.read(cx).model.ui.generation;
        if self.generation != generation {
            self.generation = generation;
            self.last_sync = None;
            self.active_slots.values_mut().for_each(|index| *index = 0);
            for list in self.slot_lists.values() {
                list.update(cx, |l, cx| l.reset_selection(cx));
            }
            self.macro_editor
                .update(cx, |m, cx| m.sync_from_model(0, cx));
            self.tap_dance_editor
                .update(cx, |t, cx| t.sync_from_model(0, cx));
            cx.notify();
        }
        if !self.state.read(cx).model.ui.canvas_panel {
            return;
        }
        let revealed = self.state.update(cx, |st, _| {
            let panel = st.model.ui.panel;
            if panel == Panel::Macros {
                st.model.take_reveal_macro().map(|i| (panel, i))
            } else {
                st.model.take_reveal_slot(panel).map(|i| (panel, i))
            }
        });
        if let Some((panel, index)) = revealed {
            self.active_slots.insert(panel, index);
            self.last_sync = None;
        }

        let panel = self.state.read(cx).model.ui.panel;
        let selected_hint = if panel == Panel::Macros && self.macro_editor.read(cx).is_dirty() {
            self.macro_editor.read(cx).index()
        } else {
            self.active_slot(panel)
        };
        let key: SyncKey = {
            let model = &self.state.read(cx).model;
            (
                panel,
                model.view().map(|v| v.revision),
                selected_hint,
                model.view().and_then(|v| v.clipboard.clone()),
                model.has_drafts(),
            )
        };
        if self.last_sync.as_ref() == Some(&key) {
            return;
        }
        self.last_sync = Some(key.clone());

        let (_, _, _, clipboard, drafts) = key;
        let items = {
            let view = self.state.read(cx).model.view();
            build_slot_items(panel, view)
        };
        let selected = selected_hint.min(items.len().saturating_sub(1));
        self.active_slots.insert(panel, selected);
        if let Some(list) = self.slot_lists.get(&panel) {
            list.update(cx, |l, cx| {
                l.sync(items, selected, clipboard, drafts, cx);
            });
        }
        match panel {
            Panel::Macros => {
                self.macro_editor
                    .update(cx, |m, cx| m.sync_from_model(selected, cx));
            }
            Panel::TapDances => {
                self.tap_dance_editor
                    .update(cx, |t, cx| t.sync_from_model(selected, cx));
            }
            _ => {}
        }
        cx.notify();
    }

    fn run_slot_action(
        panel: Panel,
        action: SlotMenuId,
        targets: &[usize],
        state: &Entity<AppState>,
        shell: &WeakEntity<Shell>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if targets.is_empty() {
            return;
        }
        let (kind, _, _, _) = panel_meta(panel);
        let (singular, plural) = nouns(kind);
        let kind_id = kind.id().to_string();
        let target_label = if targets.len() == 1 {
            format!("{singular} {}", targets[0])
        } else {
            format!("{} {plural}", targets.len())
        };

        match action {
            SlotMenuId::Rename => {
                let Some(index) = targets.first().copied() else {
                    return;
                };
                let target_cmd = match panel {
                    Panel::Combos => Command::OpenRename {
                        kind: "combo",
                        index,
                    },
                    Panel::Macros => Command::OpenRename {
                        kind: "macro",
                        index,
                    },
                    _ => return,
                };
                shell
                    .update(cx, |s, cx| s.dispatch(target_cmd, window, cx))
                    .ok();
            }
            SlotMenuId::Copy => {
                shell
                    .update(cx, |s, cx| {
                        s.apply_op(
                            OpDto::CopyFeatureSlots {
                                kind: kind_id,
                                indices: targets.to_vec(),
                            },
                            &format!("Copied {target_label}"),
                            window,
                            cx,
                        );
                    })
                    .ok();
            }
            SlotMenuId::Cut | SlotMenuId::Clear => {
                let used_jump = {
                    let view = state.read(cx).model.view();
                    view.and_then(|v| {
                        targets.iter().find_map(|&idx| {
                            let uses = uses_of(Some(v), kind, idx);
                            if uses.is_empty() {
                                None
                            } else {
                                Some((idx, uses_phrase(&uses), first_use_jump(&uses)))
                            }
                        })
                    })
                };
                let verb = if action == SlotMenuId::Cut {
                    "Cut"
                } else {
                    "Cleared"
                };
                let op = if action == SlotMenuId::Cut {
                    OpDto::CutFeatureSlots {
                        kind: kind_id,
                        indices: targets.to_vec(),
                    }
                } else {
                    OpDto::ClearFeatureSlots {
                        kind: kind_id,
                        indices: targets.to_vec(),
                    }
                };
                shell
                    .update(cx, |s, cx| {
                        if s.apply_op(op, &format!("{verb} {target_label}"), window, cx)
                            && let Some((idx, phrase, Some(jump))) = used_jump
                        {
                            let fx = s.state.update(cx, |st, _| {
                                st.model.notify(
                                    format!("{verb} {singular} {idx} — still used by {phrase}"),
                                    false,
                                    Some(ToastAction::Jump {
                                        label: "Show".into(),
                                        jump,
                                    }),
                                    "",
                                    false,
                                )
                            });
                            s.run_effects(fx, window, cx);
                            s.sync_toast(window, cx);
                        }
                    })
                    .ok();
            }
            SlotMenuId::Paste => {
                let resolved = {
                    let view = state.read(cx).model.view();
                    let count = build_slot_items(panel, view).len();
                    let clip_count = view
                        .and_then(|v| v.clipboard.as_ref())
                        .map_or(0, |c| c.count);
                    paste_targets(clip_count, targets, count)
                };
                let Ok(indices) = resolved else {
                    return;
                };
                shell
                    .update(cx, |s, cx| {
                        s.apply_op(
                            OpDto::PasteFeatureSlots {
                                kind: kind_id,
                                indices,
                            },
                            &format!("Pasted {singular}"),
                            window,
                            cx,
                        );
                    })
                    .ok();
            }
            SlotMenuId::Duplicate => {
                let (from, to) = {
                    let list_items = build_slot_items(panel, state.read(cx).model.view());
                    let cells: Vec<_> = list_items
                        .iter()
                        .map(|it| vile_app_core::slot_menu::SlotCell {
                            index: it.index,
                            set: !it.empty,
                            enabled: matches!(kind, SlotKind::KeyOverride | SlotKind::AltRepeat)
                                .then_some(!it.disabled),
                        })
                        .collect();
                    let set_targets: Vec<usize> = targets
                        .iter()
                        .copied()
                        .filter(|&i| cells.iter().any(|c| c.index == i && c.set))
                        .collect();
                    let Some(dest) = duplicate_targets(&cells, &set_targets) else {
                        return;
                    };
                    (set_targets, dest)
                };
                let Some(index) = to.first().copied().filter(|_| !from.is_empty()) else {
                    return;
                };
                shell
                    .update(cx, |s, cx| {
                        if !s.apply_op(
                            OpDto::CopyFeatureSlotsTo {
                                kind: kind_id,
                                from,
                                to,
                            },
                            &format!("Duplicated {target_label}"),
                            window,
                            cx,
                        ) {
                            return;
                        }
                        let generation = s.model(cx).ui.generation;
                        // The duplicate shortcut runs inside a slot list update.
                        cx.defer_in(window, move |s, window, cx| {
                            let ui = &s.model(cx).ui;
                            if ui.generation != generation || !ui.canvas_panel || ui.panel != panel
                            {
                                return;
                            }
                            s.state.update(cx, |st, _| {
                                let ui = &mut st.model.ui;
                                ui.inspector_paths.clear();
                                ui.base_target = false;
                                ui.combo_editing = None;
                            });
                            s.workspaces
                                .update(cx, |w, cx| w.focus_slot(panel, index, window, cx));
                            s.after(Vec::new(), window, cx);
                        });
                    })
                    .ok();
            }
            SlotMenuId::Toggle => {
                let items = build_slot_items(panel, state.read(cx).model.view());
                let any_disabled = targets
                    .iter()
                    .any(|idx| items.get(*idx).is_some_and(|it| it.disabled));
                let done = if any_disabled {
                    format!("Enabled {target_label}")
                } else {
                    format!("Disabled {target_label}")
                };
                shell
                    .update(cx, |s, cx| {
                        s.apply_op(
                            OpDto::SetFeatureSlotsEnabled {
                                kind: kind_id,
                                indices: targets.to_vec(),
                                enabled: any_disabled,
                            },
                            &done,
                            window,
                            cx,
                        );
                    })
                    .ok();
            }
            SlotMenuId::Swap => {}
        }
    }
}

fn first_field_path(panel: Panel, index: usize) -> Option<String> {
    match panel {
        Panel::Combos => Some(format!("combo[{index}][0]")),
        Panel::Macros => None,
        Panel::TapDances => Some(format!("tap_dance[{index}][0]")),
        Panel::KeyOverrides => Some(format!("key_override[{index}].trigger")),
        Panel::AltRepeat => Some(format!("alt_repeat_key[{index}].keycode")),
    }
}

impl Render for WorkspacesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_from_model(cx);
        let theme = cx.theme().clone();
        let (c, m) = (&theme.colors, &theme.metrics);
        let viewport = window.viewport_size();
        let viewport_width = viewport.width.min(px(APP_MAX_WIDTH));
        let short = viewport.height < px(850.);
        let (panel, inspector_width) = {
            let model = &self.state.read(cx).model;
            let inspector_width = (!model.active_feature_path().is_empty()).then(|| {
                px(feature_inspector_width(
                    model.settings.panel_side,
                    viewport_width.into(),
                    model.settings.inspector_collapsed,
                ))
            });
            (model.ui.panel, inspector_width)
        };
        let inspecting = inspector_width.is_some();
        let picker_clearance = if inspecting {
            let bar_height = self
                .shell
                .upgrade()
                .and_then(|shell| shell.read(cx).chrome.picker_bar.get())
                .map(|bar| bar.size.height);
            let measured_clearance = picker::feature_clearance(bar_height);
            if short {
                measured_clearance
            } else {
                measured_clearance.max(px(125.))
            }
        } else {
            m.space_5
        };
        let editor_area_width = viewport_width
            - 2. * m.space_5
            - inspector_width.map_or(px(0.), |width| width + m.space_5);
        // Inspecting a key can leave less space for both panes than the window width suggests.
        let stacked = editor_area_width <= px(650.) - 2. * m.space_5;
        let compact_stack = short && stacked && inspecting;
        let slots_width = px(320.);
        let card_max_width = px(720.) + 2. * m.space_4 + px(2.);
        let form_width = if stacked {
            editor_area_width
        } else {
            editor_area_width - slots_width - m.space_4
        };
        let content_width = form_width.min(card_max_width) - 2. * m.space_4 - px(2.);
        let active_index = self.active_slot(panel);
        match panel {
            Panel::Combos => {
                self.ensure_field_handles(&combo::combo_field_paths(active_index), cx);
            }
            Panel::KeyOverrides => {
                self.ensure_field_handles(
                    &key_override::key_override_field_paths(active_index),
                    cx,
                );
            }
            Panel::AltRepeat => {
                self.ensure_field_handles(&alt_repeat::alt_repeat_field_paths(active_index), cx);
            }
            Panel::Macros | Panel::TapDances => {}
        }
        let (_, _, heading, lede) = panel_meta(panel);
        let list = self.slot_lists.get(&panel).cloned();

        let header = div()
            .flex()
            .flex_col()
            .gap(m.space_2)
            .child(
                div()
                    .id("feature-heading")
                    .debug_selector(|| "feature-heading".into())
                    .role(Role::Heading)
                    .aria_level(1)
                    .aria_label(heading)
                    .text_color(c.text)
                    .child(TrackedLabel::new(
                        heading,
                        px(26.),
                        gpui::FontWeight(550.),
                        px(-0.7),
                    )),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(18.85))
                    .text_color(c.text_muted)
                    .child(lede),
            );

        let editor_content: AnyElement = match panel {
            Panel::Combos => {
                let model = &self.state.read(cx).model;
                combo::render_combo_editor(
                    &self.field_focuses,
                    model,
                    &self.shell,
                    active_index,
                    window,
                    cx,
                )
            }
            Panel::Macros => self.macro_editor.clone().into_any_element(),
            Panel::TapDances => self.tap_dance_editor.clone().into_any_element(),
            Panel::KeyOverrides => {
                let model = &self.state.read(cx).model;
                key_override::render_key_override_editor(
                    &self.field_focuses,
                    model,
                    &self.shell,
                    active_index,
                    content_width,
                    window,
                    cx,
                )
            }
            Panel::AltRepeat => {
                let model = &self.state.read(cx).model;
                alt_repeat::render_alt_repeat_editor(
                    &self.field_focuses,
                    model,
                    &self.shell,
                    active_index,
                    content_width,
                    window,
                    cx,
                )
            }
        };

        let shows_preview = match panel {
            Panel::Combos => true,
            Panel::Macros => self.macro_editor.read(cx).shows_uses_board(cx),
            Panel::TapDances => self.tap_dance_editor.read(cx).shows_uses_board(cx),
            _ => false,
        };
        let editor_card = div()
            .id("feature-editor")
            .debug_selector(|| "feature-editor".into())
            .w_full()
            .max_w(card_max_width)
            .min_h(gpui::relative(1.))
            .flex()
            .flex_col()
            .p(m.space_4)
            .when(shows_preview, |d| d.pb_0())
            .rounded(px(10.))
            .border_1()
            .border_color(c.border_strong)
            .bg(c.surface)
            .child(editor_content);
        let editor_pane = div()
            .id("feature-form")
            .debug_selector(|| "feature-form".into())
            .role(Role::Region)
            .aria_label(format!("{heading} editor"))
            .track_focus(&self.editor_focus)
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when(stacked, |d| d.w_full())
            .when(!stacked, |d| d.h_full())
            .overflow_y_scroll()
            .child(editor_card);

        let slots_scroll = div()
            .id("feature-slots-scroll")
            .debug_selector(|| "feature-slots-scroll".into())
            .track_focus(&self.slots_focus)
            .min_h_0()
            .flex()
            .flex_col()
            // Leave the first field row visible at the minimum window height.
            .when(stacked, |d| {
                d.w_full()
                    .h(gpui::relative(if inspecting { 0.25 } else { 0.38 }))
                    .max_h(px(180.))
                    .flex_none()
            })
            // Keep a complete 28px slot visible inside the list's padding and border.
            .when(compact_stack, |d| {
                d.min_h(px(28.) + 2. * m.space_2 + px(2.))
            })
            .when(!stacked, |d| d.w(slots_width).flex_none().h_full())
            .children(list);

        let panes = div()
            .id("feature-workspace-body")
            .debug_selector(move || {
                if stacked {
                    "feature-workspace-stacked".into()
                } else {
                    "feature-workspace-split".into()
                }
            })
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .when(stacked, |d| d.flex_col())
            .gap(if compact_stack {
                m.space_1
            } else if stacked && inspecting {
                m.space_2
            } else {
                m.space_4
            })
            .child(slots_scroll)
            .child(editor_pane);

        div()
            .id("feature-workspace")
            .debug_selector(|| "feature-workspace".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(if compact_stack { m.space_2 } else { m.space_5 })
            .px(m.space_5)
            .pt(m.space_4)
            .pb(picker_clearance)
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(m.space_5)
                    .child(panes)
                    .when_some(inspector_width, |d, width| {
                        d.child(
                            div()
                                .w(width)
                                .h_full()
                                .flex_none()
                                .child(self.inspector.clone()),
                        )
                    }),
            )
    }
}
