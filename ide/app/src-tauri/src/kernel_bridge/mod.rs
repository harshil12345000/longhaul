//! Kernel bridge: hosts the kernel in process and replays recorded runs (unit P7.6).
//!
//! Public API (Tauri commands, names and arguments match `app/src/lib/ipc/api.ts`):
//! - `kernel_open(repo_path: String) -> KernelInfo` (data under `<data dir>/kernels/<repo hash>`). ONE kernel per
//!   repository: opening another repository keeps the first one's kernel (and its running job) open; opening an
//!   open repository again reuses its kernel. The repository opened last is the current one.
//! - `kernel_subscribe(on_event: Channel<KernelEvent>)` (ONE subscription for the app; a new call replaces
//!   it). Records and provider states of every open kernel go out as they happen; views are coalesced to at
//!   most 10 per second per run.
//! - `kernel_command(cmd: Command)` (sent to the kernel that owns the run; `create_run` to the kernel of its
//!   repository, else the current one; refused for replay runs: they are read only)
//! - `kernel_runs() -> Vec<RunSummary>` (every open kernel, current first, then replays),
//!   `kernel_view(run: RunId) -> RunView`, `kernel_records(run: RunId, from_seq: u64, limit: u32) -> Vec<Record>`
//! - `kernel_digest(run: RunId) -> RunDigest`: the morning digest (proofs with the red output on base, actuals
//!   with the cost, checkpoints, the Why list, the Safety card's claims)
//! - `kernel_chat_run(chat: String) -> Option<RunId>`: the newest run started from that chat (`CreateRun.origin_chat`),
//!   so a reopened chat finds its job
//! - `kernel_test_checks(run: RunId) -> Vec<CheckTest>`: "Test checks" on a planner's pending plan: each check runs on
//!   the base commit (red, twice the same, pins hashed) without starting work; one verdict per check (Fails now,
//!   Already passes, Broken), also in the ledger and in `RunView.pending_plan`. Approval needs every command check
//!   tested red or waived. `kernel_waive_check(run: RunId, key: String, waived: bool)`: approve without that one.
//! - Keep awake: a live job holds the machine awake from its start until it stops or finishes (paused jobs keep
//!   holding: they have not ended), through [`KernelBridge::set_keep_awake`] (the app passes `keep_awake_set`'s
//!   switch, gated by the "Keep this computer awake during jobs" setting). Replays never hold it.
//! - `replay_open(source: String) -> RunId` (`"demo"` or a ledger file path), `replay_seek(run, seq)`,
//!   `replay_play(run, speed)`, `replay_pause(run)`
//!
//! The real kernel binds through the [`KernelHost`] trait as [`live::LiveHost`]:
//! [`KernelBridge::live`] is what the app uses. [`KernelBridge::demo`] keeps a [`DemoHost`] as the
//! live host (it refuses live commands with a clear message); replays (demo ledger, fold and seek from
//! `longhaul-store`) always go through a [`DemoHost`]. Quota records from the live host feed the
//! shared [`UsageStore`]; replayed quota (made up or old) does not.
//!
//! State: manage one [`KernelBridge`] (`KernelBridge::live(data_dir, Some(usage))`), created inside the
//! Tauri runtime (it spawns its forwarding task).

pub mod demo;
pub mod digest;
pub mod live;
pub mod throttle;

pub use demo::DemoHost;
pub use digest::RunDigest;

use crate::dto::KernelInfo;
use crate::system::paths::{forward_slashes, redact_home};
use crate::system::proc::runtime;
use crate::system::usage::UsageStore;
use longhaul_core::api::{CheckTest, Command, KernelEvent, RunStatus, RunSummary, RunView};
use longhaul_core::{Event, Record, RunId};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tauri::State;
use tauri::ipc::Channel;
use throttle::{VIEW_EVERY, ViewThrottle};
use tokio::sync::mpsc;
use tokio::time::Instant;

