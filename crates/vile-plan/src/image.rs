//! Device images: the exact stored value of every field, taken from a
//! snapshot's raw bytes. Planning compares images, so values a `.vil` cannot
//! carry (a keycode at a matrix position outside the layout, an undeclared
//! encoder index, an opaque setting) are kept as the keyboard stores them.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use vile_core::{Document, Slot};
use vile_device::protocol;
use vile_device::{Capability, CapabilityReport, Domain, DomainRead, Snapshot};

/// One independently stored value. The whole macro buffer is one field: it
/// is the recovery unit of the validity byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "field", rename_all = "snake_case")]
pub enum Field {
    Macros,
    TapDance {
        index: u8,
    },
    Setting {
        qsid: u16,
    },
    LayoutOptions,
    Combo {
        index: u8,
    },
    KeyOverride {
        index: u8,
    },
    AltRepeatKey {
        index: u8,
    },
    /// Direction 0 is counter-clockwise, as in `.vil` and the read reply.
    Encoder {
        layer: u8,
        index: u8,
        direction: u8,
    },
    Key {
        layer: u8,
        row: u8,
        col: u8,
    },
}

impl Field {
    pub fn domain(self) -> Domain {
        match self {
            Field::Key { .. } => Domain::Keymap,
            Field::Encoder { .. } => Domain::Encoders,
            Field::LayoutOptions => Domain::LayoutOptions,
            Field::Macros => Domain::Macros,
            Field::TapDance { .. } => Domain::TapDance,
            Field::Combo { .. } => Domain::Combo,
            Field::KeyOverride { .. } => Domain::KeyOverride,
            Field::AltRepeatKey { .. } => Domain::AltRepeatKey,
            Field::Setting { .. } => Domain::Settings,
        }
    }

    /// A short, stable name for review text and errors.
    pub fn name(self) -> String {
        match self {
            Field::Key { layer, row, col } => format!("layer {layer} r{row}c{col}"),
            Field::Encoder {
                layer,
                index,
                direction,
            } => format!(
                "layer {layer} encoder {index} {}",
                if direction == 0 { "ccw" } else { "cw" }
            ),
            Field::LayoutOptions => "layout options".into(),
            Field::Macros => "macro buffer".into(),
            Field::TapDance { index } => format!("tap dance {index}"),
            Field::Combo { index } => format!("combo {index}"),
            Field::KeyOverride { index } => format!("key override {index}"),
            Field::AltRepeatKey { index } => format!("alt repeat key {index}"),
            Field::Setting { qsid } => format!("setting {qsid}"),
        }
    }
}

/// A stored value. Entries and settings keep their stored bytes: dynamic
/// entries without the status byte, settings at their stored width.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Value {
    Keycode(u16),
    Options(u32),
    Bytes(Vec<u8>),
}

/// The keyboard an image was read from. Two images of one keyboard have
/// equal identities; a plan is bound to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub backend: String,
    pub path: Option<String>,
    pub serial: Option<String>,
    pub product: Option<String>,
    pub uid: String,
    pub vial_protocol: u32,
    pub via_protocol: Option<u16>,
    pub definition_digest: String,
    /// SHA-256 of the capability report with the unlock status removed.
    pub capabilities_digest: String,
}

/// What the definition allows a document to address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shape {
    pub layers: usize,
    pub rows: usize,
    pub cols: usize,
    /// Matrix positions the layout uses; a `.vil` holds -1 elsewhere.
    pub keys: BTreeSet<(usize, usize)>,
    /// One more than the highest declared encoder index, or 0.
    pub encoders: usize,
    pub encoder_indices: BTreeSet<usize>,
    pub layout_labels: bool,
    /// Bits of the layout options value the definition's labels use; 32
    /// bounds nothing. Older plans and journals lack it.
    #[serde(default = "all_bits")]
    pub layout_option_bits: u32,
    pub macro_count: usize,
    pub macro_buffer_size: usize,
    pub tap_dance: usize,
    pub combo: usize,
    pub key_override: usize,
    pub alt_repeat_key: usize,
}

fn all_bits() -> u32 {
    32
}

