//! Picker and inspector targets: which key cells or feature fields an assignment writes
//! (`activeFeaturePath`, `selectedPaths`, `targetLabel`, `assign`, `patch`, `editField` and
//! `clearField` in `App.svelte`), and the encoder field helpers.

use vile_core::KeyPartsPatch;
use vile_session::{KeyRefDto, KeycodeView, OpDto, ViewModel};

use super::{AppModel, DRAFT_ASSIGN, DRAFT_FIRST, Effect};
use crate::modes::{Mode, Panel};

/// The field path prefix of a feature panel.
fn panel_prefix(panel: Panel) -> &'static str {
    match panel {
        Panel::Combos => "combo",
        Panel::Macros => "macro",
        Panel::TapDances => "tap_dance",
        Panel::KeyOverrides => "key_override",
        Panel::AltRepeat => "alt_repeat_key",
    }
}

/// The numbers in the brackets of `name[1][2]...`, in order.
fn indices(path: &str) -> Vec<usize> {
    path.split('[')
        .skip(1)
        .filter_map(|part| part.split(']').next()?.parse().ok())
        .collect()
}

/// The encoder field paths of `layer`, in path order, limited to the knobs the definition selects
/// (`encoderPaths` and `visibleEncoderPaths`). Without a known selection every path shows.
pub fn visible_encoder_paths(view: &ViewModel, layer: usize) -> Vec<String> {
    let prefix = format!("encoder_layout[{layer}]");
    let visible = view.board.as_ref().and_then(|b| b.encoder_indices.as_ref());
    view.keycodes
        .keys()
        .filter(|path| path.starts_with(&prefix))
        .filter(|path| match visible {
            None => true,
            Some(list) => indices(path).get(1).is_some_and(|n| list.contains(n)),
        })
        .cloned()
        .collect()
}

/// The label of an encoder field (`encoderLabel`).
pub fn encoder_label(path: &str) -> String {
    let n = indices(path);
    if !path.starts_with("encoder_layout[") || n.len() != 3 || !path.ends_with(']') {
        return path.to_string();
    }
    format!(
        "Knob {} {}",
        n[1] + 1,
        if n[2] == 0 {
            "counterclockwise"
        } else {
            "clockwise"
        }
    )
}

/// The macro memory in use while a draft is open: the document total, minus what the macro uses
/// now, plus what the draft would use (`projectedTotal` in the macro editor).
pub fn projected_macro_total(macro_bytes: usize, committed: usize, projected: usize) -> i64 {
    macro_bytes as i64 - committed as i64 + projected as i64
}

impl AppModel {
    /// The feature field the inspector edits, when the side panel shows its feature
    /// (`activeFeaturePath`). Empty otherwise.
    pub fn active_feature_path(&self) -> Vec<String> {
        let ui = &self.ui;
        if !ui.side_visible || ui.inspector_paths.len() != 1 {
            return Vec::new();
        }
        let path = &ui.inspector_paths[0];
        let feature = format!("{}[", panel_prefix(ui.panel));
        if path.starts_with(&feature) || path.starts_with(&format!("encoder_layout[{}]", ui.layer))
        {
            ui.inspector_paths.clone()
        } else {
            Vec::new()
        }
    }

