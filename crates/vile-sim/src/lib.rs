//! `SimKeyboard`: an in-memory Vial keyboard for tests (layer 1 of the
//! device test plan in docs/vial-replacement-roadmap.md).
//!
//! It answers raw 32-byte VIA/Vial packets from its own state with a handler
//! that mirrors the firmware dispatch at the pinned vial-qmk revision
//! (`via.c` 211-467, `vial.c` 86-328). It accepts only the read commands that
//! `vile_device::protocol::is_read_payload` allows and the writes that
//! `vile_device::write::is_write_payload` allows, and panics on any other
//! packet, so a test that sends another write, unlock, lock, reset, save or
//! bootloader command fails immediately. It never implements those commands.
//!
//! This crate is a development dependency. Neither the app nor a release
//! build of the CLI depends on it.
pub mod uhid;

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use vile_core::{Document, Slot};
use vile_device::backend::identify_into;
use vile_device::protocol::{self, ReadRequest, VIAL_PREFIX};
use vile_device::write::{self, EntryKind, WriteRequest, WriteTransport};
use vile_device::{DeviceBackend, DeviceDescriptor, ReadTransport, TransportError};

/// Firmware capacities and build flags of a profile, with a citation for each.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capacity {
    pub name: String,
    /// Directory name of the profile whose `vial.json` this profile uses.
    pub definition: String,
    pub uid: u64,
    pub vial_protocol: u32,
    pub via_protocol: u16,
    pub vialrgb: bool,
    pub layers: u8,
    pub encoders: u8,
    /// `ENCODER_MAP_ENABLE`; without it `vial_get_encoder` is compiled out.
    pub encoder_map: bool,
    /// `VIA_EEPROM_LAYOUT_OPTIONS_SIZE`: bytes of the layout options value
    /// the firmware stores (1-4); the rest read back as 0.
    pub layout_options_size: u8,
    pub macro_count: u8,
    pub macro_buffer_size: u16,
    pub tap_dance: u8,
    pub combo: u8,
    pub key_override: u8,
    pub alt_repeat_key: u8,
    pub feature_bits: u8,
    /// Supported QSIDs, or None when `QMK_SETTINGS` is off.
    pub settings: Option<Vec<u16>>,
    /// `VIAL_UNLOCK_COMBO_ROWS` and `_COLS` as (row, col) pairs; empty for a
    /// `VIAL_INSECURE` build.
    pub unlock_keys: Vec<[u8; 2]>,
    /// `TAPPING_TERM`: the factory term of every tap dance.
    pub tapping_term: u16,
    /// Value of each supported QSID after `qmk_settings_reset`, or None when
    /// `QMK_SETTINGS` is off.
    pub factory_settings: Option<BTreeMap<u16, u32>>,
    pub sources: BTreeMap<String, String>,
}

/// A simulated firmware build: its definition and its capacities.
#[derive(Clone, Debug)]
pub struct Profile {
    pub capacity: Capacity,
    /// The `vial.json` bytes the firmware would embed, before compression.
    pub definition: Vec<u8>,
    /// The compressed definition the firmware serves through `vial_get_def`.
    pub compressed: Vec<u8>,
    pub rows: usize,
    pub cols: usize,
}

const PROFILES: &[(&str, &str)] = &[
    (
        "corne-owner",
        include_str!("../profiles/corne-owner/capacity.json"),
    ),
    (
        "crkbd-vial",
        include_str!("../profiles/crkbd-vial/capacity.json"),
    ),
    (
        "crkbd-vial-reduced",
        include_str!("../profiles/crkbd-vial-reduced/capacity.json"),
    ),
    (
        "bdn9-rev2",
        include_str!("../profiles/bdn9-rev2/capacity.json"),
    ),
    (
        "southpaw-fullsize",
        include_str!("../profiles/southpaw-fullsize/capacity.json"),
    ),
    ("elora", include_str!("../profiles/elora/capacity.json")),
    ("bigbae", include_str!("../profiles/bigbae/capacity.json")),
    (
        "winry315",
        include_str!("../profiles/winry315/capacity.json"),
    ),
];

/// Each definition with the bytes vial-qmk's build embeds for it: minified
/// JSON compressed by Python `lzma`, produced by
/// `tools/compress-definition.py` (the steps of vial-qmk's
/// `util/vial_generate_definition.py`). The vile-fw tests check that they
/// equal what the firmware serves.
const DEFINITIONS: &[(&str, &str, &[u8])] = &[
    (
        "corne-owner",
        include_str!("../profiles/corne-owner/vial.json"),
        include_bytes!("../profiles/corne-owner/vial.json.xz"),
    ),
    (
        "crkbd-vial",
        include_str!("../profiles/crkbd-vial/vial.json"),
        include_bytes!("../profiles/crkbd-vial/vial.json.xz"),
    ),
    (
        "bdn9-rev2",
        include_str!("../profiles/bdn9-rev2/vial.json"),
        include_bytes!("../profiles/bdn9-rev2/vial.json.xz"),
    ),
    (
        "southpaw-fullsize",
        include_str!("../profiles/southpaw-fullsize/vial.json"),
        include_bytes!("../profiles/southpaw-fullsize/vial.json.xz"),
    ),
    (
        "elora",
        include_str!("../profiles/elora/vial.json"),
        include_bytes!("../profiles/elora/vial.json.xz"),
    ),
    (
        "bigbae",
        include_str!("../profiles/bigbae/vial.json"),
        include_bytes!("../profiles/bigbae/vial.json.xz"),
    ),
    (
        "winry315",
        include_str!("../profiles/winry315/vial.json"),
        include_bytes!("../profiles/winry315/vial.json.xz"),
    ),
];

