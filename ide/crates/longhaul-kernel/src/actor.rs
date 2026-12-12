//! The run task: owns one run's state (a `Folder` and the kernel's private fold, both fed by the ledger) and waits on
//! commands, episode records, episode completion, the provider unpause timer and the view flush timer.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use longhaul_core::api::{Command, KernelEvent, RunStatus, RunView};
use longhaul_core::*;
use longhaul_logic::{Measure, Step, classify_charge, compile, deliverable_mail, next_ready, pick, spend_episode};
use longhaul_provider::EpisodeRequest;
use longhaul_provider::schema::episode_result_schema;
use longhaul_safety::oracle;
use longhaul_safety::vcs::Git;
use longhaul_store::Folder;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::admission::{AdmitCtx, admit_drafts};
use crate::episode::{BuilderJob, CHECKS_OID, CheckCmd, Done, Emit, EmitTx, ReadOnlyJob, Verdict, run_builder, run_read_only};
use crate::error::Refusal;
use crate::kernel::{Ctx, FatalSlot, Snapshot, command_name};
use crate::kstate::{
    CheckWriterExt, DraftsExt, EXT_CHECK_WRITER, EXT_DRAFTS, EXT_REJECTED, EXT_RELAY, EXT_REPO_TESTS, EXT_STEER, KState, OWNER_NOTE, RejectedExt, RelayExt,
    RepoTestsExt, SteerExt,
};
use crate::util::{blocking, last_lines, short};

/// At most one view broadcast per run per this interval.
const VIEW_EVERY: Duration = Duration::from_millis(100);

/// Messages to the run task.
pub(crate) enum Msg {
    Command(Box<Command>, oneshot::Sender<Result<(), Refusal>>),
    View(oneshot::Sender<RunView>),
    /// Go back to a checkpoint (no `Command` variant yet, see the report).
    Rewind { to: String, reason: String, tx: oneshot::Sender<Result<(), Refusal>> },
    /// Tests only: append these events as the run task would (used to force a ledger failure).
    #[cfg(test)]
    Inject(Vec<Event>),
}

/// A read only episode waiting to start.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RoRequest {
    Planner,
    Reviewer { oid: Oid },
    Steer { role: Role, oid: Option<Oid>, trigger: Option<SteerTrigger> },
}

/// A challenge waiting to be relayed into the builder's session.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Relay {
    pub oid: Oid,
    pub thread: Tid,
    pub challenge: Mid,
    /// A reviewer's findings relayed without a message: its notes and the failing test it wrote.
    pub findings: Option<String>,
}

pub(crate) struct Live {
    pub role: Role,
    pub cancel: Option<oneshot::Sender<()>>,
    pub request: Option<RoRequest>,
    pub provider: ProviderKind,
}

pub(crate) struct RunTask {
    pub run: RunId,
    pub ctx: Arc<Ctx>,
    pub folder: Folder,
    pub ks: KState,
    view_cache: Option<RunView>,
    rx: mpsc::UnboundedReceiver<Msg>,
    pub emit_tx: EmitTx,
    emit_rx: mpsc::UnboundedReceiver<Emit>,
    tasks: JoinSet<Done>,
    pub live: HashMap<Eid, Live>,
    pub pending_ro: VecDeque<RoRequest>,
    pub pending_relay: VecDeque<Relay>,
    pub triggers: Vec<SteerTrigger>,
    pub unpause: HashMap<ProviderKind, Instant>,
    dirty: bool,
    last_flush: Option<Instant>,
    snap: watch::Sender<Snapshot>,
    /// The ledger cannot be written: nothing else may happen.
    pub fatal: Option<String>,
    /// Shared with the kernel's handle: set before the task ends on a ledger failure.
    fatal_out: FatalSlot,
    /// A check writer must write the plan's missing check files before the plan can be approved.
    pub pending_check_writer: bool,
}

pub(crate) fn refusal(cmd: &str, reason: impl Into<String>) -> Result<(), Refusal> {
    Err(Refusal::new(cmd, reason))
}

fn tokens_of(u: &Usage) -> u64 {
    u.input_tokens + u.output_tokens + u.cache_creation_tokens
}

impl RunTask {
    pub fn load(run: RunId, ctx: Arc<Ctx>, rx: mpsc::UnboundedReceiver<Msg>, records: Vec<Record>, fatal_out: FatalSlot) -> (RunTask, watch::Receiver<Snapshot>) {
        let mut folder = Folder::new();
        let mut ks = KState::default();
        for r in &records {
            folder.apply(r);
            ks.apply(r);
        }
        let v = folder.view();
        let (snap, snap_rx) = watch::channel(Snapshot { status: v.summary.status, busy: false, last_seq: v.last_seq, head_commit: v.summary.head_commit.clone() });
        let (emit_tx, emit_rx) = mpsc::unbounded_channel();
        // Checks still to be written wait for their writer again after a restart (only before the plan is approved).
        let pending_check_writer =
            matches!(v.summary.status, RunStatus::Draft | RunStatus::PlanReview) && ks.check_writer.as_ref().is_some_and(|c| c.commit.is_none());
        let a = RunTask {
            run,
            ctx,
            folder,
            ks,
            view_cache: Some(v),
            rx,
            emit_tx,
            emit_rx,
            tasks: JoinSet::new(),
            live: HashMap::new(),
            pending_ro: VecDeque::new(),
            pending_relay: VecDeque::new(),
            triggers: Vec::new(),
            unpause: HashMap::new(),
            dirty: false,
            last_flush: None,
            snap,
            fatal: None,
            fatal_out,
            pending_check_writer,
        };
        (a, snap_rx)
    }

    // ------------------------------------------------------------------------------------------------------------
    // The loop
    // ------------------------------------------------------------------------------------------------------------

    pub async fn run(mut self, ready: oneshot::Sender<()>) {
        self.recover().await;
        self.arm_unpause_timers();
        self.publish();
        let _ = ready.send(());
        loop {
            self.step().await;
            if self.fatal.is_some() {
                self.stop_on_fatal();
                break;
            }
            let unpause_at = self.unpause.values().min().copied();
            let flush_at = self.dirty.then(|| self.last_flush.map_or_else(Instant::now, |t| t + VIEW_EVERY));
            tokio::select! {
                msg = self.rx.recv() => match msg {
                    Some(m) => self.on_msg(m).await,
                    None => break,
                },
                Some(Emit(events)) = self.emit_rx.recv() => self.emit(events).await,
                Some(joined) = self.tasks.join_next(), if !self.tasks.is_empty() => {
                    self.drain_emits().await;
                    match joined {
                        Ok(done) => self.on_done(done).await,
                        Err(e) => self.on_task_panic(e.to_string()).await,
                    }
                }
                () = sleep_until_opt(unpause_at), if unpause_at.is_some() => self.on_unpause().await,
                () = sleep_until_opt(flush_at), if flush_at.is_some() => self.flush_view(),
            }
        }
        // Dropping the join set aborts every episode task, which kills their process trees.
    }

    /// The ledger cannot be written, so nothing the run does can be recorded: cancel its episodes, tell the kernel
    /// why and end the task. Dropping the snapshot sender ends every wait on the run with that reason; the join set,
    /// dropped with the task, kills the episodes' process trees. Reopening the kernel recovers the run.
    fn stop_on_fatal(&mut self) {
        let why = self.fatal.clone().unwrap_or_default();
        for l in self.live.values_mut() {
            if let Some(c) = l.cancel.take() {
                let _ = c.send(());
            }
        }
        if let Ok(mut slot) = self.fatal_out.lock() {
            *slot = Some(why.clone());
        }
        tracing::error!(run = %self.run, "the ledger cannot be written: {why}");
        let _ = self.ctx.events.send(KernelEvent::Refused { command: "ledger".into(), reason: format!("The run {} stopped: its ledger cannot be written: {why}", self.run) });
    }

    /// Everything that follows from the current state: steering triggers, new episodes, finishing. Then publish.
    async fn step(&mut self) {
        self.handle_triggers().await;
        self.schedule().await;
        self.publish();
    }

    async fn drain_emits(&mut self) {
        while let Ok(Emit(events)) = self.emit_rx.try_recv() {
            self.emit(events).await;
        }
    }

    async fn on_msg(&mut self, m: Msg) {
        match m {
            Msg::View(tx) => {
                let _ = tx.send(self.view().clone());
            }
            Msg::Command(cmd, tx) => {
                let name = command_name(&cmd);
                let r = match &self.fatal {
                    Some(f) => refusal(name, format!("The run's ledger cannot be written: {f}")),
                    None => self.on_command(*cmd).await,
                };
                // Act on the command before answering, so a caller that waits on the snapshot sees its effect.
                self.step().await;
                let _ = tx.send(r);
            }
            Msg::Rewind { to, reason, tx } => {
                let r = match &self.fatal {
                    Some(f) => refusal("rewind", format!("The run's ledger cannot be written: {f}")),
                    None => self.rewind(&to, &reason).await,
                };
                self.step().await;
                let _ = tx.send(r);
            }
            #[cfg(test)]
            Msg::Inject(events) => {
                self.emit(events).await;
                self.step().await;
            }
        }
    }

    // ------------------------------------------------------------------------------------------------------------
    // Records
    // ------------------------------------------------------------------------------------------------------------

    /// Append events to the ledger and apply them. On a ledger failure the run stops doing anything.
    pub async fn emit(&mut self, events: Vec<Event>) {
        if events.is_empty() || self.fatal.is_some() {
            return;
        }
        let store = self.ctx.store.clone();
        let run = self.run.clone();
        match blocking(move || store.append_batch(&run, events)).await {
            Ok(Ok(recs)) => {
                for r in &recs {
                    self.apply(r);
                }
            }
            Ok(Err(e)) => self.fatal = Some(e.to_string()),
            Err(e) => self.fatal = Some(e.to_string()),
        }
    }

    fn steering_on(&self) -> bool {
        self.ks.config.as_ref().is_some_and(|c| !c.routing.navigator.is_empty() || !c.routing.critic.is_empty())
    }

