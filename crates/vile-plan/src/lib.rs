//! Write planning for Vial keyboards, without any device I/O.
//!
//! A plan turns a baseline snapshot and a staged document (or a raw image,
//! for a byte-exact restore) into bounded, typed operations on stored
//! values, after a three-way merge with a fresh read. A plan is a value.
//! This crate builds no packet bytes: [`DeviceWriter`] maps each operation to an
//! allowlisted `vile_device::write::WriteRequest` and sends it over a
//! transport the caller owns.
//!
//! `-1` in a `.vil` means "no key here"; see [`Image::with_document`] for
//! how a plan keeps the stored value there.
pub mod execute;
pub mod image;
pub mod journal;
pub mod macros;
pub mod plan;
pub mod writer;

pub use execute::{FieldState, Outcome, Reconciliation, StepTarget, Stop, execute, reconcile};
pub use image::{Field, Identity, Image, Refusal, Shape, Value};
pub use journal::{Event, Header, Journal, Record, load};
pub use macros::{MacroBuffer, MacroStep};
pub use plan::{
    Approved, Conflict, MixedState, Operation, Plan, PlanError, Resolution, Staged, Step,
    macro_span, plan, restore, show,
};
pub use writer::{
    DeviceIo, DeviceWriter, check_unlocked, op_needs_unlock, write_request, write_request_with,
};
