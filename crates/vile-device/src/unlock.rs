//! The Vial unlock flow (vial.c 146-201, via.c 215-223): read the status
//! and the keys to hold, start, poll until the keyboard unlocks or the
//! timeout passes, and lock again.
//!
//! The firmware decides; vile only asks. `vial_unlock_poll` counts down
//! only while every key of the unlock combo is held and more than 100 ms
//! passed since the last count; any other poll resets the counter to 50
//! (vial.c 168-191). The keyboard unlocks at zero, so the user holds the
//! keys for about 50 polls of [`POLL_INTERVAL`]. No command unlocks alone.
//!
//! While an unlock is in progress the firmware skips every command but the
//! identity, definition, status, start and poll commands, `vial_lock`
//! included (via.c 215-223). Nothing but a successful poll or a reboot ends
//! it, so a timed-out or interrupted unlock leaves the keyboard in that
//! state until it is replugged. The keyboard stays locked meanwhile.
//!
//! [`unlock`] returns an [`Unlocked`] proof, the only way to build a write
//! that carries a firmware or reset keycode
//! ([`crate::write::WriteRequest::set_key_unlocked`]). The proof says only
//! that this flow saw the keyboard unlock; every write still checks the
//! status first, because a replug relocks it.
use std::time::Duration;

use serde::Serialize;

use crate::protocol::{self, ReadRequest};
use crate::transport::{ReadTransport, TransportError};
use crate::write::{PollReply, WriteReplyError, WriteRequest, WriteTransport, decode_poll};

/// Time between two polls. The firmware counts a poll only more than
/// 100 ms after the last count (vial.c 175).
pub const POLL_INTERVAL: Duration = Duration::from_millis(150);
/// How long vile polls before it gives up.
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// Polls with the keys held that unlock the keyboard (vial.c 27).
pub const COUNTER_MAX: u8 = 50;

/// Proof that [`unlock`] saw this keyboard unlock. Not `Clone`; built only
/// here.
#[derive(Debug)]
pub struct Unlocked(());

/// The unlock status reply (vial.c 146-160).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    pub unlocked: bool,
    pub in_progress: bool,
    /// The unlock combo as (row, col) matrix positions.
    pub keys: Vec<(u8, u8)>,
}

/// What [`unlock`] reports while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The keys to hold, before the start command is sent.
    Hold(Vec<(u8, u8)>),
    /// One poll reply.
    Poll(PollReply),
}

/// Why the keyboard is not unlocked, or not locked again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum UnlockError {
    Transport(String),
    /// A reply that does not decode.
    Reply(String),
    /// The keyboard was unlocked before vile started (Vial leaves it so).
    AlreadyUnlocked,
    /// Another client started an unlock.
    InProgress,
    /// The status reply names no keys to hold.
    NoKeys,
    /// The keyboard ended the unlock without unlocking: it rebooted or was
    /// replugged.
    Ended,
    /// The keys were not held long enough before the timeout. The unlock
    /// stays in progress on the keyboard until it is replugged.
    TimedOut {
        waited: Duration,
    },
    /// `vial_lock` would be skipped: an unlock is in progress.
    LockSkipped,
    /// The keyboard still reports itself unlocked after `vial_lock`.
    StillUnlocked,
}

impl std::fmt::Display for UnlockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(e) => write!(f, "{e}"),
            Self::Reply(e) => write!(f, "unexpected reply: {e}"),
            Self::AlreadyUnlocked => write!(
                f,
                "the keyboard is already unlocked (Vial leaves it unlocked); replug it to relock it, then run again"
            ),
            Self::InProgress => write!(
                f,
                "another program started an unlock on the keyboard; close it and replug the keyboard"
            ),
            Self::NoKeys => write!(f, "the keyboard names no unlock keys"),
            Self::Ended => write!(
                f,
                "the keyboard ended the unlock without unlocking (it rebooted or was replugged)"
            ),
            Self::TimedOut { waited } => write!(
                f,
                "the keyboard did not unlock within {} s; it stays in unlock mode, where it skips every write and configuration read, until you replug it",
                waited.as_secs()
            ),
            Self::LockSkipped => write!(
                f,
                "an unlock is in progress, so the keyboard skips the lock command; replug it"
            ),
            Self::StillUnlocked => write!(
                f,
                "the keyboard still reports itself unlocked after the lock command; replug it to relock it"
            ),
        }
    }
}

