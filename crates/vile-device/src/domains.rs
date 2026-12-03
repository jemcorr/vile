//! Domain readers. Each domain is read into raw bytes first and decoded
//! separately, so a snapshot can compare the raw bytes of two passes. The
//! read order and the decoding follow vial-gui's `reload_*` and
//! `save_layout` (`keyboard_comm.py` 195-228, 292-311, 369-407; `macro.py`
//! 140-241; `dynamic.py` 11-40) at [`crate::protocol::VIAL_GUI_REVISION`].
use crate::capability::{Capability, CapabilityReport, Probe};
use crate::protocol::{self, MAX_CHUNK, ReadRequest, ReplyError};
use crate::reader::{ReadError, ReadLimits, Reader};
use crate::transport::ReadTransport;
use serde::{Serialize, Serializer};
use std::collections::BTreeMap;
use vile_core::geometry::DefinitionShape;
use vile_core::{Document, Keycode, Macro, Setting, Slot, TopKey};

/// One part of the keyboard's configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    Keymap,
    Encoders,
    LayoutOptions,
    Macros,
    TapDance,
    Combo,
    KeyOverride,
    AltRepeatKey,
    Settings,
}

impl Domain {
    pub const ALL: [Domain; 9] = [
        Domain::Keymap,
        Domain::Encoders,
        Domain::LayoutOptions,
        Domain::Macros,
        Domain::TapDance,
        Domain::Combo,
        Domain::KeyOverride,
        Domain::AltRepeatKey,
        Domain::Settings,
    ];
}

fn hex<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    s.serialize_str(&out)
}

/// The outcome of reading one domain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DomainRead {
    /// The raw bytes, in the layout described by [`read_domains`].
    Read {
        #[serde(serialize_with = "hex")]
        raw: Vec<u8>,
    },
    /// The keyboard does not have this feature.
    Unsupported,
    /// The domain could not be read; the reason says why.
    Unreadable { reason: String },
}

pub type DomainReads = BTreeMap<Domain, DomainRead>;

fn unreadable<T>(what: &str, capability: &Capability<T>) -> DomainRead {
    DomainRead::Unreadable {
        reason: match capability {
            Capability::Failed(reason) => format!("{what}: {reason}"),
            _ => format!("{what} is unknown"),
        },
    }
}

/// Reads every domain once. Raw layouts:
/// - keymap: the whole dynamic keymap buffer, big-endian keycodes;
/// - encoders: for each layer, for each declared encoder index in ascending
///   order, the 4 reply bytes (two big-endian keycodes);
/// - layout options: the 4 big-endian bytes;
/// - macros: the whole macro buffer;
/// - dynamic entries: for each index, the status byte and the entry;
/// - settings: for each ID, its little-endian ID, the status byte and the
///   value bytes (31 bytes when the width is unknown).
pub fn read_domains(
    transport: &mut (impl ReadTransport + ?Sized),
    probe: &Probe,
    limits: ReadLimits,
) -> Result<(DomainReads, usize), ReadError> {
    let mut reader = Reader::new(transport, limits);
    let reads = read_with(&mut reader, &probe.report, &probe.shape)?;
    Ok((reads, reader.requests))
}

