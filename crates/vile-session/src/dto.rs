//! Data transfer objects exchanged with the web view as JSON (camelCase).
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use vile_core::metadata::Names;
use vile_core::{KeyParts, KeyPartsPatch};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardKeyDto {
    pub id: String,
    pub row: usize,
    pub col: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub r: f64,
    pub rx: f64,
    pub ry: f64,
    pub secondary: Option<vile_core::board::KeyRect>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardDto {
    pub id: String,
    pub name: String,
    pub keys: Vec<BoardKeyDto>,
    pub can_mirror: bool,
    pub encoder_indices: Option<Vec<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyCellDto {
    pub id: String,
    pub wire: String,
    pub label: String,
    pub kind: String,
    pub changed: bool,
    pub path: String,
    pub code: u16,
    pub description: String,
    pub tooltip: String,
    pub previous: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLineDto {
    pub section: String,
    pub line: String,
    pub layer: Option<usize>,
    pub key_id: Option<String>,
    pub index: Option<usize>,
    pub field: Option<String>,
    pub old: String,
    pub new: String,
    pub old_description: String,
    pub new_description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComboDto {
    pub index: usize,
    pub keys: Vec<String>,
    pub output: String,
    pub output_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroActionDto {
    pub kind: String,
    pub keys: Vec<String>,
    pub text: String,
    pub delay: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroDto {
    pub index: usize,
    pub actions: Vec<MacroActionDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TapDanceDto {
    pub index: usize,
    pub on_tap: String,
    pub on_hold: String,
    pub on_double_tap: String,
    pub on_tap_hold: String,
    pub tapping_term: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyOverrideDto {
    pub index: usize,
    pub trigger: String,
    pub replacement: String,
    pub layers: u16,
    pub trigger_mods: u8,
    pub negative_mod_mask: u8,
    pub suppressed_mods: u8,
    pub options: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AltRepeatDto {
    pub index: usize,
    pub keycode: String,
    pub alt_keycode: String,
    pub allowed_mods: u8,
    pub options: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewModel {
    pub revision: u64,
    pub names: Names,
    pub keycodes: BTreeMap<String, KeycodeView>,
    pub pending_diff: Vec<DiffLineDto>,
    pub macro_bytes: usize,
    pub macro_capacity: Option<usize>,
    pub geometry_source: String,
    pub path: Option<String>,
    pub uid: String,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub layer_count: usize,
    pub board: Option<BoardDto>,
    pub layers: Vec<Vec<KeyCellDto>>,
    pub diff: Vec<DiffLineDto>,
    pub diff_base: String,
    pub baseline: BaselineDto,
    /// The changes as user-level actions, when there is at least one (`None` otherwise).
    pub story: Option<StoryDto>,
    pub warnings: Vec<String>,
    pub combos: Vec<ComboDto>,
    pub macros: Vec<MacroDto>,
    pub tap_dances: Vec<TapDanceDto>,
    pub key_overrides: Vec<KeyOverrideDto>,
    pub alt_repeat_keys: Vec<AltRepeatDto>,
    /// Every keycode that plays an existing macro or tap dance.
    pub slot_uses: Vec<SlotUseDto>,
    /// What copy and cut last put on the clipboard, when anything.
    pub clipboard: Option<ClipboardDto>,
    /// The last read of this document's keyboard, when there is one.
    pub keyboard: Option<KeyboardDto>,
}

/// One Vial interface as the keyboard picker lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDto {
    /// Pass this back to read the keyboard.
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub product: Option<String>,
    pub serial: Option<String>,
    /// Decimal, as `.vil` files store it.
    pub uid: Option<String>,
    pub vial_protocol: Option<u32>,
    /// Why this interface cannot be read.
    pub error: Option<String>,
}

impl From<&vile_device::DeviceDescriptor> for DeviceDto {
    fn from(d: &vile_device::DeviceDescriptor) -> DeviceDto {
        DeviceDto {
            path: d.path.clone(),
            vendor_id: d.vendor_id,
            product_id: d.product_id,
            product: d.product.clone(),
            serial: d.serial.clone(),
            uid: d.uid.map(|uid| uid.to_string()),
            vial_protocol: d.vial_protocol,
            error: d.error.clone(),
        }
    }
}

/// What was read from the keyboard, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyboardDto {
    pub product: Option<String>,
    pub path: String,
    pub uid: String,
    /// Unix time in milliseconds when the read ended.
    pub read_at_ms: u64,
    pub duration_ms: u64,
    /// Requests sent, the listing included. Every one was a read.
    pub requests: usize,
    pub definition_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHitDto {
    pub picker_label: String,
    pub summary: String,
    pub picker_group: String,
    pub code: Option<u16>,
    pub description: String,
    pub category: String,
    pub name: String,
    pub insert: String,
    pub complete: bool,
    pub label: String,
    pub group: String,
    pub matched: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyRefDto {
    pub layer: usize,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum OpDto {
    PatchFields {
        paths: Vec<String>,
        patch: KeyPartsPatch,
    },
    ReplaceFields {
        paths: Vec<String>,
        keycode: String,
    },
    Rename {
        kind: String,
        index: usize,
        name: String,
    },
    SetKeys {
        layer: usize,
        keys: Vec<String>,
        keycode: String,
    },
    ClearKeys {
        layer: usize,
        keys: Vec<String>,
    },
    TransparentKeys {
        layer: usize,
        keys: Vec<String>,
    },
    CopyKeys {
        layer: usize,
        keys: Vec<String>,
    },
    PasteKeys {
        layer: usize,
        keys: Vec<String>,
    },
    SwapKeys {
        a: Vec<KeyRefDto>,
        b: Vec<KeyRefDto>,
    },
    ClearLayer {
        layer: usize,
        transparent: bool,
    },
    CopyLayer {
        layer: usize,
    },
    PasteLayer {
        layer: usize,
    },
    CopyFeatureSlots {
        kind: String,
        indices: Vec<usize>,
    },
    CutFeatureSlots {
        kind: String,
        indices: Vec<usize>,
    },
    /// Pastes the clipboard into the selected slots (or consecutive slots from one of them).
    PasteFeatureSlots {
        kind: String,
        indices: Vec<usize>,
    },
    CopyFeatureSlotsTo {
        kind: String,
        from: Vec<usize>,
        to: Vec<usize>,
    },
    ClearFeatureSlots {
        kind: String,
        indices: Vec<usize>,
    },
    SetFeatureSlotsEnabled {
        kind: String,
        indices: Vec<usize>,
        enabled: bool,
    },
    SwapFeatureSlots {
        kind: String,
        a: usize,
        b: usize,
    },
    SwapLayers {
        a: usize,
        b: usize,
    },
    MoveLayer {
        from: usize,
        to: usize,
    },
    MirrorLayer {
        layer: usize,
        mode: String,
    },
    SetCombo {
        index: usize,
        keys: Vec<String>,
        output: String,
    },
    SetMacro {
        index: usize,
        actions: Vec<MacroActionDto>,
    },
    SetTapDance {
        index: usize,
        on_tap: String,
        on_hold: String,
        on_double_tap: String,
        on_tap_hold: String,
        tapping_term: u16,
    },
    SetKeyOverride {
        index: usize,
        trigger: String,
        replacement: String,
        layers: u16,
        trigger_mods: u8,
        negative_mod_mask: u8,
        suppressed_mods: u8,
        options: u8,
    },
    SetAltRepeat {
        index: usize,
        keycode: String,
        alt_keycode: String,
        allowed_mods: u8,
        options: u8,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeycodeView {
    pub code: u16,
    pub wire: String,
    pub label: String,
    pub description: String,
    pub tooltip: String,
    pub category: String,
    pub parts: KeyParts,
}

/// What the view compares with: the last save or the last Git commit (`ViewModel.diff_base`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineDto {
    /// Keycode fields whose baseline value differs from the current value, or that the
    /// current document no longer has, by the paths `Document::keycodes` uses.
    pub keycodes: BTreeMap<String, KeycodeView>,
    pub combos: Vec<ComboDto>,
    pub macros: Vec<MacroDto>,
    pub tap_dances: Vec<TapDanceDto>,
    pub key_overrides: Vec<KeyOverrideDto>,
    pub alt_repeat_keys: Vec<AltRepeatDto>,
    /// Names as last saved. Names are always compared with the last save.
    pub names: Names,
}

/// One key position, by layer and board key id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyAtDto {
    pub layer: usize,
    pub key_id: String,
}

/// One change as a user-level action. `value` is the keycode's wire name, `feature` is
/// "combo", "macro", "tapDance", "keyOverride" or "altRepeat".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum IntentDto {
    LayersReordered {
        order: Vec<usize>,
        renumbered: bool,
    },
    LayerFilled {
        layer: usize,
        value: String,
        keys: usize,
    },
    LayerCopied {
        from: usize,
        to: usize,
        keys: usize,
    },
    KeysSwapped {
        a: KeyAtDto,
        b: KeyAtDto,
    },
    KeyMoved {
        from: KeyAtDto,
        to: KeyAtDto,
    },
    KeysFilled {
        layer: usize,
        value: String,
        keys: Vec<String>,
    },
    SlotsSwapped {
        feature: String,
        a: usize,
        b: usize,
        renumbered: bool,
    },
    SlotCopied {
        feature: String,
        from: usize,
        to: usize,
    },
}

/// The changes explained as intents, with what the intents leave unexplained.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoryDto {
    pub intents: Vec<IntentDto>,
    /// Changes the intents do not explain, compared with the reference after the intents.
    pub rest: Vec<DiffLineDto>,
    /// Baseline values of that reference, for the rest rows.
    pub reference: BaselineDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroUsage {
    pub bytes: usize,
    pub action_bytes: Vec<usize>,
}

/// Where a keycode sits: a board key, a knob, or a field of a feature slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PlaceDto {
    Key {
        layer: usize,
        key_id: String,
    },
    Knob {
        layer: usize,
        knob: usize,
        clockwise: bool,
    },
    Slot {
        feature: String,
        index: usize,
        field: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotUseDto {
    pub feature: String,
    pub index: usize,
    pub path: String,
    pub place: PlaceDto,
}

/// "keys", "layer" or "feature", with the feature family and the number of items held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardDto {
    pub kind: String,
    pub feature: Option<String>,
    pub count: usize,
}
