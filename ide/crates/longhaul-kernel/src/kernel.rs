//! The [`Kernel`] handle: opens the store, owns one task per run, routes commands and serves projections.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use longhaul_core::api::{CheckTest, CheckTestsExt, CheckWaiveExt, Command, EXT_CHECK_TESTS, EXT_CHECK_WAIVED, KernelEvent, PendingPlan, RunStatus, RunSummary, RunView};
use longhaul_core::*;
use longhaul_safety::vcs::Git;
use longhaul_store::Store;
use tokio::sync::{Mutex, broadcast, mpsc, oneshot, watch};

use crate::actor::{Msg, RunTask};
use crate::config::KernelCfg;
use crate::error::{Error, Refusal, Result};
use crate::kstate::{EXT_ORIGIN, OriginExt};
use crate::selfhost::{data_dir_refusal, self_hosting_refusal};
use crate::util::blocking;

/// How many events a slow subscriber may fall behind before it misses some.
const EVENT_BUFFER: usize = 4_096;

/// The most characters of a chat's context a run keeps for its planner: about 2k tokens.
pub const CONTEXT_MAX_CHARS: usize = 8_000;

/// What a run started from a chat carries besides its goal (see [`Kernel::create_run_with`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunExtras {
    /// The chat's last Plan turn and a short summary, for the planner. Cut to [`CONTEXT_MAX_CHARS`].
    pub context: Option<String>,
    /// The chat that started the run; [`Kernel::run_for_chat`] finds the run again from it.
    pub origin_chat: Option<String>,
    /// The project's Style brief. UI work's episode prompts carry it (cut to [`STYLE_BRIEF_MAX_CHARS`]).
    pub style_brief: Option<String>,
    /// The repository's own test command, run after every change once the plan is approved. `None`: found from the
    /// repository at plan time (`npm test`, `cargo test`, ...). `Some("")`: none.
    pub test_command: Option<String>,
    /// Repository relative folders where a check writer may write the plan's missing check files.
    pub check_dirs: Vec<String>,
}

/// The most characters of a Style brief a run keeps for its UI episodes.
pub const STYLE_BRIEF_MAX_CHARS: usize = 8_000;

const CUT_MARK: &str = "\n[... the rest of the chat context was cut]";

/// The context, trimmed and cut to at most [`CONTEXT_MAX_CHARS`] characters (the mark included).
pub(crate) fn bound_context(text: &str) -> String {
    let t = text.trim();
    if t.chars().count() <= CONTEXT_MAX_CHARS {
        return t.to_string();
    }
    let keep = CONTEXT_MAX_CHARS - CUT_MARK.chars().count();
    let mut out: String = t.chars().take(keep).collect();
    out.push_str(CUT_MARK);
    out
}

/// What a run looks like from outside, published after every step of its task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub status: RunStatus,
    /// An episode is running or waiting to start.
    pub busy: bool,
    pub last_seq: u64,
    /// The last green commit.
    pub head_commit: String,
}

/// What every run task shares.
pub(crate) struct Ctx {
    pub store: Store,
    pub cfg: KernelCfg,
    pub events: broadcast::Sender<KernelEvent>,
}

struct Handle {
    tx: mpsc::UnboundedSender<Msg>,
    snap: watch::Receiver<Snapshot>,
    task: tokio::task::JoinHandle<()>,
    /// Set (before the task ends) when the run's ledger could not be written.
    fatal: FatalSlot,
}

/// Where a run task leaves the reason its ledger could not be written.
pub(crate) type FatalSlot = Arc<std::sync::Mutex<Option<String>>>;

fn fatal_of(slot: &FatalSlot) -> Option<String> {
    slot.lock().ok().and_then(|g| g.clone())
}

struct Shared {
    ctx: Arc<Ctx>,
    actors: Mutex<HashMap<RunId, Handle>>,
    create: Mutex<()>,
    /// Runs whose pending checks are being tested right now (see [`Kernel::test_checks`]).
    testing: std::sync::Mutex<HashSet<RunId>>,
}

