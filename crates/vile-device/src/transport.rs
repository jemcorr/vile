//! The single seam between request codecs and a device: one 32-byte request,
//! one 32-byte reply. Real HID, the simulator and the Linux `uhid` test all
//! sit behind [`ReadTransport`].
use crate::protocol::ReadRequest;
use serde::Serialize;
use std::time::Duration;

/// Per-request reply timeout used for real HID devices.
pub const REQUEST_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum TransportError {
    /// No reply arrived within the request timeout.
    Timeout,
    /// The device is gone.
    Disconnected,
    /// The reply had fewer than 32 bytes.
    ShortRead(usize),
    /// Any other I/O failure, with the OS or library message.
    Io(String),
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout => write!(f, "the keyboard did not reply in time"),
            Self::Disconnected => write!(f, "the keyboard disconnected"),
            Self::ShortRead(n) => write!(f, "expected 32 reply bytes, received {n}"),
            Self::Io(message) => write!(f, "{message}"),
        }
    }
}

impl From<TransportError> for String {
    fn from(error: TransportError) -> String {
        error.to_string()
    }
}

/// Sends one read request and returns its reply. Implementations must not
/// retry: a retry could hide a fault.
pub trait ReadTransport {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError>;
}

impl<T: ReadTransport + ?Sized> ReadTransport for Box<T> {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
        (**self).exchange(request)
    }
}

pub(crate) struct HidTransport {
    pub(crate) device: hidapi::HidDevice,
    pub(crate) timeout: Duration,
}

impl ReadTransport for HidTransport {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
        let mut packet = [0; 33];
        packet[1..].copy_from_slice(&request.payload());
        let written = self
            .device
            .write(&packet)
            .map_err(|e| TransportError::Io(e.to_string()))?;
        if written != packet.len() {
            return Err(TransportError::Io("incomplete HID request packet".into()));
        }
        let mut response = [0; 32];
        let millis = i32::try_from(self.timeout.as_millis()).unwrap_or(i32::MAX);
        let count = self
            .device
            .read_timeout(&mut response, millis)
            .map_err(|e| TransportError::Io(e.to_string()))?;
        match count {
            0 => Err(TransportError::Timeout),
            32 => Ok(response),
            n => Err(TransportError::ShortRead(n)),
        }
    }
}