impl Profile {
    /// Names of the bundled profiles.
    pub fn names() -> Vec<&'static str> {
        PROFILES.iter().map(|(name, _)| *name).collect()
    }

    /// A bundled profile. Panics on an unknown name.
    pub fn named(name: &str) -> Profile {
        let (_, capacity) = PROFILES
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("unknown simulator profile {name}"));
        let capacity: Capacity = serde_json::from_str(capacity).expect("bundled capacity file");
        let (_, definition, compressed) = DEFINITIONS
            .iter()
            .find(|(n, _, _)| *n == capacity.definition)
            .expect("bundled definition");
        let mut profile =
            Profile::new(capacity, definition.as_bytes().to_vec()).expect("bundled profile");
        profile.compressed = compressed.to_vec();
        profile
    }

    /// A profile from a definition. Its compressed form is `definition`
    /// compressed as is with xz preset 6; bundled profiles replace it with
    /// the firmware's exact bytes.
    pub fn new(capacity: Capacity, definition: Vec<u8>) -> Result<Profile, String> {
        let value: serde_json::Value =
            serde_json::from_slice(&definition).map_err(|e| e.to_string())?;
        let dim = |key: &str| {
            value
                .pointer(&format!("/matrix/{key}"))
                .and_then(serde_json::Value::as_u64)
                .map(|n| n as usize)
                .ok_or(format!("definition has no matrix {key}"))
        };
        Ok(Profile {
            rows: dim("rows")?,
            cols: dim("cols")?,
            capacity,
            compressed: compress(&definition),
            definition,
        })
    }
}

/// Everything the firmware stores and reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimState {
    /// layers × rows × cols big-endian keycodes (nvm_dynamic_keymap.c 125-133).
    pub keymap: Vec<u8>,
    /// Index `layer * encoders + index`: [direction 0, direction 1].
    pub encoders: Vec<[u16; 2]>,
    pub layout_options: u32,
    /// The whole macro buffer, `macro_buffer_size` bytes.
    pub macros: Vec<u8>,
    pub tap_dance: Vec<[u8; 10]>,
    pub combo: Vec<[u8; 10]>,
    pub key_override: Vec<[u8; 10]>,
    pub alt_repeat_key: Vec<[u8; 6]>,
    /// Setting value bytes, little-endian, keyed by QSID.
    pub settings: BTreeMap<u16, Vec<u8>>,
    pub unlocked: bool,
    pub unlock_in_progress: bool,
}

/// A state change made by another program between two requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Keycode {
        layer: usize,
        row: usize,
        col: usize,
        code: u16,
    },
    MacroByte {
        offset: usize,
        value: u8,
    },
    LayoutOptions(u32),
    /// Another client started (true) or ended (false) an unlock.
    UnlockInProgress(bool),
}

/// An injected fault. `at` and `from` count requests from 1, including
/// requests that were already answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// No reply: the transport reports a timeout.
    DropReply { at: usize },
    /// The reply is replaced with pseudo-random bytes.
    Garble { at: usize, seed: u64 },
    /// Byte 0 of the reply names another command.
    WrongCommandEcho { at: usize },
    /// Only `len` bytes arrive.
    ShortRead { at: usize, len: usize },
    /// The device disconnects before answering this request and stays gone.
    DisconnectAt { at: usize },
    /// The request is echoed unchanged and state is untouched, as when the
    /// firmware skips a command. For a write this is echo-without-write.
    EchoWithoutEffect { at: usize },
    /// Another writer changes the state just before this request.
    ConcurrentWrite { at: usize, change: Change },
    /// The previous reply is delivered again.
    RepeatPrevious { at: usize },
    /// From this request on, every request waits `delay` and then times out.
    Stall { from: usize, delay: Duration },
    /// From this request on, every request waits `delay` and then answers.
    Slow { from: usize, delay: Duration },
}

pub struct SimKeyboard {
    profile: Profile,
    compressed: Vec<u8>,
    state: SimState,
    faults: Vec<Fault>,
    log: Vec<[u8; 32]>,
    last_reply: Option<[u8; 32]>,
    disconnected: bool,
    unlock: UnlockClock,
}

/// The unlock state outside [`SimState`]: the switch matrix, QMK's timer
/// and `vial_unlock_counter`/`vial_unlock_timer` (vial.c 35-36). The clock
/// moves only through [`SimKeyboard::advance_time`], as the harness's
/// virtual timer does (platforms/test/timer.c).
#[derive(Clone, Debug, Default)]
struct UnlockClock {
    matrix: Vec<u32>,
    now: u32,
    timer: u16,
    counter: i32,
}

fn compress(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = xz2::write::XzEncoder::new(Vec::new(), 6);
    encoder.write_all(bytes).expect("in-memory compression");
    encoder.finish().expect("in-memory compression")
}

