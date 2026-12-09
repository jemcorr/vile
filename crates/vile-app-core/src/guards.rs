//! The write guard: counts keyboard writes in progress so quit, close and
//! restart can refuse while one runs. A write cut off half-way leaves the
//! keyboard inconsistent.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The text shown when quit, close or restart is refused during a write.
pub const WRITE_RUNNING_TEXT: &str = "Wait until the write to the keyboard finishes";

/// Keyboard writes in progress. Clones share one counter.
#[derive(Clone, Debug, Default)]
pub struct WriteGuard(Arc<AtomicUsize>);

/// Counts one keyboard write until it is dropped.
#[derive(Debug)]
#[must_use = "the write counts only while the token lives"]
pub struct WriteToken(Arc<AtomicUsize>);

impl WriteGuard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts counting one write; it ends when the token drops.
    pub fn begin(&self) -> WriteToken {
        self.0.fetch_add(1, Ordering::SeqCst);
        WriteToken(Arc::clone(&self.0))
    }

    /// True while any write runs.
    pub fn busy(&self) -> bool {
        self.0.load(Ordering::SeqCst) != 0
    }
}

impl Drop for WriteToken {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_by_default() {
        assert!(!WriteGuard::new().busy());
    }

    #[test]
    fn token_holds_until_dropped() {
        let guard = WriteGuard::new();
        let token = guard.begin();
        assert!(guard.busy());
        drop(token);
        assert!(!guard.busy());
    }

    #[test]
    fn clones_share_the_count_and_tokens_nest() {
        let guard = WriteGuard::new();
        let other = guard.clone();
        let a = other.begin();
        let b = guard.begin();
        drop(a);
        assert!(guard.busy());
        drop(b);
        assert!(!other.busy());
    }

    #[test]
    fn token_drops_on_another_thread() {
        let guard = WriteGuard::new();
        let token = guard.begin();
        std::thread::spawn(move || drop(token)).join().unwrap();
        assert!(!guard.busy());
    }

    #[test]
    fn token_drops_on_panic_unwind() {
        let guard = WriteGuard::new();
        let g = guard.clone();
        let _ = std::thread::spawn(move || {
            let _token = g.begin();
            panic!("write failed");
        })
        .join();
        assert!(!guard.busy());
    }
}
