//! The replay host: opens a recorded ledger (the built in demo, or a JSON lines file of [`Record`]s),
//! folds it to any position, and plays it back with the recorded timing divided by a speed. Replays are
//! read only. [`DemoHost`] implements [`KernelHost`] so the bridge treats it like any other host.
//!
//! The demo ledger, the fold and seeking come from `longhaul-store`, so a replay shows exactly
//! what the store folds; this host adds playback timing, run ids and the read only rule.

use super::{BridgeError, HostEvents, HostFuture, KernelHost};
use crate::dto::KernelInfo;
use crate::system::paths::forward_slashes;
use crate::system::proc::runtime;
use longhaul_core::api::*;
use longhaul_core::*;
use longhaul_store::Replayer;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// The longest real pause between two replayed records, before dividing by the speed. Recorded runs
/// have quiet minutes (a long build); a replay skips them.
pub const MAX_GAP: Duration = Duration::from_secs(4);
/// Allowed replay speeds.
pub const SPEED_RANGE: (f64, f64) = (0.1, 100.0);

pub use longhaul_store::demo::demo_records;

struct Replay {
    id: RunId,
    /// Positioned after at least the first record, so the view always has its run.
    replayer: Replayer,
    player: Option<tokio::task::JoinHandle<()>>,
    speed: f64,
}

impl Replay {
    /// The store's view, named after this replay.
    fn view(&self) -> RunView {
        let mut v = self.replayer.view();
        v.summary.run = self.id.clone();
        v
    }

    /// Records applied so far.
    fn applied(&self) -> usize {
        self.replayer.position().map_or(0, |seq| self.replayer.records().partition_point(|r| r.seq <= seq))
    }
}

impl Drop for Replay {
    fn drop(&mut self) {
        if let Some(p) = self.player.take() {
            p.abort();
        }
    }
}