    fn apply(&mut self, r: &Record) {
        let relevant = self.steering_on()
            && matches!(
                r.event,
                Event::Status { status: ObStatus::Parked, .. }
                    | Event::OracleRun { .. }
                    | Event::CardResolved { .. }
                    | Event::Ext { .. }
                    | Event::Message { .. }
                    | Event::PlanApproved { .. }
                    | Event::RunStarted
                    | Event::BudgetCharged { .. }
            );
        // A resolved card leaves the view, and the human reject rule needs it: evaluate on the view before the
        // record as well as after, and keep each trigger once.
        let before = relevant.then(|| longhaul_logic::triggers(self.view(), r));
        self.folder.apply(r);
        self.ks.apply(r);
        self.view_cache = None;
        if let Some(mut t) = before {
            for x in longhaul_logic::triggers(self.view(), r) {
                if !t.contains(&x) {
                    t.push(x);
                }
            }
            for x in t {
                if !self.triggers.contains(&x) {
                    self.triggers.push(x);
                }
            }
        }
        if matches!(r.event, Event::ProviderPaused { .. } | Event::ProviderResumed { .. } | Event::Quota { .. }) {
            let _ = self.ctx.events.send(KernelEvent::Providers { providers: self.folder.providers().to_vec() });
        }
        let _ = self.ctx.events.send(KernelEvent::Record { record: r.clone() });
        self.dirty = true;
    }

    pub fn view(&mut self) -> &RunView {
        self.view_cache.get_or_insert_with(|| self.folder.view())
    }

    fn flush_view(&mut self) {
        self.dirty = false;
        self.last_flush = Some(Instant::now());
        let view = self.view().clone();
        let _ = self.ctx.events.send(KernelEvent::View { view });
    }

    fn publish(&mut self) {
        let busy = !self.live.is_empty() || !self.pending_ro.is_empty() || !self.pending_relay.is_empty() || self.pending_check_writer;
        let v = self.view();
        let s = Snapshot { status: v.summary.status, busy, last_seq: v.last_seq, head_commit: v.summary.head_commit.clone() };
        self.snap.send_if_modified(|old| {
            if *old == s {
                false
            } else {
                *old = s;
                true
            }
        });
    }

    // ------------------------------------------------------------------------------------------------------------
    // Accessors
    // ------------------------------------------------------------------------------------------------------------

    pub fn status(&mut self) -> RunStatus {
        self.view().summary.status
    }

    pub fn config(&self) -> RunConfig {
        // Every run's seq 0 is RunCreated (the store refuses anything else first), so a loaded run has its config.
        self.ks.config.clone().unwrap_or_else(longhaul_store::demo::demo_config)
    }

    pub fn repo(&self) -> PathBuf {
        PathBuf::from(self.config().repo_path)
    }

    pub fn head(&mut self) -> String {
        self.view().summary.head_commit.clone()
    }

    pub fn now(&self) -> Ms {
        self.ctx.cfg.clock.now_ms()
    }

    pub fn fuel(&self) -> Fuel {
        self.ks.fuel(self.now())
    }

    pub fn ob(&mut self, oid: &Oid) -> Option<Obligation> {
        self.view().obligations.iter().find(|o| &o.obligation.id == oid).map(|o| o.obligation.clone())
    }

    pub fn obligations(&mut self) -> Vec<Obligation> {
        self.view().obligations.iter().map(|o| o.obligation.clone()).collect()
    }

    pub fn builder_running(&self) -> bool {
        self.live.values().any(|l| l.role == Role::Builder)
    }

    pub fn paused(&self, p: ProviderKind) -> bool {
        self.folder.providers().iter().any(|s| s.provider == p && matches!(s.health, longhaul_core::api::ProviderHealth::Paused { .. }))
    }

    /// The obligation's oracle commands builders may run, plus the configured patterns. Held out checks never.
    fn allowed_patterns(&mut self) -> Vec<String> {
        let mut out = self.config().allowed_commands;
        for cmd in self.root_checks().into_iter().chain(self.repo_tests()) {
            if !out.contains(&cmd) {
                out.push(cmd);
            }
        }
        out
    }

    /// The repository's own test command, once the owner approved it with the plan and it passed there.
    pub(crate) fn repo_tests(&self) -> Option<String> {
        self.ks.repo_tests.as_ref().filter(|r| r.approved).map(|r| r.cmd.clone())
    }

    /// Write a launcher for every command check a builder may see (and for the repository's tests), outside the
    /// repository, and return `(oid, path, text)` for each. Rewritten before every builder episode, so a
    /// changed launcher never survives into the next one.
    fn write_launchers(&mut self) -> Vec<(String, PathBuf, String)> {
        let dir = self.ctx.cfg.data_dir.join("launchers").join(self.run.as_str());
        let repo = self.repo();
        // A launcher folder inside the repository could be edited by the builder: never.
        if dir.starts_with(&repo) || std::fs::create_dir_all(&dir).is_err() {
            return Vec::new();
        }
        let mut checks: Vec<(String, String, Option<String>)> = Vec::new();
        for o in self.obligations() {
            if let (false, OracleKind::Command { cmd, cwd, .. }) = (o.oracle.held_out, &o.oracle.kind) {
                checks.push((o.id.to_string(), cmd.clone(), cwd.clone()));
            }
        }
        if let Some(cmd) = self.repo_tests() {
            checks.push((crate::episode::REPO_OID.to_string(), cmd, None));
        }
        let mut out = Vec::new();
        for (oid, cmd, cwd) in checks {
            let Some(name) = oracle::allow::launcher_file_name(&oid) else { continue };
            let run_dir = match cwd.as_deref().map(str::trim).filter(|c| !c.is_empty() && *c != ".") {
                Some(rel) => repo.join(rel),
                None => repo.clone(),
            };
            let Ok(text) = oracle::allow::launcher_script(&run_dir, &cmd) else { continue };
            let path = dir.join(name);
            if std::fs::write(&path, &text).is_err() {
                continue;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
            }
            out.push((oid, path, text));
        }
        out
    }

    /// The command checks builders may see, in plan order: never a held out one.
    fn root_checks(&mut self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for o in self.obligations() {
            if o.oracle.held_out {
                continue;
            }
            if let OracleKind::Command { cmd, .. } = &o.oracle.kind
                && !out.contains(cmd)
            {
                out.push(cmd.clone());
            }
        }
        out
    }

    /// The episode folder as a builder may write it after `cd`: the repository root as recorded, and on Windows
    /// also with backslashes (the form Claude Code reports as its working folder).
    fn episode_roots(&self) -> Vec<String> {
        let root = self.config().repo_path;
        let mut roots = vec![root.clone()];
        let drive = root.as_bytes().get(1) == Some(&b':');
        if drive {
            let back = root.replace('/', "\\");
            if back != root {
                roots.push(back);
            }
        }
        roots
    }

    fn project(&self) -> longhaul_logic::ProjectFrame {
        let mut p = self.ctx.cfg.project.clone();
        for n in self.ks.owner_notes.iter().rev().take(5).rev() {
            p.style_rules.push(format!("The owner says: {n}"));
        }
        p
    }

    /// The run level fuel after one more finished episode.
    fn charge_episode(&self, oid: Option<Oid>, usage: &Usage) -> Event {
        let f = self.fuel();
        let left = spend_episode(f, tokens_of(usage)).unwrap_or(Fuel { episodes_left: f.episodes_left.saturating_sub(1), tokens_left: 0, ..f });
        Event::BudgetCharged { oid, charge: Charge::Episode, budget_left: None, fuel_left: left }
    }

    /// Replace the obligation's `notes_for_next` (at most five lines). Recorded as a one obligation `PlanAdmitted`
    /// upsert, the only event that carries an obligation's notes (see the report's requests).
    pub async fn set_notes(&mut self, oid: &Oid, notes: Vec<String>) {
        if let Some(mut o) = self.ob(oid) {
            let mut n: Vec<String> = notes.into_iter().filter(|l| !l.trim().is_empty()).collect();
            n.truncate(5);
            if n == o.notes_for_next {
                return;
            }
            o.notes_for_next = n;
            self.emit(vec![Event::PlanAdmitted { obligations: vec![o] }]).await;
        }
    }

    /// Replace one obligation wholesale (deps of a split parent, a new weight).
    pub async fn upsert(&mut self, o: Obligation) {
        self.emit(vec![Event::PlanAdmitted { obligations: vec![o] }]).await;
    }

    // ------------------------------------------------------------------------------------------------------------
    // Commands
    // ------------------------------------------------------------------------------------------------------------

    async fn on_command(&mut self, cmd: Command) -> Result<(), Refusal> {
        let name = command_name(&cmd);
        let status = self.status();
        match cmd {
            Command::CreateRun { .. } => refusal(name, "a run is created by the kernel, not by a run"),
            Command::SubmitPlan { drafts, .. } => self.submit_plan(drafts).await,
            Command::DraftPlan { .. } => {
                if !matches!(status, RunStatus::Draft | RunStatus::PlanReview) {
                    return refusal(name, "A plan can only be drafted before the run is approved.");
                }
                if self.config().routing.planner.is_empty() {
                    return refusal(name, "No planner model is configured.");
                }
                if self.pending_ro.contains(&RoRequest::Planner) || self.live.values().any(|l| l.role == Role::Planner) {
                    return refusal(name, "A planner is already drafting the plan.");
                }
                self.pending_ro.push_back(RoRequest::Planner);
                Ok(())
            }
            Command::ApprovePlan { .. } => self.approve_plan().await,
            Command::Start { .. } => self.start().await,
            Command::Pause { reason, .. } => {
                if status != RunStatus::Running {
                    return refusal(name, "Only a running run can be paused.");
                }
                let reason = if reason.trim().is_empty() { "Paused by the owner".to_string() } else { reason };
                self.emit(vec![Event::RunPaused { reason }]).await;
                Ok(())
            }
            Command::Resume { .. } => {
                if status != RunStatus::Paused {
                    return refusal(name, "Only a paused run can be resumed.");
                }
                if self.builder_running() {
                    return refusal(name, "An episode is still finishing in the checkout; resume when it ends.");
                }
                if let Err(why) = self.checkout_ready().await {
                    return refusal(name, why);
                }
                self.emit(vec![Event::RunResumed]).await;
                Ok(())
            }
            Command::Stop { reason, .. } => {
                if matches!(status, RunStatus::Stopped | RunStatus::Finished) {
                    return refusal(name, "The run has already ended.");
                }
                for l in self.live.values_mut() {
                    if let Some(c) = l.cancel.take() {
                        let _ = c.send(());
                    }
                }
                self.pending_ro.clear();
                self.pending_relay.clear();
                let reason = if reason.trim().is_empty() { "Stopped by the owner".to_string() } else { reason };
                self.emit(vec![Event::RunStopped { reason }]).await;
                Ok(())
            }
            Command::ResolveCard { card, verdict, .. } => self.resolve_card(card, verdict).await,
            Command::Steer { note, .. } => {
                if note.trim().is_empty() {
                    return refusal(name, "The note is empty.");
                }
                self.emit(vec![Event::Note { text: format!("{OWNER_NOTE}{}", note.trim()) }]).await;
                Ok(())
            }
            Command::TightenCaps { caps, .. } => self.tighten(caps).await,
            Command::SetKnob { knob, .. } => {
                if !(knob.min <= knob.value && knob.value <= knob.max) {
                    return refusal(name, "The knob's value is outside its range.");
                }
                self.emit(vec![Event::KnobSet { knob }]).await;
                Ok(())
            }
            Command::Retry { oid, .. } => self.retry(&oid).await,
            Command::Park { oid, question, .. } => self.park_cmd(&oid, question).await,
            Command::Rewind { to_commit, reason, .. } => self.rewind(&to_commit, &reason).await,
        }
    }

