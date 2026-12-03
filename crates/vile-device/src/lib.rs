//! Narrow read-only Vial protocol. HID output reports request information;
//! this crate exposes no keyboard-state mutation, unlock or bootloader command.
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::Path,
    sync::{OnceLock, mpsc},
    time::Duration,
};
use vile_core::metadata::fingerprint;
use vile_core::{Board, Document};

pub mod capability;
pub mod compare;
pub mod domains;
pub mod protocol;
pub mod reader;
pub mod snapshot;
pub mod transport;
pub use capability::{Capability, CapabilityReport, Probe, probe};
pub use compare::{CapacityMismatch, Comparison, DomainComparison, compare};
pub use domains::{Decoded, Domain, DomainRead, DomainReads, DomainStatus, decode, read_domains};
pub use protocol::ReadRequest;
use reader::Reader;
pub use reader::{ReadError, ReadLimits};
pub use snapshot::{Connection, Snapshot, read_snapshot};
use transport::HidTransport;
pub use transport::{ReadTransport, TransportError};

pub const MAX_COMPRESSED: usize = 256 * 1024;
pub const MAX_DEFINITION: usize = 4 * 1024 * 1024;
const MAX_CACHE: u64 = (MAX_DEFINITION * 2) as u64;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefinitionCache {
    pub version: u32,
    pub uid: String,
    pub protocol: u32,
    pub digest: String,
    pub definition: serde_json::Value,
    pub macro_capacity: Option<usize>,
}
impl DefinitionCache {
    pub fn board(&self, doc: &Document) -> Result<Board, String> {
        if self.version != 1
            || self.protocol != 6
            || doc.vial_protocol != 6
            || self.uid != doc.uid.to_string()
        {
            return Err("Definition cache UID or protocol does not match the layout".into());
        }
        let bytes = serde_json::to_vec(&self.definition).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_DEFINITION || fingerprint(&bytes) != self.digest {
            return Err("Definition cache has an invalid digest or size".into());
        }
        vile_core::geometry::from_vial_definition(&self.definition, doc)
    }
    pub fn save(&self, directory: &Path, doc: &Document) -> Result<(), String> {
        self.board(doc)?;
        std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        vile_core::io::write_atomic(&directory.join(format!("{}.json", doc.uid)), &bytes)
            .map_err(|e| e.to_string())
    }
    pub fn load(directory: &Path, doc: &Document) -> Result<Option<Self>, String> {
        let file = match std::fs::File::open(directory.join(format!("{}.json", doc.uid))) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let mut bytes = Vec::new();
        file.take(MAX_CACHE + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_CACHE {
            return Err("Definition cache exceeds size limit".into());
        }
        let cache: Self = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        cache.board(doc)?;
        Ok(Some(cache))
    }
}
fn decompress(bytes: &[u8]) -> Result<serde_json::Value, String> {
    let stream =
        xz2::stream::Stream::new_stream_decoder(64 * 1024 * 1024, 0).map_err(|e| e.to_string())?;
    let mut decoder = xz2::read::XzDecoder::new_stream(bytes, stream);
    let mut data = Vec::new();
    (&mut decoder)
        .take(MAX_DEFINITION as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| format!("Invalid compressed definition: {e}"))?;
    if data.len() > MAX_DEFINITION {
        return Err("Decompressed definition exceeds size limit".into());
    }
    if decoder.total_in() != bytes.len() as u64 {
        return Err("Unexpected trailing data in compressed definition".into());
    }
    serde_json::from_slice(&data).map_err(|e| format!("Invalid definition JSON: {e}"))
}
/// Reads the compressed definition page by page and decompresses it.
/// Returns the definition and its compressed size.
pub(crate) fn read_definition<T: ReadTransport + ?Sized>(
    reader: &mut Reader<'_, T>,
) -> Result<(serde_json::Value, usize), ReadError> {
    let response = reader.ask_valid(ReadRequest::DefinitionSize)?;
    let size = protocol::decode_definition_size(&response) as usize;
    if size == 0 || size > MAX_COMPRESSED {
        return Err(ReadError::refused(
            "Compressed definition size is outside supported bounds",
        ));
    }
    let mut bytes = Vec::with_capacity(size);
    for block in 0..size.div_ceil(32) {
        let response = reader.ask_valid(ReadRequest::DefinitionChunk(block as u32))?;
        bytes.extend_from_slice(&response[..(size - bytes.len()).min(32)]);
    }
    Ok((decompress(&bytes).map_err(ReadError::refused)?, size))
}

fn identity(response: [u8; 32], uid: u64) -> Result<(), String> {
    let id = protocol::decode_identity(&response);
    if id.vial_protocol != 6 {
        return Err(format!(
            "Unsupported Vial protocol {}; expected 6",
            id.vial_protocol
        ));
    }
    if id.uid != uid {
        return Err("Connected keyboard UID does not match the file".into());
    }
    Ok(())
}

/// Reads information only after validating identity. The deadline bounds multi-packet transfers.
pub fn fetch(
    transport: &mut (impl ReadTransport + ?Sized),
    doc: &Document,
) -> Result<DefinitionCache, String> {
    if doc.vial_protocol != 6 {
        return Err("Only Vial protocol 6 definitions are supported".into());
    }
    let mut reader = Reader::new(
        transport,
        ReadLimits {
            deadline: Duration::from_secs(15),
        },
    );
    identity(reader.ask(ReadRequest::Identify)?, doc.uid)?;
    let (definition, _) = read_definition(&mut reader)?;
    identity(reader.ask(ReadRequest::Identify)?, doc.uid)?;
    let macro_capacity = match reader.ask(ReadRequest::MacroCapacity) {
        Ok(response) if ReadRequest::MacroCapacity.validate_reply(&response).is_ok() => {
            Some(protocol::decode_macro_capacity(&response) as usize)
        }
        _ => None,
    };
    let digest = fingerprint(&serde_json::to_vec(&definition).map_err(|e| e.to_string())?);
    let cache = DefinitionCache {
        version: 1,
        uid: doc.uid.to_string(),
        protocol: 6,
        digest,
        definition,
        macro_capacity,
    };
    cache.board(doc)?;
    Ok(cache)
}
struct ReadJob {
    doc: Document,
    reply: mpsc::SyncSender<Result<DefinitionCache, String>>,
}

/// Enumerate only Vial raw-HID interfaces. No keyboard configuration is written.
pub fn read_matching_definition(doc: &Document) -> Result<DefinitionCache, String> {
    // The macOS HID manager keeps the run loop of its initialization thread.
    // Tokio's temporary blocking workers can exit, leaving that manager with a
    // dead run loop. Keep initialization, enumeration and reads on one living
    // thread, and serialize requests so refreshes cannot race each other.
    static WORKER: OnceLock<Result<mpsc::Sender<ReadJob>, String>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<ReadJob>();
        std::thread::Builder::new()
            .name("vile-device-reads".into())
            .spawn(move || {
                for job in receiver {
                    let result = read_on_device_thread(&job.doc);
                    let _ = job.reply.send(result);
                }
            })
            .map_err(|e| format!("Cannot start device read thread: {e}"))?;
        Ok(sender)
    });
    let worker = worker.as_ref().map_err(Clone::clone)?;
    let (reply, result) = mpsc::sync_channel(1);
    worker
        .send(ReadJob {
            doc: doc.clone(),
            reply,
        })
        .map_err(|_| "Device read thread stopped".to_string())?;
    result
        .recv()
        .map_err(|_| "Device read thread stopped".to_string())?
}