/// Every stored field of one keyboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    pub identity: Identity,
    pub shape: Shape,
    #[serde(with = "entries")]
    pub values: BTreeMap<Field, Value>,
}

mod entries {
    use super::{Field, Value};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    #[derive(Serialize, Deserialize)]
    struct Entry {
        #[serde(flatten)]
        field: Field,
        #[serde(flatten)]
        value: Value,
    }

    pub fn serialize<S: Serializer>(map: &BTreeMap<Field, Value>, s: S) -> Result<S::Ok, S::Error> {
        let list: Vec<Entry> = map
            .iter()
            .map(|(field, value)| Entry {
                field: *field,
                value: value.clone(),
            })
            .collect();
        list.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> Result<BTreeMap<Field, Value>, D::Error> {
        let list = Vec::<Entry>::deserialize(d)?;
        let len = list.len();
        let map: BTreeMap<Field, Value> = list.into_iter().map(|e| (e.field, e.value)).collect();
        if map.len() != len {
            return Err(serde::de::Error::custom("an image lists a field twice"));
        }
        Ok(map)
    }
}

/// Why an image or a staged document cannot be planned. Nothing is
/// truncated, defaulted or skipped to make it fit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refusal {
    pub at: String,
    pub reason: String,
}

impl Refusal {
    pub(crate) fn new(at: impl Into<String>, reason: impl Into<String>) -> Refusal {
        Refusal {
            at: at.into(),
            reason: reason.into(),
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.at, self.reason)
    }
}

fn count(capability: &Capability<u8>) -> usize {
    capability.present().map_or(0, |n| usize::from(*n))
}

fn identity(snapshot: &Snapshot) -> Identity {
    let report: CapabilityReport = snapshot.capabilities.clone();
    let mut without_unlock = serde_json::to_value(&report).expect("report serializes");
    if let Some(map) = without_unlock.as_object_mut() {
        map.remove("unlock");
    }
    let bytes = serde_json::to_vec(&without_unlock).expect("report serializes");
    Identity {
        backend: snapshot.connection.backend.clone(),
        path: snapshot.connection.path.clone(),
        serial: snapshot.connection.serial.clone(),
        product: snapshot.connection.product.clone(),
        uid: report.uid.to_string(),
        vial_protocol: report.vial_protocol,
        via_protocol: report.via_protocol.present().copied(),
        definition_digest: report.definition_digest.clone(),
        capabilities_digest: vile_core::metadata::fingerprint(&bytes),
    }
}

impl Image {
    /// SHA-256 of the image's JSON form, without the HID path, which
    /// changes on a replug.
    pub fn digest(&self) -> String {
        let mut image = self.clone();
        image.identity.path = None;
        vile_core::metadata::fingerprint(&serde_json::to_vec(&image).expect("images serialize"))
    }

    /// The stored values of a baseline snapshot: both passes equal and every
    /// domain decoded or unsupported. Anything else is refused.
    pub fn from_snapshot(snapshot: &Snapshot) -> Result<Image, Refusal> {
        if !snapshot.is_baseline() {
            return Err(Refusal::new(
                "snapshot",
                "the read is not a baseline: it changed between passes or a domain was not decoded",
            ));
        }
        Image::raw(snapshot)
    }

    /// The stored values of a consistent read, decodable or not. For
    /// classifying fields after a fault, where a partial macro write can
    /// leave bytes no decoder accepts. Planning needs [`Image::from_snapshot`].
    pub fn from_consistent_read(snapshot: &Snapshot) -> Result<Image, Refusal> {
        if !snapshot.consistent {
            return Err(Refusal::new(
                "snapshot",
                "the keyboard changed between the two passes",
            ));
        }
        Image::raw(snapshot)
    }