/// At most this many records per `kernel_records` call.
pub const MAX_RECORDS_PER_CALL: u32 = 5_000;

/// Errors from the bridge. The text is shown to the owner.
#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("{0}")]
    Invalid(String),
    #[error("There is no run called {0}.")]
    UnknownRun(String),
    #[error("This is a replay. It cannot be changed.")]
    ReadOnly,
    #[error("Live runs need the Longhaul kernel, which is not part of this build yet. Replays work.")]
    NoKernel,
    /// The kernel refused the command; the text is its plain reason.
    #[error("{0}")]
    Refused(String),
    #[error("Open a repository first.")]
    NotOpen,
    #[error("{0}")]
    Io(String),
}

impl BridgeError {
    /// The message for the UI, with the home folder redacted.
    pub fn for_ui(&self) -> String {
        redact_home(&self.to_string())
    }
}

/// Where an event came from: the live host, or a replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Live,
    Replay,
}

/// The sending side a host pushes its events into.
#[derive(Clone)]
pub struct HostEvents {
    tx: mpsc::UnboundedSender<(Origin, KernelEvent)>,
    origin: Origin,
}

impl HostEvents {
    /// Sends one event to the bridge (dropped quietly after the bridge is gone).
    pub fn send(&self, event: KernelEvent) {
        let _ = self.tx.send((self.origin, event));
    }
}

/// A boxed future a [`KernelHost`] returns (the kernel's calls are async; the trait stays object safe).
pub type HostFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What the bridge needs from a kernel. A host runs its own tasks and pushes [`KernelEvent`]s (records,
/// views, providers, refusals) into the [`HostEvents`] it was given.
pub trait KernelHost: Send + Sync {
    /// Opens (or creates) the kernel state for `repo_path` under `data_dir`.
    fn open<'a>(&'a self, repo_path: &'a Path, data_dir: &'a Path) -> HostFuture<'a, Result<KernelInfo, BridgeError>>;
    /// Where to push events. Called once, before `open`.
    fn subscribe(&self, events: HostEvents);
    /// An owner command.
    fn command(&self, cmd: Command) -> HostFuture<'_, Result<(), BridgeError>>;
    /// Every run, newest first.
    fn runs(&self) -> HostFuture<'_, Vec<RunSummary>>;
    /// The current view of a run, `None` when the host does not know it.
    fn view<'a>(&'a self, run: &'a RunId) -> HostFuture<'a, Option<RunView>>;
    /// Records of a run from `from_seq` on, at most `limit`; `None` when the host does not know it.
    fn records<'a>(&'a self, run: &'a RunId, from_seq: u64, limit: usize) -> HostFuture<'a, Option<Vec<Record>>>;
    /// Stops the host's work (run tasks) before another host replaces it. Default: nothing to stop.
    fn shutdown(&self) -> HostFuture<'_, ()> {
        Box::pin(async {})
    }
    /// The newest run started from `chat` (`CreateRun.origin_chat`). Default: the host links no chats.
    fn run_for_chat<'a>(&'a self, _chat: &'a str) -> HostFuture<'a, Option<RunId>> {
        Box::pin(async { None })
    }
    /// "Test checks" on the run's pending plan. Default: no live kernel.
    fn test_checks<'a>(&'a self, _run: &'a RunId) -> HostFuture<'a, Result<Vec<CheckTest>, BridgeError>> {
        Box::pin(async { Err(BridgeError::NoKernel) })
    }
    /// Waive (or un-waive) testing one pending check. Default: no live kernel.
    fn waive_check<'a>(&'a self, _run: &'a RunId, _key: &'a str, _waived: bool) -> HostFuture<'a, Result<(), BridgeError>> {
        Box::pin(async { Err(BridgeError::NoKernel) })
    }
}

/// The keep awake switch a job holds (`true` on, `false` off). Called only when the answer changes.
pub type AwakeSetter = Arc<dyn Fn(bool) + Send + Sync>;

