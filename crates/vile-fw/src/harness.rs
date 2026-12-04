//! The FFI binding and transport; compiled only when build.rs built the
//! firmware sources.
use std::sync::{Mutex, MutexGuard, OnceLock};

use libloading::Library;
use vile_device::protocol::{self, ReadRequest};
use vile_device::write::{self, WriteRequest, WriteTransport};
use vile_device::{ReadTransport, TransportError};
use vile_sim::{Profile, SimState};

use crate::PROFILES;

/// The `vile_fw_*` entry points of one profile's library.
#[allow(unsafe_code)]
struct Api {
    erase: unsafe extern "C" fn(u8),
    eeprom_size: unsafe extern "C" fn() -> u32,
    eeprom_read: unsafe extern "C" fn(*mut u8, u32),
    boot: unsafe extern "C" fn(),
    exchange: unsafe extern "C" fn(*const u8, *mut u8) -> i32,
    bootloader_jumps: unsafe extern "C" fn() -> i32,
    key_events: unsafe extern "C" fn() -> i32,
    set_matrix_row: unsafe extern "C" fn(u8, u32),
    unlocked: unsafe extern "C" fn() -> i32,
    unlock_in_progress: unsafe extern "C" fn() -> i32,
    set_unlock_in_progress: unsafe extern "C" fn(i32),
    seed_keycode: unsafe extern "C" fn(u8, u8, u8, u16),
    seed_encoder: unsafe extern "C" fn(u8, u8, u8, u16) -> i32,
    seed_layout_options: unsafe extern "C" fn(u32),
    seed_macro_buffer: unsafe extern "C" fn(u16, u16, *mut u8),
    seed_tap_dance: unsafe extern "C" fn(u8, *const u8) -> i32,
    seed_combo: unsafe extern "C" fn(u8, *const u8) -> i32,
    seed_key_override: unsafe extern "C" fn(u8, *const u8) -> i32,
    seed_alt_repeat_key: unsafe extern "C" fn(u8, *const u8) -> i32,
    seed_setting: unsafe extern "C" fn(u16, *const u8, u8) -> i32,
    advance_time: unsafe extern "C" fn(u32),
    set_time: unsafe extern "C" fn(u32),
    simulate_async_tick: unsafe extern "C" fn(u32),
}

/// What `shim.c` returns when the build lacks the seeded feature.
const FEATURE_OFF: i32 = -100;

/// One loaded profile library. The firmware keeps its state in C globals,
/// so each library holds one instance, guarded by `lock`.
struct Instance {
    name: &'static str,
    api: Api,
    lock: Mutex<()>,
    // Keeps the function pointers in `api` valid; never unloaded.
    library: Library,
}

#[allow(unsafe_code)]
fn load(name: &'static str, path: &str) -> Result<Instance, String> {
    // SAFETY: the library is the one build.rs linked for this crate; its
    // initialisers are the C runtime's only.
    let library = unsafe { Library::new(path) }.map_err(|e| format!("loading {path}: {e}"))?;
    macro_rules! sym {
        ($name:literal) => {
            // SAFETY: the symbol is defined in shim.c with this signature.
            *unsafe { library.get(concat!("vile_fw_", $name, "\0").as_bytes()) }
                .map_err(|e| format!("{path}: {e}"))?
        };
    }
    // QMK's host test timer (platforms/test/timer.c), linked unprefixed.
    macro_rules! timer {
        ($name:literal) => {
            // SAFETY: platforms/test/timer.c defines the symbol with this
            // signature.
            *unsafe { library.get(concat!($name, "\0").as_bytes()) }
                .map_err(|e| format!("{path}: {e}"))?
        };
    }
    let api = Api {
        erase: sym!("erase"),
        eeprom_size: sym!("eeprom_size"),
        eeprom_read: sym!("eeprom_read"),
        boot: sym!("boot"),
        exchange: sym!("exchange"),
        bootloader_jumps: sym!("bootloader_jumps"),
        key_events: sym!("key_events"),
        set_matrix_row: sym!("set_matrix_row"),
        unlocked: sym!("unlocked"),
        unlock_in_progress: sym!("unlock_in_progress"),
        set_unlock_in_progress: sym!("set_unlock_in_progress"),
        seed_keycode: sym!("seed_keycode"),
        seed_encoder: sym!("seed_encoder"),
        seed_layout_options: sym!("seed_layout_options"),
        seed_macro_buffer: sym!("seed_macro_buffer"),
        seed_tap_dance: sym!("seed_tap_dance"),
        seed_combo: sym!("seed_combo"),
        seed_key_override: sym!("seed_key_override"),
        seed_alt_repeat_key: sym!("seed_alt_repeat_key"),
        seed_setting: sym!("seed_setting"),
        advance_time: timer!("advance_time"),
        set_time: timer!("set_time"),
        simulate_async_tick: timer!("simulate_async_tick"),
    };
    Ok(Instance {
        name,
        api,
        lock: Mutex::new(()),
        library,
    })
}