/// Removes a run from [`Shared::testing`] when the test ends, however it ends.
struct TestingGuard<'a> {
    shared: &'a Shared,
    run: RunId,
}

impl Drop for TestingGuard<'_> {
    fn drop(&mut self) {
        self.shared.testing.lock().unwrap_or_else(|p| p.into_inner()).remove(&self.run);
    }
}

/// The kernel. Cheap to clone, `Send + Sync`. Dropping the last clone stops every run task, which kills every
/// running episode's process tree; the next [`Kernel::open`] recovers.
#[derive(Clone)]
pub struct Kernel {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Kernel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kernel").field("data_dir", &self.shared.ctx.cfg.data_dir).finish_non_exhaustive()
    }
}

impl Kernel {
    /// Open the store in `cfg.data_dir` and recover every run that was running or paused.
    pub async fn open(cfg: KernelCfg) -> Result<Kernel> {
        let dir = cfg.data_dir.clone();
        let clock = cfg.clock.clone();
        let store = blocking(move || Store::open_with_clock(&dir, clock)).await??;
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        let k = Kernel {
            shared: Arc::new(Shared {
                ctx: Arc::new(Ctx { store, cfg, events }),
                actors: Mutex::new(HashMap::new()),
                create: Mutex::new(()),
                testing: std::sync::Mutex::new(HashSet::new()),
            }),
        };
        for s in k.runs().await? {
            if matches!(s.status, RunStatus::Running | RunStatus::Paused) {
                k.handle(&s.run).await?;
            }
        }
        Ok(k)
    }

    /// Every ledger record as it is written, coalesced views, provider changes and refusals.
    pub fn subscribe(&self) -> broadcast::Receiver<KernelEvent> {
        self.shared.ctx.events.subscribe()
    }

    /// Stop every run task now (their episodes are killed). The ledger stays as it is; reopening recovers.
    pub async fn shutdown(&self) {
        let handles: Vec<Handle> = self.shared.actors.lock().await.drain().map(|(_, h)| h).collect();
        for h in handles {
            // Closing the command channel ends the run task's loop; wait until it has stopped writing.
            drop(h.tx);
            let _ = h.task.await;
        }
    }

    fn refuse(&self, r: Refusal) -> Refusal {
        let _ = self.shared.ctx.events.send(KernelEvent::Refused { command: r.command.clone(), reason: r.reason.clone() });
        r
    }