    fn raw(snapshot: &Snapshot) -> Result<Image, Refusal> {
        let report = &snapshot.capabilities;
        let s = &snapshot.shape;
        let shape = Shape {
            layers: count(&report.layers),
            rows: s.rows,
            cols: s.cols,
            keys: s.keys.clone(),
            encoders: s.encoders,
            encoder_indices: s.encoder_indices.clone(),
            layout_labels: s.layout_labels,
            layout_option_bits: s.layout_option_bits,
            macro_count: count(&report.macro_count),
            macro_buffer_size: report
                .macro_buffer_size
                .present()
                .map_or(0, |n| usize::from(*n)),
            tap_dance: count(&report.tap_dance),
            combo: count(&report.combo),
            key_override: count(&report.key_override),
            alt_repeat_key: count(&report.alt_repeat_key),
        };
        let mut values = BTreeMap::new();
        let raw = |domain: Domain| match snapshot.domains.get(&domain) {
            Some(DomainRead::Read { raw }) => Some(raw.as_slice()),
            _ => None,
        };
        let bad = |domain: Domain, what: &str| {
            Refusal::new(format!("{domain:?}"), format!("raw bytes {what}"))
        };

        if let Some(keymap) = raw(Domain::Keymap) {
            if keymap.len() != shape.layers * shape.rows * shape.cols * 2 {
                return Err(bad(Domain::Keymap, "do not match layers × rows × cols"));
            }
            for (i, pair) in keymap.as_chunks::<2>().0.iter().enumerate() {
                let per_layer = shape.rows * shape.cols;
                let (layer, rest) = (i / per_layer, i % per_layer);
                values.insert(
                    Field::Key {
                        layer: layer as u8,
                        row: (rest / shape.cols) as u8,
                        col: (rest % shape.cols) as u8,
                    },
                    Value::Keycode(u16::from_be_bytes(*pair)),
                );
            }
        }
        if let Some(encoders) = raw(Domain::Encoders) {
            let indices: Vec<usize> = shape.encoder_indices.iter().copied().collect();
            if encoders.len() != shape.layers * indices.len() * 4 {
                return Err(bad(Domain::Encoders, "do not match layers × encoders"));
            }
            for (n, quad) in encoders.as_chunks::<4>().0.iter().enumerate() {
                let (layer, index) = (n / indices.len(), indices[n % indices.len()]);
                for direction in 0..2u8 {
                    let at = usize::from(direction) * 2;
                    values.insert(
                        Field::Encoder {
                            layer: layer as u8,
                            index: index as u8,
                            direction,
                        },
                        Value::Keycode(u16::from_be_bytes([quad[at], quad[at + 1]])),
                    );
                }
            }
        }
        if let Some(options) = raw(Domain::LayoutOptions) {
            let bytes: [u8; 4] = options
                .try_into()
                .map_err(|_| bad(Domain::LayoutOptions, "are not 4 bytes"))?;
            values.insert(
                Field::LayoutOptions,
                Value::Options(u32::from_be_bytes(bytes)),
            );
        }
        if let Some(buffer) = raw(Domain::Macros)
            && shape.macro_count > 0
        {
            if buffer.len() != shape.macro_buffer_size {
                return Err(bad(Domain::Macros, "do not match the buffer size"));
            }
            values.insert(Field::Macros, Value::Bytes(buffer.to_vec()));
        }
        let entries: [(Domain, usize, FieldOf); 4] = [
            (Domain::TapDance, 10, |index| Field::TapDance { index }),
            (Domain::Combo, 10, |index| Field::Combo { index }),
            (Domain::KeyOverride, 10, |index| Field::KeyOverride {
                index,
            }),
            (Domain::AltRepeatKey, 6, |index| Field::AltRepeatKey {
                index,
            }),
        ];
        for (domain, width, field) in entries {
            let Some(raw) = raw(domain) else { continue };
            if raw.len() % (1 + width) != 0 {
                return Err(bad(domain, "are not whole entries"));
            }
            for (index, chunk) in raw.chunks(1 + width).enumerate() {
                if chunk[0] != 0 {
                    return Err(Refusal::new(
                        format!("{domain:?} {index}"),
                        format!("the keyboard returned status 0x{:02x}", chunk[0]),
                    ));
                }
                values.insert(field(index as u8), Value::Bytes(chunk[1..].to_vec()));
            }
        }
        if let Some(mut rest) = raw(Domain::Settings) {
            while !rest.is_empty() {
                if rest.len() < 3 {
                    return Err(bad(Domain::Settings, "end inside a setting"));
                }
                let qsid = u16::from_le_bytes([rest[0], rest[1]]);
                let width = protocol::setting_width(qsid).unwrap_or(31);
                let Some(value) = rest.get(3..3 + width) else {
                    return Err(bad(Domain::Settings, "end inside a setting"));
                };
                // A failed get is left out, as Vial leaves it out of a file.
                if rest[2] == 0 {
                    values.insert(Field::Setting { qsid }, Value::Bytes(value.to_vec()));
                }
                rest = &rest[3 + width..];
            }
        }
        Ok(Image {
            identity: identity(snapshot),
            shape,
            values,
        })
    }