fn instance(profile: &str) -> Result<&'static Instance, String> {
    static INSTANCES: OnceLock<Result<Vec<Instance>, String>> = OnceLock::new();
    let instances = INSTANCES
        .get_or_init(|| {
            let paths = env!("VILE_FW_LIBRARIES");
            PROFILES
                .iter()
                .map(|name| {
                    let path = paths
                        .split(';')
                        .find_map(|entry| entry.strip_prefix(*name)?.strip_prefix('='))
                        .ok_or_else(|| format!("build.rs built no library for {name}"))?;
                    load(name, path)
                })
                .collect()
        })
        .as_ref()
        .map_err(Clone::clone)?;
    instances
        .iter()
        .find(|i| i.name == profile)
        .ok_or_else(|| format!("no harness profile {profile}; built: {PROFILES:?}"))
}

/// Exclusive access to one profile's firmware instance.
pub struct Firmware {
    instance: &'static Instance,
    _guard: MutexGuard<'static, ()>,
    log: Vec<([u8; 32], [u8; 32])>,
}

#[allow(unsafe_code)]
impl Firmware {
    fn lock(profile: &str) -> Result<Firmware, String> {
        let instance = instance(profile)?;
        // A panicking test leaves the lock poisoned; every constructor
        // erases and reboots, so the state is not shared.
        let guard = instance.lock.lock().unwrap_or_else(|e| e.into_inner());
        Ok(Firmware {
            instance,
            _guard: guard,
            log: Vec::new(),
        })
    }

    fn api(&self) -> &Api {
        &self.instance.api
    }

