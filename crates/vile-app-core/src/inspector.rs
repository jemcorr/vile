//! Pure state of the key inspector (extracted from `Inspector.svelte`).

use vile_core::{HoldBehavior, KeyParts, KeyPartsPatch};
use vile_session::dto::{KeycodeView, ViewModel};

use crate::modes::ChangeJump;
use crate::picker::ModifiersView;
use crate::slots::{SlotDetail, SlotKind, panel_of, slot_detail};

/// The `aria-label` of the inspector.
pub const INSPECTOR_LABEL: &str = "Key inspector";
/// The summary of the keycode details block.
pub const KEYCODE_DETAILS_SUMMARY: &str = "Keycode details";
/// The label above the tap action button.
pub const TAP_ACTION_LABEL: &str = "Tap action";
/// The summary of the hold section.
pub const HOLD_SUMMARY: &str = "Hold modifier";
/// The `aria-label` of the hold radio group.
pub const HOLD_GROUP_LABEL: &str = "Hold modifier";
/// The `aria-label` of the hold layer buttons.
pub const HOLD_LAYER_LABEL: &str = "Hold layer";
/// The summary of the tap modifier section.
pub const TAP_MODIFIER_SUMMARY: &str = "Tap modifier";
/// The `aria-label` of the layer buttons.
pub const LAYER_GROUP_LABEL: &str = "Layer";
/// The text of the slot's edit button.
pub const EDIT_BUTTON: &str = "Edit";
/// The text for an empty slot.
pub const EMPTY_SLOT: &str = "Empty";
/// The note for raw keys.
pub const RAW_NOTE: &str =
    "This numeric encoding is preserved. Choose a picker tile to replace the complete key.";
/// The note for several keys of different kinds.
pub const MIXED_KINDS_NOTE: &str =
    "These kinds have no common base or hold fields. A picker tile replaces all selected keys.";
/// The title of a disabled hold option.
pub const HOLD_DISABLED_TITLE: &str = "Needs a basic base without a tap modifier";
/// The tap button text when the bases differ.
pub const MIXED_BASES: &str = "Mixed bases";
/// The tap button text when no base label is known.
pub const CHOOSE_BASE: &str = "Choose base";
/// The caption under the tap button when no base keycode is known.
pub const BASE_PRESERVED: &str = "Each base is preserved";
/// The reason when the tap modifier needs a basic base.
pub const NEEDS_BASIC_REASON: &str = "Modifiers need a basic base key";
/// The reason when a hold modifier blocks the tap modifier.
pub const REMOVE_HOLD_REASON: &str = "Remove the hold modifier before adding a tap modifier";

/// The hold options: id, text, tooltip.
pub const HOLD_KINDS: [(&str, &str, &str); 3] = [
    ("none", "None", "Only the tap action"),
    ("mod", "Mod", "Hold for modifiers, tap for the base"),
    ("layer", "Layer", "Hold for a layer, tap for the base"),
];

/// The value shared by every key, or None when they differ or the getter has none.
fn shared<T: PartialEq + Copy>(
    keys: &[KeycodeView],
    get: impl Fn(&KeycodeView) -> Option<T>,
) -> Option<T> {
    let first = keys.first().and_then(&get);
    keys.iter()
        .all(|k| get(k) == first)
        .then_some(first)
        .flatten()
}

fn is_tap(k: &KeycodeView) -> bool {
    matches!(k.parts, KeyParts::Tap { .. })
}

/// The base keycode every selected tap key shares.
pub fn shared_base(keys: &[KeycodeView]) -> Option<u16> {
    shared(keys, |k| match k.parts {
        KeyParts::Tap { base, .. } => Some(base),
        _ => None,
    })
}

/// The wire to look up for the base label: `0x` and the code in hex. None when the base is mixed.
pub fn base_lookup_wire(base: Option<u16>) -> Option<String> {
    base.map(|b| format!("0x{b:x}"))
}