impl SimKeyboard {
    /// A keyboard with every keycode KC_NO and every other value zero.
    pub fn blank(profile: Profile) -> SimKeyboard {
        let c = &profile.capacity;
        let layers = usize::from(c.layers);
        let state = SimState {
            keymap: vec![0; layers * profile.rows * profile.cols * 2],
            encoders: vec![[0, 0]; layers * usize::from(c.encoders)],
            layout_options: 0,
            macros: vec![0; usize::from(c.macro_buffer_size)],
            tap_dance: vec![[0; 10]; usize::from(c.tap_dance)],
            combo: vec![[0; 10]; usize::from(c.combo)],
            key_override: vec![[0; 10]; usize::from(c.key_override)],
            alt_repeat_key: vec![[0; 6]; usize::from(c.alt_repeat_key)],
            settings: c
                .settings
                .iter()
                .flatten()
                .map(|qsid| {
                    let width = protocol::setting_width(*qsid).unwrap_or(2);
                    (*qsid, vec![0; width])
                })
                .collect(),
            unlocked: false,
            unlock_in_progress: false,
        };
        SimKeyboard {
            compressed: profile.compressed.clone(),
            profile,
            state,
            faults: Vec::new(),
            log: Vec::new(),
            last_reply: None,
            disconnected: false,
            unlock: UnlockClock::default(),
        }
    }

    /// The state the firmware writes on an erased store
    /// (`eeconfig_init_via` → `dynamic_keymap_reset`, dynamic_keymap.c
    /// 116-180; `qmk_settings_reset`, qmk_settings.c 190-228). The keymap and
    /// encoders come from the firmware's flash keymap, which a profile does
    /// not record; they are KC_NO here, as in the vile-fw harness keymap.
    pub fn factory(profile: Profile) -> SimKeyboard {
        let mut kb = SimKeyboard::blank(profile);
        let c = kb.profile.capacity.clone();
        for td in &mut kb.state.tap_dance {
            td[8..10].copy_from_slice(&c.tapping_term.to_le_bytes());
        }
        for ko in &mut kb.state.key_override {
            // layers = ~0; options = negative_mod_up | required_mod_down |
            // trigger_down (vial.h vial_ko_option_activation_*).
            ko[4..6].copy_from_slice(&u16::MAX.to_le_bytes());
            ko[9] = 0x07;
        }
        for (qsid, value) in c.factory_settings.iter().flatten() {
            if let Some(stored) = kb.state.settings.get_mut(qsid) {
                let width = stored.len();
                stored.copy_from_slice(&value.to_le_bytes()[..width]);
            }
        }
        kb
    }

    /// A keyboard whose stored configuration is `doc`. The document must
    /// have the profile's shape and capacities.
    pub fn from_document(profile: Profile, doc: &Document) -> Result<SimKeyboard, String> {
        let mut kb = SimKeyboard::blank(profile);
        let c = kb.profile.capacity.clone();
        let (rows, cols) = (kb.profile.rows, kb.profile.cols);
        if doc.layer_count() != usize::from(c.layers) || doc.rows() != rows || doc.cols() != cols {
            return Err(format!(
                "document is {}×{}×{}, profile {} is {}×{rows}×{cols}",
                doc.layer_count(),
                doc.rows(),
                doc.cols(),
                c.name,
                c.layers
            ));
        }
        for (l, layer) in doc.layout.iter().enumerate() {
            for (r, row) in layer.iter().enumerate() {
                for (col, slot) in row.iter().enumerate() {
                    if let Slot::Key(kc) = slot {
                        kb.set_keycode(l, r, col, kc.code());
                    }
                }
            }
        }
        let encoders = usize::from(c.encoders);
        if let Some(layout) = &doc.encoder_layout {
            for (l, layer) in layout.iter().enumerate() {
                if layer.len() != encoders {
                    return Err(format!(
                        "document has {} encoders, profile has {encoders}",
                        layer.len()
                    ));
                }
                for (e, pair) in layer.iter().enumerate() {
                    let code = |slot: Slot| match slot {
                        Slot::Key(kc) => kc.code(),
                        Slot::Absent => 0,
                    };
                    kb.state.encoders[l * encoders + e] = [code(pair[0]), code(pair[1])];
                }
            }
        } else if encoders != 0 {
            return Err("document has no encoder_layout".into());
        }
        kb.state.layout_options = u32::try_from(doc.layout_options.max(0))
            .map_err(|_| "layout_options does not fit 32 bits".to_string())?;
        if doc.macros.len() != usize::from(c.macro_count) {
            return Err(format!(
                "document has {} macros, profile has {}",
                doc.macros.len(),
                c.macro_count
            ));
        }
        let mut buffer = Vec::new();
        for m in &doc.macros {
            buffer.extend(protocol::encode_macro(&m.actions));
            buffer.push(0);
        }
        if buffer.len() > kb.state.macros.len() {
            return Err("macros exceed the macro buffer".into());
        }
        kb.state.macros[..buffer.len()].copy_from_slice(&buffer);
        let count = |n: Option<usize>, cap: u8, what: &str| {
            if n.unwrap_or(0) == usize::from(cap) {
                Ok(())
            } else {
                Err(format!(
                    "document has {} {what}, profile has {cap}",
                    n.unwrap_or(0)
                ))
            }
        };
        count(
            doc.tap_dance.as_ref().map(Vec::len),
            c.tap_dance,
            "tap dances",
        )?;
        count(doc.combo.as_ref().map(Vec::len), c.combo, "combos")?;
        count(
            doc.key_override.as_ref().map(Vec::len),
            c.key_override,
            "key overrides",
        )?;
        count(
            doc.alt_repeat_key.as_ref().map(Vec::len),
            c.alt_repeat_key,
            "alt repeat keys",
        )?;
        for (i, td) in doc.tap_dance.iter().flatten().enumerate() {
            kb.state.tap_dance[i] = le_words([
                td.on_tap.code(),
                td.on_hold.code(),
                td.on_double_tap.code(),
                td.on_tap_hold.code(),
                td.tapping_term,
            ]);
        }
        for (i, combo) in doc.combo.iter().flatten().enumerate() {
            kb.state.combo[i] = le_words([
                combo.keys[0].code(),
                combo.keys[1].code(),
                combo.keys[2].code(),
                combo.keys[3].code(),
                combo.output.code(),
            ]);
        }
        for (i, ko) in doc.key_override.iter().flatten().enumerate() {
            let mut e = [0; 10];
            e[0..2].copy_from_slice(&ko.trigger.code().to_le_bytes());
            e[2..4].copy_from_slice(&ko.replacement.code().to_le_bytes());
            e[4..6].copy_from_slice(&ko.layers.to_le_bytes());
            e[6] = ko.trigger_mods;
            e[7] = ko.negative_mod_mask;
            e[8] = ko.suppressed_mods;
            e[9] = ko.options;
            kb.state.key_override[i] = e;
        }
        for (i, ar) in doc.alt_repeat_key.iter().flatten().enumerate() {
            let mut e = [0; 6];
            e[0..2].copy_from_slice(&ar.keycode.code().to_le_bytes());
            e[2..4].copy_from_slice(&ar.alt_keycode.code().to_le_bytes());
            e[4] = ar.allowed_mods;
            e[5] = ar.options;
            kb.state.alt_repeat_key[i] = e;
        }
        for setting in doc.settings.iter().flatten() {
            let qsid: u16 = setting
                .qsid
                .parse()
                .map_err(|_| format!("setting {} is not a QSID", setting.qsid))?;
            let Some(stored) = kb.state.settings.get_mut(&qsid) else {
                return Err(format!("profile does not support setting {qsid}"));
            };
            let width = stored.len();
            stored.copy_from_slice(&setting.value.to_le_bytes()[..width]);
        }
        Ok(kb)
    }