/// Hosts replays. Also stands in as the live host until the real kernel binds to [`KernelHost`]
/// (it then has no runs and refuses commands with a clear message).
pub struct DemoHost {
    me: Weak<DemoHost>,
    runs: Mutex<HashMap<RunId, Replay>>,
    order: Mutex<Vec<RunId>>,
    events: Mutex<Option<HostEvents>>,
    next: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl DemoHost {
    pub fn new() -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            runs: Mutex::new(HashMap::new()),
            order: Mutex::new(Vec::new()),
            events: Mutex::new(None),
            next: AtomicU64::new(1),
        })
    }

    fn emit(&self, e: KernelEvent) {
        if let Some(tx) = lock(&self.events).as_ref() {
            tx.send(e);
        }
    }

    /// True when `run` is a replay held here.
    pub fn is_replay(&self, run: &RunId) -> bool {
        lock(&self.runs).contains_key(run)
    }

    /// Opens `"demo"` or a ledger file. Returns the replay's run id; its first view is emitted.
    pub async fn open_source(&self, source: &str) -> Result<RunId, BridgeError> {
        let records = if source.trim() == "demo" {
            demo_records()
        } else {
            let path = std::path::PathBuf::from(source.trim());
            tokio::task::spawn_blocking(move || load_ledger_file(&path)).await.map_err(|e| BridgeError::Io(e.to_string()))??
        };
        self.open_records(records)
    }

    /// Opens recorded records (validated: a hash chained run that starts with `run_created`).
    pub fn open_records(&self, records: Vec<Record>) -> Result<RunId, BridgeError> {
        validate(&records)?;
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        let original = match &records[0].event {
            Event::RunCreated { run, .. } => run.to_string(),
            _ => String::from("run"),
        };
        let id = RunId::new(format!("replay-{n}-{original}"));
        let first = records[0].seq;
        let mut replayer = Replayer::new(records);
        replayer.seek(first);
        let replay = Replay { id: id.clone(), replayer, player: None, speed: 1.0 };
        let view = replay.view();
        lock(&self.runs).insert(id.clone(), replay);
        lock(&self.order).push(id.clone());
        self.emit(KernelEvent::View { view });
        Ok(id)
    }

    fn with_run<T>(&self, run: &RunId, f: impl FnOnce(&mut Replay) -> T) -> Result<T, BridgeError> {
        let mut runs = lock(&self.runs);
        let r = runs.get_mut(run).ok_or_else(|| BridgeError::UnknownRun(run.to_string()))?;
        Ok(f(r))
    }

    /// Moves to just after the record with `seq` (records up to and including it are applied).
    /// A playing replay keeps playing from there.
    pub fn seek(&self, run: &RunId, seq: u64) -> Result<(), BridgeError> {
        let (view, was_playing) = self.with_run(run, |r| {
            let first = r.replayer.records()[0].seq;
            r.replayer.seek(seq.max(first));
            let was_playing = r.player.take().map(|p| p.abort()).is_some();
            (r.view(), was_playing)
        })?;
        self.emit(KernelEvent::View { view });
        if was_playing {
            self.start_player(run, None)?;
        }
        Ok(())
    }

    /// Plays from the current position (from the start when at the end) at `speed` times real time.
    pub fn play(&self, run: &RunId, speed: f64) -> Result<(), BridgeError> {
        if !speed.is_finite() || speed < SPEED_RANGE.0 || speed > SPEED_RANGE.1 {
            return Err(BridgeError::Invalid(format!("Pick a speed between {} and {}.", SPEED_RANGE.0, SPEED_RANGE.1)));
        }
        let restart = self.with_run(run, |r| {
            if let Some(p) = r.player.take() {
                p.abort();
            }
            r.applied() >= r.replayer.len()
        })?;
        if restart {
            self.seek(run, 0)?;
        }
        self.start_player(run, Some(speed))
    }

    /// Stops playback where it is.
    pub fn pause(&self, run: &RunId) -> Result<(), BridgeError> {
        self.with_run(run, |r| {
            if let Some(p) = r.player.take() {
                p.abort();
            }
        })
    }

    /// True while a replay plays.
    pub fn is_playing(&self, run: &RunId) -> bool {
        lock(&self.runs).get(run).is_some_and(|r| r.player.as_ref().is_some_and(|p| !p.is_finished()))
    }

    /// The seq of the last applied record.
    pub fn position(&self, run: &RunId) -> Option<u64> {
        lock(&self.runs).get(run).and_then(|r| r.replayer.position())
    }

    fn start_player(&self, run: &RunId, speed: Option<f64>) -> Result<(), BridgeError> {
        let speed = self.with_run(run, |r| {
            if let Some(s) = speed {
                r.speed = s;
            }
            r.speed
        })?;
        let host = self.me.clone();
        let id = run.clone();
        let handle = runtime().spawn(async move { play_loop(host, id, speed).await });
        self.with_run(run, |r| r.player = Some(handle))
    }

    /// Applies the next record. Returns the delay before the one after it, or `None` at the end.
    fn step(&self, run: &RunId) -> Option<Option<Duration>> {
        let (record, view, next_gap) = {
            let mut runs = lock(&self.runs);
            let r = runs.get_mut(run)?;
            let at = r.applied();
            let Some(record) = r.replayer.records().get(at).cloned() else {
                return Some(None);
            };
            r.replayer.seek(record.seq);
            let next_gap = r.replayer.records().get(at + 1).map(|next| gap(record.ts, next.ts));
            (record, r.view(), next_gap)
        };
        self.emit(KernelEvent::Record { record });
        self.emit(KernelEvent::View { view });
        Some(next_gap)
    }

    fn first_gap(&self, run: &RunId) -> Option<Duration> {
        let runs = lock(&self.runs);
        let r = runs.get(run)?;
        let at = r.applied();
        let next = r.replayer.records().get(at)?;
        Some(gap(r.replayer.records()[at.checked_sub(1)?].ts, next.ts))
    }
}

fn gap(from: Ms, to: Ms) -> Duration {
    Duration::from_millis(u64::try_from(to.saturating_sub(from)).unwrap_or(0)).min(MAX_GAP)
}

/// Sleeps exactly until each next record is due (no polling), then applies it.
async fn play_loop(host: Weak<DemoHost>, run: RunId, speed: f64) {
    let mut due = match host.upgrade().and_then(|h| h.first_gap(&run)) {
        Some(g) => g,
        None => return,
    };
    loop {
        tokio::time::sleep(due.div_f64(speed)).await;
        let Some(h) = host.upgrade() else { return };
        match h.step(&run) {
            Some(Some(next)) => due = next,
            _ => return,
        }
    }
}

