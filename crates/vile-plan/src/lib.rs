//! Write planning for Vial keyboards, without any device I/O.
//!
//! A plan turns a baseline snapshot and a staged document (or a raw image,
//! for a byte-exact restore) into bounded, typed operations on stored
//! values, after a three-way merge with a fresh read. A plan is a value:
//! this crate builds no request bytes and holds no transport. The read
//! allowlist in `vile_device::protocol` is the only packet codec in vile,
//! and it encodes reads only.
//!
//! `-1` in a `.vil` means "no key here"; see [`Image::with_document`] for
//! how a plan keeps the stored value there.
pub mod execute;
pub mod image;
pub mod journal;
pub mod plan;

pub use execute::{FieldState, Outcome, Reconciliation, StepTarget, Stop, execute, reconcile};
pub use image::{Field, Identity, Image, Refusal, Shape, Value};
pub use journal::{Event, Header, Journal, Record, load};
pub use plan::{
    Approved, Conflict, MixedState, Operation, Plan, PlanError, Resolution, Staged, Step, plan,
    show,
};
