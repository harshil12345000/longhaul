//! Coalesces run views to at most one per [`VIEW_EVERY`] per run (10 per second). The first view after a
//! quiet spell goes out at once; views that arrive sooner replace each other and the newest goes out when
//! the window ends. No timer runs when nothing is pending.

use longhaul_core::RunId;
use longhaul_core::api::RunView;
use std::collections::HashMap;
use std::time::Duration;
use tokio::time::Instant;

/// The minimum spacing between two views of the same run.
pub const VIEW_EVERY: Duration = Duration::from_millis(100);

#[derive(Default)]
struct Slot {
    last: Option<Instant>,
    pending: Option<RunView>,
}

/// Per run view throttle. Pure: the caller supplies the clock.
pub struct ViewThrottle {
    every: Duration,
    slots: HashMap<RunId, Slot>,
}

impl ViewThrottle {
    pub fn new(every: Duration) -> Self {
        Self { every, slots: HashMap::new() }
    }

    /// Offers a view. Returns it when it may go out now; otherwise it waits (replacing an older one).
    pub fn offer(&mut self, view: RunView, now: Instant) -> Option<RunView> {
        let slot = self.slots.entry(view.summary.run.clone()).or_default();
        let free = slot.last.is_none_or(|l| now >= l + self.every);
        if free {
            slot.last = Some(now);
            slot.pending = None;
            Some(view)
        } else {
            slot.pending = Some(view);
            None
        }
    }

    /// When the earliest waiting view may go out.
    pub fn next_due(&self) -> Option<Instant> {
        self.slots.values().filter(|s| s.pending.is_some()).filter_map(|s| s.last.map(|l| l + self.every)).min()
    }

    /// Every waiting view whose window has ended.
    pub fn take_due(&mut self, now: Instant) -> Vec<RunView> {
        let every = self.every;
        let mut out = Vec::new();
        for slot in self.slots.values_mut() {
            if slot.pending.is_some() && slot.last.is_none_or(|l| now >= l + every) {
                slot.last = Some(now);
                out.extend(slot.pending.take());
            }
        }
        out
    }
}
