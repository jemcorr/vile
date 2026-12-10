//! Text and sets the view derives from the model: layer tab marks (`LayerBar.svelte`), key hover
//! and caption (`Keyboard.svelte`), the inspector's slot detail (`Inspector.svelte`) and the
//! active field test (`Field.svelte`).

use std::collections::BTreeSet;

use super::{AppModel, Effect};
use crate::changes::short_label;
use crate::modes::ChangeJump;
use crate::slots::{SlotDetail, fit_caption, panel_of, slot_detail};

/// Caption width in characters for a key one unit wide (`CAPTION_CHARS` in `Keyboard.svelte`).
const CAPTION_CHARS: f64 = 9.0;

impl AppModel {
    /// The layers that have changes in the current comparison (`changedLayers`).
    pub fn changed_layers(&self) -> BTreeSet<usize> {
        self.view
            .as_ref()
            .map(|v| v.diff.iter().filter_map(|d| d.layer).collect())
            .unwrap_or_default()
    }

    /// The hover title of a layer tab (`title` in `LayerBar.svelte`).
    pub fn layer_tab_title(&self, layer: usize) -> String {
        format!(
            "Layer {layer}{}{}",
            if layer < 10 {
                format!(" · {layer}")
            } else {
                String::new()
            },
            if self.changed_layers().contains(&layer) {
                " · changed"
            } else {
                ""
            }
        )
    }

    /// The slot a macro or tap dance key on the current layer plays (`detailOf`).
    fn key_detail(&self, id: &str) -> Option<SlotDetail> {
        let cell = self
            .view
            .as_ref()?
            .layers
            .get(self.ui.layer)?
            .iter()
            .find(|c| c.id == id)?;
        slot_detail(self.view.as_ref(), cell.code)
    }

    /// The hover title of a board key on the current layer (`<title>` in `Keyboard.svelte`).
    pub fn key_hover(&self, id: &str) -> String {
        let Some(view) = &self.view else {
            return String::new();
        };
        let Some(cell) = view
            .layers
            .get(self.ui.layer)
            .and_then(|cells| cells.iter().find(|c| c.id == id))
        else {
            return String::new();
        };
        let mut text = format!("{} · {}", cell.tooltip, cell.wire);
        if let Some(detail) = self.key_detail(id).filter(|d| !d.hover.is_empty()) {
            text.push('\n');
            text.push_str(&detail.hover);
        }
        if cell.changed {
            let was = match view.baseline.keycodes.get(&cell.path) {
                Some(key) => short_label(Some(key)),
                None => cell.previous.clone(),
            };
            text.push_str(&format!("\nWas {was}"));
        }
        text
    }

    /// The caption under a board key's label: the macro name or a summary, cut to the key's width
    /// (`caption` in `Keyboard.svelte`). `None` when the key plays no macro or tap dance.
    pub fn key_caption(&self, id: &str) -> Option<String> {
        let detail = self.key_detail(id).filter(|d| !d.short.is_empty())?;
        let width = self
            .board_keys()
            .iter()
            .find(|k| k.id == id)
            .map_or(1.0, |k| k.w);
        let max = ((CAPTION_CHARS * width).floor() as usize).max(2);
        Some(fit_caption(&detail.short, max))
    }

    /// The macro or tap dance the inspector shows for a single inspected key (`detail`).
    pub fn inspected_slot(&self) -> Option<SlotDetail> {
        let view = self.view.as_ref()?;
        let keys: Vec<_> = self
            .selected_paths()
            .iter()
            .filter_map(|p| view.keycodes.get(p))
            .collect();
        match keys.as_slice() {
            [key] => slot_detail(Some(view), key.code),
            _ => None,
        }
    }

    /// The inspector's "Edit" button: opens the inspected macro or tap dance in its editor
    /// (`openSlot`).
    pub(super) fn open_inspected_slot(&mut self, out: &mut Vec<Effect>) {
        if let Some(detail) = self.inspected_slot() {
            let target = ChangeJump::Slot {
                panel: panel_of(detail.feature),
                index: detail.index,
            };
            self.jump(&target, out);
        }
    }

    /// The field at `path` is the inspector's single target (`active` in `Field.svelte`).
    pub fn field_active(&self, path: &str) -> bool {
        self.ui.inspector_paths.len() == 1 && self.ui.inspector_paths[0] == path
    }

    /// The view reports focus on an element: its region becomes current and remembers it.
    pub(super) fn focus_element(&mut self, region: crate::focus::RegionId, element: String) {
        self.regions.focus(region);
        self.regions.remember(region, element);
    }

    /// The combo editor's "Done" button (`finishTriggers`).
    pub(super) fn done_triggers(&mut self, out: &mut Vec<Effect>) {
        self.finish_triggers(out);
    }

    /// Board key selection: trigger keys of `ui.combo_editing` while picking triggers on the board,
    /// otherwise `ui.selection` (`comboSelection` in `App.svelte`).
    pub fn combo_selection(&self) -> Vec<String> {
        let Some(combo_index) = self.ui.combo_editing else {
            return self.ui.selection.clone();
        };
        let Some(view) = &self.view else {
            return self.ui.selection.clone();
        };
        let Some(combo) = view.combos.iter().find(|c| c.index == combo_index) else {
            return self.ui.selection.clone();
        };
        let Some(cells) = view.layers.get(self.ui.layer) else {
            return Vec::new();
        };
        let trigger_codes: Vec<u16> = (0..combo.keys.len())
            .filter_map(|slot| {
                let code = view
                    .keycodes
                    .get(&format!("combo[{combo_index}][{slot}]"))?
                    .code;
                (code != 0).then_some(code)
            })
            .collect();
        cells
            .iter()
            .filter(|cell| cell.code != 0 && trigger_codes.contains(&cell.code))
            .map(|cell| cell.id.clone())
            .collect()
    }
}