    /// The harness profile this instance runs.
    pub fn profile(&self) -> &'static str {
        self.instance.name
    }

    /// `profile`'s store filled with `fill`, then the firmware's start-up
    /// sequence: its own defaults on an empty store. Panics for a profile
    /// outside [`PROFILES`].
    pub fn erased(profile: &str, fill: u8) -> Firmware {
        let fw = Firmware::lock(profile).unwrap_or_else(|e| panic!("{e}"));
        // SAFETY: the C side is single-threaded; the lock serialises calls.
        unsafe {
            (fw.api().erase)(fill);
            (fw.api().boot)();
        }
        fw
    }

    /// The firmware after its defaults, with `state` stored through the
    /// firmware's own storage functions, then rebooted so `vial_init` and
    /// `qmk_settings_init` load it. The harness profile is the one named
    /// like `profile`.
    pub fn seeded(profile: &Profile, state: &SimState) -> Result<Firmware, String> {
        Firmware::seeded_as(&profile.capacity.name, profile, state)
    }

    /// [`Firmware::seeded`] on the harness profile `instance`, which must be
    /// built for `profile`'s shape (the experiment profiles reuse
    /// corne-owner's).
    pub fn seeded_as(
        instance: &str,
        profile: &Profile,
        state: &SimState,
    ) -> Result<Firmware, String> {
        let fw = Firmware::lock(instance)?;
        let api = fw.api();
        let (rows, cols) = (profile.rows, profile.cols);
        let encoders = usize::from(profile.capacity.encoders);
        // SAFETY: as in `erased`; every pointer is valid for its length.
        unsafe {
            (api.erase)(0xff);
            (api.boot)();
            for (i, pair) in state.keymap.as_chunks::<2>().0.iter().enumerate() {
                let code = u16::from_be_bytes(*pair);
                let (layer, rest) = (i / (rows * cols), i % (rows * cols));
                (api.seed_keycode)(layer as u8, (rest / cols) as u8, (rest % cols) as u8, code);
            }
            let check = |what: &str, i: usize, r: i32| match r {
                0 => Ok(()),
                FEATURE_OFF => Err(format!("{} is built without {what}", fw.profile())),
                r => Err(format!("seeding {what} {i} returned {r}")),
            };
            for (i, pair) in state.encoders.iter().enumerate() {
                let (layer, index) = ((i / encoders) as u8, (i % encoders) as u8);
                // Direction 0 is counter-clockwise: vial_get_encoder
                // answers get_encoder(clockwise = false) in reply bytes 0-1
                // (vial.c 133-138).
                check("encoder", i, (api.seed_encoder)(layer, index, 0, pair[0]))?;
                check("encoder", i, (api.seed_encoder)(layer, index, 1, pair[1]))?;
            }
            (api.seed_layout_options)(state.layout_options);
            let mut macros = state.macros.clone();
            (api.seed_macro_buffer)(0, macros.len() as u16, macros.as_mut_ptr());
            for (i, e) in state.tap_dance.iter().enumerate() {
                check("tap dance", i, (api.seed_tap_dance)(i as u8, e.as_ptr()))?;
            }
            for (i, e) in state.combo.iter().enumerate() {
                check("combo", i, (api.seed_combo)(i as u8, e.as_ptr()))?;
            }
            for (i, e) in state.key_override.iter().enumerate() {
                check(
                    "key override",
                    i,
                    (api.seed_key_override)(i as u8, e.as_ptr()),
                )?;
            }
            for (i, e) in state.alt_repeat_key.iter().enumerate() {
                check(
                    "alt repeat key",
                    i,
                    (api.seed_alt_repeat_key)(i as u8, e.as_ptr()),
                )?;
            }
            for (qsid, value) in &state.settings {
                let r = (api.seed_setting)(*qsid, value.as_ptr(), value.len() as u8);
                check("setting", usize::from(*qsid), r)?;
            }
            (api.boot)();
        }
        Ok(fw)
    }

    /// Reruns the firmware's start-up sequence on the current store, as a
    /// reconnect does: `vial_init` and `qmk_settings_init` reload it.
    pub fn reboot(&mut self) {
        // SAFETY: as in `erased`.
        unsafe { (self.api().boot)() }
    }

    /// Stores one value through the firmware's own storage functions, the
    /// ones seeding uses. This is not a HID request: it reaches the store
    /// the way `dynamic_keymap_set_*` does when a write command lands, and
    /// lets M2 test plans and restores without any write packet in vile.
    pub fn store(&mut self, stored: Stored<'_>) -> Result<(), String> {
        let api = self.api();
        let check = |what: &str, r: i32| match r {
            0 => Ok(()),
            FEATURE_OFF => Err(format!("{} is built without {what}", self.profile())),
            r => Err(format!("storing {what} returned {r}")),
        };
        // SAFETY: as in `seeded`; every pointer is valid for its length and
        // entry buffers have the firmware's entry sizes.
        unsafe {
            match stored {
                Stored::Keycode {
                    layer,
                    row,
                    col,
                    code,
                } => {
                    (api.seed_keycode)(layer, row, col, code);
                    Ok(())
                }
                // Direction 0 is the firmware's clockwise = false, as in
                // `seeded`.
                Stored::Encoder {
                    layer,
                    index,
                    direction,
                    code,
                } => check(
                    "encoders",
                    (api.seed_encoder)(layer, index, u8::from(direction != 0), code),
                ),
                Stored::LayoutOptions(value) => {
                    (api.seed_layout_options)(value);
                    Ok(())
                }
                Stored::MacroBuffer(bytes) => {
                    let mut copy = bytes.to_vec();
                    (api.seed_macro_buffer)(0, copy.len() as u16, copy.as_mut_ptr());
                    Ok(())
                }
                Stored::TapDance(index, e) => {
                    check("tap dance", (api.seed_tap_dance)(index, e.as_ptr()))
                }
                Stored::Combo(index, e) => check("combos", (api.seed_combo)(index, e.as_ptr())),
                Stored::KeyOverride(index, e) => {
                    check("key overrides", (api.seed_key_override)(index, e.as_ptr()))
                }
                Stored::AltRepeatKey(index, e) => check(
                    "alt repeat keys",
                    (api.seed_alt_repeat_key)(index, e.as_ptr()),
                ),
                Stored::Setting(qsid, value) => check(
                    "settings",
                    (api.seed_setting)(qsid, value.as_ptr(), value.len() as u8),
                ),
            }
        }
    }

    /// Sends one 32-byte packet through `raw_hid_receive` and returns the
    /// buffer the firmware passed to `raw_hid_send`.
    pub fn exchange_payload(&mut self, payload: [u8; 32]) -> Result<[u8; 32], TransportError> {
        assert!(
            protocol::is_read_payload(&payload),
            "the harness received a command outside the read set: {payload:02x?}"
        );
        let mut reply = [0u8; 32];
        // SAFETY: both buffers are 32 bytes.
        let sends = unsafe { (self.api().exchange)(payload.as_ptr(), reply.as_mut_ptr()) };
        if sends != 1 {
            return Err(TransportError::Io(format!(
                "firmware called raw_hid_send {sends} times for one request"
            )));
        }
        self.log.push((payload, reply));
        Ok(reply)
    }

    /// Sends one allowlisted write through `raw_hid_receive`, so vial-qmk's
    /// own handler, unlock-in-progress filter and bounds checks decide what
    /// is stored. Panics on any packet `write::is_write_payload` refuses.
    pub fn exchange_write(&mut self, payload: [u8; 32]) -> Result<[u8; 32], TransportError> {
        assert!(
            write::is_write_payload(&payload),
            "the harness received a write outside the write allowlist: {payload:02x?}"
        );
        let mut reply = [0u8; 32];
        // SAFETY: both buffers are 32 bytes.
        let sends = unsafe { (self.api().exchange)(payload.as_ptr(), reply.as_mut_ptr()) };
        if sends != 1 {
            return Err(TransportError::Io(format!(
                "firmware called raw_hid_send {sends} times for one request"
            )));
        }
        self.log.push((payload, reply));
        Ok(reply)
    }

    /// Sends a packet for the vendor-extension experiment. Allowed: read
    /// payloads, unknown top-level command IDs, and unknown sub-IDs of
    /// `id_get_keyboard_value`. Every known write, unlock, lock, reset,
    /// save and bootloader command still panics, as in
    /// [`Firmware::exchange_payload`].
    pub fn exchange_experimental(&mut self, payload: [u8; 32]) -> Result<[u8; 32], TransportError> {
        assert!(
            experimental_payload_allowed(&payload),
            "the harness received a known non-read command: {payload:02x?}"
        );
        let mut reply = [0u8; 32];
        // SAFETY: both buffers are 32 bytes.
        let sends = unsafe { (self.api().exchange)(payload.as_ptr(), reply.as_mut_ptr()) };
        if sends != 1 {
            return Err(TransportError::Io(format!(
                "firmware called raw_hid_send {sends} times for one request"
            )));
        }
        self.log.push((payload, reply));
        Ok(reply)
    }

    /// How often the experiment's `raw_hid_receive_kb` ran, or None for a
    /// profile built without it.
    pub fn ext_hook_calls(&self) -> Option<i32> {
        // SAFETY: vendor_ext.c defines this symbol with this signature; the
        // library outlives the call.
        unsafe {
            let f = self
                .instance
                .library
                .get::<unsafe extern "C" fn() -> i32>(b"vile_fw_ext_hook_calls\0")
                .ok()?;
            Some(f())
        }
    }

    /// The whole EEPROM image.
    pub fn eeprom(&self) -> Vec<u8> {
        // SAFETY: the buffer has the size the firmware reports.
        unsafe {
            let mut out = vec![0; (self.api().eeprom_size)() as usize];
            (self.api().eeprom_read)(out.as_mut_ptr(), out.len() as u32);
            out
        }
    }

    /// Times `bootloader_jump` ran, and key events the firmware emitted.
    pub fn side_effects(&self) -> (i32, i32) {
        // SAFETY: plain reads of C counters.
        unsafe { ((self.api().bootloader_jumps)(), (self.api().key_events)()) }
    }

    /// `vial_unlocked` and `vial_unlock_in_progress`.
    pub fn lock_state(&self) -> (bool, bool) {
        // SAFETY: plain reads of C globals.
        unsafe {
            (
                (self.api().unlocked)() != 0,
                (self.api().unlock_in_progress)() != 0,
            )
        }
    }

    /// Marks an unlock as started (or ended) by another client, as
    /// `SimKeyboard`'s `Change::UnlockInProgress` does.
    pub fn set_unlock_in_progress(&mut self, value: bool) {
        // SAFETY: plain write of a C global.
        unsafe { (self.api().set_unlock_in_progress)(i32::from(value)) }
    }

    /// Sets the switch state of one matrix row (bit `col` = pressed).
    pub fn set_matrix_row(&mut self, row: u8, value: u32) {
        // SAFETY: the C side bounds-checks the row.
        unsafe { (self.api().set_matrix_row)(row, value) }
    }

    /// Moves QMK's virtual clock forward by `ms`; `timer_read` returns it
    /// (platforms/test/timer.c 69-72). Nothing else moves it.
    pub fn advance_time(&mut self, ms: u32) {
        // SAFETY: plain update of a C global.
        unsafe { (self.api().advance_time)(ms) }
    }

    /// Sets QMK's virtual clock to `ms` (platforms/test/timer.c 64-67).
    pub fn set_time(&mut self, ms: u32) {
        // SAFETY: plain update of a C global.
        unsafe { (self.api().set_time)(ms) }
    }

    /// From now on every timer read after the first adds `ms`
    /// (platforms/test/timer.c 24-26, 57-62).
    pub fn simulate_async_tick(&mut self, ms: u32) {
        // SAFETY: plain update of a C global.
        unsafe { (self.api().simulate_async_tick)(ms) }
    }

    /// Every request and reply so far, in order.
    pub fn log(&self) -> &[([u8; 32], [u8; 32])] {
        &self.log
    }
}

