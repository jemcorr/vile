//! What an apply stages: one key on a test layer, or chosen sections of
//! another document of the same keyboard.
use serde::{Deserialize, Serialize};
use vile_core::{Document, Slot};
use vile_device::Domain;
use vile_device::write::needs_unlock;

use crate::{ApplyError, ErrorKind};

const KC_TRNS: u16 = 0x0001;

/// A section of a layout that an apply can write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Section {
    Keymap,
    Combos,
    TapDance,
    KeyOverrides,
    AltRepeatKeys,
    /// QMK settings.
    Settings,
    Encoders,
    LayoutOptions,
    /// The whole macro buffer.
    Macros,
}

impl Section {
    pub const ALL: [Section; 9] = [
        Section::Keymap,
        Section::Combos,
        Section::TapDance,
        Section::KeyOverrides,
        Section::AltRepeatKeys,
        Section::Settings,
        Section::Encoders,
        Section::LayoutOptions,
        Section::Macros,
    ];

    /// The section's name in review text.
    pub fn name(self) -> &'static str {
        match self {
            Section::Keymap => "keymap",
            Section::Combos => "combos",
            Section::TapDance => "tap dance",
            Section::KeyOverrides => "key overrides",
            Section::AltRepeatKeys => "alt repeat keys",
            Section::Settings => "settings",
            Section::Encoders => "encoders",
            Section::LayoutOptions => "layout options",
            Section::Macros => "macros",
        }
    }

    /// The section a planned field belongs to.
    pub fn of(domain: Domain) -> Option<Section> {
        match domain {
            Domain::Keymap => Some(Section::Keymap),
            Domain::Combo => Some(Section::Combos),
            Domain::TapDance => Some(Section::TapDance),
            Domain::KeyOverride => Some(Section::KeyOverrides),
            Domain::AltRepeatKey => Some(Section::AltRepeatKeys),
            Domain::Settings => Some(Section::Settings),
            Domain::Encoders => Some(Section::Encoders),
            Domain::LayoutOptions => Some(Section::LayoutOptions),
            Domain::Macros => Some(Section::Macros),
        }
    }

    /// Every section `doc` holds, in order: the keymap always, the others
    /// when the document has them.
    pub fn present_in(doc: &Document) -> Vec<Section> {
        Section::ALL
            .into_iter()
            .filter(|s| match s {
                Section::Keymap => true,
                Section::Combos => doc.combo.is_some(),
                Section::TapDance => doc.tap_dance.is_some(),
                Section::KeyOverrides => doc.key_override.is_some(),
                Section::AltRepeatKeys => doc.alt_repeat_key.is_some(),
                Section::Settings => doc.settings.is_some(),
                Section::Encoders => doc.encoder_layout.is_some(),
                Section::LayoutOptions => doc.layout_options >= 0,
                Section::Macros => !doc.macros.is_empty(),
            })
            .collect()
    }
}

fn refuse(kind: ErrorKind, message: String) -> ApplyError {
    ApplyError::new(kind, message)
}

/// Refuses unless `layer` is a test layer and `(row, col)` is a key of the
/// layout on it. A key that holds a firmware or reset keycode is not
/// written over (it needs an unlocked keyboard); the rest of its layer is
/// not `KC_TRNS`, so that layer is never a test layer either.
pub fn check_test_layer(
    doc: &Document,
    layer: usize,
    row: usize,
    col: usize,
) -> Result<(), ApplyError> {
    let refused = |m: String| refuse(ErrorKind::Refused, m);
    let grid = doc
        .layout
        .get(layer)
        .ok_or_else(|| refused(format!("the keyboard has no layer {layer}")))?;
    match grid.get(row).and_then(|r| r.get(col)) {
        Some(Slot::Key(k)) if needs_unlock(k.0) => {
            return Err(refused(format!(
                "needs unlock: layer {layer} r{row}c{col} holds {}, a firmware or reset keycode",
                doc.catalog().wire_name(*k)
            )));
        }
        Some(Slot::Key(_)) => {}
        _ => return Err(refused(format!("r{row}c{col} is not a key of the layout"))),
    }
    let catalog = doc.catalog();
    for (r, keys) in grid.iter().enumerate() {
        for (c, slot) in keys.iter().enumerate() {
            if let Slot::Key(k) = slot
                && (r, c) != (row, col)
                && k.0 != KC_TRNS
            {
                return Err(refused(format!(
                    "layer {layer} is not a test layer: r{r}c{c} holds {}, and only KC_TRNS is allowed besides the key written",
                    catalog.wire_name(*k)
                )));
            }
        }
    }
    let layer = u8::try_from(layer).map_err(|_| refused(format!("layer {layer} is above 255")))?;
    for (at, k) in doc.keycodes() {
        if k.layer_ref() == Some(layer) || k.fixed_layer_refs().contains(&layer) {
            return Err(refused(format!(
                "layer {layer} is not a test layer: {at} ({}) can switch to it",
                catalog.wire_name(k)
            )));
        }
    }
    Ok(())
}

