//! Registry commands (`command(id, arg)` in `App.svelte`) and the native menu host.

use vile_session::{KeyRefDto, OpDto};

use super::Review;
use super::{AppModel, BOARD_EDITS, DRAFT_FIRST, Effect, FocusTarget, Guarded, Job, PickerMode};
use crate::changes::compare_error_text;
use crate::focus::Step;
use crate::guards::WRITE_RUNNING_TEXT;
use crate::modes::{Mode, Panel};
use crate::registry::CommandId;
use crate::settings::{BoardView, BoardZoom, ThemeMode};

impl AppModel {
    pub(super) fn command(&mut self, id: CommandId, arg: Option<usize>, out: &mut Vec<Effect>) {
        use CommandId::*;
        self.sheets.menu = None;
        if !self.reason(id).is_empty() {
            return;
        }
        if BOARD_EDITS.contains(&id) && self.draft_blocks(DRAFT_FIRST, out) {
            return;
        }
        let dirty = self.view.as_ref().is_some_and(|v| v.dirty);
        match id {
            Open => {
                if self.has_drafts() || dirty {
                    self.sheets.unsaved = Some(Guarded::Open);
                } else {
                    self.open(false, out);
                }
            }
            OpenKeyboard => {
                if self.has_drafts() || dirty {
                    self.sheets.unsaved = Some(Guarded::OpenKeyboard);
                } else {
                    self.open_picker(PickerMode::Open, false, out);
                }
            }
            CompareKeyboard => self.open_picker(PickerMode::Compare, false, out),
            CleanJournals => self.sheets.cleaning_journals = true,
            WriteKeyboard => {
                if self.has_drafts() {
                    self.say(
                        "Apply or revert the macro draft before writing to the keyboard",
                        out,
                    );
                    return;
                }
                let path = self
                    .view
                    .as_ref()
                    .and_then(|v| v.keyboard.as_ref())
                    .map(|k| k.path.clone());
                self.write_to(path, out);
            }
            Save | SaveAs => self.begin_save(id == SaveAs, out),
            CheckUpdates => out.push(Effect::CheckForUpdates { manual: true }),
            RestartToUpdate => out.push(Effect::RequestRestart),
            AutoUpdatesOn | AutoUpdatesOff => {
                let on = id == AutoUpdatesOn;
                self.settings.auto_updates = on;
                out.push(Effect::SetAutoUpdates(on));
                out.push(Effect::SaveSettings);
                out.push(Effect::RefreshMenu);
                self.say(
                    if on {
                        "Automatic update checks are on"
                    } else {
                        "Automatic update checks are off"
                    },
                    out,
                );
            }
            PanelKeymap => self.show_keymap(),
            ThemeSystem | ThemeLight | ThemeDark => {
                self.settings.theme = match id {
                    ThemeSystem => ThemeMode::System,
                    ThemeLight => ThemeMode::Light,
                    _ => ThemeMode::Dark,
                };
                out.push(Effect::SaveSettings);
            }
            ViewKeyboard | ViewMatrix => {
                self.settings.board_view = if id == ViewKeyboard {
                    BoardView::Keyboard
                } else {
                    BoardView::Matrix
                };
                out.push(Effect::SaveSettings);
            }
            ToggleInspector => {
                if self.ui.canvas_panel {
                    self.show_keymap();
                }
                self.settings.inspector_collapsed = !self.settings.inspector_collapsed;
                out.push(Effect::SaveSettings);
            }
            ToggleVimMode => {
                self.settings.vim_mode = !self.settings.vim_mode;
                out.push(Effect::SaveSettings);
            }
            GoToLayer => {
                let count = self.view.as_ref().map_or(0, |v| v.layer_count);
                if let Some(layer) = arg.filter(|l| *l < count) {
                    if self.ui.canvas_panel {
                        self.show_keymap();
                    }
                    self.select_layer(layer);
                }
            }
            FindKeycode => out.push(Effect::FindKeycode),
            Shortcuts => self.sheets.showing_shortcuts = true,
            ExportPng => {
                let Some(revision) = self.view.as_ref().map(|v| v.revision) else {
                    return;
                };
                self.begin_busy(out);
                self.say("Rendering layer PNG…", out);
                let request = self.job(Job::Export);
                out.push(Effect::ExportLayers { request, revision });
            }
            Undo | Redo => {
                if self.draft_blocks(DRAFT_FIRST, out) || self.busy() {
                    return;
                }
                let result = if id == Undo {
                    self.session.undo()
                } else {
                    self.session.redo()
                };
                match result {
                    Ok(view) => self.set_view(Some(view)),
                    Err(e) => self.fail(e, out),
                }
                self.ui.inspector_paths.clear();
            }
            EditKey => self.ui.mode = Mode::Insert,
            SwapKeys => {
                if self.ui.selection.len() != 1 {
                    self.say("Select one key, then choose its swap target", out);
                    return;
                }
                let layer = self.ui.layer;
                self.ui.swap_mark = Some(
                    self.ui
                        .selection
                        .iter()
                        .map(|key| KeyRefDto {
                            layer,
                            key: key.clone(),
                        })
                        .collect(),
                );
                self.say(
                    "Choose the key to swap with: arrows, then Space or Enter. Escape cancels.",
                    out,
                );
            }
            ClearKeys | TransparentKeys | CopyKeys | PasteKeys => {
                let (layer, keys) = (self.ui.layer, self.ui.selection.clone());
                let op = match id {
                    ClearKeys => OpDto::ClearKeys { layer, keys },
                    TransparentKeys => OpDto::TransparentKeys { layer, keys },
                    CopyKeys => OpDto::CopyKeys { layer, keys },
                    _ => OpDto::PasteKeys { layer, keys },
                };
                self.apply(op, "Updated", out);
            }
            CutKeys => {
                let (layer, keys) = (self.ui.layer, self.ui.selection.clone());
                if self.apply(
                    OpDto::CopyKeys {
                        layer,
                        keys: keys.clone(),
                    },
                    "Updated",
                    out,
                ) {
                    self.apply(OpDto::ClearKeys { layer, keys }, "Updated", out);
                }
            }
            RenameLayer => {
                let index = self.ui.layer;
                let name = self.name_of("layer", index);
                self.sheets.rename = Some(super::Rename {
                    kind: "layer",
                    index,
                    name,
                });
            }
            CopyLayer => {
                self.apply(
                    OpDto::CopyLayer {
                        layer: self.ui.layer,
                    },
                    "Updated",
                    out,
                );
            }
            PasteLayer => {
                self.apply(
                    OpDto::PasteLayer {
                        layer: self.ui.layer,
                    },
                    "Updated",
                    out,
                );
            }
            ClearLayer | TransparentLayer => {
                let op = OpDto::ClearLayer {
                    layer: self.ui.layer,
                    transparent: id == TransparentLayer,
                };
                self.apply(op, "Updated", out);
            }
            SwapLayer | MoveLayer => {
                let Some(to) = arg else {
                    self.sheets.layer_action = Some(id);
                    return;
                };
                let op = if id == SwapLayer {
                    OpDto::SwapLayers {
                        a: self.ui.layer,
                        b: to,
                    }
                } else {
                    OpDto::MoveLayer {
                        from: self.ui.layer,
                        to,
                    }
                };
                if self.apply(op, "Updated", out) {
                    self.select_layer(to);
                }
                self.sheets.layer_action = None;
            }
            MirrorLeftToRight | MirrorRightToLeft | MirrorSwap => {
                let mode = match id {
                    MirrorLeftToRight => "leftToRight",
                    MirrorRightToLeft => "rightToLeft",
                    _ => "swap",
                };
                let op = OpDto::MirrorLayer {
                    layer: self.ui.layer,
                    mode: mode.into(),
                };
                self.apply(op, "Updated", out);
            }
            DiffDisk => self.compare_with("disk", out),
            DiffGit => self.compare_with("git", out),
            DiffDevice => self.compare_with("device", out),
            PanelDiff => self.open_changes(),
            PanelCombos => self.open_panel(Panel::Combos),
            PanelMacros => self.open_panel(Panel::Macros),
            PanelTapDances => self.open_panel(Panel::TapDances),
            PanelKeyOverrides => self.open_panel(Panel::KeyOverrides),
            PanelAltRepeat => self.open_panel(Panel::AltRepeat),
            ToggleComboOverlay => self.ui.show_combos = !self.ui.show_combos,
            ZoomIn | ZoomOut | ZoomFit => {
                if !self.ui.canvas_panel {
                    self.settings.board_zoom = match id {
                        ZoomFit => BoardZoom::Fit,
                        ZoomIn => {
                            BoardZoom::Scale(crate::geometry::next_step(self.ui.board_scale, 1))
                        }
                        _ => BoardZoom::Scale(crate::geometry::next_step(self.ui.board_scale, -1)),
                    };
                    out.push(Effect::SaveSettings);
                }
            }
            SelectAll => {
                if !self.ui.canvas_panel && !self.has_drafts() {
                    let keys = self.board_keys();
                    self.ui.selection = keys.iter().map(|k| k.id.clone()).collect();
                    if self.ui.cursor.is_empty() {
                        if let Some(first) = keys.first() {
                            self.ui.cursor = first.id.clone();
                        }
                        self.ui.anchor = keys.first().map(|k| k.id.clone());
                    }
                    self.ui.inspector_paths.clear();
                    self.ui.base_target = false;
                }
            }
            // Handled by the key and menu paths, or by the view (palette, context menu,
            // duplicate slots, regions, workspaces).
            Palette | ContextMenu | DuplicateSlots | NextRegion | PreviousRegion | Workspace1
            | Workspace2 | Workspace3 | Workspace4 | Workspace5 | Workspace6 => {}
        }
    }