/// Which live jobs hold the machine awake, from the views the kernel pushes (records do not name their run): a run
/// holds it while its view shows it running or paused (it has started and not ended; this also covers an app restart
/// with a job in flight) and lets go when it shows stopped or finished. A run whose configuration says
/// `keep_awake: false` never holds it.
#[derive(Default)]
pub struct JobAwake {
    holders: HashSet<RunId>,
    on: bool,
}

impl JobAwake {
    /// Takes one live event; returns the new switch state when it changed.
    pub fn observe(&mut self, e: &KernelEvent) -> Option<bool> {
        let KernelEvent::View { view } = e else { return None };
        let run = view.summary.run.clone();
        let keep = view.config.as_ref().is_none_or(|c| c.keep_awake);
        match view.summary.status {
            RunStatus::Running | RunStatus::Paused if keep => {
                self.holders.insert(run);
            }
            _ => {
                self.holders.remove(&run);
            }
        }
        let now = !self.holders.is_empty();
        (now != self.on).then(|| {
            self.on = now;
            now
        })
    }

    /// True while a job holds the machine awake.
    pub fn is_on(&self) -> bool {
        self.on
    }
}

/// Builds the live host on `kernel_open`.
pub type HostFactory = Arc<dyn Fn() -> Arc<dyn KernelHost> + Send + Sync>;
/// Where bridge events go (a Tauri channel in the app, a collector in tests).
pub type KernelSink = Arc<dyn Fn(KernelEvent) + Send + Sync>;

/// The run a command is aimed at (`None` for `create_run`).
pub fn command_run(cmd: &Command) -> Option<&RunId> {
    match cmd {
        Command::CreateRun { .. } => None,
        Command::SubmitPlan { run, .. }
        | Command::DraftPlan { run }
        | Command::ApprovePlan { run }
        | Command::Start { run }
        | Command::Pause { run, .. }
        | Command::Resume { run }
        | Command::Stop { run, .. }
        | Command::ResolveCard { run, .. }
        | Command::Steer { run, .. }
        | Command::TightenCaps { run, .. }
        | Command::SetKnob { run, .. }
        | Command::Retry { run, .. }
        | Command::Park { run, .. }
        | Command::Rewind { run, .. } => Some(run),
    }
}

/// One open kernel: its repository's data folder (the key) and its host.
struct Live {
    dir: PathBuf,
    repo: PathBuf,
    host: Arc<dyn KernelHost>,
}

/// The kernels that are open, one per repository, and which one the app shows.
#[derive(Default)]
struct Kernels {
    open: Vec<Live>,
    /// The data folder of the repository opened last.
    current: Option<PathBuf>,
}

impl Kernels {
    fn current(&self) -> Option<Arc<dyn KernelHost>> {
        let dir = self.current.as_ref()?;
        self.open.iter().find(|l| &l.dir == dir).map(|l| l.host.clone())
    }

    /// Every host, the current one first.
    fn all(&self) -> Vec<Arc<dyn KernelHost>> {
        let mut out: Vec<Arc<dyn KernelHost>> = self.current().into_iter().collect();
        for l in &self.open {
            if !out.iter().any(|h| Arc::ptr_eq(h, &l.host)) {
                out.push(l.host.clone());
            }
        }
        out
    }
}