/// One hold radio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldOption {
    /// "none", "mod" or "layer".
    pub kind: &'static str,
    /// The text.
    pub name: &'static str,
    /// The tooltip, or the disabled reason.
    pub title: &'static str,
    /// The option cannot be chosen.
    pub disabled: bool,
    /// The option is the shared hold kind.
    pub checked: bool,
}

/// One layer button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectorLayerButton {
    /// The layer.
    pub index: usize,
    /// "L" and the index.
    pub label: String,
    /// The layer is the shared one.
    pub pressed: bool,
}

fn layer_buttons(count: usize, selected: Option<u8>) -> Vec<InspectorLayerButton> {
    (0..count)
        .map(|i| InspectorLayerButton {
            index: i,
            label: format!("L{i}"),
            pressed: selected.is_some_and(|l| usize::from(l) == i),
        })
        .collect()
}

/// The controls of a selection of tap keys.
#[derive(Debug, Clone, PartialEq)]
pub struct TapControls {
    /// The shared base, or None for "Mixed bases".
    pub base: Option<u16>,
    /// The tap action button is highlighted while the picker chooses a base.
    pub choosing: bool,
    /// The shared hold behavior, or None when the keys differ.
    pub hold: Option<HoldBehavior>,
    /// The hold section opens when a hold is set.
    pub hold_open: bool,
    /// The three hold radios.
    pub hold_options: Vec<HoldOption>,
    /// The hold modifiers control, when the shared hold is a modifier.
    pub hold_mods: Option<ModifiersView>,
    /// The hold layer buttons (at most 16), when the shared hold is a layer.
    pub hold_layers: Option<Vec<InspectorLayerButton>>,
    /// The tap modifier control.
    pub wrap: ModifiersView,
}

/// The slot section of a single macro or tap dance key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotSection {
    /// All actions on one line, or "Empty".
    pub text: String,
    /// The text is the "Empty" placeholder.
    pub empty: bool,
    /// The `aria-label` of the Edit button.
    pub edit_label: String,
    /// The tooltip of the Edit button.
    pub edit_title: String,
    /// Where Edit leads.
    pub jump: ChangeJump,
}

fn slot_section(detail: &SlotDetail) -> SlotSection {
    let (aria, title) = if detail.feature == SlotKind::Macro {
        ("macro", "Macro")
    } else {
        ("tap dance", "Tap dance")
    };
    SlotSection {
        text: if detail.full.is_empty() {
            EMPTY_SLOT.to_string()
        } else {
            detail.full.clone()
        },
        empty: detail.full.is_empty(),
        edit_label: format!("Edit {aria} {}", detail.index),
        edit_title: format!("Open {title} {} in its editor", detail.index),
        jump: ChangeJump::Slot {
            panel: panel_of(detail.feature),
            index: detail.index,
        },
    }
}

/// The body below the heading.
#[derive(Debug, Clone, PartialEq)]
pub enum InspectorBody {
    /// Tap keys: base, hold, tap modifier.
    Taps(TapControls),
    /// One-shot and layer-mod keys: a modifier control.
    Mods(ModifiersView),
    /// At least one raw key: the note `RAW_NOTE`.
    Raw,
    /// Several keys of other kinds: the note `MIXED_KINDS_NOTE`.
    MixedKinds,
    /// No body.
    Empty,
}

/// Everything the inspector shows for a selection.
#[derive(Debug, Clone, PartialEq)]
pub struct InspectorModel {
    /// The heading: the description of a single key, else "N keys selected".
    pub heading: String,
    /// The heading tooltip of a single key: tooltip, newline, wire.
    pub heading_title: Option<String>,
    /// The slot section of a single macro or tap dance key.
    pub slot: Option<SlotSection>,
    /// The raw wire and tooltip of a single key ("Keycode details").
    pub details: Option<(String, String)>,
    /// The body.
    pub body: InspectorBody,
    /// The layer buttons when every key is a layer or layer-mod key.
    pub layers: Option<Vec<InspectorLayerButton>>,
}