    /// A native menu item (`menuHost.run`).
    pub(super) fn menu_run(&mut self, id: CommandId, out: &mut Vec<Effect>) {
        use CommandId::*;
        match id {
            NextRegion => self.focus_region(Step::Next, out),
            PreviousRegion => self.focus_region(Step::Prev, out),
            Palette | GoToLayer => self.ui.mode = Mode::Palette,
            Shortcuts => self.sheets.showing_shortcuts = true,
            Workspace1 | Workspace2 | Workspace3 | Workspace4 | Workspace5 | Workspace6 => {
                self.show_workspace(workspace_number(id), out)
            }
            _ => self.command(id, None, out),
        }
    }

    pub(super) fn focus_region(&mut self, step: Step, out: &mut Vec<Effect>) {
        if let Some(region) = self.regions.cycle(step) {
            out.push(Effect::Focus(FocusTarget::Region(region)));
        }
    }

    pub(super) fn show_workspace(&mut self, n: usize, out: &mut Vec<Effect>) {
        if n == 1 {
            self.show_keymap();
        } else if let Some(panel) = Panel::ALL.get(n - 2) {
            self.open_panel(*panel);
        }
        self.focus_main(out);
    }

    pub(super) fn begin_save(&mut self, save_as: bool, out: &mut Vec<Effect>) {
        if self.has_drafts() {
            self.say("Apply or revert the macro draft before saving", out);
            return;
        }
        let Some(revision) = self.view.as_ref().map(|v| v.revision) else {
            return;
        };
        self.sheets.review = Some(Review {
            revision: Some(revision),
            save_as,
            error: String::new(),
            focus_save: true,
        });
        out.push(Effect::Focus(FocusTarget::ReviewPrimary));
    }

