//! Views. [`Shell`] is the window's root; the other modules render parts of it.
//!
//! The model lives in an [`AppState`] entity, not in the shell itself, so views that are
//! their own entities (the palette today; inspector, picker and sheets later) can read it while
//! the shell is being updated, and can observe it.

pub mod apply_sheet;
pub mod board;
pub mod changes_sheet;
pub mod inspector;
pub mod journals_sheet;
pub mod key_menu;
pub mod keyboard_picker;
pub mod keycode_dialog;
pub mod layer_bar;
pub mod palette;
pub mod picker;
pub mod picker_tiles;
pub mod shell;
pub mod shortcuts_sheet;
pub mod toolbar;
pub mod unlock_hold;
pub mod workspaces;

pub use shell::{AppState, Shell};