pub(crate) fn read_with<T: ReadTransport + ?Sized>(
    reader: &mut Reader<'_, T>,
    report: &CapabilityReport,
    shape: &DefinitionShape,
) -> Result<DomainReads, ReadError> {
    let mut reads = DomainReads::new();
    let layers = report.layers.present().copied();
    reads.insert(
        Domain::Keymap,
        match layers {
            Some(layers) => {
                let size = usize::from(layers) * shape.rows * shape.cols * 2;
                DomainRead::Read {
                    raw: read_buffer(reader, size, |offset, size| ReadRequest::KeymapBuffer {
                        offset,
                        size,
                    })?,
                }
            }
            None => unreadable("layer count", &report.layers),
        },
    );
    reads.insert(
        Domain::Encoders,
        match (&report.encoders, layers) {
            (Capability::Absent, _) => DomainRead::Unsupported,
            (Capability::Present(_), Some(layers)) => {
                let mut raw = Vec::new();
                for layer in 0..layers {
                    for &index in &shape.encoder_indices {
                        let request = ReadRequest::Encoder {
                            layer,
                            index: index as u8,
                        };
                        raw.extend_from_slice(&reader.ask_valid(request)?[..4]);
                    }
                }
                DomainRead::Read { raw }
            }
            (_, None) => unreadable("layer count", &report.layers),
            (other, _) => unreadable("encoder count", other),
        },
    );
    reads.insert(
        Domain::LayoutOptions,
        if shape.layout_labels {
            let reply = reader.ask_valid(ReadRequest::LayoutOptions)?;
            DomainRead::Read {
                raw: reply[2..6].to_vec(),
            }
        } else {
            DomainRead::Unsupported
        },
    );
    reads.insert(
        Domain::Macros,
        match (&report.macro_count, &report.macro_buffer_size) {
            (Capability::Absent, _) => DomainRead::Unsupported,
            (Capability::Present(_), Capability::Present(size)) => DomainRead::Read {
                raw: read_buffer(reader, usize::from(*size), |offset, size| {
                    ReadRequest::MacroBuffer { offset, size }
                })?,
            },
            // macro.py 149: no buffer means every macro is empty.
            (Capability::Present(_), Capability::Absent) => DomainRead::Read { raw: Vec::new() },
            (Capability::Present(_), other) => unreadable("macro buffer size", other),
            (other, _) => unreadable("macro count", other),
        },
    );
    let entries = [
        (
            Domain::TapDance,
            &report.tap_dance,
            ReadRequest::TapDance as fn(u8) -> ReadRequest,
        ),
        (Domain::Combo, &report.combo, ReadRequest::Combo),
        (
            Domain::KeyOverride,
            &report.key_override,
            ReadRequest::KeyOverride,
        ),
        (
            Domain::AltRepeatKey,
            &report.alt_repeat_key,
            ReadRequest::AltRepeatKey,
        ),
    ];
    for (domain, count, request) in entries {
        let read = match count {
            Capability::Absent => DomainRead::Unsupported,
            Capability::Present(count) => {
                let mut raw = Vec::new();
                for index in 0..*count {
                    let request = request(index);
                    let reply = reader.ask_valid(request)?;
                    let entry = protocol::entry_bytes(request, &reply);
                    raw.push(reply[0]);
                    raw.extend_from_slice(entry);
                }
                DomainRead::Read { raw }
            }
            other => unreadable("entry count", other),
        };
        reads.insert(domain, read);
    }
    reads.insert(
        Domain::Settings,
        match &report.settings {
            Capability::Absent => DomainRead::Unsupported,
            Capability::Present(ids) => {
                let mut raw = Vec::new();
                for &qsid in ids {
                    let reply = reader.ask_valid(ReadRequest::SettingValue { qsid })?;
                    let width = protocol::setting_width(qsid).unwrap_or(31);
                    raw.extend_from_slice(&qsid.to_le_bytes());
                    raw.extend_from_slice(&reply[..1 + width]);
                }
                DomainRead::Read { raw }
            }
            other => unreadable("settings list", other),
        },
    );
    Ok(reads)
}

fn read_buffer<T: ReadTransport + ?Sized>(
    reader: &mut Reader<'_, T>,
    size: usize,
    request: impl Fn(u16, u8) -> ReadRequest,
) -> Result<Vec<u8>, ReadError> {
    if size > usize::from(u16::MAX) + 1 {
        return Err(ReadError::refused(
            "The buffer is larger than a 16-bit offset can address",
        ));
    }
    let mut raw = Vec::with_capacity(size);
    while raw.len() < size {
        let chunk = (size - raw.len()).min(usize::from(MAX_CHUNK)) as u8;
        let request = request(raw.len() as u16, chunk);
        let reply = reader.ask_valid(request)?;
        raw.extend_from_slice(protocol::buffer_data(request, &reply));
    }
    Ok(raw)
}