    pub(super) fn open_changes(&mut self) {
        let Some(revision) = self.view.as_ref().map(|v| v.revision) else {
            return;
        };
        self.sheets.review = Some(Review {
            revision: Some(revision),
            save_as: false,
            error: String::new(),
            focus_save: false,
        });
    }

    pub(super) fn compare_with(&mut self, base: &str, out: &mut Vec<Effect>) {
        let Some(view) = &self.view else { return };
        if self.busy() || view.diff_base == base {
            return;
        }
        match self.session.set_diff_base(base) {
            Ok(view) => self.set_view(Some(view)),
            Err(e) => {
                let text = if base == "git" {
                    compare_error_text(&e, &self.file_name())
                } else {
                    e
                };
                self.fail(text, out);
            }
        }
    }

    /// Confirms the reviewed save (`confirmSave`).
    pub(super) fn confirm_save(&mut self, out: &mut Vec<Effect>) {
        if self.busy() {
            return;
        }
        let (Some(review), Some(current)) = (
            self.sheets.review.clone(),
            self.view.as_ref().map(|v| v.revision),
        ) else {
            return;
        };
        let Some(reviewed) = review.revision else {
            self.refresh_view();
            let revision = self.view.as_ref().map(|v| v.revision);
            if let Some(r) = &mut self.sheets.review {
                r.revision = revision;
                r.error = "Review the current diff, then save again.".into();
            }
            return;
        };
        if reviewed != current {
            self.say(
                "The document changed. Review its current diff before saving",
                out,
            );
            if let Some(r) = &mut self.sheets.review {
                r.revision = Some(current);
                r.error = "Review the current diff, then save again.".into();
            }
            return;
        }
        let has_path = self.view.as_ref().is_some_and(|v| v.path.is_some());
        if review.save_as || !has_path {
            self.begin_busy(out);
            let request = self.job(Job::SaveAs {
                revision: current,
                generation: self.ui.generation,
            });
            out.push(Effect::PickSavePath {
                request,
                suggested: "layout.vil".into(),
            });
            return;
        }
        let result = self.session.save().map(Some);
        self.finish_save(result, out);
    }

