//! The macro buffer as a recovery unit.
//!
//! The firmware stores every macro in one buffer of `macro_buffer_size`
//! bytes, written at most 28 bytes per packet
//! (`id_dynamic_keymap_macro_set_buffer`, via.c 400-411), only while the
//! keyboard is unlocked (via.c 402-404). Its last byte is a validity flag:
//! while it is nonzero no macro plays (dynamic_keymap.c 250-256), so a
//! buffer cut off mid-write plays nothing rather than wrong macros.
//!
//! A plan rewrites the buffer as one field, from the bytes the fresh read
//! holds (the backup in the journal) to the bytes the document encodes, in
//! steps of one packet each, each verified by a read of the whole buffer:
//!
//! 1. set the validity byte to `0xFF`, unless it is nonzero already;
//! 2. write each changed 28-byte window of the rest of the buffer;
//! 3. set the validity byte to its intended value (0 for a document).
//!
//! The validity byte is cleared only after every other byte read back as
//! intended. A run that stops between steps 1 and 3 leaves the macros
//! disabled; [`classify`] says how far it got, and a restore plan from the
//! journal (`crate::plan::restore`) writes the backup back the same way.
use serde::Serialize;
use vile_device::write::MACRO_CHUNK;

/// The value the validity byte holds while the rest is written.
pub const WRITING: u8 = 0xff;

/// One macro step: the bytes that differ between `from` and `to`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum MacroStep {
    /// The validity byte, the buffer's last, changes.
    Validity { from: u8, to: u8 },
    /// `bytes` at `offset`, before the validity byte.
    Bytes { offset: usize, bytes: Vec<u8> },
}

impl MacroStep {
    /// Review text, without macro content.
    pub fn describe(&self) -> String {
        match self {
            MacroStep::Validity { from, to: 0 } => {
                format!("validity byte 0x{from:02x} -> 0x00: macros play again")
            }
            MacroStep::Validity { from: 0, to } => format!(
                "validity byte 0x00 -> 0x{to:02x}: no macro plays until the validity byte is 0 again"
            ),
            MacroStep::Validity { from, to } => {
                format!("validity byte 0x{from:02x} -> 0x{to:02x}")
            }
            MacroStep::Bytes { offset, bytes } => format!(
                "bytes {offset}-{} ({} bytes)",
                offset + bytes.len() - 1,
                bytes.len()
            ),
        }
    }
}

/// The intermediate buffers of a whole-buffer rewrite from `from` to `to`,
/// as `(before, after)` per step, in order. Empty when they are equal.
/// Both must have the same nonzero length.
pub fn chunk_steps(from: &[u8], to: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    assert_eq!(from.len(), to.len(), "macro buffers of one keyboard");
    let Some(flag) = from.len().checked_sub(1) else {
        return Vec::new();
    };
    let mut steps = Vec::new();
    let mut now = from.to_vec();
    let mut push = |now: &mut Vec<u8>, next: Vec<u8>| {
        steps.push((std::mem::replace(now, next.clone()), next));
    };
    if from[..flag] != to[..flag] {
        if now[flag] == 0 {
            let mut next = now.clone();
            next[flag] = WRITING;
            push(&mut now, next);
        }
        for start in (0..flag).step_by(MACRO_CHUNK) {
            let end = (start + MACRO_CHUNK).min(flag);
            if now[start..end] != to[start..end] {
                let mut next = now.clone();
                next[start..end].copy_from_slice(&to[start..end]);
                push(&mut now, next);
            }
        }
    }
    if now[flag] != to[flag] {
        push(&mut now, to.to_vec());
    }
    steps
}

/// The one packet that takes the buffer from `from` to `to`, or why there is
/// none: the buffers must be `size` bytes, differ within 28 bytes, and
/// change bytes before the validity byte only while it is nonzero before
/// and after. A step of [`chunk_steps`] always has one.
pub fn step(from: &[u8], to: &[u8], size: usize) -> Result<MacroStep, String> {
    if size == 0 || size > 0x1_0000 {
        return Err(format!("a macro buffer of {size} bytes cannot be written"));
    }
    if from.len() != size || to.len() != size {
        return Err(format!(
            "the keyboard's macro buffer is {size} bytes, the step's {} and {}",
            from.len(),
            to.len()
        ));
    }
    let differs = |i: &usize| from[*i] != to[*i];
    let (Some(first), Some(last)) = ((0..size).find(differs), (0..size).rev().find(differs)) else {
        return Err("the step changes nothing".into());
    };
    let flag = size - 1;
    if first == flag {
        return Ok(MacroStep::Validity {
            from: from[flag],
            to: to[flag],
        });
    }
    if last == flag || from[flag] == 0 {
        return Err(
            "bytes before the validity byte are written only while the validity byte is nonzero, and not in the step that changes it".into(),
        );
    }
    if last - first + 1 > MACRO_CHUNK {
        return Err(format!(
            "a macro step writes at most {MACRO_CHUNK} bytes, this one {}",
            last - first + 1
        ));
    }
    Ok(MacroStep::Bytes {
        offset: first,
        bytes: to[first..=last].to_vec(),
    })
}

/// What a read of the macro buffer holds after a run that planned
/// `before` -> `intended`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MacroBuffer {
    /// The backup's bytes.
    Backup,
    /// The intended bytes.
    Intended,
    /// Neither: of the 28-byte windows before the validity byte that the
    /// plan changes, `written` hold the intended bytes, `pending` the
    /// backup's, `other` neither. Macros play only when `validity` is 0.
    Interrupted {
        written: usize,
        pending: usize,
        other: usize,
        validity: u8,
    },
    /// The read is of another length.
    Unknown,
}

impl MacroBuffer {
    /// One line for the verdict.
    pub fn describe(&self) -> String {
        match self {
            MacroBuffer::Backup => "the macro buffer holds the backup".into(),
            MacroBuffer::Intended => "the macro buffer holds the intended macros".into(),
            MacroBuffer::Interrupted {
                written,
                pending,
                other,
                validity,
            } => format!(
                "the macro buffer write was interrupted: of {} changed windows, {written} written, {pending} not yet, {other} hold neither; validity byte 0x{validity:02x}, so {}. Restore it from the journal",
                written + pending + other,
                if *validity == 0 {
                    "macros play, possibly mixed"
                } else {
                    "no macro plays"
                }
            ),
            MacroBuffer::Unknown => "the macro buffer read is of another length".into(),
        }
    }
}

/// Classifies `now` against the run from `before` to `intended`.
pub fn classify(before: &[u8], intended: &[u8], now: &[u8]) -> MacroBuffer {
    if now.len() != before.len() || intended.len() != before.len() || now.is_empty() {
        return MacroBuffer::Unknown;
    }
    if now == intended {
        return MacroBuffer::Intended;
    }
    if now == before {
        return MacroBuffer::Backup;
    }
    let flag = now.len() - 1;
    let (mut written, mut pending, mut other) = (0, 0, 0);
    for start in (0..flag).step_by(MACRO_CHUNK) {
        let w = start..(start + MACRO_CHUNK).min(flag);
        if before[w.clone()] == intended[w.clone()] {
            if now[w.clone()] != before[w] {
                other += 1;
            }
        } else if now[w.clone()] == intended[w.clone()] {
            written += 1;
        } else if now[w.clone()] == before[w] {
            pending += 1;
        } else {
            other += 1;
        }
    }
    MacroBuffer::Interrupted {
        written,
        pending,
        other,
        validity: now[flag],
    }
}