    /// Carry out an owner command. A refusal is returned and broadcast.
    pub async fn command(&self, cmd: Command) -> std::result::Result<(), Refusal> {
        if let Command::CreateRun { goal, repo_path, caps, routing, context, origin_chat } = cmd {
            return self.create_run_with(&goal, Path::new(&repo_path), caps, routing, RunExtras { context, origin_chat, ..RunExtras::default() }).await.map(|_| ());
        }
        let run = run_of(&cmd).clone();
        let name = command_name(&cmd);
        if self.is_testing(&run) {
            return Err(self.refuse(Refusal::new(name, "The plan's checks are being tested. Wait until that ends.")));
        }
        let handle = match self.handle(&run).await {
            Ok(h) => h,
            Err(e) => return Err(self.refuse(Refusal::new(name, e.to_string()))),
        };
        // The plan gate: a planner's checks must be tested red, or waived, before approval.
        if matches!(cmd, Command::ApprovePlan { .. }) {
            match self.pending_plan(&run).await {
                Ok(Some(p)) => {
                    if let Some(why) = crate::plan_check::approval_refusal(&p) {
                        return Err(self.refuse(Refusal::new(name, why)));
                    }
                    if self.snapshot(&run).await.is_some_and(|s| s.busy) {
                        return Err(self.refuse(Refusal::new(name, "A planner is still drafting the plan.")));
                    }
                }
                Ok(None) => {}
                Err(e) => return Err(self.refuse(Refusal::new(name, e.to_string()))),
            }
        }
        let (tx, rx) = oneshot::channel();
        if handle.send(Msg::Command(Box::new(cmd), tx)).is_err() {
            return Err(self.refuse(Refusal::new(name, "the kernel is shutting down")));
        }
        match rx.await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(r)) => Err(self.refuse(r)),
            Err(_) => Err(self.refuse(Refusal::new(name, "the kernel is shutting down"))),
        }
    }

    /// `CreateRun`, returning the new run's id. The repository must be the root of a git checkout, outside the
    /// Longhaul source (unless allowed). The run starts at the checkout's HEAD.
    pub async fn create_run(&self, goal: &str, repo: &Path, caps: Option<Caps>, routing: Option<Routing>) -> std::result::Result<RunId, Refusal> {
        self.create_run_with(goal, repo, caps, routing, RunExtras::default()).await
    }

    /// [`Kernel::create_run`] with the chat it came from and the chat's context for the planner (cut to
    /// [`CONTEXT_MAX_CHARS`]). Both are recorded in the ledger right after `RunCreated`; neither is logged.
    pub async fn create_run_with(&self, goal: &str, repo: &Path, caps: Option<Caps>, routing: Option<Routing>, extras: RunExtras) -> std::result::Result<RunId, Refusal> {
        let refuse = |reason: String| self.refuse(Refusal::new("create_run", reason));
        if goal.trim().is_empty() {
            return Err(refuse("The run needs a goal.".into()));
        }
        let cfg = &self.shared.ctx.cfg;
        if !cfg.allow_self
            && let Some(why) = self_hosting_refusal(repo)
        {
            return Err(refuse(why));
        }
        let repo_buf = repo.to_path_buf();
        let probe = blocking(move || -> std::result::Result<(String, String), String> {
            let git = Git::new(&repo_buf).map_err(|e| format!("{} is not the root of a git repository ({e})", repo_buf.display()))?;
            let head = git.head().map_err(|e| format!("the repository has no commit yet ({e})"))?;
            Ok((git.root().to_string_lossy().replace('\\', "/"), head))
        })
        .await;
        let (root, head) = match probe {
            Ok(Ok(x)) => x,
            Ok(Err(e)) => return Err(refuse(e)),
            Err(e) => return Err(refuse(e.to_string())),
        };
        if let Some(why) = data_dir_refusal(&cfg.data_dir, Path::new(&root)) {
            return Err(refuse(why));
        }
        let caps = caps.unwrap_or_else(|| cfg.default_caps.clone());
        if caps.max_episodes == 0 || caps.max_tokens == 0 || caps.attempts_per_obligation == 0 {
            return Err(refuse("The caps must allow at least one episode, one token and one attempt.".into()));
        }
        let _guard = self.shared.create.lock().await;
        let id = RunId::new(format!("r{}", &uuid::Uuid::new_v4().simple().to_string()[..8]));
        let config = RunConfig {
            goal: goal.trim().to_string(),
            repo_path: root,
            branch: format!("longhaul/{id}"),
            base_commit: head,
            routing: routing.unwrap_or_else(|| cfg.default_routing.clone()),
            caps,
            allowed_commands: cfg.allowed_commands.clone(),
            redact: Vec::new(),
            keep_awake: true,
        };
        let mut check_dirs = Vec::new();
        for d in &extras.check_dirs {
            match longhaul_safety::paths::normalize_rel(d.trim()) {
                Ok(n) if !check_dirs.contains(&n) => check_dirs.push(n),
                Ok(_) => {}
                Err(e) => return Err(refuse(format!("The check folder {d:?} cannot be used: {e}"))),
            }
        }
        let origin = OriginExt {
            origin_chat: extras.origin_chat.map(|c| c.trim().to_string()).filter(|c| !c.is_empty()),
            context: extras.context.as_deref().map(bound_context).filter(|c| !c.is_empty()),
            style_brief: extras.style_brief.as_deref().map(str::trim).filter(|b| !b.is_empty()).map(|b| b.chars().take(STYLE_BRIEF_MAX_CHARS).collect()),
            test_command: extras.test_command.map(|c| c.trim().to_string()),
            check_dirs,
        };
        let any = origin.origin_chat.is_some() || origin.context.is_some() || origin.style_brief.is_some() || origin.test_command.is_some() || !origin.check_dirs.is_empty();
        let origin = any.then(|| Event::Ext { kind: EXT_ORIGIN.into(), data: serde_json::to_value(origin).unwrap_or_default() });
        let store = self.shared.ctx.store.clone();
        let (run, conf) = (id.clone(), config);
        let written = blocking(move || -> longhaul_store::Result<Vec<Record>> {
            let mut out = vec![store.create_run(&run, &conf)?];
            if let Some(e) = origin {
                out.push(store.append(&run, e)?);
            }
            Ok(out)
        })
        .await;
        match written {
            Ok(Ok(recs)) => {
                for rec in recs {
                    let _ = self.shared.ctx.events.send(KernelEvent::Record { record: rec });
                }
                Ok(id)
            }
            Ok(Err(e)) => Err(refuse(e.to_string())),
            Err(e) => Err(refuse(e.to_string())),
        }
    }

    /// The newest run started from `chat` (see [`RunExtras::origin_chat`]), so a reopened chat finds its job.
    pub async fn run_for_chat(&self, chat: &str) -> Result<Option<RunId>> {
        let chat = chat.trim();
        if chat.is_empty() {
            return Ok(None);
        }
        for s in self.runs().await? {
            // The origin record, when there is one, sits right after RunCreated.
            let head = self.records(&s.run, 0, 2).await?;
            let linked = head.iter().any(|r| match &r.event {
                Event::Ext { kind, data } if kind == EXT_ORIGIN => serde_json::from_value::<OriginExt>(data.clone()).is_ok_and(|o| o.origin_chat.as_deref() == Some(chat)),
                _ => false,
            });
            if linked {
                return Ok(Some(s.run));
            }
        }
        Ok(None)
    }

    /// Every run, newest first.
    pub async fn runs(&self) -> Result<Vec<RunSummary>> {
        let store = self.shared.ctx.store.clone();
        Ok(blocking(move || store.runs()).await??)
    }

    /// The run's current projection.
    pub async fn view(&self, run: &RunId) -> Result<RunView> {
        let handle = self.handle(run).await?;
        let (tx, rx) = oneshot::channel();
        handle.send(Msg::View(tx)).map_err(|_| Error::Closed)?;
        let mut view = rx.await.map_err(|_| Error::Closed)?;
        self.overlay_plan(run, &mut view).await?;
        Ok(view)
    }

    /// Before approval, the pending plan comes from the ledger itself: test results and waivers are written by the
    /// kernel handle, not by the run task (see [`Kernel::test_checks`]), so the run task's own fold lacks them.
    pub async fn overlay_plan(&self, run: &RunId, view: &mut RunView) -> Result<()> {
        if !matches!(view.summary.status, RunStatus::Draft | RunStatus::PlanReview) {
            return Ok(());
        }
        let records = self.records(run, 0, usize::MAX).await?;
        let full = longhaul_store::fold::fold(&records);
        view.pending_plan = full.pending_plan;
        view.last_seq = view.last_seq.max(full.last_seq);
        Ok(())
    }

    /// The planner's plan waiting for the owner, with what "Test checks" found; `None` when none waits.
    pub async fn pending_plan(&self, run: &RunId) -> Result<Option<PendingPlan>> {
        let records = self.records(run, 0, usize::MAX).await?;
        if records.is_empty() {
            return Err(Error::UnknownRun(run.to_string()));
        }
        Ok(longhaul_store::fold::fold(&records).pending_plan)
    }

    fn is_testing(&self, run: &RunId) -> bool {
        self.shared.testing.lock().unwrap_or_else(|p| p.into_inner()).contains(run)
    }

    async fn snapshot(&self, run: &RunId) -> Option<Snapshot> {
        let actors = self.shared.actors.lock().await;
        actors.get(run).map(|h| h.snap.borrow().clone())
    }

    /// Append events written by the kernel handle (not by the run task) and broadcast them, then a fresh view.
    async fn append_owner_events(&self, run: &RunId, events: Vec<Event>) -> std::result::Result<(), String> {
        let store = self.shared.ctx.store.clone();
        let r = run.clone();
        let recs = match blocking(move || store.append_batch(&r, events)).await {
            Ok(Ok(recs)) => recs,
            Ok(Err(e)) => return Err(e.to_string()),
            Err(e) => return Err(e.to_string()),
        };
        for rec in recs {
            let _ = self.shared.ctx.events.send(KernelEvent::Record { record: rec });
        }
        if let Ok(view) = self.view(run).await {
            let _ = self.shared.ctx.events.send(KernelEvent::View { view });
        }
        Ok(())
    }

    /// "Test checks": run admission of every check of the planner's pending plan on the base commit (red, twice the
    /// same, pins hashed) WITHOUT admitting anything or starting work, and record one verdict per check (Fails now,
    /// Already passes, Broken) in the ledger (`kernel.check_tests`, with a plain note) and in
    /// `RunView::pending_plan`. Refused unless a planner's plan waits, nothing is in flight, and the checkout is at
    /// the base commit with nothing uncommitted. Every other command for the run is refused while it runs.
    pub async fn test_checks(&self, run: &RunId) -> std::result::Result<Vec<CheckTest>, Refusal> {
        let name = "test_checks";
        let refuse = |why: String| self.refuse(Refusal::new(name, why));
        self.handle(run).await.map_err(|e| refuse(e.to_string()))?;
        {
            let mut t = self.shared.testing.lock().unwrap_or_else(|p| p.into_inner());
            if !t.insert(run.clone()) {
                return Err(refuse("The plan's checks are already being tested.".into()));
            }
        }
        let _guard = TestingGuard { shared: &self.shared, run: run.clone() };
        if self.snapshot(run).await.is_some_and(|s| s.busy) {
            return Err(refuse("A planner is still drafting the plan. Test the checks when it is done.".into()));
        }
        let view = self.view(run).await.map_err(|e| refuse(e.to_string()))?;
        if view.summary.status != RunStatus::PlanReview {
            return Err(refuse("No plan from a planner is waiting to be tested.".into()));
        }
        let Some(plan) = view.pending_plan else {
            return Err(refuse("No plan from a planner is waiting to be tested.".into()));
        };
        let Some(config) = view.config else { return Err(refuse("The run has no configuration.".into())) };
        let results = crate::plan_check::test_drafts(&plan.drafts, Path::new(&config.repo_path), &config.base_commit, &self.shared.ctx.cfg.runner)
            .await
            .map_err(&refuse)?;
        let note = crate::plan_check::summary_note(&results);
        let data = serde_json::to_value(CheckTestsExt { drafts_seq: plan.drafts_seq, results: results.clone() }).unwrap_or_default();
        self.append_owner_events(run, vec![Event::Ext { kind: EXT_CHECK_TESTS.into(), data }, Event::Note { text: note }]).await.map_err(&refuse)?;
        Ok(results)
    }

    /// The owner approves the plan without one check being tested red (`waived`), or takes that back. Approval still
    /// runs admission on a waived check: one that is not red then is refused and its task dropped.
    pub async fn waive_check(&self, run: &RunId, key: &str, waived: bool) -> std::result::Result<(), Refusal> {
        let name = "waive_check";
        let refuse = |why: String| self.refuse(Refusal::new(name, why));
        if self.is_testing(run) {
            return Err(refuse("The plan's checks are being tested. Wait until that ends.".into()));
        }
        let plan = self.pending_plan(run).await.map_err(|e| refuse(e.to_string()))?.ok_or_else(|| refuse("No plan from a planner is waiting.".into()))?;
        if !plan.checks.iter().any(|c| c.key == key) {
            return Err(refuse(format!("The plan has no task called {key}.")));
        }
        let data = serde_json::to_value(CheckWaiveExt { drafts_seq: plan.drafts_seq, key: key.to_string(), waived }).unwrap_or_default();
        self.append_owner_events(run, vec![Event::Ext { kind: EXT_CHECK_WAIVED.into(), data }]).await.map_err(&refuse)
    }

    /// Up to `limit` records of `run` from `from` on.
    pub async fn records(&self, run: &RunId, from: u64, limit: usize) -> Result<Vec<Record>> {
        let store = self.shared.ctx.store.clone();
        let run = run.clone();
        Ok(blocking(move || store.records(&run, from, limit)).await??)
    }

    /// Go back to a checkpoint of `run`: its base commit or a retire commit still in place (see
    /// [`crate::digest::Checkpoint`]). Later retires and the work built on them are reverted with `git revert` on the
    /// run branch and reopened; the run is left Paused. Refused while the run is running, while an episode is in the
    /// checkout, or on a dirty or moved checkout. A refusal is returned and broadcast like a command's.
    pub async fn rewind(&self, run: &RunId, to_commit: &str, reason: &str) -> std::result::Result<(), Refusal> {
        let handle = match self.handle(run).await {
            Ok(h) => h,
            Err(e) => return Err(self.refuse(Refusal::new("rewind", e.to_string()))),
        };
        let (tx, rx) = oneshot::channel();
        if handle.send(Msg::Rewind { to: to_commit.to_string(), reason: reason.to_string(), tx }).is_err() {
            return Err(self.refuse(Refusal::new("rewind", "the kernel is shutting down")));
        }
        match rx.await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(r)) => Err(self.refuse(r)),
            Err(_) => Err(self.refuse(Refusal::new("rewind", "the kernel is shutting down"))),
        }
    }

    /// The morning digest of a run (see [`crate::digest`]).
    pub async fn digest(&self, run: &RunId) -> Result<crate::digest::Digest> {
        let records = self.records(run, 0, usize::MAX).await?;
        if records.is_empty() {
            return Err(Error::UnknownRun(run.to_string()));
        }
        Ok(crate::digest::digest(&records))
    }

    /// Wait until the run's [`Snapshot`] satisfies `pred` (event driven: woken by the run task's updates).
    pub async fn wait_until(&self, run: &RunId, pred: impl Fn(&Snapshot) -> bool) -> Result<Snapshot> {
        let (mut rx, fatal) = {
            self.handle(run).await?;
            let actors = self.shared.actors.lock().await;
            actors.get(run).map(|h| (h.snap.clone(), h.fatal.clone())).ok_or(Error::Closed)?
        };
        // The run task ends when its ledger cannot be written; the wait then ends with that reason.
        let s = rx.wait_for(|s| pred(s)).await.map_err(|_| fatal_of(&fatal).map_or(Error::Closed, Error::Fatal))?;
        Ok(s.clone())
    }

    /// The run's task, started (and recovered) on first use.
    async fn handle(&self, run: &RunId) -> Result<mpsc::UnboundedSender<Msg>> {
        let mut actors = self.shared.actors.lock().await;
        if let Some(h) = actors.get(run) {
            // A run whose ledger failed stays stopped in this kernel (reopening the kernel recovers it).
            if let Some(f) = fatal_of(&h.fatal) {
                return Err(Error::Fatal(f));
            }
            if !h.tx.is_closed() {
                return Ok(h.tx.clone());
            }
        }
        let store = self.shared.ctx.store.clone();
        let r = run.clone();
        let records = blocking(move || store.records(&r, 0, usize::MAX)).await??;
        if records.is_empty() {
            return Err(Error::UnknownRun(run.to_string()));
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let fatal: FatalSlot = Arc::default();
        let (actor, snap) = RunTask::load(run.clone(), self.shared.ctx.clone(), rx, records, fatal.clone());
        let (ready_tx, ready_rx) = oneshot::channel();
        let task = tokio::spawn(actor.run(ready_tx));
        // Recovery runs before the task serves anything.
        let _ = ready_rx.await;
        actors.insert(run.clone(), Handle { tx: tx.clone(), snap, task, fatal });
        Ok(tx)
    }
}