/// The one kernel bridge of the app.
pub struct KernelBridge {
    data_dir: PathBuf,
    factory: HostFactory,
    live: Mutex<Kernels>,
    replay: Arc<DemoHost>,
    sink: Arc<Mutex<Option<KernelSink>>>,
    notifier: Arc<Mutex<Option<crate::system::webhook::Notifier>>>,
    awake: Arc<Mutex<Option<AwakeSetter>>>,
    tx: mpsc::UnboundedSender<(Origin, KernelEvent)>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl KernelBridge {
    /// A bridge whose live host comes from `factory`. Spawns the forwarding task on the current runtime.
    pub fn new(data_dir: PathBuf, factory: HostFactory, usage: Option<Arc<UsageStore>>) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let sink: Arc<Mutex<Option<KernelSink>>> = Arc::new(Mutex::new(None));
        let notifier: Arc<Mutex<Option<crate::system::webhook::Notifier>>> = Arc::new(Mutex::new(None));
        let awake: Arc<Mutex<Option<AwakeSetter>>> = Arc::new(Mutex::new(None));
        runtime().spawn(forward(rx, sink.clone(), usage, notifier.clone(), awake.clone()));
        let replay = DemoHost::new();
        replay.subscribe(HostEvents { tx: tx.clone(), origin: Origin::Replay });
        Self { data_dir, factory, live: Mutex::new(Kernels::default()), replay, sink, notifier, awake, tx }
    }

    /// The switch live jobs hold the machine awake with. Called with `true` when the first job starts
    /// and `false` when the last one ends.
    pub fn set_keep_awake(&self, setter: AwakeSetter) {
        *lock(&self.awake) = Some(setter);
    }

    /// The app's bridge: the real kernel (Claude Code and Codex from this machine) on `kernel_open`.
    pub fn live(data_dir: PathBuf, usage: Option<Arc<UsageStore>>) -> Self {
        Self::new(data_dir, live::LiveHost::factory(live::app_cfg), usage)
    }

    /// A bridge with no live kernel: replays work, live commands are refused.
    pub fn demo(data_dir: PathBuf, usage: Option<Arc<UsageStore>>) -> Self {
        Self::new(data_dir, Arc::new(|| DemoHost::new() as Arc<dyn KernelHost>), usage)
    }

    /// Sends "needs you" and "finished" webhooks for the LIVE kernel (never for replays).
    pub fn set_notifier(&self, notifier: crate::system::webhook::Notifier) {
        *lock(&self.notifier) = Some(notifier);
    }

    /// Sets the one subscriber (replacing any earlier one).
    pub fn subscribe(&self, sink: KernelSink) {
        *lock(&self.sink) = Some(sink);
    }

