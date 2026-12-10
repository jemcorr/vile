//! The vile desktop app on GPUI.
//!
//! The binary (`main.rs`) only starts things. Everything else lives in this library so the
//! integration tests under `tests/` can mount the views:
//!
//! - [`startup`]: app-wide actions, key bindings, the quit/close write guard, paths, tracing.
//! - [`menus`]: registry shortcuts as key bindings, and the native menu bar.
//! - [`views`]: the root [`views::Shell`] and its parts.
//! - [`effects`]: runs the `Effect`s the headless `AppModel` returns.
//! - [`apply`]: the write-to-keyboard sheet (rebuilt in P4).
//! - [`backend`]: device backend selection and debug/release `sim` / `VILE_REAL_HID` guards.
//! - [`theme`]: the light and dark themes from the core colour tokens.

pub mod apply;
pub mod backend;
pub mod effects;
pub mod export;
pub mod menus;
#[cfg(feature = "screenshots")]
pub mod screenshots;
pub mod startup;
pub mod theme;
pub mod updater;
pub mod views;

pub use startup::{Approve, Close, Quit, Restart, WriteToKeyboard};