    /// The checkout is on the run branch with nothing uncommitted.
    pub(crate) async fn checkout_ready(&mut self) -> Result<(), String> {
        let repo = self.repo();
        let branch = self.config().branch;
        let head = self.head();
        blocking(move || -> Result<(), String> {
            let git = Git::new(&repo).map_err(|e| format!("The repository cannot be opened: {e}"))?;
            match git.branch() {
                Ok(b) if b == branch => {}
                Ok(b) => return Err(format!("The checkout is on {b}, not on the run branch {branch}.")),
                Err(e) => return Err(format!("The checkout is not on the run branch {branch}: {e}")),
            }
            if git.head().map_err(|e| e.to_string())? != head {
                return Err(format!("The run branch has moved away from the last green commit {}.", short(&head)));
            }
            if !git.is_clean().map_err(|e| e.to_string())? {
                return Err("The checkout has uncommitted changes. Commit or remove them first.".into());
            }
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    /// Guard between episodes: did the checkout change since the last episode ended (an edit, a new file, a commit or
    /// another branch)? Such a change is nobody's episode, so no builder may start on it: a restore after a failed
    /// attempt would throw it away, and a retire could commit it. Returns the reason to pause with, in plain words.
    pub(crate) async fn outside_change(&mut self) -> Option<String> {
        let repo = self.repo();
        let branch = self.config().branch;
        let head = self.head();
        let found = blocking(move || -> Result<Option<String>, String> {
            let git = Git::new(&repo).map_err(|e| e.to_string())?;
            match git.branch() {
                Ok(b) if b == branch => {}
                Ok(b) => return Ok(Some(format!("the checkout is now on {b}, not on the run branch {branch}"))),
                Err(_) => return Ok(Some(format!("the checkout is no longer on the run branch {branch}"))),
            }
            let now = git.head().map_err(|e| e.to_string())?;
            if now != head {
                return Ok(Some(format!("the run branch moved from {} to {}", short(&head), short(&now))));
            }
            let changed = git.changed_since(&head).map_err(|e| e.to_string())?;
            if changed.is_empty() {
                return Ok(None);
            }
            let mut names: Vec<String> = changed.iter().take(5).cloned().collect();
            if changed.len() > 5 {
                names.push(format!("and {} more", changed.len() - 5));
            }
            Ok(Some(format!("these files changed: {}", names.join(", "))))
        })
        .await;
        match found {
            Ok(Ok(x)) => x,
            Ok(Err(e)) => Some(format!("the checkout could not be checked ({e})")),
            Err(e) => Some(format!("the checkout could not be checked ({e})")),
        }
    }

    /// Pause before a builder starts when the checkout changed outside an episode. True when the run paused.
    pub(crate) async fn pause_on_outside_change(&mut self) -> bool {
        let Some(what) = self.outside_change().await else { return false };
        let reason = format!(
            "The working tree changed outside an episode ({what}). Longhaul paused before keeping anything and left the change alone. Commit or undo it, then resume."
        );
        self.emit(vec![Event::RunPaused { reason }]).await;
        true
    }

    /// The owner approves the plan. A planner's pending drafts are admitted now, with the owner's approval: their
    /// check commands run here for the first time (red on base, twice), never before (DESIGN 19.1 C-1 rule 5).
    async fn approve_plan(&mut self) -> Result<(), Refusal> {
        let name = "approve_plan";
        if self.status() != RunStatus::PlanReview {
            return refusal(name, "There is no plan waiting for approval.");
        }
        let pending = self.ks.pending_drafts.clone();
        let writer = self.ks.check_writer.clone();
        if writer.as_ref().is_some_and(|c| c.commit.is_none()) {
            let why = if self.pending_check_writer || self.builder_running() {
                "The plan's missing checks are still being written. Approve once you have read them."
            } else {
                "The plan's missing checks were not written (see the notes). Submit the plan again to write them."
            };
            return refusal(name, why);
        }
        if self.view().obligations.is_empty() && pending.is_none() && writer.is_none() {
            return refusal(name, "The plan has no admitted obligation to approve.");
        }
        if self.live.values().any(|l| l.role == Role::Planner) || self.pending_ro.contains(&RoRequest::Planner) {
            return refusal(name, "A planner is still drafting the plan.");
        }
        if let Some(cw) = writer {
            // The written test files become the pinned checks, red on the commit that holds them.
            let head = self.head();
            if let Err(e) = self.probe_at(&head).await {
                return refusal(name, e);
            }
            self.admit_and_record(cw.drafts.clone(), cw.author.clone(), &head, None).await;
            if self.view().obligations.is_empty() {
                return refusal(name, "None of the plan's checks could be admitted (see the refused checks), so there is nothing to approve.");
            }
            let data = serde_json::to_value(CheckWriterExt { drafts: Vec::new(), ..cw }).unwrap_or_default();
            self.emit(vec![Event::Ext { kind: EXT_CHECK_WRITER.into(), data }]).await;
        } else if let Some((eid, drafts)) = pending {
            if let Err(e) = self.base_probe().await {
                return refusal(name, e);
            }
            let data = serde_json::to_value(DraftsExt { eid: eid.clone(), drafts: Vec::new() }).unwrap_or_default();
            self.emit(vec![Event::Ext { kind: EXT_DRAFTS.into(), data }]).await;
            let base = self.config().base_commit;
            self.admit_and_record(drafts, Some(eid), &base, None).await;
            if self.view().obligations.is_empty() {
                return refusal(name, "None of the plan's checks could be admitted (see the refused checks), so there is nothing to approve.");
            }
        }
        self.approve_repo_tests().await;
        self.emit(vec![Event::PlanApproved { by: Actor::Owner }]).await;
        Ok(())
    }

    /// The checkout is at the run's base commit with nothing uncommitted, so checks can be tried on the base.
    async fn base_probe(&mut self) -> Result<(), String> {
        let base = self.config().base_commit;
        self.probe_at(&base).await
    }

    /// The checkout is at `base` (the run's base commit, or the commit holding written checks) with nothing
    /// uncommitted.
    async fn probe_at(&mut self, base: &str) -> Result<(), String> {
        let repo = self.repo();
        let base = base.to_string();
        let probe = blocking(move || -> Result<(), String> {
            let git = Git::new(&repo).map_err(|e| format!("The repository cannot be opened: {e}"))?;
            let head = git.head().map_err(|e| e.to_string())?;
            if head != base {
                return Err(format!(
                    "The checkout is at {}, not at the run's base commit {}. Check out the base commit so the checks can be tried on it.",
                    short(&head),
                    short(&base)
                ));
            }
            if !git.is_clean().map_err(|e| e.to_string())? {
                return Err("The checkout has uncommitted changes, so the checks cannot be tried on the base commit.".into());
            }
            Ok(())
        })
        .await;
        probe.map_err(|e| e.to_string())?
    }

    async fn submit_plan(&mut self, drafts: Vec<ObligationDraft>) -> Result<(), Refusal> {
        let name = "submit_plan";
        if !matches!(self.status(), RunStatus::Draft | RunStatus::PlanReview) {
            return refusal(name, "The plan can only change before it is approved.");
        }
        if drafts.is_empty() {
            return refusal(name, "The plan has no obligations.");
        }
        if let Err(e) = self.base_probe().await {
            return refusal(name, e);
        }
        self.note_repo_tests().await;
        if self.hold_for_check_writer(&drafts, None).await {
            return Ok(());
        }
        let base = self.config().base_commit;
        self.admit_and_record(drafts, None, &base, None).await;
        Ok(())
    }

    /// Admit drafts against `base` and record the outcome. Returns the admitted obligations.
    pub async fn admit_and_record(&mut self, drafts: Vec<ObligationDraft>, author: Option<Eid>, base: &str, parent: Option<Oid>) -> Vec<Obligation> {
        let caps = self.ks.caps();
        let existing = self.obligations();
        let repo = self.repo();
        let out = admit_drafts(
            &drafts,
            AdmitCtx {
                repo: &repo,
                base,
                runner: &self.ctx.cfg.runner,
                author,
                caps: &caps,
                root_rank: self.ctx.cfg.root_rank,
                now: self.now(),
                existing: &existing,
                ids: self.ks.next_oids(drafts.len()),
                parent,
            },
        )
        .await;
        let mut events: Vec<Event> = out.rejected.into_iter().map(|(key, reason)| Event::OracleRejected { key, reason }).collect();
        // O3: each check's failing run on base, before the plan that admits it.
        events.extend(out.red_runs);
        events.push(Event::PlanAdmitted { obligations: out.obligations.clone() });
        self.emit(events).await;
        out.obligations
    }

    async fn start(&mut self) -> Result<(), Refusal> {
        let name = "start";
        match self.status() {
            RunStatus::Ready => {}
            RunStatus::Draft => return refusal(name, "There is no plan yet. Submit or draft a plan first."),
            RunStatus::PlanReview => return refusal(name, "The plan's checks need your approval: approve the plan before the run can start."),
            RunStatus::Running => return refusal(name, "The run is already running."),
            RunStatus::Paused => return refusal(name, "The run is paused; resume it instead."),
            RunStatus::Stopped | RunStatus::Finished => return refusal(name, "The run has ended."),
        }
        let config = self.config();
        for spec in config.routing.builder.iter().take(1) {
            if self.ctx.cfg.providers.get(spec.provider).is_none() {
                return refusal(name, format!("The builder's provider ({:?}) is not set up.", spec.provider));
            }
        }
        // One run at a time per repository: they share the checkout.
        let store = self.ctx.store.clone();
        let me = self.run.clone();
        let repo_path = config.repo_path.clone();
        let busy = blocking(move || store.runs()).await;
        if let Ok(Ok(runs)) = busy
            && let Some(other) = runs.iter().find(|s| s.run != me && s.repo_path == repo_path && matches!(s.status, RunStatus::Running | RunStatus::Paused))
        {
            return refusal(name, format!("Run {} is already working in this repository. Stop it first.", other.run));
        }
        let repo = self.repo();
        let (branch, base) = (config.branch.clone(), config.base_commit.clone());
        // The branch may already hold the check writer's commit: then it is the last green commit.
        let head = self.head();
        let prepared = blocking(move || -> Result<(), String> {
            let git = Git::new(&repo).map_err(|e| format!("The repository cannot be opened: {e}"))?;
            if !git.is_clean().map_err(|e| e.to_string())? {
                return Err("The checkout has uncommitted changes. Commit or remove them so the run starts from a clean tree.".into());
            }
            match git.resolve_commit(&branch) {
                Ok(sha) if sha == base || sha == head => {}
                Ok(_) => return Err(format!("The branch {branch} already exists and is not at the run's base commit.")),
                Err(_) => git.create_branch(&branch, &base).map_err(|e| format!("Could not create the run branch: {e}"))?,
            }
            git.checkout(&branch).map_err(|e| format!("Could not switch to the run branch: {e}"))?;
            Ok(())
        })
        .await;
        match prepared {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return refusal(name, e),
            Err(e) => return refusal(name, e.to_string()),
        }
        self.emit(vec![Event::RunStarted]).await;
        Ok(())
    }

    async fn tighten(&mut self, caps: Caps) -> Result<(), Refusal> {
        let name = "tighten_caps";
        if matches!(self.status(), RunStatus::Stopped | RunStatus::Finished) {
            return refusal(name, "The run has ended.");
        }
        let old = self.ks.caps();
        let new = match longhaul_logic::tighten(&old, &caps) {
            Ok(c) => c,
            Err(l) => return refusal(name, l.to_string()),
        };
        let fuel = crate::kstate::tightened_fuel(self.fuel(), &old, &new);
        let data = serde_json::to_value(crate::kstate::CapsExt { caps: new }).unwrap_or_default();
        self.emit(vec![
            Event::Ext { kind: crate::kstate::EXT_CAPS.into(), data },
            Event::BudgetCharged { oid: None, charge: Charge::SteerFuel { amount: 0 }, budget_left: None, fuel_left: fuel },
        ])
        .await;
        Ok(())
    }

    // ------------------------------------------------------------------------------------------------------------
    // Scheduling
    // ------------------------------------------------------------------------------------------------------------

    async fn schedule(&mut self) {
        // Each pass either starts work, changes one obligation's state, or returns, so the loop is bounded by the
        // number of state changes the ledger can take.
        for _ in 0..10_000 {
            if self.fatal.is_some() {
                return;
            }
            let status = self.status();
            // The check writer works before the plan is approved, alone in the checkout.
            if self.pending_check_writer && matches!(status, RunStatus::Draft | RunStatus::PlanReview) && self.live.is_empty() && self.pending_ro.is_empty() {
                self.start_check_writer().await;
                continue;
            }
            // The planner works before the run starts; other read only roles only while it runs.
            if self.pending_ro.front() == Some(&RoRequest::Planner) && !self.builder_running() && matches!(status, RunStatus::Draft | RunStatus::PlanReview) {
                self.start_pending_ro().await;
                continue;
            }
            if status != RunStatus::Running {
                return;
            }
            if self.builder_running() {
                return;
            }
            if !self.pending_ro.is_empty() {
                // Read only roles run beside each other, never beside a builder (the whole tree guard could not tell
                // whose change it saw).
                if self.start_pending_ro().await {
                    continue;
                }
                return;
            }
            if !self.live.is_empty() {
                return;
            }
            let fuel = self.fuel();
            if !Measure::fuel_ok(&fuel) {
                let caps = self.ks.caps();
                let reason = if fuel.episodes_left == 0 {
                    format!("The run used all of its {} episodes.", caps.max_episodes)
                } else if fuel.tokens_left == 0 {
                    format!("The run used all of its {} tokens.", caps.max_tokens)
                } else {
                    format!("The run reached its time limit of {} minutes.", caps.max_wall_minutes.unwrap_or(0))
                };
                self.emit(vec![Event::RunStopped { reason }]).await;
                return;
            }
            if let Some((p, n)) = self.ks.provider_failures.iter().find(|(_, n)| **n >= self.ctx.cfg.provider_failures_max).map(|(p, n)| (*p, *n)) {
                self.emit(vec![Event::RunStopped { reason: format!("The {p:?} provider failed {n} times; check its login and network, then start a new run.") }])
                    .await;
                return;
            }
            if let Some(r) = self.pending_relay.pop_front() {
                if !self.start_relay(r).await {
                    continue;
                }
                return;
            }
            match self.pick_next().await {
                Pick::Started => return,
                Pick::Changed => continue,
                Pick::Waiting => return,
                Pick::Nothing => {}
            }
            if self.block_stuck().await {
                continue;
            }
            self.maybe_finish().await;
            return;
        }
    }

    async fn pick_next(&mut self) -> Pick {
        let obs = self.obligations();
        let ready = next_ready(&obs);
        let routing = self.config().routing;
        let mut waiting = false;
        for oid in ready {
            let Some(ob) = obs.iter().find(|o| o.id == oid).cloned() else { continue };
            match Measure::step(&ob.budget) {
                Step::Exhausted => {
                    self.park(&oid, "It ran out of attempts and escalations. A person should look at it, or a navigator may split it.".into(), None).await;
                    return Pick::Changed;
                }
                Step::Escalate => {
                    match longhaul_logic::escalate(ob.budget) {
                        Ok(b) => {
                            let fuel = self.fuel();
                            self.emit(vec![Event::BudgetCharged { oid: Some(oid.clone()), charge: Charge::Escalation, budget_left: Some(b), fuel_left: fuel }]).await;
                        }
                        Err(_) => self.park(&oid, "It ran out of escalations.".into(), None).await,
                    }
                    return Pick::Changed;
                }
                Step::Attempt => {
                    let used = self.ks.escalations_used(&ob);
                    let attempt = self.ks.builder_episodes.get(&oid).copied().unwrap_or(0) + 1;
                    let Some(model) = pick(ob.role, attempt, used, &routing) else {
                        self.park(&oid, format!("No {} model is configured for this work.", crate::util::role_name(ob.role)), None).await;
                        return Pick::Changed;
                    };
                    if self.ctx.cfg.providers.get(model.provider).is_none() {
                        self.park(&oid, format!("The {:?} provider is not set up.", model.provider), None).await;
                        return Pick::Changed;
                    }
                    if self.paused(model.provider) {
                        waiting = true;
                        continue;
                    }
                    if self.pause_on_outside_change().await {
                        return Pick::Changed;
                    }
                    self.start_builder(ob, model, None).await;
                    return Pick::Started;
                }
            }
        }
        if waiting { Pick::Waiting } else { Pick::Nothing }
    }

    /// Park an obligation with a reason, and block what depends on it.
    pub async fn park(&mut self, oid: &Oid, reason: String, card: Option<String>) {
        let mut events = vec![Event::Status { oid: oid.clone(), status: ObStatus::Parked }];
        if let Some(q) = card {
            let id = self.ks.next_card();
            events.push(Event::CardCreated {
                card: ReviewCard {
                    id,
                    kind: CardKind::Question { oid: Some(oid.clone()) },
                    title: format!("{oid} needs an answer"),
                    detail: q,
                    options: Vec::new(),
                    priority: 0.5,
                    created: self.now(),
                },
            });
        }
        self.emit(events).await;
        self.set_notes(oid, vec![reason]).await;
        self.block_stuck().await;
    }

    /// Mark open obligations whose dependencies can no longer be met (parked or blocked) as blocked. True when
    /// something changed.
    async fn block_stuck(&mut self) -> bool {
        let obs = self.obligations();
        let stuck: HashSet<&Oid> = obs.iter().filter(|o| matches!(o.status, ObStatus::Parked | ObStatus::Blocked)).map(|o| &o.id).collect();
        let events: Vec<Event> = obs
            .iter()
            .filter(|o| o.status == ObStatus::Open && o.deps.iter().any(|d| stuck.contains(d)))
            .map(|o| Event::Status { oid: o.id.clone(), status: ObStatus::Blocked })
            .collect();
        if events.is_empty() {
            return false;
        }
        self.emit(events).await;
        true
    }

    async fn maybe_finish(&mut self) {
        if !self.live.is_empty() || !self.pending_ro.is_empty() || !self.pending_relay.is_empty() {
            return;
        }
        let obs = self.obligations();
        if obs.iter().any(|o| matches!(o.status, ObStatus::Open | ObStatus::Active | ObStatus::Stale)) {
            return;
        }
        let count = |s: ObStatus| obs.iter().filter(|o| o.status == s).count();
        let done = count(ObStatus::Discharged) + count(ObStatus::Accepted);
        let summary = format!(
            "{done} of {} obligations done: {} discharged, {} accepted, {} provisional, {} parked, {} blocked.",
            obs.len(),
            count(ObStatus::Discharged),
            count(ObStatus::Accepted),
            count(ObStatus::Provisional),
            count(ObStatus::Parked),
            count(ObStatus::Blocked)
        );
        self.emit(vec![Event::RunFinished { summary }]).await;
    }

    // ------------------------------------------------------------------------------------------------------------
    // Starting episodes
    // ------------------------------------------------------------------------------------------------------------

    fn request(&mut self, eid: &Eid, ob: &Obligation, role: Role, model: &ModelSpec, prompt: String, (session, resume): (Option<String>, bool)) -> EpisodeRequest {
        let read_only = role.read_only();
        let mut tools: Vec<String> =
            if read_only { vec!["Read".into(), "Glob".into(), "Grep".into()] } else { vec!["Read".into(), "Edit".into(), "Write".into(), "Glob".into(), "Grep".into()] };
        if !read_only {
            let patterns = self.allowed_patterns();
            tools.extend(oracle::allow::to_claude_allowed_tools(&patterns));
            // D3: `cd <this folder> && <declared check>`, as exact rules only (never a wildcard `cd`).
            let checks = self.root_checks();
            for rule in oracle::allow::claude_cd_root_rules(&self.episode_roots(), &checks) {
                if !tools.contains(&rule) {
                    tools.push(rule);
                }
            }
            // Delete and move tracked files.
            tools.extend(oracle::allow::claude_git_file_rules());
        }
        EpisodeRequest {
            eid: eid.clone(),
            oid: ob.id.clone(),
            role,
            model: model.clone(),
            cwd: self.repo(),
            prompt,
            system_append: None,
            allowed_tools: tools,
            read_only,
            session,
            resume,
            result_schema: Some(episode_result_schema()),
            lease: self.ctx.cfg.lease,
            env: Vec::new(),
            add_dirs: Vec::new(),
            max_budget_usd: None,
        }
    }

    /// The session an obligation's next episode uses: its own, when the provider is the same; a fresh UUID otherwise
    /// (Codex picks its own thread id, so it starts with none).
    fn session_for(&self, ob: &Obligation, model: &ModelSpec) -> (Option<String>, bool) {
        let same = self.ks.last_provider.get(&ob.id) == Some(&model.provider);
        match (&ob.session, same) {
            (Some(s), true) => (Some(s.clone()), true),
            _ if model.provider == ProviderKind::Codex => (None, false),
            _ => (Some(uuid::Uuid::new_v4().to_string()), false),
        }
    }

    /// The compiled closure plus `extra` (sections the kernel adds), stored as one redacted blob: the ledger's closure
    /// hash names exactly what the episode was sent.
    async fn closure(&mut self, ob: &Obligation, role: Role, extra: &str) -> (String, String) {
        let project = self.project();
        let cap = self.ctx.cfg.mail_cap_chars;
        let view = self.view().clone();
        let mail = deliverable_mail(&view.threads, &Party::RoleAt { role, oid: ob.id.clone() }, cap);
        let mut c = compile(ob, &view, &mail, role, &project);
        if !extra.is_empty() {
            c.text.push_str(extra);
        }
        let blobs = self.ctx.store.blobs().clone();
        let text = c.text.clone();
        let hash = match blocking(move || blobs.put_text_redacted(&text)).await {
            Ok(Ok(h)) => h,
            _ => c.hash.clone(),
        };
        (c.text, hash)
    }

    /// Start a builder episode on `ob`. `relay` marks a relay turn answering a challenge.
    pub async fn start_builder(&mut self, ob: Obligation, model: ModelSpec, relay: Option<Relay>) {
        let Some(provider) = self.ctx.cfg.providers.get(model.provider) else { return };
        let eid = self.ks.next_eid();
        let attempt = self.ks.builder_episodes.get(&ob.id).copied().unwrap_or(0) + 1;
        let (session, resume) = match &relay {
            Some(_) => match &ob.session {
                Some(s) if self.ks.last_provider.get(&ob.id) == Some(&model.provider) => (Some(s.clone()), true),
                _ => self.session_for(&ob, &model),
            },
            None => self.session_for(&ob, &model),
        };
        let launchers = self.write_launchers();
        let extra = self.builder_sections(&ob, relay.as_ref(), &launchers);
        let (text, closure) = self.closure(&ob, Role::Builder, &extra).await;
        let lease_s = u32::try_from(self.ctx.cfg.lease.as_secs()).unwrap_or(u32::MAX);
        let mut events = Vec::new();
        if relay.is_none() {
            events.push(Event::Status { oid: ob.id.clone(), status: ObStatus::Active });
        }
        events.push(Event::EpisodePlanned { eid: eid.clone(), oid: ob.id.clone(), role: Role::Builder, model: model.clone(), attempt, lease_s, closure });
        if let Some(r) = &relay {
            let data = serde_json::to_value(RelayExt { eid: eid.clone(), oid: r.oid.clone(), thread: r.thread.clone(), challenge: r.challenge.clone(), findings: r.findings.clone() })
                .unwrap_or_default();
            events.push(Event::Ext { kind: EXT_RELAY.into(), data });
        }
        self.emit(events).await;
        let mut req = self.request(&eid, &ob, Role::Builder, &model, text, (session, resume));
        for (_, path, _) in &launchers {
            for rule in oracle::allow::claude_launcher_rules(path) {
                if !req.allowed_tools.contains(&rule) {
                    req.allowed_tools.push(rule);
                }
            }
        }
        let soft = matches!(ob.oracle.tier, Tier::T3 | Tier::T4);
        let check = CheckCmd::of(&ob.id, &ob.oracle);
        let obs = self.view().obligations.clone();
        let mut regression: Vec<CheckCmd> = obs
            .iter()
            .filter(|o| o.obligation.id != ob.id && matches!(o.obligation.status, ObStatus::Discharged | ObStatus::Provisional | ObStatus::Accepted))
            .filter_map(|o| CheckCmd::of(&o.obligation.id, &o.obligation.oracle))
            .collect();
        // The repository's own tests guard every retire.
        if let Some(cmd) = self.repo_tests() {
            regression.push(CheckCmd::repo_tests(&cmd));
        }
        let previous_change = if relay.is_none() { self.ks.last_rejected.get(&ob.id).map(|r| r.hash.clone()) } else { None };
        let pins: Vec<PinnedFile> = obs.iter().flat_map(|o| o.obligation.oracle.pinned.clone()).collect();
        let (cancel_tx, cancel_rx) = oneshot::channel();
        let head = self.head();
        let message = match &relay {
            Some(_) => format!("longhaul: {} answer a challenge ({eid})", ob.id),
            None => format!("longhaul: {} {} ({eid})", ob.id, ob.title),
        };
        let job = BuilderJob {
            eid: eid.clone(),
            oid: ob.id.clone(),
            repo: self.repo(),
            head,
            provider,
            req,
            lease: self.ctx.cfg.lease,
            check: if soft && check.is_none() { None } else { check },
            regression,
            pins,
            runner: self.ctx.cfg.runner.clone(),
            commit_message: message,
            tx: self.emit_tx.clone(),
            cancel: cancel_rx,
            allow_only: None,
            launchers: launchers.into_iter().map(|(_, p, t)| (p, t)).collect(),
            previous_change,
        };
        self.live.insert(eid, Live { role: Role::Builder, cancel: Some(cancel_tx), request: None, provider: model.provider });
        self.tasks.spawn(async move { Done::Builder(run_builder(job).await) });
    }

    /// The sections the kernel adds to a builder's prompt: how to run its check,
    /// how to delete and move files, a reviewer's findings, a plain account of a rolled back attempt, the repository's
    /// own tests and, for UI work, the project's Style brief.
    fn builder_sections(&self, ob: &Obligation, relay: Option<&Relay>, launchers: &[(String, PathBuf, String)]) -> String {
        let mut s = String::new();
        if !ob.oracle.held_out
            && let OracleKind::Command { cmd, .. } = &ob.oracle.kind
            && let Some((_, path, _)) = launchers.iter().find(|(o, _, _)| o == ob.id.as_str())
        {
            s.push_str(&format!(
                "\n## Running your check\nRun your check with exactly this command, as written, with nothing before or after it:\n{}\nIt runs `{}` in the repository root, the same way Longhaul's own run of the check does. Only Longhaul's run decides whether the work is done.\n",
                oracle::allow::launcher_command(path),
                cmd
            ));
        }
        s.push_str(
            "\n## Deleting and moving files\nTo delete a tracked file run `git rm <path>`; to move or rename one run `git mv <from> <to>`. Plain `rm` and `mv` are not allowed. Never delete or move a check or a file a check reads: that change is thrown away.\n",
        );
        if let Some(cmd) = self.repo_tests() {
            s.push_str(&format!(
                "\n## The repository's own tests\nAfter your change Longhaul also runs `{cmd}`. A change that breaks a test that passed before is undone, even if your own check passes.\n"
            ));
        }
        if let Some(f) = relay.and_then(|r| r.findings.as_deref()) {
            s.push_str(&format!(
                "\n## A reviewer challenged your finished work\nA reviewer read your retired change and found this. If it is real, fix it now; your change must still pass your check and every earlier check.\n{f}\n"
            ));
        }
        if relay.is_none()
            && let Some(r) = self.ks.last_rejected.get(&ob.id)
        {
            let why = r.reason.lines().next().unwrap_or("").trim();
            s.push_str(&format!(
                "\n## Your last attempt was rolled back\nLonghaul undid your last change: it is NOT in the files any more, so the files are exactly as they were before that attempt. Do not repeat it: the same change will be rejected again. Change your approach.\nWhy it was rejected: {why}\nThe rejected change (files: {}):\n{}\n",
                if r.files.is_empty() { "none".to_string() } else { r.files.join(", ") },
                if r.change.trim().is_empty() { "(no file was changed)".to_string() } else { r.change.trim_end().to_string() }
            ));
            if !r.output.trim().is_empty() {
                s.push_str(&format!("The failing output (its last lines):\n{}\n", r.output.trim_end()));
            }
        }
        if let Some(brief) = self.ks.origin.style_brief.as_deref().filter(|_| is_ui_work(ob)) {
            s.push_str(&format!(
                "\n## The project's Style brief\nThis is UI work. Follow the owner's Style brief for everything a person sees: layout, spacing, colour, type and words.\n{brief}\n"
            ));
        }
        s
    }

    /// Start every pending read only request whose provider is ready. True when at least one started.
    async fn start_pending_ro(&mut self) -> bool {
        let mut started = false;
        let mut keep = VecDeque::new();
        while let Some(req) = self.pending_ro.pop_front() {
            match self.start_ro(req.clone()).await {
                RoStart::Started => started = true,
                RoStart::Wait => keep.push_back(req),
                RoStart::Dropped => {}
            }
        }
        self.pending_ro = keep;
        started
    }

    async fn start_ro(&mut self, req: RoRequest) -> RoStart {
        let routing = self.config().routing;
        let (role, ob) = match &req {
            RoRequest::Planner => (Role::Planner, self.planner_obligation()),
            RoRequest::Reviewer { oid } => match self.ob(oid) {
                Some(o) => (Role::Reviewer, o),
                None => return RoStart::Dropped,
            },
            RoRequest::Steer { role, oid, trigger } => {
                let ob = match oid.as_ref().and_then(|o| self.ob(o)) {
                    Some(o) => o,
                    None => self.run_obligation(trigger.as_ref()),
                };
                (*role, ob)
            }
        };
        let Some(model) = pick(role, 0, 0, &routing) else { return RoStart::Dropped };
        let Some(provider) = self.ctx.cfg.providers.get(model.provider) else {
            self.emit(vec![Event::Note { text: format!("The {} could not run: the {:?} provider is not set up.", crate::util::role_name(role), model.provider) }]).await;
            return RoStart::Dropped;
        };
        if self.paused(model.provider) {
            return RoStart::Wait;
        }
        let eid = self.ks.next_eid();
        let (text, closure) = self.closure(&ob, role, "").await;
        let text = match &req {
            RoRequest::Steer { trigger: Some(t), .. } => format!("{text}\n## Why you were called\n{}\n", crate::steering::trigger_text(t)),
            // The chat's context (cut to about 2k tokens at CreateRun), once, so the owner never explains the goal twice.
            RoRequest::Planner => match self.ks.origin.context.as_deref().filter(|t| !t.trim().is_empty()) {
                Some(ctx) => format!("{text}\n## What the owner and the chat already settled\nUse it; do not ask again.\n{ctx}\n"),
                None => text,
            },
            _ => text,
        };
        let lease_s = u32::try_from(self.ctx.cfg.lease.as_secs()).unwrap_or(u32::MAX);
        let mut events = vec![Event::EpisodePlanned { eid: eid.clone(), oid: ob.id.clone(), role, model: model.clone(), attempt: 1, lease_s, closure }];
        if let RoRequest::Steer { trigger, .. } = &req {
            let data = serde_json::to_value(SteerExt { eid: eid.clone(), trigger: trigger.clone() }).unwrap_or_default();
            events.push(Event::Ext { kind: EXT_STEER.into(), data });
        }
        self.emit(events).await;
        let request = self.request(&eid, &ob, role, &model, text, (None, false));
        let (cancel_tx, cancel_rx) = oneshot::channel();
        let job = ReadOnlyJob {
            eid: eid.clone(),
            oid: ob.id.clone(),
            role,
            repo: self.repo(),
            head: self.head(),
            provider,
            req: request,
            lease: self.ctx.cfg.lease,
            tx: self.emit_tx.clone(),
            cancel: cancel_rx,
        };
        self.live.insert(eid, Live { role, cancel: Some(cancel_tx), request: Some(req), provider: model.provider });
        self.tasks.spawn(async move { Done::ReadOnly(run_read_only(job).await) });
        RoStart::Started
    }

    /// The obligation a planner episode works on: the run's goal itself.
    fn planner_obligation(&self) -> Obligation {
        let c = self.config();
        let spec = format!(
            "Goal: {}\nDraft obligations for this goal. Each needs an oracle: a command that fails on the current commit and passes only when the work is really done, with the files it reads listed in pinned_paths. Return them in the plan field; keys are short names, deps name other keys.",
            c.goal
        );
        Obligation {
            id: Oid::new("PLAN"),
            parent: None,
            title: "Draft the plan".into(),
            spec,
            deps: Vec::new(),
            rank: self.ctx.cfg.root_rank,
            risk: Risk::Low,
            oracle: Oracle {
                id: OracleId::new("PLAN.check"),
                tier: Tier::T4,
                kind: OracleKind::Human { prompt: "The owner approves the plan.".into() },
                pinned: Vec::new(),
                admission: None,
                held_out: false,
            },
            role: Role::Planner,
            status: ObStatus::Active,
            budget: Budget { reopens_left: 0, escalations_left: 0, attempts_left: 1 },
            session: None,
            notes_for_next: Vec::new(),
            weight: 0.0,
        }
    }

    /// The obligation a run level navigator works on (no single obligation is at fault).
    fn run_obligation(&self, trigger: Option<&SteerTrigger>) -> Obligation {
        let mut o = self.planner_obligation();
        o.id = Oid::new("RUN");
        o.title = "Steer the run".into();
        o.role = Role::Navigator;
        o.spec = format!(
            "Goal: {}\n{}",
            self.config().goal,
            trigger.map(crate::steering::trigger_text).unwrap_or_else(|| "Look at the whole run and propose steer ops.".into())
        );
        o
    }

    // ------------------------------------------------------------------------------------------------------------
    // Episode ends
    // ------------------------------------------------------------------------------------------------------------

    async fn on_task_panic(&mut self, why: String) {
        // A task that panicked left no Done; whatever it held is unknown. Pause and let the owner look.
        self.live.clear();
        self.emit(vec![Event::Note { text: format!("An episode task failed inside the kernel: {why}") }]).await;
        if self.status() == RunStatus::Running {
            self.emit(vec![Event::RunPaused { reason: "An episode task failed inside the kernel.".into() }]).await;
        }
    }

    async fn on_done(&mut self, done: Done) {
        match done {
            Done::Builder(d) => self.on_builder_done(d).await,
            Done::ReadOnly(d) => self.on_ro_done(d).await,
        }
    }

    async fn pause_provider(&mut self, provider: ProviderKind, exit: &ExitClass) {
        let now = self.now();
        let backoff = i64::try_from(self.ctx.cfg.provider_backoff.as_millis()).unwrap_or(i64::MAX);
        let until = match exit {
            ExitClass::Limit { resets_at: Some(s) } => (s.saturating_mul(1000)).max(now),
            _ => now.saturating_add(backoff),
        };
        let reason = match exit {
            ExitClass::Auth => "The login expired or is missing.".to_string(),
            ExitClass::Network => "The network failed.".to_string(),
            ExitClass::Limit { .. } => "A usage limit was reached.".to_string(),
            ExitClass::CliCrash { detail } => format!("The command line tool crashed: {}", crate::util::tail(detail, 200)),
            _ => "The provider failed.".to_string(),
        };
        let fuel = self.fuel();
        self.emit(vec![
            Event::BudgetCharged { oid: None, charge: Charge::Provider { provider }, budget_left: None, fuel_left: fuel },
            Event::ProviderPaused { provider, until: Some(until), reason },
        ])
        .await;
        let wait = Duration::from_millis(u64::try_from(until - now).unwrap_or(0));
        self.unpause.insert(provider, Instant::now() + wait);
    }

    async fn on_builder_done(&mut self, d: crate::episode::BuilderDone) {
        let Some(live) = self.live.remove(&d.eid) else { return };
        if d.oid.as_str() == CHECKS_OID {
            self.on_check_writer_done(d).await;
            return;
        }
        let relay = self.ks.relay_episodes.get(&d.eid).cloned();
        let oid = d.oid.clone();
        let head = self.head();
        let episode_charge = self.charge_episode(Some(oid.clone()), &d.usage);
        match d.verdict {
            Verdict::Retired { commit, files } => {
                let ob = self.ob(&oid);
                let soft = ob.as_ref().is_some_and(|o| matches!(o.oracle.tier, Tier::T3 | Tier::T4));
                let mut events = vec![Event::RetireCommit { oid: oid.clone(), eid: d.eid.clone(), commit, files }];
                events.push(episode_charge);
                if relay.is_none() {
                    events.push(Event::Status { oid: oid.clone(), status: if soft { ObStatus::Provisional } else { ObStatus::Discharged } });
                    if soft && let Some(o) = &ob {
                        events.push(Event::CardCreated { card: crate::cards::provisional_card(self.ks.next_card(), o, self.now()) });
                    }
                }
                self.emit(events).await;
                if let Some(o) = &ob {
                    self.route_messages(&d.eid, Role::Builder, o, d.result.as_ref()).await;
                    let review = relay.is_none() && !self.config().routing.reviewer.is_empty() && o.risk != Risk::Low;
                    if review {
                        self.pending_ro.push_back(RoRequest::Reviewer { oid: oid.clone() });
                    }
                }
            }
            Verdict::Failed { reason, output, change } => {
                let mut events = vec![Event::RetireRestore { oid: oid.clone(), eid: d.eid.clone(), to_commit: head, reason: reason.clone() }];
                // What the retry is shown, in plain words, with the rejected change.
                if relay.is_none() {
                    let change = change.unwrap_or_default();
                    let rejected = RejectedExt {
                        eid: d.eid.clone(),
                        oid: oid.clone(),
                        reason: reason.clone(),
                        change: change.text,
                        files: change.files,
                        output: output.as_deref().map(|o| last_lines(o, crate::episode::REASON_LINES)).unwrap_or_default(),
                        hash: change.hash,
                    };
                    events.push(Event::Ext { kind: EXT_REJECTED.into(), data: serde_json::to_value(rejected).unwrap_or_default() });
                }
                let mut notes = Vec::new();
                notes.push(reason.lines().next().unwrap_or_default().to_string());
                if let Some(out) = &output {
                    notes.extend(last_lines(out, 3).lines().map(|l| l.trim().chars().take(200).collect::<String>()));
                }
                if let Some(r) = &d.result {
                    notes.extend(r.notes_for_next.iter().cloned());
                }
                if relay.is_none() {
                    if let Some(ob) = self.ob(&oid)
                        && classify_charge(&d.exit, Some(false)) == longhaul_logic::ChargeClass::Attempt
                    {
                        let b = longhaul_logic::charge_attempt(ob.budget).unwrap_or(Budget { attempts_left: 0, ..ob.budget });
                        let fuel = self.fuel();
                        events.push(Event::BudgetCharged { oid: Some(oid.clone()), charge: Charge::Attempt, budget_left: Some(b), fuel_left: fuel });
                    }
                    events.push(Event::Status { oid: oid.clone(), status: ObStatus::Open });
                }
                events.push(episode_charge);
                self.emit(events).await;
                if relay.is_none() {
                    self.set_notes(&oid, notes).await;
                }
            }
            Verdict::Infra => {
                let mut events = vec![Event::RetireRestore { oid: oid.clone(), eid: d.eid.clone(), to_commit: head, reason: "The provider failed; nothing was charged to the obligation.".into() }];
                if relay.is_none() {
                    events.push(Event::Status { oid: oid.clone(), status: ObStatus::Open });
                }
                self.emit(events).await;
                self.pause_provider(live.provider, &d.exit).await;
                if let Some((o, t, m)) = relay {
                    let findings = self.ks.relay_findings.get(&d.eid).cloned();
                    self.pending_relay.push_front(Relay { oid: o, thread: t, challenge: m, findings });
                }
            }
            Verdict::Cancelled => {
                let mut events = vec![Event::RetireRestore { oid: oid.clone(), eid: d.eid.clone(), to_commit: head, reason: "The episode was cancelled.".into() }];
                if relay.is_none() {
                    events.push(Event::Status { oid: oid.clone(), status: ObStatus::Open });
                }
                self.emit(events).await;
            }
            Verdict::Error(e) => {
                let mut events = Vec::new();
                if relay.is_none() {
                    events.push(Event::Status { oid: oid.clone(), status: ObStatus::Open });
                }
                events.push(Event::Note { text: format!("The kernel could not finish {}: {e}", d.eid) });
                if self.status() == RunStatus::Running {
                    events.push(Event::RunPaused { reason: format!("The kernel could not finish an episode: {e}") });
                }
                self.emit(events).await;
            }
        }
    }

    async fn on_ro_done(&mut self, d: crate::episode::ReadOnlyDone) {
        let Some(live) = self.live.remove(&d.eid) else { return };
        let charge = self.charge_episode(None, &d.usage);
        self.emit(vec![charge]).await;
        if let Some(e) = &d.error {
            let mut events = vec![Event::Note { text: format!("The kernel could not finish {}: {e}", d.eid) }];
            if self.status() == RunStatus::Running {
                events.push(Event::RunPaused { reason: format!("The kernel could not finish an episode: {e}") });
            }
            self.emit(events).await;
            return;
        }
        match &d.exit {
            ExitClass::Auth | ExitClass::Network | ExitClass::Limit { .. } | ExitClass::CliCrash { .. } => {
                self.pause_provider(live.provider, &d.exit).await;
                // The work is still wanted: try again after the pause (a navigator's trigger has passed: drop it).
                if let Some(r) = live.request
                    && !matches!(r, RoRequest::Steer { .. })
                {
                    self.pending_ro.push_back(r);
                }
                return;
            }
            ExitClass::Clean => {}
            // A reviewer that wrote its failing test to disk broke the read only rule (restored), but what it found
            // still reaches the builder.
            ExitClass::Violation { .. } if d.role == Role::Reviewer && (d.result.is_some() || !d.wrote.is_empty()) => {
                self.relay_findings(&d.eid, &d.oid, d.result.as_ref(), &d.wrote).await;
                return;
            }
            _ => return,
        }
        if d.role == Role::Reviewer {
            let before = self.pending_relay.iter().filter(|r| r.oid == d.oid).count();
            if let (Some(o), Some(result)) = (self.ob(&d.oid), d.result.as_ref()) {
                self.route_messages(&d.eid, d.role, &o, Some(result)).await;
            }
            // No admitted challenge: its notes still reach the builder.
            if self.pending_relay.iter().filter(|r| r.oid == d.oid).count() == before {
                self.relay_findings(&d.eid, &d.oid, d.result.as_ref(), &d.wrote).await;
            }
            return;
        }
        let Some(result) = d.result else { return };
        match d.role {
            Role::Planner => self.on_plan(&d.eid, result).await,
            Role::Navigator | Role::Critic => {
                let trigger = self.ks.steer_episodes.get(&d.eid).cloned().flatten();
                self.on_steer(&d.eid, trigger, result).await;
            }
            Role::Reviewer | Role::Judge | Role::Researcher | Role::Builder => {
                if let Some(o) = self.ob(&d.oid) {
                    self.route_messages(&d.eid, d.role, &o, Some(&result)).await;
                }
            }
        }
    }

    /// A planner's result: its drafts go through admission with the planner as the oracles' author.
    async fn on_plan(&mut self, eid: &Eid, result: EpisodeResult) {
        let drafts = result.plan.unwrap_or_default();
        if drafts.is_empty() {
            self.emit(vec![Event::Note { text: format!("The planner ({eid}) returned no plan.") }]).await;
            return;
        }
        if !matches!(self.status(), RunStatus::Draft | RunStatus::PlanReview) {
            self.emit(vec![Event::Note { text: format!("The planner's plan ({eid}) arrived after the plan was approved and was not used.") }]).await;
            return;
        }
        self.note_repo_tests().await;
        // Checks whose files must be written first: a check writer writes them (it runs no command), the owner
        // approves them with the plan.
        if self.hold_for_check_writer(&drafts, Some(eid.clone())).await {
            return;
        }
        // A model wrote these checks: none of them runs before the owner approves the plan (DESIGN 19.1 C-1 rule 5).
        // They wait, with every command shown, and are admitted by ApprovePlan.
        let commands: Vec<String> = drafts
            .iter()
            .map(|d| match &d.oracle {
                OracleKind::Command { cmd, .. } => format!("{}: {cmd}", d.key),
                _ => format!("{}: decided by a person or a panel", d.key),
            })
            .collect();
        let text = format!(
            "The planner ({eid}) proposed {} obligation(s). Their checks run only after you approve the plan. Checks: {}",
            drafts.len(),
            commands.join("; ")
        );
        let data = serde_json::to_value(DraftsExt { eid: eid.clone(), drafts }).unwrap_or_default();
        self.emit(vec![Event::PlanAdmitted { obligations: Vec::new() }, Event::Ext { kind: EXT_DRAFTS.into(), data }, Event::Note { text }]).await;
    }

    /// Relay a reviewer's findings that came without an admitted challenge: its notes, its open points and
    /// the text of any test it wrote become the builder's next turn. A reviewer with none of these conceded.
    async fn relay_findings(&mut self, eid: &Eid, oid: &Oid, result: Option<&EpisodeResult>, wrote: &[(String, String)]) {
        let mut points: Vec<String> = Vec::new();
        if let Some(r) = result {
            points.extend(r.notes_for_next.iter().map(|n| n.trim().to_string()).filter(|n| !n.is_empty()));
            if let Some(h) = &r.handoff {
                points.extend(h.not_done.iter().chain(&h.risks).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()));
            }
        }
        if points.is_empty() && wrote.is_empty() {
            return;
        }
        let mut text = String::new();
        if let Some(r) = result.filter(|r| !r.summary.trim().is_empty()) {
            text.push_str(&format!("The reviewer says: {}\n", r.summary.trim()));
        }
        for p in points.iter().take(8) {
            text.push_str(&format!("- {}\n", p.chars().take(500).collect::<String>()));
        }
        for (path, body) in wrote {
            text.push_str(&format!(
                "The reviewer wrote this test, {path}, which fails on your code. It was not kept in the repository; add it if it is right:\n{}\n",
                body.trim_end()
            ));
        }
        let Some(ob) = self.ob(oid) else { return };
        if !matches!(ob.status, ObStatus::Discharged | ObStatus::Provisional | ObStatus::Accepted) {
            return;
        }
        self.emit(vec![Event::Note { text: format!("The reviewer ({eid}) found a problem with {oid}; it goes back to the builder.") }]).await;
        self.pending_relay.push_back(Relay { oid: oid.clone(), thread: Tid::new(format!("R-{eid}")), challenge: Mid::new(format!("F-{eid}")), findings: Some(text) });
    }

    // --------------------------------------------------------------------------------------------------------------
    // The check writer
    // --------------------------------------------------------------------------------------------------------------

    /// Drafts whose check needs files that do not exist yet, all under the run's check folders. `None` when the run
    /// has no check folders or every check file exists.
    fn drafts_needing_checks(&self, drafts: &[ObligationDraft]) -> Option<Vec<String>> {
        let dirs = &self.ks.origin.check_dirs;
        if dirs.is_empty() {
            return None;
        }
        let repo = self.repo();
        let mut missing_all = Vec::new();
        for d in drafts {
            if !matches!(d.oracle, OracleKind::Command { .. }) {
                continue;
            }
            for p in &d.pinned_paths {
                let Ok(n) = longhaul_safety::paths::normalize_rel(p) else { continue };
                if repo.join(&n).exists() {
                    continue;
                }
                let key = longhaul_safety::paths::path_key(&n);
                if !dirs.iter().any(|dir| key.starts_with(&format!("{}/", longhaul_safety::paths::path_key(dir)))) {
                    // A missing file outside the check folders: admission refuses it as before.
                    return None;
                }
                if !missing_all.contains(&n) {
                    missing_all.push(n);
                }
            }
        }
        (!missing_all.is_empty()).then_some(missing_all)
    }

    /// Hold the drafts until a check writer has written their missing files. True when they are held.
    async fn hold_for_check_writer(&mut self, drafts: &[ObligationDraft], author: Option<Eid>) -> bool {
        let Some(missing) = self.drafts_needing_checks(drafts) else { return false };
        let dirs = self.ks.origin.check_dirs.clone();
        let data = serde_json::to_value(CheckWriterExt { drafts: drafts.to_vec(), dirs: dirs.clone(), author, commit: None, files: Vec::new() }).unwrap_or_default();
        let text = format!(
            "Some checks do not exist yet: {}. A check writer will write them as test files under {}, in a first commit on the run branch. You read them, and approving the plan makes them the pinned checks.",
            missing.join(", "),
            dirs.join(", ")
        );
        self.emit(vec![Event::PlanAdmitted { obligations: Vec::new() }, Event::Ext { kind: EXT_CHECK_WRITER.into(), data }, Event::Note { text }]).await;
        self.pending_check_writer = true;
        true
    }

    /// Start the check writer: on the run branch (made from the base commit now), a builder episode that may write test
    /// files only, under the check folders, and runs no command at all.
    async fn start_check_writer(&mut self) {
        self.pending_check_writer = false;
        let Some(cw) = self.ks.check_writer.clone() else { return };
        let routing = self.config().routing;
        let Some(model) = pick(Role::Builder, 1, 0, &routing) else {
            self.emit(vec![Event::Note { text: "The checks could not be written: no builder model is configured.".into() }]).await;
            return;
        };
        let Some(provider) = self.ctx.cfg.providers.get(model.provider) else {
            self.emit(vec![Event::Note { text: format!("The checks could not be written: the {:?} provider is not set up.", model.provider) }]).await;
            return;
        };
        let repo = self.repo();
        let (branch, base) = (self.config().branch, self.config().base_commit);
        let prepared = blocking(move || -> Result<(), String> {
            let git = Git::new(&repo).map_err(|e| format!("The repository cannot be opened: {e}"))?;
            if !git.is_clean().map_err(|e| e.to_string())? {
                return Err("The checkout has uncommitted changes.".into());
            }
            match git.resolve_commit(&branch) {
                Ok(sha) if sha == base => {}
                Ok(_) => return Err(format!("The branch {branch} already exists and is not at the run's base commit.")),
                Err(_) => git.create_branch(&branch, &base).map_err(|e| format!("Could not create the run branch: {e}"))?,
            }
            git.checkout(&branch).map_err(|e| format!("Could not switch to the run branch: {e}"))
        })
        .await;
        let why = match prepared {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(e),
            Err(e) => Some(e.to_string()),
        };
        if let Some(e) = why {
            self.emit(vec![Event::Note { text: format!("The checks could not be written: {e}") }]).await;
            return;
        }
        let eid = self.ks.next_eid();
        let mut ob = self.planner_obligation();
        ob.id = Oid::new(CHECKS_OID);
        ob.title = "Write the checks".into();
        ob.role = Role::Builder;
        let mut files = String::new();
        for d in &cw.drafts {
            if let OracleKind::Command { cmd, .. } = &d.oracle {
                let wanted: Vec<&String> = d.pinned_paths.iter().filter(|p| !self.repo().join(p).exists()).collect();
                if wanted.is_empty() {
                    continue;
                }
                files.push_str(&format!(
                    "- {}: {}\n  Spec: {}\n  It will be run as `{cmd}` from the repository root.\n",
                    wanted.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "),
                    d.title,
                    d.spec
                ));
            }
        }
        let prompt = format!(
            "You are the check writer of a Longhaul run. Goal: {goal}\n\nWrite test files only, and only under: {dirs}. Do not write or change anything else: no implementation, no configuration, no other file. Write these files:\n{files}\nEach test must fail today for a real reason: an assertion about behaviour. It must not fail only because a file is missing: an empty stub of the implementation must still fail it, and only a correct implementation may pass it. You cannot run commands. Longhaul commits your files in a first commit on the run branch; the owner reads them, and approving the plan makes them the pinned checks no builder may change.\n",
            goal = self.config().goal,
            dirs = cw.dirs.join(", "),
        );
        let blobs = self.ctx.store.blobs().clone();
        let p2 = prompt.clone();
        let closure = match blocking(move || blobs.put_text_redacted(&p2)).await {
            Ok(Ok(h)) => h,
            _ => String::new(),
        };
        let lease_s = u32::try_from(self.ctx.cfg.lease.as_secs()).unwrap_or(u32::MAX);
        self.emit(vec![Event::EpisodePlanned { eid: eid.clone(), oid: ob.id.clone(), role: Role::Builder, model: model.clone(), attempt: 1, lease_s, closure }]).await;
        let mut req = self.request(&eid, &ob, Role::Builder, &model, prompt, (Some(uuid::Uuid::new_v4().to_string()), false));
        if model.provider == ProviderKind::Codex {
            req.session = None;
        }
        // Test files only: no shell at all.
        req.allowed_tools = vec!["Read".into(), "Edit".into(), "Write".into(), "Glob".into(), "Grep".into()];
        let head = self.head();
        let (cancel_tx, cancel_rx) = oneshot::channel();
        let job = BuilderJob {
            eid: eid.clone(),
            oid: ob.id.clone(),
            repo: self.repo(),
            head,
            provider,
            req,
            lease: self.ctx.cfg.lease,
            check: None,
            regression: Vec::new(),
            pins: Vec::new(),
            runner: self.ctx.cfg.runner.clone(),
            commit_message: format!("longhaul: write the checks ({eid})"),
            tx: self.emit_tx.clone(),
            cancel: cancel_rx,
            allow_only: Some(cw.dirs.clone()),
            launchers: Vec::new(),
            previous_change: None,
        };
        self.live.insert(eid, Live { role: Role::Builder, cancel: Some(cancel_tx), request: None, provider: model.provider });
        self.tasks.spawn(async move { Done::Builder(run_builder(job).await) });
    }

    async fn on_check_writer_done(&mut self, d: crate::episode::BuilderDone) {
        let head = self.head();
        let charge = self.charge_episode(None, &d.usage);
        let Some(mut cw) = self.ks.check_writer.clone() else { return };
        match d.verdict {
            Verdict::Retired { commit, files } if !files.is_empty() => {
                cw.commit = Some(commit.clone());
                cw.files = files.clone();
                let text = format!(
                    "The check writer ({}) wrote {} in commit {}. Read them, then approve the plan to make them the pinned checks.",
                    d.eid,
                    files.join(", "),
                    short(&commit)
                );
                let data = serde_json::to_value(cw).unwrap_or_default();
                self.emit(vec![
                    Event::RetireCommit { oid: d.oid.clone(), eid: d.eid.clone(), commit, files },
                    charge,
                    Event::Ext { kind: EXT_CHECK_WRITER.into(), data },
                    Event::Note { text },
                ])
                .await;
            }
            Verdict::Retired { .. } => {
                self.emit(vec![charge, Event::Note { text: format!("The check writer ({}) wrote no file. Submit the plan again to retry.", d.eid) }]).await;
            }
            Verdict::Failed { reason, .. } => {
                self.emit(vec![
                    Event::RetireRestore { oid: d.oid.clone(), eid: d.eid.clone(), to_commit: head, reason: reason.clone() },
                    charge,
                    Event::Note { text: format!("The check writer's work was thrown away: {reason} Submit the plan again to retry.") },
                ])
                .await;
            }
            Verdict::Infra | Verdict::Cancelled => {
                self.emit(vec![
                    Event::RetireRestore { oid: d.oid.clone(), eid: d.eid.clone(), to_commit: head, reason: "The check writer did not finish.".into() },
                    Event::Note { text: "The check writer did not finish (the provider failed or it was stopped). Submit the plan again to retry.".into() },
                ])
                .await;
            }
            Verdict::Error(e) => {
                self.emit(vec![Event::Note { text: format!("The kernel could not finish the check writer {}: {e}", d.eid) }]).await;
            }
        }
    }

    // --------------------------------------------------------------------------------------------------------------
    // The repository's own tests
    // --------------------------------------------------------------------------------------------------------------

    /// At plan time: the repository's test command (the owner's, or one found in the repository), shown before the
    /// gate. Nothing runs before approval.
    async fn note_repo_tests(&mut self) {
        let cmd = match self.ks.origin.test_command.clone() {
            Some(c) if c.trim().is_empty() => return,
            Some(c) => Some(c),
            None => detect_test_command(&self.repo()),
        };
        let Some(cmd) = cmd else { return };
        if self.ks.repo_tests.as_ref().is_some_and(|r| r.cmd == cmd) {
            return;
        }
        let data = serde_json::to_value(RepoTestsExt { cmd: cmd.clone(), approved: false, refused: false }).unwrap_or_default();
        let text = format!(
            "The repository's own tests run with `{cmd}`. When you approve the plan, Longhaul runs them once to see that they pass, then after every change: a change that breaks one is undone."
        );
        self.emit(vec![Event::Ext { kind: EXT_REPO_TESTS.into(), data }, Event::Note { text }]).await;
    }

    /// At approval: run the repository's tests once on the approval commit. Passing, they guard every retire; already
    /// failing, they cannot, and the owner is told why.
    async fn approve_repo_tests(&mut self) {
        let Some(r) = self.ks.repo_tests.clone().filter(|r| !r.approved && !r.refused) else { return };
        let runner = self.ctx.cfg.runner.clone();
        let repo = self.repo();
        let out = runner.run(&r.cmd, &repo, std::time::Duration::from_secs(600)).await;
        let (ok, output) = match out {
            Ok(o) => (o.passed(), o.output),
            Err(e) => (false, e.to_string()),
        };
        let (approved, refused, text) = if ok {
            (true, false, format!("The repository's own tests (`{}`) pass on the approved commit. They now run after every change.", r.cmd))
        } else {
            (
                false,
                true,
                format!(
                    "The repository's own tests (`{}`) already fail on the approved commit, so they cannot guard the run. The last lines of their output:\n{}",
                    r.cmd,
                    last_lines(&output, 5)
                ),
            )
        };
        let data = serde_json::to_value(RepoTestsExt { cmd: r.cmd, approved, refused }).unwrap_or_default();
        self.emit(vec![Event::Ext { kind: EXT_REPO_TESTS.into(), data }, Event::Note { text }]).await;
    }

    async fn on_unpause(&mut self) {
        let now = Instant::now();
        let due: Vec<ProviderKind> = self.unpause.iter().filter(|(_, t)| **t <= now).map(|(p, _)| *p).collect();
        for p in due {
            self.unpause.remove(&p);
            if self.paused(p) {
                self.emit(vec![Event::ProviderResumed { provider: p }]).await;
            }
        }
    }

    fn arm_unpause_timers(&mut self) {
        let now = self.now();
        for s in self.folder.providers() {
            if let longhaul_core::api::ProviderHealth::Paused { until: Some(until), .. } = s.health {
                let wait = Duration::from_millis(u64::try_from(until - now).unwrap_or(0));
                self.unpause.insert(s.provider, Instant::now() + wait);
            }
        }
    }
}

enum Pick {
    Started,
    Changed,
    Waiting,
    Nothing,
}

enum RoStart {
    Started,
    Wait,
    Dropped,
}

/// Words that mark a task as UI work, matched as whole words in its title and spec.
const UI_WORDS: &[&str] = &[
    "ui", "ux", "screen", "screens", "page", "pages", "component", "components", "layout", "css", "html", "svelte", "tsx", "jsx", "button", "buttons", "modal", "dialog",
    "form", "styling", "frontend", "view", "views", "sidebar", "navbar", "theme",
];

/// True when the task is UI work: its check is a screenshot panel, its title carries a `[ui]` tag, or its title or
/// spec names UI work (a screen, a page, a component, a `.svelte` file, ...).
pub(crate) fn is_ui_work(ob: &Obligation) -> bool {
    if matches!(ob.oracle.kind, OracleKind::PanelRubric { .. }) {
        return true;
    }
    let text = format!("{} {}", ob.title, ob.spec).to_lowercase();
    if text.contains("[ui]") || text.contains("(ui)") {
        return true;
    }
    text.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| UI_WORDS.contains(&w))
}

/// The repository's own test command, found from its files: a real `scripts.test` in `package.json`
/// (`npm test`), `Cargo.toml` (`cargo test`), `go.mod` (`go test ./...`), pytest settings (`python -m pytest`), or a
/// `test:` target in a `Makefile` (`make test`). `None` when there is none.
pub(crate) fn detect_test_command(repo: &std::path::Path) -> Option<String> {
    let read = |name: &str| std::fs::read_to_string(repo.join(name)).ok();
    if let Some(pkg) = read("package.json")
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(&pkg)
        && let Some(t) = v.get("scripts").and_then(|s| s.get("test")).and_then(|t| t.as_str())
        && !t.trim().is_empty()
        && !t.contains("no test specified")
    {
        return Some("npm test".into());
    }
    if repo.join("Cargo.toml").is_file() {
        return Some("cargo test".into());
    }
    if repo.join("go.mod").is_file() {
        return Some("go test ./...".into());
    }
    let pytest = repo.join("pytest.ini").is_file()
        || read("pyproject.toml").is_some_and(|t| t.contains("[tool.pytest"))
        || read("setup.cfg").is_some_and(|t| t.contains("[tool:pytest]"));
    if pytest {
        return Some("python -m pytest".into());
    }
    if read("Makefile").is_some_and(|m| m.lines().any(|l| l.starts_with("test:"))) {
        return Some("make test".into());
    }
    None
}

async fn sleep_until_opt(t: Option<Instant>) {
    match t {
        Some(t) => tokio::time::sleep_until(t).await,
        None => std::future::pending().await,
    }
}