    pub fn with_fault(mut self, fault: Fault) -> SimKeyboard {
        self.faults.push(fault);
        self
    }

    pub fn add_fault(&mut self, fault: Fault) {
        self.faults.push(fault);
    }

    pub fn clear_faults(&mut self) {
        self.faults.clear();
        self.disconnected = false;
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn state(&self) -> &SimState {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut SimState {
        &mut self.state
    }

    /// Replaces the compressed definition the firmware serves.
    pub fn set_compressed_definition(&mut self, bytes: Vec<u8>) {
        self.compressed = bytes;
    }

    /// Every payload received, in order, including unanswered ones.
    pub fn log(&self) -> &[[u8; 32]] {
        &self.log
    }

    pub fn set_keycode(&mut self, layer: usize, row: usize, col: usize, code: u16) {
        let at = ((layer * self.profile.rows + row) * self.profile.cols + col) * 2;
        self.state.keymap[at..at + 2].copy_from_slice(&code.to_be_bytes());
    }

    /// Sets the switch state of one matrix row (bit `col` = pressed), as
    /// the harness's `Firmware::set_matrix_row`.
    pub fn set_matrix_row(&mut self, row: u8, bits: u32) {
        let row = usize::from(row);
        if row < self.profile.rows {
            if self.unlock.matrix.len() <= row {
                self.unlock.matrix.resize(row + 1, 0);
            }
            self.unlock.matrix[row] = bits;
        }
    }

    /// Presses (true) or releases every key of the unlock combo.
    pub fn hold_unlock_keys(&mut self, held: bool) {
        for [row, col] in self.profile.capacity.unlock_keys.clone() {
            let bits = self
                .unlock
                .matrix
                .get(usize::from(row))
                .copied()
                .unwrap_or(0);
            let bit = 1u32 << col;
            self.set_matrix_row(row, if held { bits | bit } else { bits & !bit });
        }
    }

    fn pressed(&self, row: u8, col: u8) -> bool {
        self.unlock
            .matrix
            .get(usize::from(row))
            .is_some_and(|bits| bits & (1 << col) != 0)
    }

    /// Moves the keyboard's clock forward, as `advance_time` on the harness.
    pub fn advance_time(&mut self, ms: u32) {
        self.unlock.now = self.unlock.now.wrapping_add(ms);
    }

    /// The firmware's start-up as the harness models it (`vile_fw_boot`):
    /// locked, no unlock in progress, no key held, the clock at zero. The
    /// unlock counter keeps its value, as the harness's static does (a
    /// board zeroes it at power-up; vile reads it only during an unlock).
    pub fn reboot(&mut self) {
        self.state.unlocked = false;
        self.state.unlock_in_progress = false;
        self.unlock.matrix.clear();
        self.unlock.now = 0;
    }

    fn apply(&mut self, change: Change) {
        match change {
            Change::Keycode {
                layer,
                row,
                col,
                code,
            } => self.set_keycode(layer, row, col, code),
            Change::MacroByte { offset, value } => self.state.macros[offset] = value,
            Change::LayoutOptions(value) => self.state.layout_options = value,
            Change::UnlockInProgress(value) => self.state.unlock_in_progress = value,
        }
    }

    /// One exchange with faults applied, as a HID transport would see it.
    pub fn exchange(&mut self, payload: [u8; 32]) -> Result<[u8; 32], TransportError> {
        self.log.push(payload);
        assert!(
            allowed(&payload),
            "SimKeyboard received a command outside the read and write sets: {payload:02x?}"
        );
        let n = self.log.len();
        if self.disconnected {
            return Err(TransportError::Disconnected);
        }
        let mut echo = false;
        for fault in self.faults.clone() {
            match fault {
                Fault::DisconnectAt { at } if n >= at => {
                    self.disconnected = true;
                    return Err(TransportError::Disconnected);
                }
                Fault::Stall { from, delay } if n >= from => {
                    std::thread::sleep(delay);
                    return Err(TransportError::Timeout);
                }
                Fault::Slow { from, delay } if n >= from => std::thread::sleep(delay),
                Fault::ConcurrentWrite { at, change } if n == at => self.apply(change),
                Fault::EchoWithoutEffect { at } if n == at => echo = true,
                _ => {}
            }
        }
        let mut reply = if echo { payload } else { self.handle(payload) };
        for fault in &self.faults {
            match *fault {
                Fault::DropReply { at } if n == at => return Err(TransportError::Timeout),
                Fault::ShortRead { at, len } if n == at => {
                    return Err(TransportError::ShortRead(len));
                }
                Fault::Garble { at, seed } if n == at => {
                    let mut x = seed | 1;
                    for b in &mut reply {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        *b = x as u8;
                    }
                }
                Fault::WrongCommandEcho { at } if n == at => {
                    reply[0] = if payload[0] == 0x11 { 0x12 } else { 0x11 };
                }
                Fault::RepeatPrevious { at } if n == at => {
                    if let Some(previous) = self.last_reply {
                        reply = previous;
                    }
                }
                _ => {}
            }
        }
        self.last_reply = Some(reply);
        Ok(reply)
    }

    /// The firmware's reply to one packet, without faults.
    pub fn handle(&mut self, mut msg: [u8; 32]) -> [u8; 32] {
        assert!(
            allowed(&msg),
            "SimKeyboard received a command outside the read and write sets: {msg:02x?}"
        );
        let c = &self.profile.capacity;
        // via.c 215-223: during an unlock only identity, definition and
        // unlock commands run; everything else is echoed.
        if self.state.unlock_in_progress
            && (msg[0] != VIAL_PREFIX || !matches!(msg[1], 0x00 | 0x01 | 0x02 | 0x05 | 0x06 | 0x07))
        {
            return msg;
        }
        match msg[0] {
            0x01 => msg[1..3].copy_from_slice(&c.via_protocol.to_be_bytes()),
            // via.c 157-167, 242-248: the stored low bytes, big-endian.
            0x02 => {
                let value = self.state.layout_options & self.layout_mask();
                msg[2..6].copy_from_slice(&value.to_be_bytes());
            }
            // via.c 284-288, 171-180: store the low bytes; the buffer is
            // returned untouched.
            write::SET_KEYBOARD_VALUE => {
                let value = write::receive(&msg)
                    .and_then(write::Received::layout_options)
                    .expect("checked by allowed()");
                self.state.layout_options = value & self.layout_mask();
            }
            // via.c 400-411: skipped while locked; otherwise the bytes
            // inside the buffer are stored (nvm_dynamic_keymap.c 259-268).
            // The buffer is returned untouched.
            write::MACRO_SET_BUFFER => {
                let (offset, bytes) = write::receive(&msg)
                    .and_then(write::Received::macro_chunk)
                    .expect("checked by allowed()");
                if self.state.unlocked {
                    for (i, b) in bytes.into_iter().enumerate() {
                        if let Some(slot) = self.state.macros.get_mut(usize::from(offset) + i) {
                            *slot = b;
                        }
                    }
                }
            }
            0x0c => msg[1] = c.macro_count,
            0x0d => msg[1..3].copy_from_slice(&c.macro_buffer_size.to_be_bytes()),
            0x0e => read_buffer(&self.state.macros, &mut msg),
            0x11 => msg[1] = c.layers,
            0x12 => read_buffer(&self.state.keymap, &mut msg),
            // via.c 302-305 and nvm_dynamic_keymap.c 137-143: store the
            // big-endian keycode unless the address is out of range; the
            // buffer is returned untouched.
            write::SET_KEYCODE => {
                let (layer, row, col, code) = write::receive(&msg)
                    .and_then(write::Received::key)
                    .expect("checked by allowed()");
                let (layer, row, col) = (usize::from(layer), usize::from(row), usize::from(col));
                if layer < usize::from(c.layers)
                    && row < self.profile.rows
                    && col < self.profile.cols
                {
                    self.set_keycode(layer, row, col, code);
                }
            }
            VIAL_PREFIX => self.vial(&mut msg),
            other => unreachable!("read set admitted 0x{other:02x}"),
        }
        msg
    }

    /// The bits of the layout options value the firmware stores.
    fn layout_mask(&self) -> u32 {
        match self.profile.capacity.layout_options_size {
            0 => 0,
            n @ 1..=3 => (1u32 << (8 * u32::from(n))) - 1,
            _ => u32::MAX,
        }
    }

    fn vial(&mut self, msg: &mut [u8; 32]) {
        let c = &self.profile.capacity;
        match msg[1] {
            0x00 => {
                *msg = [0; 32];
                msg[0..4].copy_from_slice(&c.vial_protocol.to_le_bytes());
                msg[4..12].copy_from_slice(&c.uid.to_le_bytes());
                if c.vialrgb {
                    msg[12] = 1;
                }
            }
            0x01 => {
                let size = u32::try_from(self.compressed.len()).unwrap_or(u32::MAX);
                msg[0..4].copy_from_slice(&size.to_le_bytes());
            }
            0x02 => {
                let start = (usize::from(msg[2]) + (usize::from(msg[3]) << 8)) * 32;
                if start < self.compressed.len() {
                    let end = (start + 32).min(self.compressed.len());
                    msg[..end - start].copy_from_slice(&self.compressed[start..end]);
                }
            }
            0x03 if c.encoder_map => {
                let (layer, index) = (usize::from(msg[2]), usize::from(msg[3]));
                let encoders = usize::from(c.encoders);
                let pair = if layer < usize::from(c.layers) && index < encoders {
                    self.state.encoders[layer * encoders + index]
                } else {
                    [0, 0]
                };
                msg[0..2].copy_from_slice(&pair[0].to_be_bytes());
                msg[2..4].copy_from_slice(&pair[1].to_be_bytes());
            }
            0x03 => {}
            // vial.c 141-143, nvm_dynamic_keymap.c 159-165: QK_BOOT becomes 0
            // while locked (vial.c 80-84); a layer or index out of range is
            // ignored. The buffer is returned untouched. Compiled out
            // without ENCODER_MAP_ENABLE: echoed.
            write::SET_ENCODER if c.encoder_map => {
                let (layer, index, direction, mut code) = write::receive(msg)
                    .and_then(write::Received::encoder)
                    .expect("checked by allowed()");
                if code == write::QK_BOOT && !self.state.unlocked {
                    code = 0;
                }
                let encoders = usize::from(c.encoders);
                let (layer, index) = (usize::from(layer), usize::from(index));
                if layer < usize::from(c.layers) && index < encoders {
                    self.state.encoders[layer * encoders + index][usize::from(direction)] = code;
                }
            }
            write::SET_ENCODER => {}
            0x05 => {
                *msg = [0xff; 32];
                msg[0] = u8::from(self.state.unlocked);
                msg[1] = u8::from(self.state.unlock_in_progress);
                // vial.c 153-158: then the keys to hold, as (row, col) pairs.
                for (slot, key) in msg[2..]
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(&c.unlock_keys)
                {
                    *slot = *key;
                }
            }
            // vial.c 162-167: start an unlock; the buffer is returned.
            write::UNLOCK_START => {
                self.state.unlock_in_progress = true;
                self.unlock.counter = i32::from(vile_device::unlock::COUNTER_MAX);
                self.unlock.timer = self.unlock.now as u16;
            }
            // vial.c 168-195: count down while every combo key is held and
            // more than 100 ms passed since the last count; otherwise
            // start over. Unlocked at zero.
            write::UNLOCK_POLL => {
                if self.state.unlock_in_progress {
                    let holding = c.unlock_keys.iter().all(|[r, col]| self.pressed(*r, *col));
                    let elapsed = (self.unlock.now as u16).wrapping_sub(self.unlock.timer);
                    if elapsed > 100 && holding {
                        self.unlock.timer = self.unlock.now as u16;
                        self.unlock.counter -= 1;
                        if self.unlock.counter == 0 {
                            self.state.unlock_in_progress = false;
                            self.state.unlocked = true;
                        }
                    } else {
                        self.unlock.counter = i32::from(vile_device::unlock::COUNTER_MAX);
                    }
                }
                msg[0] = u8::from(self.state.unlocked);
                msg[1] = u8::from(self.state.unlock_in_progress);
                msg[2] = self.unlock.counter as u8;
            }
            // vial.c 196-201: lock; the buffer is returned.
            write::LOCK => self.state.unlocked = false,
            0x09 => {
                // vial.c 200-208, qmk_settings.c 230-247: IDs above `gt` in
                // table order (ascending), 16 per reply, the rest 0xFF.
                let after = u16::from_le_bytes([msg[2], msg[3]]);
                *msg = [0xff; 32];
                let ids = c.settings.iter().flatten().filter(|qsid| **qsid > after);
                for (slot, qsid) in msg.as_chunks_mut::<2>().0.iter_mut().zip(ids) {
                    *slot = qsid.to_le_bytes();
                }
            }
            0x0a if c.settings.is_some() => {
                let qsid = u16::from_le_bytes([msg[2], msg[3]]);
                match self.state.settings.get(&qsid) {
                    Some(value) => {
                        msg[0] = 0;
                        msg[1..1 + value.len()].copy_from_slice(value);
                    }
                    None => msg[0] = 0xff,
                }
            }
            0x0a => {}
            // vial.c 216-221, qmk_settings.c 269-286: store the value at
            // the setting's width; status 0, or -1 for a QSID the firmware
            // lacks. Compiled out without QMK settings: echoed.
            write::SETTINGS_SET if c.settings.is_some() => {
                let (qsid, value) = write::receive(msg)
                    .and_then(write::Received::setting)
                    .expect("checked by allowed()");
                let listed = c.settings.iter().flatten().any(|q| *q == qsid);
                match self.state.settings.get_mut(&qsid) {
                    Some(stored) if listed => {
                        let width = stored.len();
                        stored.copy_from_slice(&value.to_le_bytes()[..width]);
                        msg[0] = 0;
                    }
                    _ => msg[0] = 0xff,
                }
            }
            write::SETTINGS_SET => {}
            0x0d => self.dynamic(msg),
            other => unreachable!("read set admitted Vial 0x{other:02x}"),
        }
    }

    fn dynamic(&mut self, msg: &mut [u8; 32]) {
        let c = &self.profile.capacity;
        let index = usize::from(msg[3]);
        let entry = |msg: &mut [u8; 32], bytes: Option<&[u8]>, len: usize| match bytes {
            Some(bytes) => {
                msg[0] = 0;
                msg[1..1 + len].copy_from_slice(bytes);
            }
            None => {
                // nvm_dynamic_keymap.c 303-305: -1, with the zeroed entry copied.
                msg[0] = 0xff;
                msg[1..1 + len].fill(0);
            }
        };
        match msg[2] {
            0x00 => {
                *msg = [0; 32];
                msg[0] = c.tap_dance;
                msg[1] = c.combo;
                msg[2] = c.key_override;
                msg[3] = c.alt_repeat_key;
                msg[31] = c.feature_bits;
            }
            0x01 if c.tap_dance > 0 => {
                let e = self.state.tap_dance.get(index).map(|e| &e[..]);
                entry(msg, e, 10);
            }
            0x03 if c.combo > 0 => {
                let e = self.state.combo.get(index).map(|e| &e[..]);
                entry(msg, e, 10);
            }
            0x05 if c.key_override > 0 => {
                let e = self.state.key_override.get(index).map(|e| &e[..]);
                entry(msg, e, 10);
            }
            0x07 if c.alt_repeat_key > 0 => {
                let e = self.state.alt_repeat_key.get(index).map(|e| &e[..]);
                entry(msg, e, 6);
            }
            // A disabled feature's getter is compiled out: the packet is echoed.
            0x01 | 0x03 | 0x05 | 0x07 => {}
            // vial.c 255-321, nvm_dynamic_keymap.c 313-384: store the
            // entry, status 0; -1 and nothing stored for an index at or
            // above the count. Compiled out when the feature is off.
            0x02 | 0x04 | 0x06 | 0x08 => {
                let (kind, _, mut bytes) = write::receive(msg)
                    .and_then(write::Received::entry)
                    .expect("checked by allowed()");
                if !self.state.unlocked {
                    firewall(kind, &mut bytes);
                }
                let state = &mut self.state;
                let slot: Option<&mut [u8]> = match kind {
                    EntryKind::TapDance if c.tap_dance > 0 => Some(
                        state
                            .tap_dance
                            .get_mut(index)
                            .map_or(&mut [][..], |e| &mut e[..]),
                    ),
                    EntryKind::Combo if c.combo > 0 => Some(
                        state
                            .combo
                            .get_mut(index)
                            .map_or(&mut [][..], |e| &mut e[..]),
                    ),
                    EntryKind::KeyOverride if c.key_override > 0 => Some(
                        state
                            .key_override
                            .get_mut(index)
                            .map_or(&mut [][..], |e| &mut e[..]),
                    ),
                    EntryKind::AltRepeatKey if c.alt_repeat_key > 0 => Some(
                        state
                            .alt_repeat_key
                            .get_mut(index)
                            .map_or(&mut [][..], |e| &mut e[..]),
                    ),
                    _ => None,
                };
                match slot {
                    None => {}
                    Some([]) => msg[0] = 0xff,
                    Some(stored) => {
                        stored.copy_from_slice(&bytes);
                        msg[0] = 0;
                    }
                }
            }
            other => unreachable!("read set admitted dynamic op 0x{other:02x}"),
        }
    }
}

/// `vial_keycode_firewall` (vial.c 80-84) on the fields vial.c passes
/// through it while locked: every tap dance keycode (259-262), a combo's
/// output but not its inputs (280), a key override's replacement (298),
/// both alt repeat keycodes (316-317). Only `QK_BOOT` becomes 0.
fn firewall(kind: EntryKind, bytes: &mut [u8]) {
    let words: &[usize] = match kind {
        EntryKind::TapDance => &[0, 1, 2, 3],
        EntryKind::Combo => &[4],
        EntryKind::KeyOverride => &[1],
        EntryKind::AltRepeatKey => &[0, 1],
    };
    for &w in words {
        let at = w * 2;
        if u16::from_le_bytes([bytes[at], bytes[at + 1]]) == write::QK_BOOT {
            bytes[at..at + 2].fill(0);
        }
    }
}

fn le_words(words: [u16; 5]) -> [u8; 10] {
    let mut out = [0; 10];
    for (i, w) in words.iter().enumerate() {
        out[i * 2..i * 2 + 2].copy_from_slice(&w.to_le_bytes());
    }
    out
}

/// via.c 393-399 and 420-426: offset big-endian, size at most 28, bytes past
/// the end read as zero.
fn read_buffer(source: &[u8], msg: &mut [u8; 32]) {
    let offset = usize::from(u16::from_be_bytes([msg[1], msg[2]]));
    let size = usize::from(msg[3]);
    if size > usize::from(protocol::MAX_CHUNK) {
        return;
    }
    for i in 0..size {
        msg[4 + i] = source.get(offset + i).copied().unwrap_or(0);
    }
}

/// A read or an allowlisted write.
fn allowed(payload: &[u8; 32]) -> bool {
    protocol::is_read_payload(payload) || write::is_write_payload(payload)
}

/// A shared simulated keyboard, so tests can inspect it while a reader uses it.
pub type SharedKeyboard = Arc<Mutex<SimKeyboard>>;

pub fn shared(keyboard: SimKeyboard) -> SharedKeyboard {
    Arc::new(Mutex::new(keyboard))
}

/// `ReadTransport` and `WriteTransport` over a simulated keyboard. It
/// encodes each request with `ReadRequest::payload` or
/// `WriteRequest::payload`, so the encoders are exercised as well.
pub struct SimTransport {
    keyboard: SharedKeyboard,
    requests: Vec<ReadRequest>,
    writes: Vec<WriteRequest>,
    waited: u32,
    on_wait: Option<WaitHook>,
}

/// Called after each [`WriteTransport::wait`] with the keyboard and the
/// total time waited so far, in ms: tests press, release or reboot there.
pub type WaitHook = Box<dyn FnMut(&mut SimKeyboard, u32) + Send>;

impl SimTransport {
    pub fn new(keyboard: SharedKeyboard) -> SimTransport {
        SimTransport {
            keyboard,
            requests: Vec::new(),
            writes: Vec::new(),
            waited: 0,
            on_wait: None,
        }
    }

    /// Runs `hook` after every wait.
    pub fn on_wait(mut self, hook: WaitHook) -> SimTransport {
        self.on_wait = Some(hook);
        self
    }

    pub fn requests(&self) -> &[ReadRequest] {
        &self.requests
    }

    /// Every write sent, failed ones included.
    pub fn writes(&self) -> &[WriteRequest] {
        &self.writes
    }

    pub fn keyboard(&self) -> &SharedKeyboard {
        &self.keyboard
    }
}

impl WriteTransport for SimTransport {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError> {
        self.writes.push(request);
        self.keyboard
            .lock()
            .expect("simulator lock")
            .exchange(request.payload())
    }

    /// Advances the simulated clock; no real time passes.
    fn wait(&mut self, duration: Duration) {
        let ms = u32::try_from(duration.as_millis()).unwrap_or(u32::MAX);
        self.waited = self.waited.saturating_add(ms);
        let mut keyboard = self.keyboard.lock().expect("simulator lock");
        keyboard.advance_time(ms);
        if let Some(hook) = &mut self.on_wait {
            hook(&mut keyboard, self.waited);
        }
    }
}

impl ReadTransport for SimTransport {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
        self.requests.push(request);
        self.keyboard
            .lock()
            .expect("simulator lock")
            .exchange(request.payload())
    }
}

/// A [`DeviceBackend`] over simulated keyboards, with paths `sim:0`,
/// `sim:1`, and so on in the order they were added.
#[derive(Default)]
pub struct SimBackend {
    keyboards: Vec<SharedKeyboard>,
}

impl SimBackend {
    pub fn new() -> SimBackend {
        SimBackend::default()
    }

