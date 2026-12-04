//! The FFI binding and transport; compiled only when build.rs built the
//! firmware sources.
use std::sync::{Mutex, MutexGuard};

use vile_device::protocol::{self, ReadRequest};
use vile_device::{ReadTransport, TransportError};
use vile_sim::{Profile, SimState};

use crate::PROFILE;

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        pub fn vile_fw_erase(fill: u8);
        pub fn vile_fw_eeprom_size() -> u32;
        pub fn vile_fw_eeprom_read(out: *mut u8, len: u32);
        pub fn vile_fw_boot();
        pub fn vile_fw_exchange(request: *const u8, out: *mut u8) -> i32;
        pub fn vile_fw_bootloader_jumps() -> i32;
        pub fn vile_fw_key_events() -> i32;
        pub fn vile_fw_set_matrix_row(row: u8, value: u32);
        pub fn vile_fw_unlocked() -> i32;
        pub fn vile_fw_unlock_in_progress() -> i32;
        pub fn vile_fw_set_unlock_in_progress(value: i32);
        pub fn vile_fw_seed_keycode(layer: u8, row: u8, col: u8, keycode: u16);
        pub fn vile_fw_seed_encoder(layer: u8, index: u8, clockwise: u8, keycode: u16);
        pub fn vile_fw_seed_layout_options(value: u32);
        pub fn vile_fw_seed_macro_buffer(offset: u16, size: u16, data: *mut u8);
        pub fn vile_fw_seed_tap_dance(index: u8, entry: *const u8) -> i32;
        pub fn vile_fw_seed_combo(index: u8, entry: *const u8) -> i32;
        pub fn vile_fw_seed_key_override(index: u8, entry: *const u8) -> i32;
        pub fn vile_fw_seed_alt_repeat_key(index: u8, entry: *const u8) -> i32;
        pub fn vile_fw_seed_setting(qsid: u16, value: *const u8, len: u8) -> i32;
    }
}

/// The firmware keeps its state in C globals: one instance per process.
static FIRMWARE: Mutex<()> = Mutex::new(());

/// Exclusive access to the one firmware instance in this process.
pub struct Firmware {
    _guard: MutexGuard<'static, ()>,
    log: Vec<([u8; 32], [u8; 32])>,
}

#[allow(unsafe_code)]
impl Firmware {
    fn lock() -> Firmware {
        // A panicking test leaves the lock poisoned; every constructor
        // erases and reboots, so the state is not shared.
        let guard = FIRMWARE.lock().unwrap_or_else(|e| e.into_inner());
        Firmware {
            _guard: guard,
            log: Vec::new(),
        }
    }

    /// A store filled with `fill`, then the firmware's start-up sequence:
    /// its own defaults on an empty store.
    pub fn erased(fill: u8) -> Firmware {
        let fw = Firmware::lock();
        // SAFETY: the C side is single-threaded; the lock serialises calls.
        unsafe {
            ffi::vile_fw_erase(fill);
            ffi::vile_fw_boot();
        }
        fw
    }

    /// The firmware after its defaults, with `state` stored through the
    /// firmware's own storage functions, then rebooted so `vial_init` and
    /// `qmk_settings_init` load it. `profile` must be [`PROFILE`].
    pub fn seeded(profile: &Profile, state: &SimState) -> Result<Firmware, String> {
        if profile.capacity.name != PROFILE {
            return Err(format!(
                "the harness is built for {PROFILE}, not {}",
                profile.capacity.name
            ));
        }
        let fw = Firmware::erased(0xff);
        let (rows, cols) = (profile.rows, profile.cols);
        let encoders = usize::from(profile.capacity.encoders);
        // SAFETY: as in `erased`; every pointer is valid for its length.
        unsafe {
            for (i, pair) in state.keymap.as_chunks::<2>().0.iter().enumerate() {
                let code = u16::from_be_bytes(*pair);
                let (layer, rest) = (i / (rows * cols), i % (rows * cols));
                ffi::vile_fw_seed_keycode(
                    layer as u8,
                    (rest / cols) as u8,
                    (rest % cols) as u8,
                    code,
                );
            }
            for (i, pair) in state.encoders.iter().enumerate() {
                let (layer, index) = ((i / encoders) as u8, (i % encoders) as u8);
                // Direction 0 is clockwise (vial.c vial_get_encoder).
                ffi::vile_fw_seed_encoder(layer, index, 1, pair[0]);
                ffi::vile_fw_seed_encoder(layer, index, 0, pair[1]);
            }
            ffi::vile_fw_seed_layout_options(state.layout_options);
            let mut macros = state.macros.clone();
            ffi::vile_fw_seed_macro_buffer(0, macros.len() as u16, macros.as_mut_ptr());
            let check = |what: &str, i: usize, r: i32| match r {
                0 => Ok(()),
                r => Err(format!("seeding {what} {i} returned {r}")),
            };
            for (i, e) in state.tap_dance.iter().enumerate() {
                check(
                    "tap dance",
                    i,
                    ffi::vile_fw_seed_tap_dance(i as u8, e.as_ptr()),
                )?;
            }
            for (i, e) in state.combo.iter().enumerate() {
                check("combo", i, ffi::vile_fw_seed_combo(i as u8, e.as_ptr()))?;
            }
            for (i, e) in state.key_override.iter().enumerate() {
                check(
                    "key override",
                    i,
                    ffi::vile_fw_seed_key_override(i as u8, e.as_ptr()),
                )?;
            }
            for (i, e) in state.alt_repeat_key.iter().enumerate() {
                check(
                    "alt repeat key",
                    i,
                    ffi::vile_fw_seed_alt_repeat_key(i as u8, e.as_ptr()),
                )?;
            }
            for (qsid, value) in &state.settings {
                let r = ffi::vile_fw_seed_setting(*qsid, value.as_ptr(), value.len() as u8);
                check("setting", usize::from(*qsid), r)?;
            }
            ffi::vile_fw_boot();
        }
        Ok(fw)
    }

