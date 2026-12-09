//! Pending-state tracking for slow work (port of `pending.ts`).
//!
//! Keep the previous content on screen while work runs. Show a pending indicator only when the
//! work is still running after [`PENDING_DELAY_MS`], so fast work never flashes a loading state.
//! There is no clock here: the tracker asks for a timer and the caller reports when it fires.

/// How long work must run before the pending indicator shows.
pub const PENDING_DELAY_MS: u64 = 200;

/// What the tracker asks its owner to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingEvent {
    /// Show (`true`) or hide (`false`) the indicator (`onPending` in the TS).
    Pending(bool),
    /// Start a one-shot timer; report it with [`PendingTracker::fire`] after `ms`.
    StartTimer {
        /// The timer token.
        token: u64,
        /// The delay.
        ms: u64,
    },
    /// Cancel the timer with this token.
    CancelTimer {
        /// The timer token.
        token: u64,
    },
}

/// Tracks the latest request; earlier requests become stale.
#[derive(Debug, Clone)]
pub struct PendingTracker {
    seq: u64,
    timer: Option<u64>,
    delay_ms: u64,
}

impl Default for PendingTracker {
    fn default() -> Self {
        Self::new(PENDING_DELAY_MS)
    }
}

impl PendingTracker {
    /// A tracker with the given indicator delay.
    pub fn new(delay_ms: u64) -> Self {
        PendingTracker {
            seq: 0,
            timer: None,
            delay_ms,
        }
    }

    fn clear(&mut self, out: &mut Vec<PendingEvent>) {
        if let Some(token) = self.timer.take() {
            out.push(PendingEvent::CancelTimer { token });
        }
    }

    /// Starts a request and returns its id. Any earlier request becomes stale.
    pub fn start(&mut self) -> (u64, Vec<PendingEvent>) {
        self.seq += 1;
        let id = self.seq;
        let mut out = Vec::new();
        self.clear(&mut out);
        self.timer = Some(id);
        out.push(PendingEvent::StartTimer {
            token: id,
            ms: self.delay_ms,
        });
        (id, out)
    }

    /// Settles request `id`. The flag is false when a newer request has started since.
    pub fn finish(&mut self, id: u64) -> (bool, Vec<PendingEvent>) {
        if id != self.seq {
            return (false, Vec::new());
        }
        let mut out = Vec::new();
        self.clear(&mut out);
        out.push(PendingEvent::Pending(false));
        (true, out)
    }

    /// Invalidates every in-flight request and hides the indicator.
    pub fn cancel(&mut self) -> Vec<PendingEvent> {
        self.seq += 1;
        let mut out = Vec::new();
        self.clear(&mut out);
        out.push(PendingEvent::Pending(false));
        out
    }

    /// The timer `token` elapsed. Shows the indicator when it is still the armed timer.
    pub fn fire(&mut self, token: u64) -> Vec<PendingEvent> {
        if self.timer == Some(token) {
            self.timer = None;
            vec![PendingEvent::Pending(true)]
        } else {
            Vec::new()
        }
    }
}
