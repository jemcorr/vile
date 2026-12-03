//! Capability discovery. Every field records how it was learned: a value,
//! an explicit absence, a failure with its reason, or not queried. A failure
//! is never turned into zero or a default.
use crate::protocol::{self, ReadRequest, ReplyError, UnlockStatus};
use crate::reader::{ReadError, ReadLimits, Reader};
use crate::transport::ReadTransport;
use serde::{Serialize, Serializer};
use vile_core::geometry::{DefinitionShape, definition_shape};
use vile_core::metadata::fingerprint;

/// The outcome of one capability query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", content = "value", rename_all = "snake_case")]
pub enum Capability<T> {
    /// The firmware reported this value.
    Present(T),
    /// The firmware answered `id_unhandled`, compiled the handler out, or
    /// reported zero.
    Absent,
    /// The reply was rejected; the reason says how.
    Failed(String),
    /// Not queried.
    Unknown,
}

impl<T> Capability<T> {
    pub fn present(&self) -> Option<&T> {
        match self {
            Capability::Present(value) => Some(value),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Features {
    pub caps_word: bool,
    pub layer_lock: bool,
    /// The whole feature byte, so unknown bits are kept.
    pub bits: u8,
}

fn uid_string<S: Serializer>(uid: &u64, s: S) -> Result<S::Ok, S::Error> {
    // JSON readers that use doubles lose precision above 2^53.
    s.serialize_str(&uid.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CapabilityReport {
    pub vial_protocol: u32,
    #[serde(serialize_with = "uid_string")]
    pub uid: u64,
    /// Byte 12 of the keyboard-id reply.
    pub vialrgb: bool,
    pub via_protocol: Capability<u16>,
    /// Reported only. Vile never starts, polls or ends an unlock, and a
    /// probe refuses to continue while one is in progress.
    pub unlock: Capability<UnlockStatus>,
    /// SHA-256 of the definition JSON, as in the definition cache.
    pub definition_digest: String,
    pub definition_compressed_bytes: usize,
    pub matrix_rows: usize,
    pub matrix_cols: usize,
    /// From the definition; 0 is `Absent`.
    pub encoders: Capability<usize>,
    /// The definition offers layout options.
    pub layout_labels: bool,
    pub layers: Capability<u8>,
    pub macro_count: Capability<u8>,
    pub macro_buffer_size: Capability<u16>,
    pub tap_dance: Capability<u8>,
    pub combo: Capability<u8>,
    pub key_override: Capability<u8>,
    pub alt_repeat_key: Capability<u8>,
    pub features: Capability<Features>,
    pub settings: Capability<Vec<u16>>,
}

/// A capability report together with the definition it came from.
#[derive(Debug, Clone)]
pub struct Probe {
    pub report: CapabilityReport,
    pub definition: serde_json::Value,
    pub shape: DefinitionShape,
    /// Requests sent by the probe.
    pub requests: usize,
}

/// Reads identity, protocols, the definition and every capacity. A transport
/// failure ends the probe with an error; a rejected reply marks its field
/// `Failed`.
pub fn probe(
    transport: &mut (impl ReadTransport + ?Sized),
    limits: ReadLimits,
) -> Result<Probe, ReadError> {
    let mut reader = Reader::new(transport, limits);
    let probe = probe_with(&mut reader)?;
    Ok(Probe {
        requests: reader.requests,
        ..probe
    })
}

fn rejected<T>(error: ReplyError) -> Capability<T> {
    match error {
        ReplyError::Unhandled | ReplyError::Echoed => Capability::Absent,
        other => Capability::Failed(other.to_string()),
    }
}

fn nonzero<T: PartialEq + Default>(value: T) -> Capability<T> {
    if value == T::default() {
        Capability::Absent
    } else {
        Capability::Present(value)
    }
}

pub(crate) fn unlock_in_progress() -> ReadError {
    ReadError::refused(
        "An unlock is in progress on the keyboard. Finish or cancel it in Vial, then read again",
    )
}

pub(crate) fn identify<T: ReadTransport + ?Sized>(
    reader: &mut Reader<'_, T>,
) -> Result<protocol::Identity, ReadError> {
    let reply = reader.ask_valid(ReadRequest::Identify)?;
    let identity = protocol::decode_identity(&reply);
    if identity.vial_protocol != 6 {
        return Err(ReadError::refused(format!(
            "Unsupported Vial protocol {}; expected 6",
            identity.vial_protocol
        )));
    }
    Ok(identity)
}

pub(crate) fn probe_with<T: ReadTransport + ?Sized>(
    reader: &mut Reader<'_, T>,
) -> Result<Probe, ReadError> {
    let identity = identify(reader)?;
    // While an unlock runs the firmware echoes VIA reads, and an echo decodes
    // as zero (via.c 215-223), so nothing after this point could be trusted.
    let status = reader.ask_valid(ReadRequest::UnlockStatus)?;
    let status = protocol::decode_unlock_status(&status).map_err(|error| ReadError::Reply {
        request: ReadRequest::UnlockStatus,
        error,
    })?;
    if status.in_progress {
        return Err(unlock_in_progress());
    }
    let unlock = Capability::Present(status);
    let via_protocol = match reader.ask_valid(ReadRequest::ViaProtocolVersion) {
        Ok(reply) => Capability::Present(protocol::decode_via_protocol(&reply)),
        Err(ReadError::Reply { error, .. }) => rejected(error),
        Err(e) => return Err(e),
    };
    let (definition, compressed) = crate::read_definition(reader)?;
    let shape = definition_shape(&definition).map_err(ReadError::refused)?;
    let digest = fingerprint(
        &serde_json::to_vec(&definition).map_err(|e| ReadError::refused(e.to_string()))?,
    );
    if identify(reader)?.uid != identity.uid {
        return Err(ReadError::refused(
            "The keyboard changed while its definition was read",
        ));
    }
    let mut count = |request: ReadRequest| -> Result<Capability<u8>, ReadError> {
        match reader.ask_valid(request) {
            Ok(reply) => Ok(nonzero(protocol::decode_count(&reply))),
            Err(ReadError::Reply { error, .. }) => Ok(rejected(error)),
            Err(e) => Err(e),
        }
    };
    let layers = count(ReadRequest::LayerCount)?;
    let macro_count = count(ReadRequest::MacroCount)?;
    let macro_buffer_size = match reader.ask_valid(ReadRequest::MacroCapacity) {
        Ok(reply) => nonzero(protocol::decode_macro_capacity(&reply)),
        Err(ReadError::Reply { error, .. }) => rejected(error),
        Err(e) => return Err(e),
    };
    let (tap_dance, combo, key_override, alt_repeat_key, features) =
        match reader.ask_valid(ReadRequest::DynamicEntryCounts) {
            Ok(reply) => {
                let c = protocol::decode_entry_counts(&reply);
                (
                    nonzero(c.tap_dance),
                    nonzero(c.combo),
                    nonzero(c.key_override),
                    nonzero(c.alt_repeat_key),
                    Capability::Present(Features {
                        caps_word: c.features & 1 != 0,
                        layer_lock: c.features & 2 != 0,
                        bits: c.features,
                    }),
                )
            }
            // Protocol 6 firmware always handles this command, so an echo is
            // a failure, not an absence.
            Err(ReadError::Reply { error, .. }) => {
                let reason = error.to_string();
                (
                    Capability::Failed(reason.clone()),
                    Capability::Failed(reason.clone()),
                    Capability::Failed(reason.clone()),
                    Capability::Failed(reason.clone()),
                    Capability::Failed(reason),
                )
            }
            Err(e) => return Err(e),
        };
    let settings = query_settings(reader)?;
    let report = CapabilityReport {
        vial_protocol: identity.vial_protocol,
        uid: identity.uid,
        vialrgb: identity.vialrgb,
        via_protocol,
        unlock,
        definition_digest: digest,
        definition_compressed_bytes: compressed,
        matrix_rows: shape.rows,
        matrix_cols: shape.cols,
        encoders: nonzero(shape.encoders),
        layout_labels: shape.layout_labels,
        layers,
        macro_count,
        macro_buffer_size,
        tap_dance,
        combo,
        key_override,
        alt_repeat_key,
        features,
        settings,
    };
    Ok(Probe {
        report,
        definition,
        shape,
        requests: 0,
    })
}

/// keyboard_comm.py 292-300: query with the largest ID seen until a reply
/// contains the 0xFFFF end marker.
fn query_settings<T: ReadTransport + ?Sized>(
    reader: &mut Reader<'_, T>,
) -> Result<Capability<Vec<u16>>, ReadError> {
    let mut ids: Vec<u16> = Vec::new();
    let mut after = 0;
    for _ in 0..64 {
        let reply = reader.ask_valid(ReadRequest::SettingsQuery { after })?;
        let page = protocol::decode_settings_query(&reply);
        if page.iter().any(|qsid| *qsid <= after) || page.windows(2).any(|w| w[0] >= w[1]) {
            return Ok(Capability::Failed(
                "the settings query returned IDs out of order".into(),
            ));
        }
        ids.extend(&page);
        if page.len() < 16 {
            return Ok(if ids.is_empty() {
                Capability::Absent
            } else {
                Capability::Present(ids)
            });
        }
        after = *page.last().expect("16 IDs");
    }
    Ok(Capability::Failed(
        "the settings query did not end within 64 replies".into(),
    ))
}
