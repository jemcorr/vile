//! Where keyboards come from: real HID, or with the `sim` feature and
//! `VILE_SIM` set, simulated keyboards.
use vile_device::{DeviceBackend, HidBackend};

/// The environment variable that selects simulated keyboards.
pub const SIM_VAR: &str = "VILE_SIM";

/// Refusal for `VILE_SIM` in a build without the sim feature: a rehearsal
/// meant for the simulator must not fall through to a real keyboard.
pub const SIM_UNAVAILABLE: &str = "VILE_SIM is set, but this vile was built without the sim feature; rebuild with --features sim, or unset VILE_SIM to use real keyboards";

/// True when `VILE_SIM` is set, whether or not this build can honour it.
pub fn sim_requested() -> bool {
    std::env::var_os(SIM_VAR).is_some()
}

/// Real HID, or with the `sim` feature and `VILE_SIM` set, simulated
/// keyboards: `VILE_SIM=profile[=file.vil][,profile[=file.vil]...]`.
/// `VILE_SIM_UNLOCKED` leaves them unlocked; `VILE_SIM_HOLD_UNLOCK` holds
/// their unlock keys. Without the feature, `VILE_SIM` is refused.
pub fn from_env() -> Result<Box<dyn DeviceBackend>, String> {
    #[cfg(feature = "sim")]
    if let Ok(spec) = std::env::var(SIM_VAR) {
        return sim(&spec);
    }
    #[cfg(not(feature = "sim"))]
    if sim_requested() {
        return Err(SIM_UNAVAILABLE.to_string());
    }
    Ok(Box::new(
        HidBackend::new().map_err(|e| format!("cannot start HID: {e}"))?,
    ))
}

/// Simulated keyboards from a `VILE_SIM` spec.
#[cfg(feature = "sim")]
pub fn sim(spec: &str) -> Result<Box<dyn DeviceBackend>, String> {
    use std::path::Path;
    use vile_core::Document;
    use vile_sim::{Profile, SimBackend, SimKeyboard, shared};
    let mut backend = SimBackend::new();
    for part in spec.split(',').filter(|p| !p.is_empty()) {
        let (name, file) = match part.split_once('=') {
            Some((name, file)) => (name, Some(file)),
            None => (part, None),
        };
        if !Profile::names().contains(&name) {
            return Err(format!(
                "unknown simulator profile {name}; known: {}",
                Profile::names().join(", ")
            ));
        }
        let mut keyboard = match file {
            Some(file) => {
                let (doc, _) = Document::load(Path::new(file)).map_err(|e| crate::chain(&e))?;
                SimKeyboard::from_document(Profile::named(name), &doc)?
            }
            None => SimKeyboard::blank(Profile::named(name)),
        };
        // As Vial leaves a keyboard after writing a firmware keycode.
        keyboard.state_mut().unlocked = std::env::var_os("VILE_SIM_UNLOCKED").is_some();
        keyboard.hold_unlock_keys(std::env::var_os("VILE_SIM_HOLD_UNLOCK").is_some());
        backend.add(shared(keyboard));
    }
    Ok(Box::new(backend))
}