fn read_on_device_thread(doc: &Document) -> Result<DefinitionCache, String> {
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let mut last = "No matching Vial keyboard is connected".to_string();
    let mut found = None;
    for info in api
        .device_list()
        .filter(|info| {
            info.usage_page() == 0xff60
                && info.usage() == 0x61
                && info
                    .serial_number()
                    .is_some_and(|s| s.contains("vial:f64c2b3c"))
        })
        .take(8)
    {
        let device = match info.open_device(&api) {
            Ok(device) => device,
            Err(e) => {
                last = e.to_string();
                continue;
            }
        };
        let mut transport = HidTransport {
            device,
            timeout: transport::REQUEST_TIMEOUT,
        };
        // Identify before fetching the definition so other keyboards are never queried for their configuration.
        match transport
            .exchange(ReadRequest::Identify)
            .map_err(String::from)
            .and_then(|data| identity(data, doc.uid))
        {
            Ok(()) => {
                if found.is_some() {
                    return Err(
                        "Multiple keyboards have this UID; connect only the target keyboard".into(),
                    );
                }
                found = Some(transport);
            }
            Err(e) => last = e,
        }
    }
    let mut transport = found.ok_or(last)?;
    fetch(&mut transport, doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    // Transport-level tests run against vile-sim in tests/definition.rs.
    #[test]
    fn expanded_definition_limit_is_enforced() {
        let mut enc = xz2::write::XzEncoder::new(Vec::new(), 6);
        enc.write_all(&vec![b' '; MAX_DEFINITION + 1]).unwrap();
        assert!(
            decompress(&enc.finish().unwrap())
                .unwrap_err()
                .contains("size limit")
        );
    }
}
