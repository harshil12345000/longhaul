//! The pure parts of terminal streaming: batching, flow control and resize debouncing.
//!
//! None of these types touch a thread, a clock or a pty. Callers pass the current `Instant`, so the rules
//! are tested with synthetic time (see `tests/pty_term.rs`) and the session code only has to wire them to
//! condition variables.

use std::time::{Duration, Instant};

/// A batch is sent as soon as it holds this many bytes.
pub const BATCH_BYTES: usize = 32 * 1024;
/// A batch is sent at most this long after its first byte arrived.
pub const BATCH_DELAY: Duration = Duration::from_millis(8);
/// Reading from the pty pauses while more than this many bytes are unacknowledged.
pub const HIGH_WATER: usize = 512 * 1024;
/// A resize waits this long for the next one before it is applied.
pub const RESIZE_DEBOUNCE: Duration = Duration::from_millis(50);

/// Collects output until it is worth sending: 32 KB, or 8 ms after the first byte, whichever comes first.
#[derive(Debug, Default)]
pub struct Batcher {
    buf: Vec<u8>,
    first_byte_at: Option<Instant>,
}

impl Batcher {
    /// Add output that arrived at `now`.
    pub fn push(&mut self, now: Instant, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if self.buf.is_empty() {
            self.first_byte_at = Some(now);
        }
        self.buf.extend_from_slice(bytes);
    }

    /// Bytes waiting to be sent.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// True when nothing is waiting.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// When the waiting bytes must go out at the latest. `None` when nothing is waiting. A full batch is due
    /// at the moment its first byte arrived, which is always in the past.
    pub fn deadline(&self) -> Option<Instant> {
        let first = self.first_byte_at?;
        if self.buf.len() >= BATCH_BYTES { Some(first) } else { Some(first + BATCH_DELAY) }
    }

    /// Whether a batch should be sent at `now`.
    pub fn due(&self, now: Instant) -> bool {
        self.deadline().is_some_and(|d| d <= now)
    }

    /// Take up to [`BATCH_BYTES`] bytes. Whatever is left stays due: it keeps its place in the queue.
    pub fn take(&mut self) -> Vec<u8> {
        if self.buf.len() <= BATCH_BYTES {
            self.first_byte_at = None;
            return std::mem::take(&mut self.buf);
        }
        let rest = self.buf.split_off(BATCH_BYTES);
        std::mem::replace(&mut self.buf, rest)
    }
}

/// Counts bytes read from the pty against bytes the frontend has acknowledged.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Flow {
    read: u64,
    acked: u64,
}

impl Flow {
    /// `n` more bytes were read from the pty.
    pub fn on_read(&mut self, n: usize) {
        self.read += n as u64;
    }

    /// The frontend says it has consumed `n` bytes. More than was ever sent cannot be acknowledged.
    pub fn on_ack(&mut self, n: u64) {
        self.acked = self.acked.saturating_add(n).min(self.read);
    }

    /// Bytes read but not yet acknowledged.
    pub fn unacked(&self) -> u64 {
        self.read - self.acked
    }

    /// Total bytes read so far.
    pub fn read_total(&self) -> u64 {
        self.read
    }

    /// Total bytes acknowledged so far.
    pub fn acked_total(&self) -> u64 {
        self.acked
    }

    /// Reading must pause: more than [`HIGH_WATER`] bytes are outstanding.
    pub fn paused(&self) -> bool {
        self.unacked() > HIGH_WATER as u64
    }
}

/// Trailing edge debounce for terminal resizes: only the last size of a burst is applied, 50 ms after the
/// burst ended. A size equal to the one already applied is dropped.
#[derive(Debug)]
pub struct ResizeDebounce {
    applied: (u16, u16),
    pending: Option<(u16, u16)>,
    due: Option<Instant>,
}

impl ResizeDebounce {
    /// Start from the size the terminal was opened with.
    pub fn new(cols: u16, rows: u16) -> Self {
        Self { applied: (cols, rows), pending: None, due: None }
    }

    /// The size last applied (or the opening size).
    pub fn applied(&self) -> (u16, u16) {
        self.applied
    }

    /// A resize was requested at `now`.
    pub fn request(&mut self, now: Instant, cols: u16, rows: u16) {
        if (cols, rows) == self.applied {
            // Back to the applied size: nothing to do, and any older pending size is obsolete.
            self.pending = None;
            self.due = None;
            return;
        }
        self.pending = Some((cols, rows));
        self.due = Some(now + RESIZE_DEBOUNCE);
    }

    /// When the pending resize is applied. `None` when there is none.
    pub fn deadline(&self) -> Option<Instant> {
        self.due
    }

    /// The size to apply at `now`, if its quiet period is over. It then counts as applied.
    pub fn take_due(&mut self, now: Instant) -> Option<(u16, u16)> {
        if self.due.is_some_and(|d| d <= now) {
            self.due = None;
            let size = self.pending.take()?;
            self.applied = size;
            return Some(size);
        }
        None
    }
}