/// The model of the inspector for `keys`. `view` supplies the macro and tap dance contents.
/// For the base label, look up `base_lookup_wire(shared_base(keys))` and use `base_button_text`.
pub fn inspect(
    keys: &[KeycodeView],
    layer_count: usize,
    choosing: bool,
    view: Option<&ViewModel>,
) -> InspectorModel {
    let single = keys.len() == 1;
    let heading = if single {
        keys[0].description.clone()
    } else {
        format!("{} keys selected", keys.len())
    };
    let slot = if single {
        slot_detail(view, keys[0].code).as_ref().map(slot_section)
    } else {
        None
    };
    let layer_all = !keys.is_empty()
        && keys
            .iter()
            .all(|k| matches!(k.parts, KeyParts::Layer { .. } | KeyParts::LayerMod { .. }));
    let layers = layer_all.then(|| {
        let any_mod = keys
            .iter()
            .any(|k| matches!(k.parts, KeyParts::LayerMod { .. }));
        let layer = shared(keys, |k| match k.parts {
            KeyParts::Layer { layer, .. } | KeyParts::LayerMod { layer, .. } => Some(layer),
            _ => None,
        });
        layer_buttons(layer_count.min(if any_mod { 16 } else { 32 }), layer)
    });
    InspectorModel {
        heading,
        heading_title: single.then(|| format!("{}\n{}", keys[0].tooltip, keys[0].wire)),
        slot,
        details: single.then(|| (keys[0].wire.clone(), keys[0].tooltip.clone())),
        body: body(keys, layer_count, choosing),
        layers,
    }
}

fn body(keys: &[KeycodeView], layer_count: usize, choosing: bool) -> InspectorBody {
    let taps = !keys.is_empty() && keys.iter().all(is_tap);
    if taps {
        return InspectorBody::Taps(tap_controls(keys, layer_count, choosing));
    }
    if !keys.is_empty()
        && keys.iter().all(|k| {
            matches!(
                k.parts,
                KeyParts::OneShot { .. } | KeyParts::LayerMod { .. }
            )
        })
    {
        let mods = shared(keys, |k| match k.parts {
            KeyParts::OneShot { mods } | KeyParts::LayerMod { mods, .. } => Some(mods),
            _ => None,
        });
        return InspectorBody::Mods(ModifiersView {
            value: mods,
            disabled: false,
            reason: String::new(),
        });
    }
    if keys.iter().any(|k| matches!(k.parts, KeyParts::Raw { .. })) {
        return InspectorBody::Raw;
    }
    if keys.len() > 1 {
        return InspectorBody::MixedKinds;
    }
    InspectorBody::Empty
}

fn tap_controls(keys: &[KeycodeView], layer_count: usize, choosing: bool) -> TapControls {
    let base = shared_base(keys);
    let wrap = shared(keys, |k| match k.parts {
        KeyParts::Tap { wrap_mods, .. } => Some(wrap_mods),
        _ => None,
    });
    let hold = shared(keys, |k| match k.parts {
        KeyParts::Tap { hold, .. } => Some(hold),
        _ => None,
    });
    let basic = keys
        .iter()
        .all(|k| matches!(k.parts, KeyParts::Tap { base, .. } if base <= 255));
    let can_wrap = basic
        && keys.iter().all(|k| {
            matches!(
                k.parts,
                KeyParts::Tap {
                    hold: HoldBehavior::None,
                    ..
                }
            )
        });
    let can_hold = basic
        && keys
            .iter()
            .all(|k| matches!(k.parts, KeyParts::Tap { wrap_mods: 0, .. }));
    let hold_id = hold.map(|h| match h {
        HoldBehavior::None => "none",
        HoldBehavior::Mod { .. } => "mod",
        HoldBehavior::Layer { .. } => "layer",
    });
    let hold_options = HOLD_KINDS
        .iter()
        .map(|(kind, name, hint)| {
            let disabled = *kind != "none" && !can_hold;
            HoldOption {
                kind,
                name,
                title: if disabled { HOLD_DISABLED_TITLE } else { hint },
                disabled,
                checked: hold_id == Some(*kind),
            }
        })
        .collect();
    let reason = if !basic {
        NEEDS_BASIC_REASON
    } else if !can_wrap {
        REMOVE_HOLD_REASON
    } else {
        ""
    };
    TapControls {
        base,
        choosing,
        hold,
        hold_open: matches!(hold, Some(h) if h != HoldBehavior::None),
        hold_options,
        hold_mods: match hold {
            Some(HoldBehavior::Mod { mods }) => Some(ModifiersView {
                value: Some(mods),
                disabled: false,
                reason: String::new(),
            }),
            _ => None,
        },
        hold_layers: match hold {
            Some(HoldBehavior::Layer { layer }) => {
                Some(layer_buttons(layer_count.min(16), Some(layer)))
            }
            _ => None,
        },
        wrap: ModifiersView {
            value: wrap,
            disabled: !can_wrap,
            reason: reason.to_string(),
        },
    }
}

