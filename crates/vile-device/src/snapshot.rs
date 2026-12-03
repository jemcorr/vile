//! Read-only snapshots. The whole configuration is read twice under one
//! deadline; the raw bytes of the two passes must match. A transport failure,
//! a rejected reply or the deadline ends the read with an error and no
//! snapshot. Nothing here sends a write, unlock, lock, reset or save.
use crate::capability::{self, Capability, CapabilityReport, identify, probe_with};
use crate::domains::{self, Decoded, Domain, DomainReads, DomainStatus};
use crate::protocol::{self, ReadRequest};
use crate::reader::{ReadError, ReadLimits, Reader};
use crate::transport::ReadTransport;
use serde::{Serialize, Serializer};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};
use vile_core::geometry::DefinitionShape;

/// The snapshot JSON format version.
pub const SNAPSHOT_FORMAT: u32 = 1;

/// The VIA protocol whose layouts vile decodes.
pub const VIA_PROTOCOL: u16 = 9;

/// How the keyboard was reached.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Connection {
    /// `hid` or `sim`.
    pub backend: String,
    pub path: Option<String>,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub product: Option<String>,
    pub serial: Option<String>,
}

fn hex_map<S: Serializer>(map: &BTreeMap<u16, Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut out = s.serialize_map(Some(map.len()))?;
    for (qsid, bytes) in map {
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        out.serialize_entry(&qsid.to_string(), &hex)?;
    }
    out.end()
}

fn vil_json<S: Serializer>(decoded: &Decoded, s: S) -> Result<S::Ok, S::Error> {
    let value: serde_json::Value = serde_json::from_slice(&decoded.document.to_vil_bytes())
        .map_err(serde::ser::Error::custom)?;
    value.serialize(s)
}

#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub format: u32,
    pub vile_version: String,
    pub connection: Connection,
    /// Unix time in milliseconds when the first request was sent.
    pub started_unix_ms: u64,
    /// Unix time in milliseconds when the last reply arrived.
    pub ended_unix_ms: u64,
    pub capabilities: CapabilityReport,
    pub definition_digest: String,
    /// Raw bytes of the first pass, per domain.
    pub domains: DomainReads,
    pub domain_status: BTreeMap<Domain, DomainStatus>,
    pub undecodable_macros: Vec<usize>,
    #[serde(serialize_with = "hex_map")]
    pub opaque_settings: BTreeMap<u16, Vec<u8>>,
    /// Both passes returned the same bytes for every domain.
    pub consistent: bool,
    /// Domains whose bytes differed between the passes.
    pub changed_between_passes: Vec<Domain>,
    /// The decoded configuration as `.vil` JSON. Placeholders stand in for
    /// domains that are not decoded; see `domain_status`.
    #[serde(rename = "document", serialize_with = "vil_json")]
    pub decoded: Decoded,
    /// Every request of the read, both passes included.
    pub request_count: usize,
    #[serde(skip)]
    pub definition: serde_json::Value,
    #[serde(skip)]
    pub shape: DefinitionShape,
}

impl Snapshot {
    /// The snapshot is consistent and every domain decoded or unsupported.
    pub fn is_baseline(&self) -> bool {
        self.consistent && self.decoded.complete()
    }

    /// The configuration as Vial would export it. Refused unless the
    /// snapshot is a baseline: consistent, every domain decoded or
    /// unsupported.
    pub fn export(&self) -> Result<Vec<u8>, String> {
        if !self.consistent {
            return Err(format!(
                "The keyboard changed between the two passes ({}); read it again",
                self.changed_between_passes
                    .iter()
                    .map(|d| format!("{d:?}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !self.decoded.complete() {
            let problems: Vec<String> = self
                .decoded
                .status
                .iter()
                .filter_map(|(domain, status)| match status {
                    DomainStatus::Unreadable(reason) | DomainStatus::Undecodable(reason) => {
                        Some(format!("{domain:?}: {reason}"))
                    }
                    _ => None,
                })
                .collect();
            return Err(format!(
                "Some of the configuration could not be decoded: {}",
                if problems.is_empty() {
                    "the VIA protocol is unknown".to_string()
                } else {
                    problems.join("; ")
                }
            ));
        }
        // Vial would write "macro": [], which vile refuses to load.
        if self.decoded.document.macros.is_empty() {
            return Err("The keyboard has no macro slots; vile cannot load such a file".into());
        }
        Ok(self.decoded.document.to_vil_bytes())
    }

    pub fn to_json(&self) -> Vec<u8> {
        let mut out = serde_json::to_vec_pretty(self).expect("snapshot serializes");
        out.push(b'\n');
        out
    }
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Probes the keyboard and reads its configuration twice. Returns no
/// snapshot when a request fails, a reply is rejected, the keyboard changes
/// identity, an unlock is in progress or the deadline passes.
pub fn read_snapshot(
    transport: &mut (impl ReadTransport + ?Sized),
    connection: Connection,
    limits: ReadLimits,
) -> Result<Snapshot, ReadError> {
    let started_unix_ms = unix_ms();
    let mut reader = Reader::new(transport, limits);
    let probe = probe_with(&mut reader)?;
    let report = probe.report;
    if report.via_protocol != Capability::Present(VIA_PROTOCOL) {
        return Err(ReadError::refused(format!(
            "Unsupported VIA protocol {}; expected {VIA_PROTOCOL}",
            match &report.via_protocol {
                Capability::Present(v) => v.to_string(),
                other => format!("{other:?}"),
            }
        )));
    }
    let first = domains::read_with(&mut reader, &report, &probe.shape)?;
    second_pass_preconditions(&mut reader, &report)?;
    let second = domains::read_with(&mut reader, &report, &probe.shape)?;
    let ended_unix_ms = unix_ms();
    let changed_between_passes: Vec<Domain> = Domain::ALL
        .into_iter()
        .filter(|d| first.get(d) != second.get(d))
        .collect();
    let decoded = domains::decode(&report, &probe.shape, &first);
    Ok(Snapshot {
        format: SNAPSHOT_FORMAT,
        vile_version: env!("CARGO_PKG_VERSION").to_string(),
        connection,
        started_unix_ms,
        ended_unix_ms,
        definition_digest: report.definition_digest.clone(),
        capabilities: report,
        domains: first,
        domain_status: decoded.status.clone(),
        undecodable_macros: decoded.undecodable_macros.clone(),
        opaque_settings: decoded.opaque_settings.clone(),
        consistent: changed_between_passes.is_empty(),
        changed_between_passes,
        decoded,
        request_count: reader.requests,
        definition: probe.definition,
        shape: probe.shape,
    })
}

/// The same keyboard, and no unlock started since the probe.
fn second_pass_preconditions<T: ReadTransport + ?Sized>(
    reader: &mut Reader<'_, T>,
    report: &CapabilityReport,
) -> Result<(), ReadError> {
    if identify(reader)?.uid != report.uid {
        return Err(ReadError::refused(
            "The keyboard changed between the two passes",
        ));
    }
    let reply = reader.ask_valid(ReadRequest::UnlockStatus)?;
    let status = protocol::decode_unlock_status(&reply).map_err(|error| ReadError::Reply {
        request: ReadRequest::UnlockStatus,
        error,
    })?;
    if status.in_progress {
        return Err(capability::unlock_in_progress());
    }
    Ok(())
}
