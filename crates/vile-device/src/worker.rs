//! The one device thread. The macOS HID manager keeps the run loop of the
//! thread that created it, and Tokio's blocking workers can exit, leaving a
//! dead run loop behind. So one living thread owns the HID backend, and every
//! device job runs there, one at a time.
//!
//! The jobs are fixed: list, read one listed keyboard, and refresh the open
//! file's definition. None takes a packet, so no caller can send anything
//! but the reader's own read requests.
use crate::backend::{DeviceBackend, DeviceDescriptor, HidBackend, select};
use crate::reader::ReadLimits;
use crate::snapshot::{Snapshot, read_snapshot};
use crate::transport::Recording;
use crate::{DefinitionCache, read_matching_with};
use std::sync::{OnceLock, mpsc};
use vile_core::Document;

/// A read of one selected keyboard.
#[derive(Debug)]
pub struct DeviceRead {
    pub device: DeviceDescriptor,
    /// The snapshot, or why there is none.
    pub snapshot: Result<Snapshot, String>,
    /// Requests sent, the listing included.
    pub requests: usize,
    /// True when every request sent was a read; the log is checked, not
    /// assumed.
    pub only_reads: bool,
}

/// Lists, then reads the interface at `path` only. Other keyboards receive
/// the keyboard-id request of the listing and nothing else. Errors before
/// the read (listing, selection, opening) are returned as `Err`.
pub fn read_selected(
    backend: &mut dyn DeviceBackend,
    path: &str,
    limits: ReadLimits,
) -> Result<DeviceRead, String> {
    let devices = backend.list()?;
    let listed: usize = devices.iter().map(|d| d.requests).sum();
    let device = select(&devices, Some(path))?.clone();
    let mut transport = backend.open(&device.path)?;
    let mut recording = Recording::new(transport.as_mut());
    let snapshot = read_snapshot(&mut recording, device.connection(backend.name()), limits)
        .map_err(|e| e.to_string());
    let only_reads = recording
        .log
        .iter()
        .all(|e| crate::protocol::is_read_payload(&e.payload));
    Ok(DeviceRead {
        device,
        snapshot,
        requests: listed + recording.log.len(),
        only_reads,
    })
}

type Job = Box<dyn FnOnce(&mut dyn DeviceBackend) + Send>;

fn run<R: Send + 'static>(
    job: impl FnOnce(&mut dyn DeviceBackend) -> Result<R, String> + Send + 'static,
) -> Result<R, String> {
    static WORKER: OnceLock<Result<mpsc::Sender<Job>, String>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("vile-device".into())
            .spawn(move || {
                let mut backend: Option<HidBackend> = None;
                for job in receiver {
                    if backend.is_none() {
                        match HidBackend::new() {
                            Ok(created) => backend = Some(created),
                            Err(error) => {
                                job(&mut Unavailable(error));
                                continue;
                            }
                        }
                    }
                    job(backend.as_mut().expect("created above"));
                }
            })
            .map_err(|e| format!("Cannot start the device thread: {e}"))?;
        Ok(sender)
    });
    let worker = worker.as_ref().map_err(Clone::clone)?;
    let (reply, result) = mpsc::sync_channel(1);
    worker
        .send(Box::new(move |backend: &mut dyn DeviceBackend| {
            let _ = reply.send(job(backend));
        }))
        .map_err(|_| "The device thread stopped".to_string())?;
    result
        .recv()
        .map_err(|_| "The device thread stopped".to_string())?
}

/// A backend that could not start; every job gets its error.
struct Unavailable(String);

impl DeviceBackend for Unavailable {
    fn name(&self) -> &'static str {
        "hid"
    }
    fn list(&mut self) -> Result<Vec<DeviceDescriptor>, String> {
        Err(format!("Cannot start HID: {}", self.0))
    }
    fn open(&mut self, _: &str) -> Result<Box<dyn crate::ReadTransport>, String> {
        Err(format!("Cannot start HID: {}", self.0))
    }
}

/// Every Vial interface, each identified with one keyboard-id request.
pub fn list() -> Result<Vec<DeviceDescriptor>, String> {
    run(|backend| backend.list())
}

/// Reads the listed keyboard at `path`; see [`read_selected`].
pub fn read(path: String) -> Result<DeviceRead, String> {
    run(move |backend| read_selected(backend, &path, ReadLimits::default()))
}

/// Reads the definition of the one keyboard with the file's UID.
pub fn refresh_definition(doc: Document) -> Result<DefinitionCache, String> {
    run(move |backend| read_matching_with(backend, &doc))
}