fn run_of(cmd: &Command) -> &RunId {
    match cmd {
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
        | Command::Rewind { run, .. } => run,
        Command::CreateRun { .. } => unreachable_create(),
    }
}

fn unreachable_create() -> &'static RunId {
    // `command` handles CreateRun before it asks for a run id.
    static NONE: std::sync::OnceLock<RunId> = std::sync::OnceLock::new();
    NONE.get_or_init(|| RunId::new(""))
}

/// The snake case name of a command, for refusals.
pub(crate) fn command_name(cmd: &Command) -> &'static str {
    match cmd {
        Command::CreateRun { .. } => "create_run",
        Command::SubmitPlan { .. } => "submit_plan",
        Command::DraftPlan { .. } => "draft_plan",
        Command::ApprovePlan { .. } => "approve_plan",
        Command::Start { .. } => "start",
        Command::Pause { .. } => "pause",
        Command::Resume { .. } => "resume",
        Command::Stop { .. } => "stop",
        Command::ResolveCard { .. } => "resolve_card",
        Command::Steer { .. } => "steer",
        Command::TightenCaps { .. } => "tighten_caps",
        Command::SetKnob { .. } => "set_knob",
        Command::Retry { .. } => "retry",
        Command::Park { .. } => "park",
        Command::Rewind { .. } => "rewind",
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::config::Providers;

    fn git(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git").args(args).current_dir(dir).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    /// FB3: when the ledger cannot be written the run must not go silent: a wait on it ends with the error.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_ledger_write_failure_ends_a_wait_with_the_error() {
        let d = tempfile::tempdir().unwrap();
        let repo = d.path().join("shop");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("README.md"), "shop\n").unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "user.name", "Test Owner"]);
        git(&repo, &["config", "user.email", "owner@example.invalid"]);
        git(&repo, &["config", "commit.gpgsign", "false"]);
        git(&repo, &["add", "README.md"]);
        git(&repo, &["commit", "-q", "-m", "base"]);
        let mock = Arc::new(longhaul_provider::MockProvider::new(longhaul_provider::Script::new()));
        let mut cfg = KernelCfg::new(d.path().join("data"), Providers::new().with(mock));
        cfg.allow_self = false;
        let k = Kernel::open(cfg).await.unwrap();
        let run = k.create_run("fail the ledger", &repo, None, None).await.unwrap();
        let config = match &k.records(&run, 0, 1).await.unwrap()[0].event {
            Event::RunCreated { config, .. } => config.clone(),
            other => panic!("seq 0 is {other:?}"),
        };
        // A second RunCreated for the same run: the store refuses it, which is a ledger write failure.
        let tx = k.handle(&run).await.unwrap();
        tx.send(Msg::Inject(vec![Event::RunCreated { run: run.clone(), config }])).unwrap();
        let waited = tokio::time::timeout(Duration::from_secs(5), k.wait_until(&run, |s| s.status == RunStatus::Finished)).await;
        let err = waited.expect("the wait ends within 5 seconds").expect_err("the wait ends with an error");
        assert!(err.to_string().contains("cannot be written"), "{err}");
        // Later commands are refused with the same reason instead of hanging.
        let r = tokio::time::timeout(Duration::from_secs(5), k.command(Command::DraftPlan { run: run.clone() })).await.expect("answered in time");
        assert!(r.unwrap_err().reason.contains("cannot be written"));
    }
}