/// The text of the tap action button: the base label, else "Mixed bases" or "Choose base".
pub fn base_button_text(base_view: Option<&KeycodeView>, base: Option<u16>) -> String {
    match base_view.filter(|v| !v.label.is_empty()) {
        Some(v) => v.label.clone(),
        None if base.is_none() => MIXED_BASES.to_string(),
        None => CHOOSE_BASE.to_string(),
    }
}

/// The tooltip of the tap action button.
pub fn base_button_title(base_view: Option<&KeycodeView>) -> String {
    let lead = base_view
        .map(|v| format!("{}\n{}\n", v.tooltip, v.wire))
        .unwrap_or_default();
    format!("{lead}Choose a base from the picker, or drop a tile here")
}

/// The caption under the tap action button.
pub fn base_caption(base_view: Option<&KeycodeView>) -> String {
    base_view
        .map(|v| v.description.clone())
        .unwrap_or_else(|| BASE_PRESERVED.to_string())
}

/// The patch for a press on a hold radio.
pub fn hold_patch(kind: &str) -> KeyPartsPatch {
    let hold = match kind {
        "mod" => HoldBehavior::Mod { mods: 8 },
        "layer" => HoldBehavior::Layer { layer: 0 },
        _ => HoldBehavior::None,
    };
    KeyPartsPatch {
        hold: Some(hold),
        ..KeyPartsPatch::default()
    }
}

/// The patch for a change of the hold modifiers: a value without a modifier clears the hold.
pub fn hold_mods_patch(value: u8) -> KeyPartsPatch {
    let hold = if value & 15 != 0 {
        HoldBehavior::Mod { mods: value }
    } else {
        HoldBehavior::None
    };
    KeyPartsPatch {
        hold: Some(hold),
        ..KeyPartsPatch::default()
    }
}

/// The patch for a press on a hold layer button.
pub fn hold_layer_patch(layer: u8) -> KeyPartsPatch {
    KeyPartsPatch {
        hold: Some(HoldBehavior::Layer { layer }),
        ..KeyPartsPatch::default()
    }
}

/// The patch for a change of the tap modifiers.
pub fn wrap_patch(wrap_mods: u8) -> KeyPartsPatch {
    KeyPartsPatch {
        wrap_mods: Some(wrap_mods),
        ..KeyPartsPatch::default()
    }
}

/// The patch for a change of the one-shot or layer-mod modifiers.
pub fn mods_patch(mods: u8) -> KeyPartsPatch {
    KeyPartsPatch {
        mods: Some(mods),
        ..KeyPartsPatch::default()
    }
}

/// The patch for a press on a layer button.
pub fn layer_patch(layer: u8) -> KeyPartsPatch {
    KeyPartsPatch {
        layer: Some(layer),
        ..KeyPartsPatch::default()
    }
}

/// The patch for a keycode tile dropped on the tap action button. A drop without a code is refused.
pub fn drop_patch(code: Option<u16>) -> Option<KeyPartsPatch> {
    code.map(|base| KeyPartsPatch {
        base: Some(base),
        ..KeyPartsPatch::default()
    })
}
