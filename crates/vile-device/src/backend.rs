//! Device enumeration and explicit selection. Listing sends only the
//! keyboard-id request to each Vial interface; nothing reads a keyboard's
//! configuration until a caller selects it by path.
use crate::protocol::{self, ReadRequest};
use crate::snapshot::Connection;
use crate::transport::{self, HidTransport, ReadTransport};
use crate::write::ReadWrite;
use serde::{Serialize, Serializer};

/// Vial raw-HID interfaces: usage page 0xFF60, usage 0x61 and this marker in
/// the serial number (vial-gui `util.py` 20, 70-71, 96).
pub const USAGE_PAGE: u16 = 0xff60;
pub const USAGE: u16 = 0x61;
pub const SERIAL_MARKER: &str = "vial:f64c2b3c";

/// At most this many interfaces are listed.
pub const MAX_DEVICES: usize = 8;

fn uid_string<S: Serializer>(uid: &Option<u64>, s: S) -> Result<S::Ok, S::Error> {
    match uid {
        Some(uid) => s.serialize_str(&uid.to_string()),
        None => s.serialize_none(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceDescriptor {
    /// The backend's path for this interface; selection uses it.
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub product: Option<String>,
    pub serial: Option<String>,
    #[serde(serialize_with = "uid_string")]
    pub uid: Option<u64>,
    pub vial_protocol: Option<u32>,
    /// Why this interface cannot be read; None when it answered as a Vial
    /// protocol 6 keyboard.
    pub error: Option<String>,
    /// Requests sent while listing: 1 when the interface opened, else 0.
    pub requests: usize,
}

impl DeviceDescriptor {
    pub fn usable(&self) -> bool {
        self.error.is_none()
    }

    pub fn connection(&self, backend: &str) -> Connection {
        Connection {
            backend: backend.into(),
            path: Some(self.path.clone()),
            vendor_id: Some(self.vendor_id),
            product_id: Some(self.product_id),
            product: self.product.clone(),
            serial: self.serial.clone(),
        }
    }
}

/// Where keyboards come from: real HID or the simulator.
pub trait DeviceBackend {
    /// `hid` or `sim`.
    fn name(&self) -> &'static str;
    /// Every Vial interface, each identified with one keyboard-id request.
    fn list(&mut self) -> Result<Vec<DeviceDescriptor>, String>;
    /// Opens one listed interface. Paths that are not Vial interfaces are
    /// refused, so nothing is ever sent to another device.
    fn open(&mut self, path: &str) -> Result<Box<dyn ReadTransport>, String>;
    /// Opens one listed interface for reads and allowlisted writes. Only
    /// `vile device write-key` calls this; by default a backend cannot write.
    fn open_writer(&mut self, path: &str) -> Result<Box<dyn ReadWrite>, String> {
        Err(format!("the {} backend cannot write ({path})", self.name()))
    }
}

/// Identifies one opened interface, filling the descriptor's identity
/// fields or its error.
pub fn identify_into(transport: &mut dyn ReadTransport, descriptor: &mut DeviceDescriptor) {
    descriptor.requests += 1;
    let reply = match transport.exchange(ReadRequest::Identify) {
        Ok(reply) => reply,
        Err(error) => {
            descriptor.error = Some(error.to_string());
            return;
        }
    };
    if let Err(error) = ReadRequest::Identify.validate_reply(&reply) {
        descriptor.error = Some(error.to_string());
        return;
    }
    let identity = protocol::decode_identity(&reply);
    descriptor.uid = Some(identity.uid);
    descriptor.vial_protocol = Some(identity.vial_protocol);
    if identity.vial_protocol != 6 {
        descriptor.error = Some(format!(
            "Unsupported Vial protocol {}; expected 6",
            identity.vial_protocol
        ));
    }
}

/// Picks the interface to read. With a path, that interface; without one,
/// the only usable interface. Several usable interfaces need a path.
pub fn select<'a>(
    devices: &'a [DeviceDescriptor],
    path: Option<&str>,
) -> Result<&'a DeviceDescriptor, String> {
    if let Some(path) = path {
        let device = devices
            .iter()
            .find(|d| d.path == path)
            .ok_or_else(|| format!("No Vial keyboard at {path}"))?;
        return match &device.error {
            Some(error) => Err(format!("{path}: {error}")),
            None => Ok(device),
        };
    }
    let usable: Vec<&DeviceDescriptor> = devices.iter().filter(|d| d.usable()).collect();
    match usable.as_slice() {
        [one] => Ok(one),
        [] => Err(devices
            .iter()
            .find_map(|d| d.error.clone())
            .unwrap_or_else(|| "No Vial keyboard is connected".into())),
        several => Err(format!(
            "{} Vial keyboards are connected; choose one with --path: {}",
            several.len(),
            several
                .iter()
                .map(|d| d.path.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// The one usable interface with this UID. The app's Refresh definition
/// uses this through [`crate::read_matching_definition`].
pub fn select_by_uid(devices: &[DeviceDescriptor], uid: u64) -> Result<&DeviceDescriptor, String> {
    let matching: Vec<&DeviceDescriptor> = devices
        .iter()
        .filter(|d| d.usable() && d.uid == Some(uid))
        .collect();
    match matching.as_slice() {
        [one] => Ok(one),
        [] if devices.iter().any(DeviceDescriptor::usable) => {
            Err("Connected keyboard UID does not match the file".into())
        }
        [] => Err(devices
            .iter()
            .rev()
            .find_map(|d| d.error.clone())
            .unwrap_or_else(|| "No matching Vial keyboard is connected".into())),
        _ => Err("Multiple keyboards have this UID; connect only the target keyboard".into()),
    }
}

/// Real HID through hidapi. Keep it on one thread: the macOS HID manager
/// belongs to the run loop of the thread that created it.
pub struct HidBackend {
    api: hidapi::HidApi,
}

impl HidBackend {
    pub fn new() -> Result<HidBackend, String> {
        Ok(HidBackend {
            api: hidapi::HidApi::new().map_err(|e| e.to_string())?,
        })
    }

    fn vial_interfaces(&self) -> Vec<hidapi::DeviceInfo> {
        self.api
            .device_list()
            .filter(|info| {
                info.usage_page() == USAGE_PAGE
                    && info.usage() == USAGE
                    && info
                        .serial_number()
                        .is_some_and(|s| s.contains(SERIAL_MARKER))
            })
            .take(MAX_DEVICES)
            .cloned()
            .collect()
    }
}

impl DeviceBackend for HidBackend {
    fn name(&self) -> &'static str {
        "hid"
    }

    fn list(&mut self) -> Result<Vec<DeviceDescriptor>, String> {
        self.api.refresh_devices().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for info in self.vial_interfaces() {
            let mut descriptor = DeviceDescriptor {
                path: info.path().to_string_lossy().into_owned(),
                vendor_id: info.vendor_id(),
                product_id: info.product_id(),
                product: info.product_string().map(str::to_string),
                serial: info.serial_number().map(str::to_string),
                uid: None,
                vial_protocol: None,
                error: None,
                requests: 0,
            };
            match info.open_device(&self.api) {
                Ok(device) => {
                    let mut transport = HidTransport {
                        device,
                        timeout: transport::REQUEST_TIMEOUT,
                    };
                    identify_into(&mut transport, &mut descriptor);
                }
                Err(e) => descriptor.error = Some(e.to_string()),
            }
            out.push(descriptor);
        }
        Ok(out)
    }

    fn open(&mut self, path: &str) -> Result<Box<dyn ReadTransport>, String> {
        Ok(Box::new(self.open_hid(path)?))
    }

    fn open_writer(&mut self, path: &str) -> Result<Box<dyn ReadWrite>, String> {
        Ok(Box::new(self.open_hid(path)?))
    }
}

impl HidBackend {
    /// Opens a listed Vial interface; any other path is refused.
    fn open_hid(&self, path: &str) -> Result<HidTransport, String> {
        let info = self
            .vial_interfaces()
            .into_iter()
            .find(|info| info.path().to_string_lossy() == path)
            .ok_or_else(|| format!("{path} is not a connected Vial interface"))?;
        let device = info
            .open_device(&self.api)
            .map_err(|e| open_error(&e.to_string()))?;
        Ok(HidTransport {
            device,
            timeout: transport::REQUEST_TIMEOUT,
        })
    }
}

/// macOS refuses a second open of a HID device that another program, such
/// as Vial, holds exclusively: `kIOReturnExclusiveAccess`, 0xE00002C5.
fn open_error(message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    if lower.contains("e00002c5") || lower.contains("exclusive access") {
        format!(
            "another program holds the keyboard exclusively; close Vial and any other keyboard tool, then run again ({message})"
        )
    } else {
        message.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::open_error;

    #[test]
    fn an_exclusive_open_says_to_close_vial() {
        let hidapi = "hid_open_path: failed to open IOHIDDevice from mach entry: (0xE00002C5) (iokit/common) exclusive access and device already open";
        let message = open_error(hidapi);
        assert!(message.contains("close Vial"), "{message}");
        assert!(message.contains("0xE00002C5"), "{message}");
        assert_eq!(open_error("no such device"), "no such device");
    }
}
