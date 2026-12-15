//! Window key handling (`onkeydown` in `App.svelte`).

use super::{AppModel, Effect, KeyTarget};
use crate::focus::Step;
use crate::geometry::{keyboard_range, matrix_geometry, matrix_range, neighbor};
use crate::modes::Mode;
use crate::registry::{Action, CommandId, KeyLike, action_for, match_shortcut, platform_of};
use crate::settings::BoardView;

const NAV_KEYS: &[&str] = &[
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
];

impl AppModel {
    pub(super) fn key(&mut self, e: &KeyLike, target: KeyTarget, out: &mut Vec<Effect>) {
        use CommandId::*;
        if self.ui.canvas_panel && e.key.starts_with("Arrow") {
            return;
        }
        if e.key == "Escape" {
            self.escape(target, out);
            return;
        }
        let p = platform_of(&self.platform);
        // The shortcut that opened the shortcuts sheet or a layer rename closes it (the dialogs'
        // own handlers run before the window's).
        if self.sheets.showing_shortcuts && match_shortcut(e, &[Shortcuts], p).is_some() {
            self.sheets.showing_shortcuts = false;
            return;
        }
        if self
            .sheets
            .rename
            .as_ref()
            .is_some_and(|r| r.kind == "layer")
            && match_shortcut(e, &[RenameLayer], p).is_some()
        {
            self.sheets.rename = None;
            return;
        }
        if self.sheets.review.is_some() && match_shortcut(e, &[Save], p) == Some(Save) {
            self.confirm_save(out);
            return;
        }
        if self.modal_open() {
            return;
        }
        let has_view = self.view.is_some();
        let in_text = target == KeyTarget::Text;
        if has_view && match_shortcut(e, &[FindKeycode], p).is_some() {
            self.command(FindKeycode, None, out);
            return;
        }
        if match_shortcut(e, &[Shortcuts], p).is_some() {
            self.sheets.showing_shortcuts = true;
            return;
        }
        let region_ids = [
            NextRegion,
            PreviousRegion,
            Workspace1,
            Workspace2,
            Workspace3,
            Workspace4,
            Workspace5,
            Workspace6,
        ];
        if let Some(id) = match_shortcut(e, &region_ids, p)
            && has_view
        {
            match id {
                NextRegion => self.focus_region(Step::Next, out),
                PreviousRegion => self.focus_region(Step::Prev, out),
                _ => self.menu_run(id, out),
            }
            return;
        }
        if !self.ui.canvas_panel
            && has_view
            && !in_text
            && match_shortcut(e, &[RenameLayer], p).is_some()
        {
            self.command(RenameLayer, None, out);
            return;
        }
        if !self.ui.canvas_panel
            && has_view
            && self.ui.mode == Mode::Normal
            && !in_text
            && match_shortcut(e, &[SelectAll], p).is_some()
        {
            let keys = self.board_keys();
            self.ui.selection = keys.iter().map(|k| k.id.clone()).collect();
            if self.ui.cursor.is_empty() {
                self.ui.anchor = keys.first().map(|k| k.id.clone());
            }
            self.ui.inspector_paths.clear();
            return;
        }
        match target {
            KeyTarget::Dialog | KeyTarget::Text => return,
            KeyTarget::Roving if NAV_KEYS.contains(&e.key.as_str()) => return,
            KeyTarget::Control
                if !e.key.starts_with("Arrow")
                    && match_shortcut(
                        e,
                        &[
                            Open,
                            OpenKeyboard,
                            Save,
                            SaveAs,
                            Undo,
                            Redo,
                            Palette,
                            ZoomIn,
                            ZoomOut,
                            ZoomFit,
                        ],
                        p,
                    )
                    .is_none() =>
            {
                return;
            }
            _ => {}
        }
        if self.ui.mode != Mode::Normal {
            return;
        }
        let Some(action) = action_for(self.ui.mode, e, &self.platform) else {
            return;
        };
        let id = match action {
            Action::ZoomIn => ZoomIn,
            Action::ZoomOut => ZoomOut,
            Action::ZoomFit => ZoomFit,
            Action::Move { .. } | Action::Edge { .. } => {
                let keys = self.board_keys();
                let previous = self.ui.cursor.clone();
                let first = || keys.first().map(|k| k.id.clone()).unwrap_or_default();
                let (new_cursor, extend) = match action {
                    Action::Move { dir, extend } if !previous.is_empty() => {
                        (neighbor(&keys, &previous, dir), extend)
                    }
                    Action::Edge { last: true, extend } => (
                        keys.last().map(|k| k.id.clone()).unwrap_or_default(),
                        extend,
                    ),
                    Action::Move { extend, .. } | Action::Edge { extend, .. } => (first(), extend),
                    _ => return,
                };
                self.ui.cursor = new_cursor;
                self.ui.reveal_tick += 1;
                let cursor = self.ui.cursor.clone();
                if extend && !cursor.is_empty() {
                    let anchor = self.ui.anchor.clone().unwrap_or(if previous.is_empty() {
                        cursor.clone()
                    } else {
                        previous
                    });
                    self.ui.selection = if self.settings.board_view == BoardView::Matrix {
                        matrix_range(&keys, &anchor, &cursor)
                    } else {
                        keyboard_range(&keys, &anchor, &cursor)
                    };
                    self.ui.anchor = Some(anchor);
                } else {
                    self.ui.anchor = (!cursor.is_empty()).then(|| cursor.clone());
                    self.ui.selection = if cursor.is_empty() {
                        vec![]
                    } else {
                        vec![cursor.clone()]
                    };
                }
                self.ui.inspector_paths.clear();
                if !cursor.is_empty() {
                    out.push(Effect::RevealKey(cursor));
                }
                return;
            }
            Action::Layer(layer) => {
                if !self.ui.canvas_panel
                    && (layer as usize) < self.view.as_ref().map_or(0, |v| v.layer_count)
                {
                    self.select_layer(layer as usize);
                }
                return;
            }
            Action::Palette => {
                self.ui.mode = Mode::Palette;
                return;
            }
            Action::Escape => return,
            Action::Open => Open,
            Action::OpenKeyboard => OpenKeyboard,
            Action::Save => Save,
            Action::SaveAs => SaveAs,
            Action::Undo => Undo,
            Action::Redo => Redo,
            Action::Insert => EditKey,
            Action::Copy => CopyKeys,
            Action::Paste => PasteKeys,
            Action::Cut => CutKeys,
            Action::Clear => ClearKeys,
        };
        self.command(id, None, out);
    }

    /// The keys of the displayed board: the physical layout or the matrix.
    pub(super) fn board_keys(&self) -> Vec<vile_session::BoardKeyDto> {
        let keys = self
            .view
            .as_ref()
            .and_then(|v| v.board.as_ref())
            .map(|b| b.keys.clone())
            .unwrap_or_default();
        if self.settings.board_view == BoardView::Matrix {
            matrix_geometry(&keys)
        } else {
            keys
        }
    }
}