    /// The kernel data folder for a repository: `<data dir>/kernels/<first 16 hex of sha256(path)>`.
    pub fn repo_data_dir(&self, repo: &Path) -> PathBuf {
        let canonical = std::fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf());
        let mut key = forward_slashes(&canonical);
        if cfg!(windows) {
            key = key.to_lowercase();
        }
        let hash = hex::encode(Sha256::digest(key.as_bytes()));
        self.data_dir.join("kernels").join(&hash[..16])
    }

    /// Opens the kernel for a repository and makes it the current one. Kernels of other repositories stay open, so
    /// switching project never cuts off a job; opening a repository that is already open reuses its kernel. Each
    /// kernel has its own data folder, so two kernels never share one.
    pub async fn open(&self, repo_path: &str) -> Result<KernelInfo, BridgeError> {
        let repo = PathBuf::from(repo_path.trim());
        if repo_path.trim().is_empty() || !repo.is_dir() {
            return Err(BridgeError::Invalid("That folder does not exist. Pick a repository folder.".into()));
        }
        let dir = self.repo_data_dir(&repo);
        let existing = {
            let mut k = lock(&self.live);
            let host = k.open.iter().find(|l| l.dir == dir).map(|l| l.host.clone());
            if host.is_some() {
                k.current = Some(dir.clone());
            }
            host
        };
        if let Some(host) = existing {
            let runs = host.runs().await.len();
            return Ok(KernelInfo { repo_path: forward_slashes(&repo), data_dir: forward_slashes(&dir), runs: u32::try_from(runs).unwrap_or(u32::MAX) });
        }
        let host = (self.factory)();
        host.subscribe(HostEvents { tx: self.tx.clone(), origin: Origin::Live });
        let info = host.open(&repo, &dir).await?;
        let duplicate = {
            let mut k = lock(&self.live);
            // Another open of the same repository may have finished first: keep one kernel per data folder.
            let dup = k.open.iter().any(|l| l.dir == dir);
            if !dup {
                k.open.push(Live { dir: dir.clone(), repo, host: host.clone() });
            }
            k.current = Some(dir);
            dup
        };
        if duplicate {
            host.shutdown().await;
        }
        Ok(info)
    }

    /// The repositories whose kernels are open, the current one first.
    pub fn open_repos(&self) -> Vec<String> {
        let k = lock(&self.live);
        let mut out: Vec<String> = Vec::new();
        let current = k.current.clone();
        for l in k.open.iter().filter(|l| Some(&l.dir) == current.as_ref()).chain(k.open.iter().filter(|l| Some(&l.dir) != current.as_ref())) {
            out.push(forward_slashes(&l.repo));
        }
        out
    }

    fn live_host(&self) -> Option<Arc<dyn KernelHost>> {
        lock(&self.live).current()
    }

    fn live_hosts(&self) -> Vec<Arc<dyn KernelHost>> {
        lock(&self.live).all()
    }

    /// The open kernel that knows `run` (the current one is asked first).
    async fn host_of(&self, run: &RunId) -> Option<Arc<dyn KernelHost>> {
        for h in self.live_hosts() {
            if h.records(run, 0, 1).await.is_some_and(|r| !r.is_empty()) {
                return Some(h);
            }
        }
        None
    }

    /// Sends a command to the live kernel that owns the run (`create_run`: the kernel of its repository when that one
    /// is open, else the current one). Commands aimed at a replay are refused.
    pub async fn command(&self, cmd: Command) -> Result<(), BridgeError> {
        if let Some(run) = command_run(&cmd)
            && self.replay.is_replay(run)
        {
            return Err(BridgeError::ReadOnly);
        }
        let host = match &cmd {
            Command::CreateRun { repo_path, .. } => {
                let path = PathBuf::from(repo_path.trim());
                let dir = (!repo_path.trim().is_empty() && path.is_dir()).then(|| self.repo_data_dir(&path));
                let of_repo = dir.and_then(|d| lock(&self.live).open.iter().find(|l| l.dir == d).map(|l| l.host.clone()));
                of_repo.or_else(|| self.live_host())
            }
            other => match command_run(other) {
                Some(run) => match self.host_of(run).await {
                    Some(h) => Some(h),
                    None => self.live_host(),
                },
                None => self.live_host(),
            },
        };
        host.ok_or(BridgeError::NotOpen)?.command(cmd).await
    }

    /// Live runs of every open kernel (the current one first), then replays (each newest first).
    pub async fn runs(&self) -> Vec<RunSummary> {
        let mut out = Vec::new();
        for h in self.live_hosts() {
            for s in h.runs().await {
                if !out.iter().any(|o: &RunSummary| o.run == s.run) {
                    out.push(s);
                }
            }
        }
        out.extend(self.replay.replay_runs());
        out
    }

    /// The current view of a live or replay run.
    pub async fn view(&self, run: &RunId) -> Result<RunView, BridgeError> {
        if let Some(v) = self.replay.replay_view(run) {
            return Ok(v);
        }
        for h in self.live_hosts() {
            if let Some(v) = h.view(run).await {
                return Ok(v);
            }
        }
        Err(BridgeError::UnknownRun(run.to_string()))
    }

    /// Records of a run (for a replay: only those already played).
    pub async fn records(&self, run: &RunId, from_seq: u64, limit: u32) -> Result<Vec<Record>, BridgeError> {
        let limit = limit.clamp(1, MAX_RECORDS_PER_CALL) as usize;
        if let Some(r) = self.replay.replay_records(run, from_seq, limit) {
            return Ok(r);
        }
        for h in self.live_hosts() {
            if let Some(r) = h.records(run, from_seq, limit).await {
                return Ok(r);
            }
        }
        Err(BridgeError::UnknownRun(run.to_string()))
    }

    /// The morning digest of a live or replay run (a replay: of the records played so far).
    pub async fn digest(&self, run: &RunId) -> Result<RunDigest, BridgeError> {
        if let Some(r) = self.replay.replay_records(run, 0, usize::MAX) {
            return Ok(digest::digest_of(&r));
        }
        let host = self.host_of(run).await.ok_or_else(|| BridgeError::UnknownRun(run.to_string()))?;
        let records = host.records(run, 0, usize::MAX).await.ok_or_else(|| BridgeError::UnknownRun(run.to_string()))?;
        Ok(digest::digest_of(&records))
    }

    /// The newest live run started from `chat`, in any open kernel (the current one first): a reopened chat finds
    /// its job.
    pub async fn run_for_chat(&self, chat: &str) -> Option<RunId> {
        if chat.trim().is_empty() {
            return None;
        }
        for h in self.live_hosts() {
            if let Some(r) = h.run_for_chat(chat).await {
                return Some(r);
            }
        }
        None
    }

    /// "Test checks" on a live run's pending plan (refused for replays).
    pub async fn test_checks(&self, run: &RunId) -> Result<Vec<CheckTest>, BridgeError> {
        if self.replay.is_replay(run) {
            return Err(BridgeError::ReadOnly);
        }
        let host = self.host_of(run).await.ok_or_else(|| BridgeError::UnknownRun(run.to_string()))?;
        host.test_checks(run).await
    }

    /// Approve a live run's plan without testing one check (`waived`), or take that back.
    pub async fn waive_check(&self, run: &RunId, key: &str, waived: bool) -> Result<(), BridgeError> {
        if self.replay.is_replay(run) {
            return Err(BridgeError::ReadOnly);
        }
        let host = self.host_of(run).await.ok_or_else(|| BridgeError::UnknownRun(run.to_string()))?;
        host.waive_check(run, key, waived).await
    }

    /// Opens a replay of `"demo"` or a ledger file.
    pub async fn replay_open(&self, source: &str) -> Result<RunId, BridgeError> {
        if source.trim().is_empty() {
            return Err(BridgeError::Invalid("Choose the demo or a ledger file to replay.".into()));
        }
        self.replay.open_source(source).await
    }

    /// Moves a replay to `seq`.
    pub fn replay_seek(&self, run: &RunId, seq: u64) -> Result<(), BridgeError> {
        self.replay.seek(run, seq)
    }

    /// Plays a replay at `speed` times the recorded pace.
    pub fn replay_play(&self, run: &RunId, speed: f64) -> Result<(), BridgeError> {
        self.replay.play(run, speed)
    }

    /// Pauses a replay.
    pub fn replay_pause(&self, run: &RunId) -> Result<(), BridgeError> {
        self.replay.pause(run)
    }

    /// The replay host (tests and the replay controls read its position).
    pub fn replays(&self) -> &Arc<DemoHost> {
        &self.replay
    }
}