impl From<TransportError> for UnlockError {
    fn from(e: TransportError) -> Self {
        UnlockError::Transport(e.to_string())
    }
}

impl From<WriteReplyError> for UnlockError {
    fn from(e: WriteReplyError) -> Self {
        UnlockError::Reply(e.to_string())
    }
}

/// The unlock status and the keys to hold.
pub fn status<T: ReadTransport + ?Sized>(io: &mut T) -> Result<Status, UnlockError> {
    let reply = io.exchange(ReadRequest::UnlockStatus)?;
    ReadRequest::UnlockStatus
        .validate_reply(&reply)
        .map_err(|e| UnlockError::Reply(format!("{e:?}")))?;
    let flags =
        protocol::decode_unlock_status(&reply).map_err(|e| UnlockError::Reply(format!("{e:?}")))?;
    // vial.c 147-158: the buffer is filled with FF, then (row, col) pairs.
    let keys = reply[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .take_while(|pair| pair[0] != 0xff)
        .map(|pair| (pair[0], pair[1]))
        .collect();
    Ok(Status {
        unlocked: flags.unlocked,
        in_progress: flags.in_progress,
        keys,
    })
}

/// Unlocks a locked keyboard: reads the status, reports the keys to hold,
/// starts, and polls every [`POLL_INTERVAL`] until the keyboard unlocks,
/// the unlock ends otherwise, or `timeout` of waiting passes. On success
/// the status is read again and must show the keyboard unlocked with no
/// unlock in progress.
///
/// Refuses a keyboard that is already unlocked or has an unlock in
/// progress: vile uses only an unlock it made.
///
/// An error after the start command does not mean the keyboard is locked:
/// the unlocking poll's reply, or the status read after it, can fail after
/// the firmware unlocked. Call [`lock`] after any error.
pub fn unlock<T: ReadTransport + WriteTransport + ?Sized>(
    io: &mut T,
    timeout: Duration,
    on: &mut dyn FnMut(Event),
) -> Result<Unlocked, UnlockError> {
    let before = status(io)?;
    if before.unlocked {
        return Err(UnlockError::AlreadyUnlocked);
    }
    if before.in_progress {
        return Err(UnlockError::InProgress);
    }
    if before.keys.is_empty() {
        return Err(UnlockError::NoKeys);
    }
    on(Event::Hold(before.keys));
    let start = WriteRequest::unlock_start();
    start.validate_reply(&io.write(start)?)?;
    let mut waited = Duration::ZERO;
    loop {
        io.wait(POLL_INTERVAL);
        waited += POLL_INTERVAL;
        let reply = io.write(WriteRequest::unlock_poll())?;
        let poll = decode_poll(&reply)?;
        on(Event::Poll(poll));
        if poll.unlocked {
            let after = status(io)?;
            return if after.unlocked && !after.in_progress {
                Ok(Unlocked(()))
            } else {
                Err(UnlockError::Reply(format!(
                    "the poll reported an unlock, the status {after:?}"
                )))
            };
        }
        if !poll.in_progress {
            return Err(UnlockError::Ended);
        }
        if waited >= timeout {
            return Err(UnlockError::TimedOut { waited });
        }
    }
}

/// Locks the keyboard: sends `vial_lock` unless the status shows an unlock
/// in progress (the firmware would skip it), then reads the status, which
/// must show it locked. A failed first status read does not stop the lock:
/// `vial_lock` is harmless on a locked keyboard. Safe to call after any
/// failure of [`unlock`], and on a keyboard that is already locked.
pub fn lock<T: ReadTransport + WriteTransport + ?Sized>(io: &mut T) -> Result<(), UnlockError> {
    if let Ok(before) = status(io)
        && before.in_progress
    {
        return Err(UnlockError::LockSkipped);
    }
    let lock = WriteRequest::lock();
    lock.validate_reply(&io.write(lock)?)?;
    let after = status(io)?;
    if after.in_progress {
        return Err(UnlockError::LockSkipped);
    }
    if after.unlocked {
        return Err(UnlockError::StillUnlocked);
    }
    Ok(())
}
