//! The Escape ladder: one ordered decision of what Escape closes (from `onkeydown` and
//! `dismissInteraction` in `App.svelte`).

use super::{AppModel, Effect, KeyTarget};
use crate::modes::Mode;

/// What one Escape press does. The variants are listed in ladder order: the first that applies wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscapeStep {
    /// 1. Close the canvas board popover menu.
    CloseBoardMenu,
    /// 2. The floating keycode picker is open: it handles Escape itself; the model does nothing.
    LeaveToKeycodePicker,
    /// 3. Close every transient at once: keyboard picker, context menu, layer chooser, changes
    ///    sheet (and its pending after-save action), unsaved dialog, rename dialog, insert or
    ///    palette mode.
    DismissTransient,
    /// 4. Close the shortcuts sheet.
    CloseShortcuts,
    /// 5. Close the journals sheet.
    CloseJournals,
    /// 6. The apply sheet is open: it owns Escape (it may refuse while a write runs).
    LeaveToApplySheet,
    /// 7. Focus is in a region other than the main one: move focus to the main region.
    FocusMain,
    /// 8. Nothing else applies: clear cursor, selection, inspector targets, swap mark and base
    ///    target, and finish combo trigger editing.
    ClearSelection,
    /// Escape in a text field, a dialog or on a control: the model does nothing.
    Ignore,
}

impl AppModel {
    /// The Escape ladder: decides what Escape at `target` does, without changing anything.
    pub fn escape_step(&self, target: KeyTarget) -> EscapeStep {
        let s = &self.sheets;
        if s.board_menu {
            return EscapeStep::CloseBoardMenu;
        }
        if s.keycode_picker_open {
            return EscapeStep::LeaveToKeycodePicker;
        }
        if s.picker.is_some()
            || s.menu.is_some()
            || s.layer_action.is_some()
            || s.review.is_some()
            || s.unsaved.is_some()
            || s.rename.is_some()
            || matches!(self.ui.mode, Mode::Insert | Mode::Palette)
        {
            return EscapeStep::DismissTransient;
        }
        if s.showing_shortcuts {
            return EscapeStep::CloseShortcuts;
        }
        if s.cleaning_journals {
            return EscapeStep::CloseJournals;
        }
        if s.applying.is_some() {
            return EscapeStep::LeaveToApplySheet;
        }
        if self.ui.mode != Mode::Normal {
            return EscapeStep::Ignore;
        }
        if target != KeyTarget::Text && self.regions.escape_consumes() {
            return EscapeStep::FocusMain;
        }
        match target {
            KeyTarget::Board | KeyTarget::Roving => EscapeStep::ClearSelection,
            KeyTarget::Text | KeyTarget::Dialog | KeyTarget::Control => EscapeStep::Ignore,
        }
    }

    /// Runs the Escape ladder and returns the step taken.
    pub(super) fn escape(&mut self, target: KeyTarget, out: &mut Vec<Effect>) -> EscapeStep {
        let step = self.escape_step(target);
        match step {
            EscapeStep::CloseBoardMenu => self.sheets.board_menu = false,
            EscapeStep::DismissTransient => {
                self.dismiss_interaction(false, out);
            }
            EscapeStep::CloseShortcuts => self.sheets.showing_shortcuts = false,
            EscapeStep::CloseJournals => self.sheets.cleaning_journals = false,
            EscapeStep::FocusMain => self.focus_main(out),
            EscapeStep::ClearSelection => {
                self.dismiss_interaction(true, out);
            }
            EscapeStep::LeaveToKeycodePicker
            | EscapeStep::LeaveToApplySheet
            | EscapeStep::Ignore => {}
        }
        step
    }
}
