//! The single seam between request codecs and a device: one 32-byte request,
//! one 32-byte reply. Real HID, the simulator and the Linux `uhid` test all
//! sit behind [`ReadTransport`].
use crate::protocol::ReadRequest;
use crate::write::{WriteRequest, WriteTransport};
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

impl<T: ReadTransport + ?Sized> ReadTransport for &mut T {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
        (**self).exchange(request)
    }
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

impl HidTransport {
    /// Writes one 32-byte payload with report ID 0 and waits for one reply.
    fn send(&mut self, payload: [u8; 32]) -> Result<[u8; 32], TransportError> {
        let mut packet = [0; 33];
        packet[1..].copy_from_slice(&payload);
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

impl ReadTransport for HidTransport {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
        self.send(request.payload())
    }
}

/// Real HID writes, reachable only through
/// [`crate::DeviceBackend::open_writer`]. The payload is always an
/// allowlisted [`WriteRequest`]; there is no raw-packet path.
impl WriteTransport for HidTransport {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError> {
        self.send(request.payload())
    }

    fn wait(&mut self, duration: std::time::Duration) {
        std::thread::sleep(duration);
    }
}

/// One request and what came back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    pub request: ReadRequest,
    pub payload: [u8; 32],
    pub reply: Result<[u8; 32], TransportError>,
}

/// Lowercase hex, two digits per byte.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Exchange {
    /// `request-hex reply-hex`, or `request-hex !error`, then the request.
    pub fn line(&self) -> String {
        let reply = match &self.reply {
            Ok(reply) => hex(reply),
            Err(error) => format!("!{error}"),
        };
        format!("{} {reply} {:?}", hex(&self.payload), self.request)
    }
}

/// Records every exchange, failed ones included, without changing it.
pub struct Recording<T> {
    pub inner: T,
    pub log: Vec<Exchange>,
}

impl<T> Recording<T> {
    pub fn new(inner: T) -> Recording<T> {
        Recording {
            inner,
            log: Vec::new(),
        }
    }

    /// One [`Exchange::line`] per exchange, newline-terminated.
    pub fn text(&self) -> String {
        self.log.iter().map(|e| e.line() + "\n").collect()
    }
}

impl<T: ReadTransport> ReadTransport for Recording<T> {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
        let reply = self.inner.exchange(request);
        self.log.push(Exchange {
            request,
            payload: request.payload(),
            reply: reply.clone(),
        });
        reply
    }
}

/// Parses a 64-digit hex field of an [`Exchange::line`].
pub fn parse_hex32(field: &str) -> Option<[u8; 32]> {
    if field.len() != 64 {
        return None;
    }
    let mut out = [0; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(field.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo;
    impl ReadTransport for Echo {
        fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
            match request {
                ReadRequest::LayerCount => Err(TransportError::Timeout),
                _ => Ok(request.payload()),
            }
        }
    }

    #[test]
    fn recording_keeps_every_exchange_and_its_failure() {
        let mut t = Recording::new(Echo);
        t.exchange(ReadRequest::Identify).unwrap();
        t.exchange(ReadRequest::LayerCount).unwrap_err();
        let text = t.text();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let fields: Vec<&str> = lines[0].split(' ').collect();
        assert_eq!(
            parse_hex32(fields[0]),
            Some(ReadRequest::Identify.payload())
        );
        assert_eq!(
            parse_hex32(fields[1]),
            Some(ReadRequest::Identify.payload())
        );
        assert_eq!(fields[2], "Identify");
        assert!(lines[1].contains(" !the keyboard did not reply in time LayerCount"));
    }
}