    /// Sends one 32-byte packet through `raw_hid_receive` and returns the
    /// buffer the firmware passed to `raw_hid_send`.
    fn exchange_payload(&mut self, payload: [u8; 32]) -> Result<[u8; 32], TransportError> {
        assert!(
            protocol::is_read_payload(&payload),
            "the harness received a command outside the read set: {payload:02x?}"
        );
        let mut reply = [0u8; 32];
        // SAFETY: both buffers are 32 bytes.
        let sends = unsafe { ffi::vile_fw_exchange(payload.as_ptr(), reply.as_mut_ptr()) };
        if sends != 1 {
            return Err(TransportError::Io(format!(
                "firmware called raw_hid_send {sends} times for one request"
            )));
        }
        self.log.push((payload, reply));
        Ok(reply)
    }

    /// The whole EEPROM image.
    pub fn eeprom(&self) -> Vec<u8> {
        // SAFETY: the buffer has the size the firmware reports.
        unsafe {
            let mut out = vec![0; ffi::vile_fw_eeprom_size() as usize];
            ffi::vile_fw_eeprom_read(out.as_mut_ptr(), out.len() as u32);
            out
        }
    }

    /// Times `bootloader_jump` ran, and key events the firmware emitted.
    pub fn side_effects(&self) -> (i32, i32) {
        // SAFETY: plain reads of C counters.
        unsafe { (ffi::vile_fw_bootloader_jumps(), ffi::vile_fw_key_events()) }
    }

    /// `vial_unlocked` and `vial_unlock_in_progress`.
    pub fn lock_state(&self) -> (bool, bool) {
        // SAFETY: plain reads of C globals.
        unsafe {
            (
                ffi::vile_fw_unlocked() != 0,
                ffi::vile_fw_unlock_in_progress() != 0,
            )
        }
    }

    /// Marks an unlock as started (or ended) by another client, as
    /// `SimKeyboard`'s `Change::UnlockInProgress` does.
    pub fn set_unlock_in_progress(&mut self, value: bool) {
        // SAFETY: plain write of a C global.
        unsafe { ffi::vile_fw_set_unlock_in_progress(i32::from(value)) }
    }

    /// Sets the switch state of one matrix row (bit `col` = pressed).
    pub fn set_matrix_row(&mut self, row: u8, value: u32) {
        // SAFETY: the C side bounds-checks the row.
        unsafe { ffi::vile_fw_set_matrix_row(row, value) }
    }

    /// Every request and reply so far, in order.
    pub fn log(&self) -> &[([u8; 32], [u8; 32])] {
        &self.log
    }
}

/// [`ReadTransport`] over the harnessed firmware. It never retries and never
/// sends anything but a [`ReadRequest`] payload.
pub struct FirmwareTransport {
    pub firmware: Firmware,
    requests: Vec<ReadRequest>,
}

impl FirmwareTransport {
    pub fn new(firmware: Firmware) -> FirmwareTransport {
        FirmwareTransport {
            firmware,
            requests: Vec::new(),
        }
    }

    pub fn requests(&self) -> &[ReadRequest] {
        &self.requests
    }
}

impl ReadTransport for FirmwareTransport {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
        self.requests.push(request);
        self.firmware.exchange_payload(request.payload())
    }
}