    /// Adds a keyboard and returns its path.
    pub fn add(&mut self, keyboard: SharedKeyboard) -> String {
        self.keyboards.push(keyboard);
        format!("sim:{}", self.keyboards.len() - 1)
    }

    pub fn keyboard(&self, path: &str) -> Option<&SharedKeyboard> {
        let index: usize = path.strip_prefix("sim:")?.parse().ok()?;
        self.keyboards.get(index)
    }
}

fn hex_id(definition: &serde_json::Value, key: &str) -> u16 {
    definition
        .get(key)
        .and_then(serde_json::Value::as_str)
        .and_then(|s| u16::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .unwrap_or(0)
}

impl DeviceBackend for SimBackend {
    fn name(&self) -> &'static str {
        "sim"
    }

    fn list(&mut self) -> Result<Vec<DeviceDescriptor>, String> {
        let mut out = Vec::new();
        for (index, keyboard) in self.keyboards.iter().enumerate() {
            let definition: serde_json::Value = {
                let kb = keyboard.lock().expect("simulator lock");
                serde_json::from_slice(&kb.profile().definition).unwrap_or_default()
            };
            let mut descriptor = DeviceDescriptor {
                path: format!("sim:{index}"),
                vendor_id: hex_id(&definition, "vendorId"),
                product_id: hex_id(&definition, "productId"),
                product: definition
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string),
                serial: Some(format!("{}{index}", vile_device::backend::SERIAL_MARKER)),
                uid: None,
                vial_protocol: None,
                error: None,
                requests: 0,
            };
            identify_into(&mut SimTransport::new(keyboard.clone()), &mut descriptor);
            out.push(descriptor);
        }
        Ok(out)
    }

    fn open(&mut self, path: &str) -> Result<Box<dyn ReadTransport>, String> {
        let keyboard = self
            .keyboard(path)
            .ok_or_else(|| format!("{path} is not a connected Vial interface"))?;
        Ok(Box::new(SimTransport::new(keyboard.clone())))
    }

    fn open_writer(&mut self, path: &str) -> Result<Box<dyn write::ReadWrite>, String> {
        let keyboard = self
            .keyboard(path)
            .ok_or_else(|| format!("{path} is not a connected Vial interface"))?;
        Ok(Box::new(SimTransport::new(keyboard.clone())))
    }
}
