//! One bounded read session over a transport: a whole-read deadline, a
//! request count, and errors that name the request that failed. No request
//! is ever retried, so a fault cannot be hidden.
use crate::protocol::{ReadRequest, ReplyError};
use crate::transport::{ReadTransport, TransportError};
use serde::Serialize;
use std::time::{Duration, Instant};

/// Bounds of one read. The per-request timeout belongs to the transport
/// ([`crate::transport::REQUEST_TIMEOUT`] for HID).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadLimits {
    /// The whole read, including both passes, must finish within this time.
    pub deadline: Duration,
}

impl Default for ReadLimits {
    fn default() -> Self {
        ReadLimits {
            deadline: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReadError {
    /// The transport failed on this request.
    Transport {
        request: ReadRequest,
        error: TransportError,
    },
    /// The whole-read deadline passed after this many requests.
    Deadline { requests: usize },
    /// A reply was rejected where the read cannot continue without it.
    Reply {
        request: ReadRequest,
        error: ReplyError,
    },
    /// The device or its data cannot be read safely; the message says why.
    Refused { message: String },
}

impl ReadError {
    pub fn refused(message: impl Into<String>) -> ReadError {
        ReadError::Refused {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport { request, error } => write!(f, "{error} (request {request:?})"),
            Self::Deadline { requests } => {
                write!(
                    f,
                    "the read exceeded its time limit after {requests} requests"
                )
            }
            Self::Reply { request, error } => write!(f, "{error} (request {request:?})"),
            Self::Refused { message } => write!(f, "{message}"),
        }
    }
}

impl From<ReadError> for String {
    fn from(error: ReadError) -> String {
        error.to_string()
    }
}

pub(crate) struct Reader<'t, T: ReadTransport + ?Sized> {
    transport: &'t mut T,
    deadline: Instant,
    pub(crate) requests: usize,
}

impl<'t, T: ReadTransport + ?Sized> Reader<'t, T> {
    pub(crate) fn new(transport: &'t mut T, limits: ReadLimits) -> Self {
        Reader {
            transport,
            deadline: Instant::now() + limits.deadline,
            requests: 0,
        }
    }

    /// One exchange. Checks the deadline first; never retries.
    pub(crate) fn ask(&mut self, request: ReadRequest) -> Result<[u8; 32], ReadError> {
        if Instant::now() >= self.deadline {
            return Err(ReadError::Deadline {
                requests: self.requests,
            });
        }
        self.requests += 1;
        let reply = self
            .transport
            .exchange(request)
            .map_err(|error| ReadError::Transport { request, error })?;
        if Instant::now() > self.deadline {
            return Err(ReadError::Deadline {
                requests: self.requests,
            });
        }
        Ok(reply)
    }

    /// One exchange whose echoed bytes must match the request.
    pub(crate) fn ask_valid(&mut self, request: ReadRequest) -> Result<[u8; 32], ReadError> {
        let reply = self.ask(request)?;
        request
            .validate_reply(&reply)
            .map_err(|error| ReadError::Reply { request, error })?;
        Ok(reply)
    }
}