impl DemoHost {
    /// Every replay, newest first.
    pub fn replay_runs(&self) -> Vec<RunSummary> {
        let runs = lock(&self.runs);
        lock(&self.order).iter().rev().filter_map(|id| runs.get(id)).map(|r| r.view().summary).collect()
    }

    /// The view of a replay at its current position.
    pub fn replay_view(&self, run: &RunId) -> Option<RunView> {
        lock(&self.runs).get(run).map(Replay::view)
    }

    /// The records of a replay played so far, from `from_seq` on, at most `limit`.
    pub fn replay_records(&self, run: &RunId, from_seq: u64, limit: usize) -> Option<Vec<Record>> {
        let runs = lock(&self.runs);
        let r = runs.get(run)?;
        Some(r.replayer.records()[..r.applied()].iter().filter(|rec| rec.seq >= from_seq).take(limit).cloned().collect())
    }
}

impl KernelHost for DemoHost {
    fn open<'a>(&'a self, repo_path: &'a Path, data_dir: &'a Path) -> HostFuture<'a, Result<KernelInfo, BridgeError>> {
        let out = std::fs::create_dir_all(data_dir)
            .map_err(|e| BridgeError::Io(format!("Could not create the data folder: {e}")))
            .map(|()| KernelInfo { repo_path: forward_slashes(repo_path), data_dir: forward_slashes(data_dir), runs: 0 });
        Box::pin(async move { out })
    }

    fn subscribe(&self, events: HostEvents) {
        *lock(&self.events) = Some(events);
    }

    fn command(&self, cmd: Command) -> HostFuture<'_, Result<(), BridgeError>> {
        let out = match super::command_run(&cmd) {
            Some(run) if self.is_replay(run) => Err(BridgeError::ReadOnly),
            _ => Err(BridgeError::NoKernel),
        };
        Box::pin(async move { out })
    }

    fn runs(&self) -> HostFuture<'_, Vec<RunSummary>> {
        let out = self.replay_runs();
        Box::pin(async move { out })
    }

    fn view<'a>(&'a self, run: &'a RunId) -> HostFuture<'a, Option<RunView>> {
        let out = self.replay_view(run);
        Box::pin(async move { out })
    }

    fn records<'a>(&'a self, run: &'a RunId, from_seq: u64, limit: usize) -> HostFuture<'a, Option<Vec<Record>>> {
        let out = self.replay_records(run, from_seq, limit);
        Box::pin(async move { out })
    }
}

/// Reads a ledger exported as JSON lines (one [`Record`] per line) or as one JSON array.
pub fn load_ledger_file(path: &Path) -> Result<Vec<Record>, BridgeError> {
    let bytes = std::fs::read(path).map_err(|_| BridgeError::Invalid("That ledger file could not be read.".into()))?;
    if bytes.starts_with(b"SQLite format 3\0") {
        return Err(BridgeError::Invalid("That is a ledger database. Open its repository instead of replaying the file.".into()));
    }
    let text = String::from_utf8(bytes).map_err(|_| BridgeError::Invalid("That file is not a Longhaul ledger.".into()))?;
    let records: Vec<Record> = if text.trim_start().starts_with('[') {
        serde_json::from_str(&text).map_err(|e| BridgeError::Invalid(format!("That file is not a Longhaul ledger ({e}).")))?
    } else {
        let mut out = Vec::new();
        for (i, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
            out.push(serde_json::from_str(line).map_err(|_| BridgeError::Invalid(format!("Line {} of that file is not a ledger record.", i + 1)))?);
        }
        out
    };
    validate(&records)?;
    Ok(records)
}

/// A replayable ledger: not empty, starts with `run_created`, and the hash chain verifies (each record
/// links to the one before and hashes to its stored hash, checked by `longhaul_store::verify_records`).
pub fn validate(records: &[Record]) -> Result<(), BridgeError> {
    let first = records.first().ok_or_else(|| BridgeError::Invalid("That ledger has no records.".into()))?;
    if !matches!(first.event, Event::RunCreated { .. }) {
        return Err(BridgeError::Invalid("That ledger does not start with a run.".into()));
    }
    let report = longhaul_store::verify_records(records);
    if !report.ok {
        let at = report.first_bad.map_or_else(|| "an unknown record".to_string(), |s| format!("record {s}"));
        return Err(BridgeError::Invalid(format!("The ledger chain breaks at {at}.")));
    }
    Ok(())
}