/// Forwards host events to the subscriber: records and provider states at once, views through the
/// throttle. Sleeps only while a view waits.
async fn forward(
    mut rx: mpsc::UnboundedReceiver<(Origin, KernelEvent)>,
    sink: Arc<Mutex<Option<KernelSink>>>,
    usage: Option<Arc<UsageStore>>,
    notifier: Arc<Mutex<Option<crate::system::webhook::Notifier>>>,
    awake: Arc<Mutex<Option<AwakeSetter>>>,
) {
    let mut throttle = ViewThrottle::new(VIEW_EVERY);
    let mut jobs = JobAwake::default();
    let emit = |e: KernelEvent| {
        let s = lock(&sink).clone();
        if let Some(s) = s {
            s(e);
        }
    };
    loop {
        let due = throttle.next_due();
        tokio::select! {
            msg = rx.recv() => {
                let Some((origin, event)) = msg else { break };
                // Every live view counts for keep awake, before the throttle drops any.
                if origin == Origin::Live
                    && let Some(on) = jobs.observe(&event)
                    && let Some(set) = lock(&awake).clone()
                {
                    set(on);
                }
                match event {
                    KernelEvent::View { view } => {
                        if let Some(v) = throttle.offer(view, Instant::now()) {
                            emit(KernelEvent::View { view: v });
                        }
                    }
                    other => {
                        if origin == Origin::Live
                            && let Some(n) = lock(&notifier).clone()
                        {
                            n.observe_kernel(&other);
                        }
                        if origin == Origin::Live
                            && let Some(u) = &usage
                        {
                            match &other {
                                KernelEvent::Record { record } => {
                                    if let Event::Quota { sample } = &record.event {
                                        u.record(sample.clone());
                                    }
                                }
                                KernelEvent::Providers { providers } => {
                                    for p in providers {
                                        for q in &p.quota {
                                            u.record(q.clone());
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                        emit(other);
                    }
                }
            }
            _ = sleep_until_opt(due), if due.is_some() => {
                for v in throttle.take_due(Instant::now()) {
                    emit(KernelEvent::View { view: v });
                }
            }
        }
    }
}

async fn sleep_until_opt(due: Option<Instant>) {
    match due {
        Some(d) => tokio::time::sleep_until(d).await,
        None => std::future::pending().await,
    }
}

// ------------------------------------------------------------------------------------------------
// Tauri commands
// ------------------------------------------------------------------------------------------------

#[tauri::command]
pub async fn kernel_open(state: State<'_, KernelBridge>, repo_path: String) -> Result<KernelInfo, String> {
    state.open(&repo_path).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn kernel_subscribe(state: State<'_, KernelBridge>, on_event: Channel<KernelEvent>) -> Result<(), String> {
    state.subscribe(Arc::new(move |e| {
        let _ = on_event.send(e);
    }));
    Ok(())
}

#[tauri::command]
pub async fn kernel_command(state: State<'_, KernelBridge>, cmd: Command) -> Result<(), String> {
    state.command(cmd).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn kernel_runs(state: State<'_, KernelBridge>) -> Result<Vec<RunSummary>, String> {
    Ok(state.runs().await)
}

#[tauri::command]
pub async fn kernel_view(state: State<'_, KernelBridge>, run: RunId) -> Result<RunView, String> {
    state.view(&run).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn kernel_records(state: State<'_, KernelBridge>, run: RunId, from_seq: u64, limit: u32) -> Result<Vec<Record>, String> {
    state.records(&run, from_seq, limit).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn kernel_digest(state: State<'_, KernelBridge>, run: RunId) -> Result<RunDigest, String> {
    state.digest(&run).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn kernel_chat_run(state: State<'_, KernelBridge>, chat: String) -> Result<Option<RunId>, String> {
    Ok(state.run_for_chat(&chat).await)
}

#[tauri::command]
pub async fn kernel_test_checks(state: State<'_, KernelBridge>, run: RunId) -> Result<Vec<CheckTest>, String> {
    state.test_checks(&run).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn kernel_waive_check(state: State<'_, KernelBridge>, run: RunId, key: String, waived: bool) -> Result<(), String> {
    state.waive_check(&run, &key, waived).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn replay_open(state: State<'_, KernelBridge>, source: String) -> Result<RunId, String> {
    state.replay_open(&source).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn replay_seek(state: State<'_, KernelBridge>, run: RunId, seq: u64) -> Result<(), String> {
    state.replay_seek(&run, seq).map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn replay_play(state: State<'_, KernelBridge>, run: RunId, speed: f64) -> Result<(), String> {
    state.replay_play(&run, speed).map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn replay_pause(state: State<'_, KernelBridge>, run: RunId) -> Result<(), String> {
    state.replay_pause(&run).map_err(|e| e.for_ui())
}