/// VIA command IDs vial-qmk `dd43959` handles (via.h 55-78). Anything else
/// reaches `raw_hid_receive_kb`.
const KNOWN_COMMANDS: std::ops::RangeInclusive<u8> = 0x01..=0x13;

/// True for a packet the vendor-extension experiment may send: a read, an
/// unknown top-level command ID, or an unknown `id_get_keyboard_value`
/// sub-ID. Never a known write or the Vial prefix's non-read commands.
pub fn experimental_payload_allowed(payload: &[u8; 32]) -> bool {
    let unknown_top = !KNOWN_COMMANDS.contains(&payload[0])
        && payload[0] != protocol::VIAL_PREFIX
        && payload[0] != protocol::UNHANDLED;
    let unknown_get_value = payload[0] == 0x02 && !(0x01..=0x05).contains(&payload[1]);
    protocol::is_read_payload(payload) || unknown_top || unknown_get_value
}

/// One stored value for [`Firmware::store`]. Entries carry the firmware's
/// stored bytes (no status byte); settings their little-endian bytes.
#[derive(Debug, Clone, Copy)]
pub enum Stored<'a> {
    Keycode {
        layer: u8,
        row: u8,
        col: u8,
        code: u16,
    },
    Encoder {
        layer: u8,
        index: u8,
        direction: u8,
        code: u16,
    },
    LayoutOptions(u32),
    MacroBuffer(&'a [u8]),
    TapDance(u8, &'a [u8; 10]),
    Combo(u8, &'a [u8; 10]),
    KeyOverride(u8, &'a [u8; 10]),
    AltRepeatKey(u8, &'a [u8; 6]),
    Setting(u16, &'a [u8]),
}

/// [`ReadTransport`] and [`WriteTransport`] over the harnessed firmware. It
/// never retries and sends nothing but [`ReadRequest`] and allowlisted
/// [`WriteRequest`] payloads. Its wait moves the virtual clock.
pub struct FirmwareTransport {
    pub firmware: Firmware,
    requests: Vec<ReadRequest>,
    writes: Vec<WriteRequest>,
    waited: u32,
    on_wait: Option<WaitHook>,
}

/// Called after each [`WriteTransport::wait`] with the firmware and the
/// total time waited so far, in ms: tests press, release or reboot there.
pub type WaitHook = Box<dyn FnMut(&mut Firmware, u32)>;

impl FirmwareTransport {
    pub fn new(firmware: Firmware) -> FirmwareTransport {
        FirmwareTransport {
            firmware,
            requests: Vec::new(),
            writes: Vec::new(),
            waited: 0,
            on_wait: None,
        }
    }

    /// Runs `hook` after every wait.
    pub fn on_wait(mut self, hook: WaitHook) -> FirmwareTransport {
        self.on_wait = Some(hook);
        self
    }

    pub fn requests(&self) -> &[ReadRequest] {
        &self.requests
    }

    /// Every write sent through this transport.
    pub fn writes(&self) -> &[WriteRequest] {
        &self.writes
    }

    /// The firmware, for a simulated reconnect: a new transport over the
    /// same running firmware, without a reboot.
    pub fn into_firmware(self) -> Firmware {
        self.firmware
    }
}

impl WriteTransport for FirmwareTransport {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError> {
        self.writes.push(request);
        self.firmware.exchange_write(request.payload())
    }

    /// Advances the firmware's virtual clock; no real time passes.
    fn wait(&mut self, duration: std::time::Duration) {
        let ms = u32::try_from(duration.as_millis()).unwrap_or(u32::MAX);
        self.waited = self.waited.saturating_add(ms);
        self.firmware.advance_time(ms);
        if let Some(hook) = &mut self.on_wait {
            hook(&mut self.firmware, self.waited);
        }
    }
}

impl ReadTransport for FirmwareTransport {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
        self.requests.push(request);
        self.firmware.exchange_payload(request.payload())
    }
}