/// The decoded configuration and what could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// The configuration in Vial's export shape. A domain that is not
    /// [`DomainStatus::Decoded`] or [`DomainStatus::Unsupported`] holds a
    /// placeholder and must not be exported or compared.
    pub document: Document,
    pub status: BTreeMap<Domain, DomainStatus>,
    /// Macro slots whose bytes did not survive a decode and re-encode.
    pub undecodable_macros: Vec<usize>,
    /// Settings the firmware reports whose width vile does not know, with
    /// their 31 reply bytes. Vial does not export them either.
    pub opaque_settings: BTreeMap<u16, Vec<u8>>,
    /// The VIA protocol version is known; the document's `via_protocol` is a
    /// placeholder otherwise.
    pub via_protocol_known: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", content = "reason", rename_all = "snake_case")]
pub enum DomainStatus {
    Decoded,
    Unsupported,
    Unreadable(String),
    Undecodable(String),
}

impl Decoded {
    /// True when every domain is decoded or unsupported and the VIA protocol
    /// is known: the document can be exported.
    pub fn complete(&self) -> bool {
        self.via_protocol_known
            && self
                .status
                .values()
                .all(|s| matches!(s, DomainStatus::Decoded | DomainStatus::Unsupported))
    }
}

/// Decodes raw domain bytes into a document in Vial's export shape. Unknown
/// keycodes stay numeric.
pub fn decode(report: &CapabilityReport, shape: &DefinitionShape, reads: &DomainReads) -> Decoded {
    let layers = report.layers.present().map_or(0, |n| usize::from(*n));
    let mut status: BTreeMap<Domain, DomainStatus> = Domain::ALL
        .into_iter()
        .map(|domain| {
            let state = match reads.get(&domain) {
                Some(DomainRead::Read { .. }) => DomainStatus::Decoded,
                Some(DomainRead::Unsupported) => DomainStatus::Unsupported,
                Some(DomainRead::Unreadable { reason }) => DomainStatus::Unreadable(reason.clone()),
                None => DomainStatus::Unreadable("not read".into()),
            };
            (domain, state)
        })
        .collect();
    let raw = |domain: Domain| -> Option<&[u8]> {
        match reads.get(&domain) {
            Some(DomainRead::Read { raw }) => Some(raw),
            _ => None,
        }
    };

    // keyboard_comm.py 207-215, 375-385: positions without a key are -1.
    let keymap = raw(Domain::Keymap).unwrap_or(&[]).to_vec();
    let mut layout = vec![vec![vec![Slot::Absent; shape.cols]; shape.rows]; layers];
    for (l, layer) in layout.iter_mut().enumerate() {
        for &(row, col) in &shape.keys {
            let at = ((l * shape.rows + row) * shape.cols + col) * 2;
            if let Some(code) = keymap.get(at..at + 2) {
                layer[row][col] = Slot::Key(Keycode(u16::from_be_bytes([code[0], code[1]])));
            }
        }
    }

    // keyboard_comm.py 387-395: one list per layer, encoder_count entries,
    // -1 for undeclared indices.
    let encoders = raw(Domain::Encoders).unwrap_or(&[]).to_vec();
    let mut encoder_layout = vec![vec![[Slot::Absent; 2]; shape.encoders]; layers];
    let per_layer = shape.encoder_indices.len() * 4;
    for (l, layer) in encoder_layout.iter_mut().enumerate() {
        for (n, &index) in shape.encoder_indices.iter().enumerate() {
            let at = l * per_layer + n * 4;
            if let Some(b) = encoders.get(at..at + 4) {
                layer[index] = [
                    Slot::Key(Keycode(u16::from_be_bytes([b[0], b[1]]))),
                    Slot::Key(Keycode(u16::from_be_bytes([b[2], b[3]]))),
                ];
            }
        }
    }

    // keyboard_comm.py 224-227: read only with labels, otherwise -1.
    let layout_options = match raw(Domain::LayoutOptions) {
        Some(b) if b.len() == 4 => i64::from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])),
        _ => -1,
    };

    let macro_count = report.macro_count.present().map_or(0, |n| usize::from(*n));
    let mut undecodable_macros = Vec::new();
    let macros = match raw(Domain::Macros) {
        Some(buffer) => protocol::split_macros(buffer, macro_count)
            .iter()
            .enumerate()
            .map(|(i, bytes)| match protocol::decode_macro(bytes) {
                Ok(actions) => Macro { actions },
                Err(_) => {
                    undecodable_macros.push(i);
                    Macro::default()
                }
            })
            .collect(),
        None => Vec::new(),
    };
    if !undecodable_macros.is_empty() {
        status.insert(
            Domain::Macros,
            DomainStatus::Undecodable(format!(
                "macro slots {undecodable_macros:?} do not re-encode to their bytes"
            )),
        );
    }

    let mut entry_status = Vec::new();
    let entries = |domain: Domain, width: usize| -> Vec<[u8; 32]> {
        let Some(raw) = raw(domain) else {
            return Vec::new();
        };
        raw.chunks(1 + width)
            .map(|chunk| {
                let mut reply = [0; 32];
                reply[..chunk.len()].copy_from_slice(chunk);
                reply
            })
            .collect()
    };
    let tap_dance = collect(
        &mut entry_status,
        Domain::TapDance,
        entries(Domain::TapDance, 10),
        protocol::decode_tap_dance,
    );
    let combo = collect(
        &mut entry_status,
        Domain::Combo,
        entries(Domain::Combo, 10),
        protocol::decode_combo,
    );
    let key_override = collect(
        &mut entry_status,
        Domain::KeyOverride,
        entries(Domain::KeyOverride, 10),
        protocol::decode_key_override,
    );
    let alt_repeat_key = collect(
        &mut entry_status,
        Domain::AltRepeatKey,
        entries(Domain::AltRepeatKey, 6),
        protocol::decode_alt_repeat_key,
    );
    for (domain, reason) in entry_status {
        status.insert(domain, DomainStatus::Undecodable(reason));
    }

    // keyboard_comm.py 292-311: settings whose get fails are left out.
    let mut settings = Vec::new();
    let mut opaque_settings = BTreeMap::new();
    let mut rest = raw(Domain::Settings).unwrap_or(&[]);
    while rest.len() >= 3 {
        let qsid = u16::from_le_bytes([rest[0], rest[1]]);
        let width = protocol::setting_width(qsid).unwrap_or(31);
        let Some(value) = rest.get(3..3 + width) else {
            break;
        };
        let ok = rest[2] == 0;
        match protocol::setting_width(qsid) {
            Some(_) if ok => {
                let mut bytes = [0; 4];
                bytes[..width].copy_from_slice(value);
                settings.push(Setting {
                    qsid: qsid.to_string(),
                    value: u32::from_le_bytes(bytes),
                });
            }
            None if ok => {
                opaque_settings.insert(qsid, value.to_vec());
            }
            _ => {}
        }
        rest = &rest[3 + width..];
    }

    let document = Document {
        key_order: TopKey::CANONICAL.to_vec(),
        version: 1,
        uid: report.uid,
        layout,
        encoder_layout: Some(encoder_layout),
        layout_options,
        macros,
        vial_protocol: report.vial_protocol,
        via_protocol: report.via_protocol.present().map_or(0, |v| u32::from(*v)),
        tap_dance: Some(tap_dance),
        combo: Some(combo),
        key_override: Some(key_override),
        alt_repeat_key: Some(alt_repeat_key),
        settings: Some(settings),
    };
    Decoded {
        document,
        status,
        undecodable_macros,
        opaque_settings,
        via_protocol_known: report.via_protocol.present().is_some(),
    }
}

fn collect<T>(
    problems: &mut Vec<(Domain, String)>,
    domain: Domain,
    replies: Vec<[u8; 32]>,
    decode: fn(&[u8; 32]) -> Result<T, ReplyError>,
) -> Vec<T> {
    let mut out = Vec::new();
    for (index, reply) in replies.iter().enumerate() {
        match decode(reply) {
            Ok(entry) => out.push(entry),
            Err(error) => {
                problems.push((domain, format!("entry {index}: {error}")));
                return Vec::new();
            }
        }
    }
    out
}