    /// The image `doc` describes on this keyboard. Rules for `-1`
    /// (`Slot::Absent`), which a `.vil` uses where the layout has no key:
    ///
    /// - at a matrix position or encoder index outside the layout it means
    ///   "keep": the field keeps this image's value. It is never written, so
    ///   a `KC_TRNS` the keyboard stores there survives;
    /// - at a position inside the layout it is refused: the document lost a
    ///   key, and vile does not guess one;
    /// - a keycode at a position outside the layout is refused.
    ///
    /// A setting the document does not list keeps this image's value. A
    /// setting, entry or macro the keyboard does not have is refused.
    pub fn with_document(&self, doc: &Document) -> Result<Image, Vec<Refusal>> {
        let shape = &self.shape;
        let mut out = self.values.clone();
        let mut refusals = Vec::new();
        let mut refuse = |at: String, reason: String| refusals.push(Refusal::new(at, reason));

        if doc.uid.to_string() != self.identity.uid {
            refuse(
                "uid".into(),
                format!(
                    "the document is for UID {}, the keyboard is {}",
                    doc.uid, self.identity.uid
                ),
            );
        }
        if doc.vial_protocol != self.identity.vial_protocol {
            refuse(
                "vial_protocol".into(),
                format!(
                    "the document has protocol {}, the keyboard {}",
                    doc.vial_protocol, self.identity.vial_protocol
                ),
            );
        }
        if doc.layer_count() != shape.layers || doc.rows() != shape.rows || doc.cols() != shape.cols
        {
            refuse(
                "layout".into(),
                format!(
                    "the document is {}×{}×{}, the keyboard {}×{}×{}",
                    doc.layer_count(),
                    doc.rows(),
                    doc.cols(),
                    shape.layers,
                    shape.rows,
                    shape.cols
                ),
            );
            return Err(refusals);
        }
        for (l, layer) in doc.layout.iter().enumerate() {
            for (r, row) in layer.iter().enumerate() {
                for (c, slot) in row.iter().enumerate() {
                    let field = Field::Key {
                        layer: l as u8,
                        row: r as u8,
                        col: c as u8,
                    };
                    let inside = shape.keys.contains(&(r, c));
                    match (slot, inside) {
                        (Slot::Key(kc), true) => {
                            out.insert(field, Value::Keycode(kc.code()));
                        }
                        (Slot::Absent, false) => {}
                        (Slot::Absent, true) => refuse(
                            field.name(),
                            "-1 at a position the layout uses; vile does not guess a key".into(),
                        ),
                        (Slot::Key(_), false) => refuse(
                            field.name(),
                            "a keycode at a position the layout does not use".into(),
                        ),
                    }
                }
            }
        }

        match &doc.encoder_layout {
            Some(layers) => {
                if layers.len() != shape.layers {
                    refuse(
                        "encoder_layout".into(),
                        format!("{} layers, the keyboard has {}", layers.len(), shape.layers),
                    );
                }
                for (l, encoders) in layers.iter().enumerate().take(shape.layers) {
                    if encoders.len() != shape.encoders {
                        refuse(
                            format!("encoder_layout layer {l}"),
                            format!(
                                "{} encoders, the definition has {}",
                                encoders.len(),
                                shape.encoders
                            ),
                        );
                        continue;
                    }
                    for (index, pair) in encoders.iter().enumerate() {
                        let declared = shape.encoder_indices.contains(&index);
                        for (direction, slot) in pair.iter().enumerate() {
                            let field = Field::Encoder {
                                layer: l as u8,
                                index: index as u8,
                                direction: direction as u8,
                            };
                            match (slot, declared) {
                                (Slot::Key(kc), true) => {
                                    out.insert(field, Value::Keycode(kc.code()));
                                }
                                (Slot::Absent, false) => {}
                                (Slot::Absent, true) => refuse(
                                    field.name(),
                                    "-1 at an encoder the definition declares".into(),
                                ),
                                (Slot::Key(_), false) => refuse(
                                    field.name(),
                                    "a keycode at an encoder the definition does not declare"
                                        .into(),
                                ),
                            }
                        }
                    }
                }
            }
            None if shape.encoder_indices.is_empty() => {}
            None => refuse(
                "encoder_layout".into(),
                "missing; the keyboard has encoders".into(),
            ),
        }

        match (doc.layout_options, out.contains_key(&Field::LayoutOptions)) {
            (-1, _) => {}
            (value, true) => match u32::try_from(value) {
                Ok(v) => {
                    out.insert(Field::LayoutOptions, Value::Options(v));
                }
                Err(_) => refuse(
                    "layout_options".into(),
                    format!("{value} does not fit 32 bits"),
                ),
            },
            (value, false) => refuse(
                "layout_options".into(),
                format!("{value}, but the keyboard has no layout options"),
            ),
        }

        if doc.macros.len() != shape.macro_count {
            refuse(
                "macro".into(),
                format!(
                    "{} macros, the keyboard has {}",
                    doc.macros.len(),
                    shape.macro_count
                ),
            );
        } else if let Some(Value::Bytes(stored)) = self.values.get(&Field::Macros) {
            let current: Vec<_> = protocol::split_macros(stored, shape.macro_count)
                .iter()
                .map(|bytes| protocol::decode_macro(bytes).ok())
                .collect();
            let wanted: Vec<_> = doc.macros.iter().map(|m| Some(m.actions.clone())).collect();
            // Equal macros keep the stored bytes, trailing bytes included.
            if current != wanted {
                let mut buffer = Vec::new();
                for (i, m) in doc.macros.iter().enumerate() {
                    let bytes = protocol::encode_macro(&m.actions);
                    // A NUL inside a macro would split it; anything else
                    // that does not decode back would read as other macros.
                    if bytes.contains(&0)
                        || protocol::decode_macro(&bytes).as_ref() != Ok(&m.actions)
                    {
                        refuse(
                            format!("macro {i}"),
                            "its bytes do not decode back to the same actions".into(),
                        );
                    }
                    buffer.extend(bytes);
                    buffer.push(0);
                }
                // The last byte is the validity flag (dynamic_keymap.c 250-256).
                if buffer.len() > shape.macro_buffer_size.saturating_sub(1) {
                    refuse(
                        "macro".into(),
                        format!(
                            "the macros need {} bytes, the keyboard has {} (one is the validity byte)",
                            buffer.len(),
                            shape.macro_buffer_size
                        ),
                    );
                } else {
                    buffer.resize(shape.macro_buffer_size, 0);
                    out.insert(Field::Macros, Value::Bytes(buffer));
                }
            } else if stored.last().is_some_and(|flag| *flag != 0) {
                // A write that stopped before its last step left the validity
                // byte set, so the firmware plays no macro (dynamic_keymap.c
                // 250-256). The macros already match: clear only that byte.
                let mut buffer = stored.clone();
                if let Some(flag) = buffer.last_mut() {
                    *flag = 0;
                }
                out.insert(Field::Macros, Value::Bytes(buffer));
            }
        }

        let mut put = |name: &str,
                       have: Option<usize>,
                       capacity: usize,
                       encoded: Vec<Vec<u8>>,
                       field: fn(u8) -> Field| {
            let have = have.unwrap_or(0);
            if have != capacity {
                refusals.push(Refusal::new(
                    name,
                    format!("{have} entries, the keyboard has {capacity}"),
                ));
                return;
            }
            for (i, bytes) in encoded.into_iter().enumerate() {
                out.insert(field(i as u8), Value::Bytes(bytes));
            }
        };
        put(
            "tap_dance",
            doc.tap_dance.as_ref().map(Vec::len),
            shape.tap_dance,
            doc.tap_dance
                .iter()
                .flatten()
                .map(|t| {
                    words(&[
                        t.on_tap.code(),
                        t.on_hold.code(),
                        t.on_double_tap.code(),
                        t.on_tap_hold.code(),
                        t.tapping_term,
                    ])
                })
                .collect(),
            |index| Field::TapDance { index },
        );
        put(
            "combo",
            doc.combo.as_ref().map(Vec::len),
            shape.combo,
            doc.combo
                .iter()
                .flatten()
                .map(|c| {
                    words(&[
                        c.keys[0].code(),
                        c.keys[1].code(),
                        c.keys[2].code(),
                        c.keys[3].code(),
                        c.output.code(),
                    ])
                })
                .collect(),
            |index| Field::Combo { index },
        );
        put(
            "key_override",
            doc.key_override.as_ref().map(Vec::len),
            shape.key_override,
            doc.key_override
                .iter()
                .flatten()
                .map(|k| {
                    let mut e = words(&[k.trigger.code(), k.replacement.code(), k.layers]);
                    e.extend([
                        k.trigger_mods,
                        k.negative_mod_mask,
                        k.suppressed_mods,
                        k.options,
                    ]);
                    e
                })
                .collect(),
            |index| Field::KeyOverride { index },
        );
        put(
            "alt_repeat_key",
            doc.alt_repeat_key.as_ref().map(Vec::len),
            shape.alt_repeat_key,
            doc.alt_repeat_key
                .iter()
                .flatten()
                .map(|a| {
                    let mut e = words(&[a.keycode.code(), a.alt_keycode.code()]);
                    e.extend([a.allowed_mods, a.options]);
                    e
                })
                .collect(),
            |index| Field::AltRepeatKey { index },
        );

        for setting in doc.settings.iter().flatten() {
            let Ok(qsid) = setting.qsid.parse::<u16>() else {
                refusals.push(Refusal::new(
                    format!("setting {}", setting.qsid),
                    "is not a setting ID",
                ));
                continue;
            };
            let field = Field::Setting { qsid };
            let Some(Value::Bytes(stored)) = self.values.get(&field) else {
                refusals.push(Refusal::new(
                    field.name(),
                    "the keyboard does not report this setting",
                ));
                continue;
            };
            let width = stored.len();
            let bytes = setting.value.to_le_bytes();
            if width < 4 && bytes[width..].iter().any(|b| *b != 0) {
                refusals.push(Refusal::new(
                    field.name(),
                    format!("{} does not fit {width} bytes", setting.value),
                ));
                continue;
            }
            out.insert(field, Value::Bytes(bytes[..width.min(4)].to_vec()));
        }

        if refusals.is_empty() {
            Ok(Image {
                identity: self.identity.clone(),
                shape: self.shape.clone(),
                values: out,
            })
        } else {
            Err(refusals)
        }
    }
}

/// Builds the field of one entry index.
type FieldOf = fn(u8) -> Field;

fn words(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Keycodes a stored value plays, for dependency ordering. The macro buffer
/// and settings play none.
pub(crate) fn keycodes(field: Field, value: &Value) -> Vec<u16> {
    match (field, value) {
        (Field::Key { .. } | Field::Encoder { .. }, Value::Keycode(code)) => vec![*code],
        (Field::TapDance { .. }, Value::Bytes(b)) => le_words(b, 4),
        (Field::Combo { .. }, Value::Bytes(b)) => le_words(b, 5),
        (Field::KeyOverride { .. }, Value::Bytes(b)) => le_words(b, 2),
        (Field::AltRepeatKey { .. }, Value::Bytes(b)) => le_words(b, 2),
        _ => Vec::new(),
    }
}

fn le_words(bytes: &[u8], n: usize) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .take(n)
        .map(|p| u16::from_le_bytes(*p))
        .collect()
}
