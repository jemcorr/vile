//! UI-independent application model for the vile desktop app. Never depends on GPUI.

pub mod app;
pub mod apply_view;
pub mod changes;
pub mod focus;
pub mod geometry;
pub mod guards;
pub mod inspector;
pub mod journals;
pub mod picker;
pub mod registry;
pub mod selection;
pub mod settings;
pub mod slots;
pub mod style;
pub mod toasts;

// Dependencies the skeleton modules will use; keeps the unused-dependency lint quiet until then.
use vile_apply as _;
use vile_core as _;
use vile_plan as _;
use vile_session as _;
