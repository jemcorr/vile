//! Device backend selection and safety guards.
//!
//! Policy:
//! - Release builds never include `sim` (`compile_error!` below) and open real HID.
//! - Debug builds use simulated keyboards by default (requiring `--features sim`, or overriding
//!   with `VILE_SIM=...`) and refuse real HID unless `VILE_REAL_HID=1` is set.
//! - If `VILE_SIM` is set, it always wins over `VILE_REAL_HID=1` so a rehearsal never falls
//!   through to a physical keyboard.

#[cfg(all(feature = "sim", not(debug_assertions)))]
compile_error!("vile-desktop release builds must not enable the `sim` feature");

use vile_apply::backend::{SIM_UNAVAILABLE, SIM_VAR};
use vile_device::{DeviceBackend, HidBackend};

/// Environment variable that opts a debug build into real HID hardware.
pub const REAL_HID_VAR: &str = "VILE_REAL_HID";

/// Refusal when a debug build has neither `sim` compiled in nor `VILE_REAL_HID=1` set.
pub const DEBUG_NO_REAL_HID: &str = "debug builds do not open real HID without VILE_REAL_HID=1; rebuild with --features sim for simulated keyboards";

/// The default simulated keyboard spec used when a debug build with `--features sim` starts
/// without `VILE_SIM` or `VILE_REAL_HID=1`.
pub fn default_sim_spec() -> String {
    format!("corne-owner={}", crate::apply::SIM_LAYOUT)
}

/// Resolved backend policy for the device thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    /// Simulated keyboard backend initialized from the given spec.
    Sim(String),
    /// Physical USB HID backend.
    RealHid,
    /// Explicit refusal returned by the device thread on every job.
    Refuse(&'static str),
}

/// Pure policy resolver; separated from `std::env` so tests cover every combination.
pub fn select(
    debug_build: bool,
    has_sim_feature: bool,
    vile_sim: Option<&str>,
    real_hid: Option<&str>,
) -> Selection {
    if let Some(spec) = vile_sim {
        if has_sim_feature {
            Selection::Sim(spec.to_string())
        } else {
            Selection::Refuse(SIM_UNAVAILABLE)
        }
    } else if debug_build {
        if real_hid == Some("1") {
            Selection::RealHid
        } else if has_sim_feature {
            Selection::Sim(default_sim_spec())
        } else {
            Selection::Refuse(DEBUG_NO_REAL_HID)
        }
    } else {
        Selection::RealHid
    }
}

/// Resolves the backend policy from the current build configuration and environment variables.
pub fn select_from_env() -> Selection {
    let vile_sim = std::env::var(SIM_VAR).ok();
    let real_hid = std::env::var(REAL_HID_VAR).ok();
    select(
        cfg!(debug_assertions),
        cfg!(feature = "sim"),
        vile_sim.as_deref(),
        real_hid.as_deref(),
    )
}

/// Instantiates a [`DeviceBackend`] according to `selection`.
pub fn make_backend(selection: &Selection) -> Result<Box<dyn DeviceBackend>, String> {
    match selection {
        Selection::Refuse(msg) => Err((*msg).to_string()),
        Selection::RealHid => HidBackend::new()
            .map(|b| Box::new(b) as Box<dyn DeviceBackend>)
            .map_err(|e| format!("Cannot start HID: {e}")),
        Selection::Sim(spec) => {
            #[cfg(feature = "sim")]
            {
                vile_apply::backend::sim(spec)
            }
            #[cfg(not(feature = "sim"))]
            {
                let _ = spec;
                Err(SIM_UNAVAILABLE.to_string())
            }
        }
    }
}

/// Locks the environment-selected backend factory into the device worker thread.
pub fn install() -> Result<Selection, String> {
    let selection = select_from_env();
    let for_worker = selection.clone();
    vile_device::worker::install(Box::new(move || make_backend(&for_worker)))?;
    Ok(selection)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_with_sim_defaults_to_simulator() {
        assert_eq!(
            select(true, true, None, None),
            Selection::Sim(default_sim_spec())
        );
    }

    #[test]
    fn debug_without_sim_and_without_real_hid_refuses() {
        assert_eq!(
            select(true, false, None, None),
            Selection::Refuse(DEBUG_NO_REAL_HID)
        );
    }

    #[test]
    fn debug_non_one_real_hid_values_do_not_unlock_real_hid() {
        for value in ["", "0", "true", "yes", "2"] {
            assert_eq!(
                select(true, false, None, Some(value)),
                Selection::Refuse(DEBUG_NO_REAL_HID)
            );
            assert_eq!(
                select(true, true, None, Some(value)),
                Selection::Sim(default_sim_spec())
            );
        }
    }

    #[test]
    fn debug_real_hid_one_uses_real_hid_when_vile_sim_unset() {
        assert_eq!(select(true, false, None, Some("1")), Selection::RealHid);
        assert_eq!(select(true, true, None, Some("1")), Selection::RealHid);
    }

    #[test]
    fn vile_sim_overrides_real_hid() {
        assert_eq!(
            select(true, true, Some("corne-owner"), Some("1")),
            Selection::Sim("corne-owner".into())
        );
        assert_eq!(
            select(true, false, Some("corne-owner"), Some("1")),
            Selection::Refuse(SIM_UNAVAILABLE)
        );
        assert_eq!(
            select(false, false, Some("corne-owner"), None),
            Selection::Refuse(SIM_UNAVAILABLE)
        );
    }

    #[test]
    fn release_without_vile_sim_uses_real_hid() {
        assert_eq!(select(false, false, None, None), Selection::RealHid);
        assert_eq!(select(false, false, None, Some("0")), Selection::RealHid);
    }

    #[test]
    fn make_backend_honors_refuse() {
        let Err(msg) = make_backend(&Selection::Refuse(DEBUG_NO_REAL_HID)) else {
            panic!("refuse must return Err");
        };
        assert_eq!(msg, DEBUG_NO_REAL_HID);
    }
}