    /// The paths the picker and inspector write: the active field, else the selected cells
    /// (`selectedPaths`).
    pub fn selected_paths(&self) -> Vec<String> {
        let active = self.active_feature_path();
        if !active.is_empty() {
            return active;
        }
        self.view
            .as_ref()
            .and_then(|v| v.layers.get(self.ui.layer))
            .map(|cells| {
                cells
                    .iter()
                    .filter(|c| self.ui.selection.contains(&c.id))
                    .map(|c| c.path.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// What the picker writes to, in words (`targetLabel`).
    pub fn target_label(&self) -> String {
        let active = self.active_feature_path();
        if let Some(index) = self.ui.combo_editing
            && active.first().map(String::as_str) != Some(&format!("combo[{index}][4]"))
        {
            return format!("Select combo {index} output field for picker assignment");
        }
        if let Some(path) = active.first() {
            let n = indices(path);
            if path.starts_with("encoder_layout") {
                return format!("Encoder on layer {}: {path}", self.ui.layer);
            }
            if path.starts_with("combo[") && n.len() == 2 {
                return if n[1] == 4 {
                    format!("Combo {} output", n[0])
                } else {
                    format!("Combo {} trigger {}", n[0], n[1] + 1)
                };
            }
            if path.starts_with("macro[") && n.len() == 3 {
                return format!("Macro {}, action {}, key {}", n[0], n[1] + 1, n[2]);
            }
            if path.starts_with("tap_dance[") && n.len() == 2 {
                let kind = ["tap", "hold", "double tap", "tap and hold"]
                    .get(n[1])
                    .map_or_else(|| path.clone(), |s| s.to_string());
                return format!("Tap dance {} {kind}", n[0]);
            }
            if path.starts_with("key_override[") && n.len() == 1 {
                if path.ends_with(".trigger") {
                    return format!("Override {} trigger", n[0]);
                }
                if path.ends_with(".replacement") {
                    return format!("Override {} replacement", n[0]);
                }
            }
            if path.starts_with("alt_repeat_key[") && n.len() == 1 {
                if path.ends_with(".keycode") {
                    return format!("Alt repeat {} key", n[0]);
                }
                if path.ends_with(".alt_keycode") {
                    return format!("Alt repeat {} alternate key", n[0]);
                }
            }
            return format!("Feature field: {path}");
        }
        let selected: Vec<&str> = self
            .view
            .as_ref()
            .and_then(|v| v.layers.get(self.ui.layer))
            .map(|cells| {
                cells
                    .iter()
                    .filter(|c| self.ui.selection.contains(&c.id))
                    .map(|c| c.id.as_str())
                    .collect()
            })
            .unwrap_or_default();
        match selected.len() {
            0 => "No picker target selected".into(),
            1 => format!("Board key on layer {}: {}", self.ui.layer, selected[0]),
            n => format!("{n} board keys on layer {}", self.ui.layer),
        }
    }

    /// The picker chose a keycode (`assign`).
    pub(super) fn assign(&mut self, key: &KeycodeView, out: &mut Vec<Effect>) {
        if self.draft_blocks(DRAFT_ASSIGN, out) {
            return;
        }
        if let Some(index) = self.ui.combo_editing
            && self.active_feature_path().first().map(String::as_str)
                != Some(&format!("combo[{index}][4]"))
        {
            self.say(
                "Select this combo's output field before assigning from the picker",
                out,
            );
            return;
        }
        let paths = self.selected_paths();
        if paths.is_empty() {
            self.say("Select a key or keycode field first", out);
            return;
        }
        if self.ui.base_target {
            let patch = KeyPartsPatch {
                base: Some(key.code),
                ..KeyPartsPatch::default()
            };
            self.apply(OpDto::PatchFields { paths, patch }, "Base changed", out);
            self.ui.base_target = false;
        } else {
            let op = OpDto::ReplaceFields {
                paths,
                keycode: key.wire.clone(),
            };
            self.apply(op, "Updated", out);
        }
    }

    /// A key dragged onto another (`ondragkey`).
    pub(super) fn drag_key(&mut self, from: &str, to: String, copy: bool, out: &mut Vec<Effect>) {
        if self.draft_blocks(DRAFT_FIRST, out) {
            return;
        }
        let layer = self.ui.layer;
        if copy {
            let source = self
                .view
                .as_ref()
                .and_then(|v| v.layers.get(layer))
                .and_then(|cells| cells.iter().find(|c| c.id == from))
                .map(|c| c.wire.clone());
            if let Some(keycode) = source {
                let op = OpDto::SetKeys {
                    layer,
                    keys: vec![to],
                    keycode,
                };
                self.apply(op, "Updated", out);
            }
        } else {
            let op = OpDto::SwapKeys {
                a: vec![KeyRefDto {
                    layer,
                    key: from.to_string(),
                }],
                b: vec![KeyRefDto { layer, key: to }],
            };
            self.apply(op, "Updated", out);
        }
    }

    /// A picker keycode dropped on a board key (`onassign`).
    pub(super) fn drop_keycode(&mut self, id: String, wire: String, out: &mut Vec<Effect>) {
        if self.draft_blocks(DRAFT_ASSIGN, out) {
            return;
        }
        let op = OpDto::SetKeys {
            layer: self.ui.layer,
            keys: vec![id],
            keycode: wire,
        };
        self.apply(op, "Updated", out);
    }

    /// The keycode dialog submitted `wire` (`KeycodeInput onsubmit`).
    pub(super) fn submit_keycode(&mut self, wire: String, out: &mut Vec<Effect>) {
        self.ui.mode = Mode::Normal;
        let paths = self.selected_paths();
        if !paths.is_empty() && !self.draft_blocks(DRAFT_ASSIGN, out) {
            let op = OpDto::ReplaceFields {
                paths,
                keycode: wire,
            };
            self.apply(op, "Updated", out);
        }
    }

    /// An inspector edit of the key parts (`patch`).
    pub(super) fn patch(&mut self, patch: KeyPartsPatch, out: &mut Vec<Effect>) {
        if self.draft_blocks(DRAFT_FIRST, out) {
            return;
        }
        let paths = self.selected_paths();
        self.apply(OpDto::PatchFields { paths, patch }, "Updated", out);
    }

    /// Enter on an active feature field: the keycode dialog then writes that field (`editField`).
    pub(super) fn edit_field(&mut self, path: &str, out: &mut Vec<Effect>) {
        if self.draft_blocks(DRAFT_ASSIGN, out) {
            return;
        }
        self.ui.inspector_paths = vec![path.to_string()];
        self.ui.mode = Mode::Insert;
    }

    /// Delete on an active feature field writes `KC_NO` (`clearField`).
    pub(super) fn clear_field(&mut self, path: &str, out: &mut Vec<Effect>) {
        if self.draft_blocks(DRAFT_ASSIGN, out) {
            return;
        }
        let op = OpDto::ReplaceFields {
            paths: vec![path.to_string()],
            keycode: "KC_NO".into(),
        };
        self.apply(op, "Updated", out);
    }

    /// A marquee selection on the board; `end` is the key it ended nearest (`onmarquee`).
    pub(super) fn marquee(&mut self, ids: Vec<String>, additive: bool, end: Option<String>) {
        self.ui.selection = if additive {
            let mut all = self.ui.selection.clone();
            for id in ids {
                if !all.contains(&id) {
                    all.push(id);
                }
            }
            all
        } else {
            ids
        };
        if let Some(end) = &end {
            self.ui.cursor = end.clone();
        }
        self.ui.anchor = end;
        self.ui.inspector_paths.clear();
    }
}