    /// The end of a save, from `save()` or the save dialog. `Ok(None)` is a canceled dialog.
    pub(super) fn finish_save(
        &mut self,
        result: Result<Option<vile_session::ViewModel>, String>,
        out: &mut Vec<Effect>,
    ) {
        match result {
            Ok(Some(view)) => {
                let path = view.path.clone().unwrap_or_default();
                self.set_view(Some(view));
                self.sheets.review = None;
                self.say(format!("Saved {path}"), out);
                if let Some(action) = self.sheets.after_save.take() {
                    match action {
                        Guarded::Open => self.open(false, out),
                        Guarded::OpenKeyboard => self.open_picker(PickerMode::Open, false, out),
                        Guarded::Restart => out.push(Effect::RestartToUpdate { discard: false }),
                        Guarded::Close => out.push(Effect::CloseWindow),
                    }
                }
            }
            Ok(None) => {}
            Err(e) => {
                self.refresh_view();
                self.fail(e.clone(), out);
                if let Some(r) = &mut self.sheets.review {
                    r.revision = None;
                    r.error = e;
                }
            }
        }
    }

    /// The window asks to close (`requestClose`).
    pub(super) fn request_close(&mut self, out: &mut Vec<Effect>) {
        if self.busy() {
            return;
        }
        if self.writing() {
            self.say(WRITE_RUNNING_TEXT, out);
            return;
        }
        let dirty = self.view.as_ref().is_some_and(|v| v.dirty);
        if dirty || self.has_drafts() {
            self.sheets.unsaved = Some(Guarded::Close);
        } else {
            out.push(Effect::CloseWindow);
        }
    }

    /// A click on a board key (`onkeyclick`).
    pub(super) fn on_key_click(&mut self, id: &str, toggle: bool, out: &mut Vec<Effect>) {
        if self.ui.combo_editing.is_none() {
            self.set_canvas(false);
        }
        let Some(cell) = self
            .view
            .as_ref()
            .and_then(|v| v.layers.get(self.ui.layer))
            .and_then(|cells| cells.iter().find(|c| c.id == id))
            .cloned()
        else {
            return;
        };
        if let Some(index) = self.ui.combo_editing
            && let Some(combo) = self
                .view
                .as_ref()
                .and_then(|v| v.combos.iter().find(|c| c.index == index))
                .cloned()
        {
            if self.draft_blocks(super::DRAFT_ASSIGN, out) {
                return;
            }
            let view = self.view.as_ref().expect("combo implies a view");
            let codes: Vec<u16> = (0..combo.keys.len())
                .map(|i| {
                    view.keycodes
                        .get(&format!("combo[{}][{i}]", combo.index))
                        .map_or(0, |k| k.code)
                })
                .collect();
            let existing = codes.iter().position(|c| *c == cell.code);
            let mut keys: Vec<String> = combo
                .keys
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    let c = codes[*i];
                    c != 0 && c != cell.code && codes.iter().position(|x| *x == c) == Some(*i)
                })
                .map(|(_, k)| k.clone())
                .collect();
            if existing.is_none() {
                if keys.len() >= 4 {
                    self.say(
                        "A combo supports at most four distinct trigger keycodes",
                        out,
                    );
                    return;
                }
                if cell.code == 0 {
                    self.say("No key cannot be a combo trigger", out);
                    return;
                }
                keys.push(cell.wire.clone());
            }
            while keys.len() < 4 {
                keys.push("KC_NO".into());
            }
            let op = OpDto::SetCombo {
                index: combo.index,
                keys,
                output: combo.output.clone(),
            };
            self.apply(op, "Updated", out);
            return;
        }
        self.ui.cursor = id.to_string();
        self.ui.anchor = Some(id.to_string());
        self.ui.inspector_paths.clear();
        self.ui.base_target = false;
        if self.ui.swap_mark.is_some() {
            if self.draft_blocks(DRAFT_FIRST, out) {
                return;
            }
            let a = self.ui.swap_mark.take().unwrap_or_default();
            let b = vec![KeyRefDto {
                layer: self.ui.layer,
                key: id.to_string(),
            }];
            self.apply(OpDto::SwapKeys { a, b }, "Updated", out);
            self.ui.selection = vec![id.to_string()];
            return;
        }
        if !toggle {
            self.ui.selection = vec![id.to_string()];
            return;
        }
        if let Some(i) = self.ui.selection.iter().position(|k| k == id) {
            self.ui.selection.remove(i);
        } else {
            self.ui.selection.push(id.to_string());
        }
    }

    /// Enter on a board key (`editKey`).
    pub(super) fn edit_key(&mut self, id: &str, out: &mut Vec<Effect>) {
        if self.ui.swap_mark.is_some() {
            self.on_key_click(id, false, out);
            return;
        }
        if self.draft_blocks(super::DRAFT_ASSIGN, out) {
            return;
        }
        self.on_key_click(id, false, out);
        self.ui.mode = Mode::Insert;
    }
}

fn workspace_number(id: CommandId) -> usize {
    id.id()
        .chars()
        .last()
        .and_then(|c| c.to_digit(10))
        .map_or(1, |d| d as usize)
}
