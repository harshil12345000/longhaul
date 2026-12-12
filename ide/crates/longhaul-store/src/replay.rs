//! Time travel over a recorded run.
//!
//! - [`Replayer::new`]: take a run's records (ordered by seq).
//! - [`Replayer::seek`]: the [`RunView`] after every record with `seq <= target`. Pure: seeking to the same
//!   seq always gives the same view, and it equals `fold` of that prefix.
//! - [`Replayer::delay_ms`]: how long to wait between two records at a playback speed. Playing (the
//!   virtual clock) is the caller's job; this module only answers questions.
//!
//! Seeking keeps a folder snapshot every [`CHECKPOINT_EVERY`] records, so a jump backwards costs at most
//! that many applies.

use longhaul_core::api::RunView;
use longhaul_core::model::Record;

use crate::fold::Folder;

/// Records between two snapshots.
pub const CHECKPOINT_EVERY: usize = 128;

/// A seekable replay of one run.
#[derive(Clone, Debug)]
pub struct Replayer {
    records: Vec<Record>,
    /// `checkpoints[k]` is the folder after the first `k * CHECKPOINT_EVERY` records.
    checkpoints: Vec<Folder>,
    folder: Folder,
    /// Records applied to `folder`.
    pos: usize,
}

impl Replayer {
    /// A replay positioned before the first record.
    pub fn new(records: Vec<Record>) -> Self {
        let mut checkpoints = vec![Folder::new()];
        let mut f = Folder::new();
        for (i, r) in records.iter().enumerate() {
            f.apply(r);
            if (i + 1) % CHECKPOINT_EVERY == 0 {
                checkpoints.push(f.clone());
            }
        }
        Replayer { records, checkpoints, folder: Folder::new(), pos: 0 }
    }

    /// Number of records.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// True when there is nothing to replay.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The records being replayed.
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    /// The seq of the last applied record, or `None` before the first.
    pub fn position(&self) -> Option<u64> {
        self.pos.checked_sub(1).map(|i| self.records[i].seq)
    }

    /// Move to just after the last record with `seq <= target` and return the view there.
    /// A target past the end shows the whole run.
    pub fn seek(&mut self, target: u64) -> RunView {
        let n = self.records.partition_point(|r| r.seq <= target);
        if n < self.pos || n - self.pos > CHECKPOINT_EVERY {
            let k = n / CHECKPOINT_EVERY;
            self.folder = self.checkpoints[k].clone();
            self.pos = k * CHECKPOINT_EVERY;
        }
        for r in &self.records[self.pos..n] {
            self.folder.apply(r);
        }
        self.pos = n;
        self.folder.view()
    }

    /// The view at the current position.
    pub fn view(&self) -> RunView {
        self.folder.view()
    }

    /// The incremental fold at the current position (for side state such as providers).
    pub fn folder(&self) -> &Folder {
        &self.folder
    }

    fn ts_at(&self, seq: u64) -> Option<i64> {
        let n = self.records.partition_point(|r| r.seq <= seq);
        self.records.get(n.saturating_sub(1)).map(|r| r.ts)
    }

    /// Milliseconds to wait between showing `from_seq` and `to_seq` at `speed` (2.0 is twice as fast).
    /// Zero when going backwards or for an empty replay; a speed that is not a positive number means 1.0.
    pub fn delay_ms(&self, from_seq: u64, to_seq: u64, speed: f64) -> u64 {
        let (Some(from), Some(to)) = (self.ts_at(from_seq), self.ts_at(to_seq)) else {
            return 0;
        };
        let delta = to.saturating_sub(from);
        if delta <= 0 {
            return 0;
        }
        let speed = if speed.is_finite() && speed > 0.0 { speed } else { 1.0 };
        (delta as f64 / speed).round() as u64
    }
}