/// `doc` with `sections` of `theirs`, named `label` in messages. Keymap:
/// every layout key of the keyboard takes their value; positions outside
/// the layout keep the keyboard's. Entries: their whole list of that type.
/// Settings: every setting they list; the others keep the keyboard's
/// value. Encoders: every encoder the definition declares takes their
/// value. Layout options: their value. Macros: all of theirs, as one
/// buffer. `theirs` must be of this keyboard (its UID) and use the
/// keyboard's Vial and VIA protocols (keycode numbering depends on them);
/// for the keymap it must have the keyboard's layer count and matrix.
pub fn with_sections(
    doc: &Document,
    theirs: &Document,
    label: &str,
    sections: &[Section],
) -> Result<Document, ApplyError> {
    if theirs.uid != doc.uid {
        return Err(refuse(
            ErrorKind::OtherKeyboard,
            format!(
                "{label} is from keyboard UID {}, not this keyboard (UID {}); nothing was written",
                theirs.uid, doc.uid
            ),
        ));
    }
    if (theirs.vial_protocol, theirs.via_protocol) != (doc.vial_protocol, doc.via_protocol) {
        return Err(refuse(
            ErrorKind::Incompatible,
            format!(
                "{label} uses Vial protocol {} and VIA protocol {}, the keyboard {} and {}; keycode numbers differ between versions, so nothing was written",
                theirs.vial_protocol, theirs.via_protocol, doc.vial_protocol, doc.via_protocol
            ),
        ));
    }
    let mut staged = doc.clone();
    let missing = |what: &str| {
        refuse(
            ErrorKind::Incompatible,
            format!("{label} has no {what} section; nothing was written"),
        )
    };
    for section in sections {
        match section {
            Section::Keymap => copy_keymap(&mut staged, theirs, label)?,
            Section::Combos => {
                staged.combo = Some(theirs.combo.clone().ok_or_else(|| missing("combo"))?)
            }
            Section::TapDance => {
                staged.tap_dance = Some(
                    theirs
                        .tap_dance
                        .clone()
                        .ok_or_else(|| missing("tap_dance"))?,
                )
            }
            Section::KeyOverrides => {
                staged.key_override = Some(
                    theirs
                        .key_override
                        .clone()
                        .ok_or_else(|| missing("key_override"))?,
                )
            }
            Section::AltRepeatKeys => {
                staged.alt_repeat_key = Some(
                    theirs
                        .alt_repeat_key
                        .clone()
                        .ok_or_else(|| missing("alt_repeat_key"))?,
                )
            }
            Section::Settings => {
                let listed = theirs
                    .settings
                    .as_ref()
                    .ok_or_else(|| missing("settings"))?;
                let mut merged = staged.settings.clone().unwrap_or_default();
                for setting in listed {
                    match merged.iter_mut().find(|s| s.qsid == setting.qsid) {
                        Some(s) => s.value = setting.value,
                        None => merged.push(setting.clone()),
                    }
                }
                staged.settings = Some(merged);
            }
            Section::Encoders => {
                let theirs_enc = theirs
                    .encoder_layout
                    .as_ref()
                    .ok_or_else(|| missing("encoder_layout"))?;
                let mine = staged.encoder_layout.as_mut().ok_or_else(|| {
                    refuse(
                        ErrorKind::Incompatible,
                        "the keyboard has no encoders; nothing was written".into(),
                    )
                })?;
                if mine.len() != theirs_enc.len()
                    || mine.iter().zip(theirs_enc).any(|(a, b)| a.len() != b.len())
                {
                    return Err(refuse(
                        ErrorKind::Incompatible,
                        format!(
                            "{label} has another encoder count or layer count than the keyboard; nothing was written"
                        ),
                    ));
                }
                for (layer, other) in mine.iter_mut().zip(theirs_enc) {
                    for (pair, other_pair) in layer.iter_mut().zip(other) {
                        for (slot, other_slot) in pair.iter_mut().zip(other_pair) {
                            if let (Slot::Key(_), Slot::Key(k)) = (&*slot, other_slot) {
                                *slot = Slot::Key(*k);
                            }
                        }
                    }
                }
            }
            Section::LayoutOptions => {
                if theirs.layout_options < 0 {
                    return Err(missing("layout_options"));
                }
                staged.layout_options = theirs.layout_options;
            }
            Section::Macros => {
                if theirs.macros.len() != staged.macros.len() {
                    return Err(refuse(
                        ErrorKind::Incompatible,
                        format!(
                            "{label} has {} macros and the keyboard {}; nothing was written",
                            theirs.macros.len(),
                            staged.macros.len()
                        ),
                    ));
                }
                staged.macros = theirs.macros.clone();
            }
        }
    }
    Ok(staged)
}

fn copy_keymap(staged: &mut Document, theirs: &Document, label: &str) -> Result<(), ApplyError> {
    if theirs.layout.len() != staged.layout.len() {
        return Err(refuse(
            ErrorKind::Incompatible,
            format!(
                "{label} has {} layers and the keyboard {}; nothing was written",
                theirs.layout.len(),
                staged.layout.len()
            ),
        ));
    }
    for (l, (mine, other)) in staged.layout.iter_mut().zip(&theirs.layout).enumerate() {
        if mine.len() != other.len() || mine.iter().zip(other).any(|(a, b)| a.len() != b.len()) {
            return Err(refuse(
                ErrorKind::Incompatible,
                format!(
                    "layer {l} of {label} has another matrix than the keyboard; nothing was written"
                ),
            ));
        }
        for (row, other_row) in mine.iter_mut().zip(other) {
            for (slot, other_slot) in row.iter_mut().zip(other_row) {
                if let (Slot::Key(_), Slot::Key(k)) = (&*slot, other_slot) {
                    *slot = Slot::Key(*k);
                }
            }
        }
    }
    Ok(())
}
