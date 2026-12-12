//! The projection: a [`RunView`] is a pure fold over a run's records.
//!
//! - [`Folder::new`], [`Folder::apply`], [`Folder::view`]: incremental fold, one record at a time.
//! - [`fold`]: fold a whole slice. `fold(&r[..n])` equals a `Folder` after `n` applies.
//! - [`apply_summary`] / [`empty_summary`]: the [`RunSummary`] part alone; the ledger keeps it in its run
//!   index so listing runs never folds.
//! - Side state that `RunView` has no field for yet: [`Folder::ext`] (module private `Ext` events, for a
//!   generic list in the UI), [`Folder::providers`] (health and quota), [`Folder::notes`] and
//!   [`Folder::rejected_oracles`].
//!
//! Rules: an obligation's status follows `Status` events only; `PlanAdmitted` inserts obligations and
//! recomputes children from `parent`; an episode keeps its last [`PROGRESS_KEEP`] progress labels; the view
//! keeps the newest [`MAX_EPISODES`] episodes; threads come from `Message` and `Attested` with a cap of
//! [`ROUNDS_MAX`] rounds; `fuel` is the latest `BudgetCharged`; `bound` comes from `RunConfig.caps`.

use std::collections::{HashMap, VecDeque};

use longhaul_core::api::*;
use longhaul_core::ids::*;
use longhaul_core::model::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

/// Episodes kept in the view (newest last).
pub const MAX_EPISODES: usize = 300;
/// Progress labels kept per episode.
pub const PROGRESS_KEEP: usize = 5;
/// Rounds a thread may use before it closes.
pub const ROUNDS_MAX: u32 = 3;
/// Characters of oracle output kept as an obligation's `last_failure`.
const FAILURE_CHARS: usize = 200;

/// A module private event, kept so the UI can list unknown kinds generically.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtEntry {
    pub seq: u64,
    pub ts: Ms,
    pub kind: String,
    pub data: Json,
}

/// A free text note from the ledger.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoteEntry {
    pub seq: u64,
    pub ts: Ms,
    pub text: String,
}

/// A summary with nothing in it: the state before `RunCreated`.
pub fn empty_summary() -> RunSummary {
    RunSummary {
        run: RunId::new(""),
        goal: String::new(),
        status: RunStatus::Draft,
        repo_path: String::new(),
        branch: String::new(),
        base_commit: String::new(),
        head_commit: String::new(),
        created: 0,
        started: None,
        updated: 0,
    }
}

/// Advance a [`RunSummary`] by one record: lifecycle status, head commit and timestamps.
pub fn apply_summary(s: &mut RunSummary, r: &Record) {
    match &r.event {
        Event::RunCreated { run, config } => {
            s.run = run.clone();
            s.goal = config.goal.clone();
            s.repo_path = config.repo_path.clone();
            s.branch = config.branch.clone();
            s.base_commit = config.base_commit.clone();
            s.head_commit = config.base_commit.clone();
            s.status = RunStatus::Draft;
            s.created = r.ts;
            s.started = None;
        }
        Event::PlanAdmitted { .. } if s.status == RunStatus::Draft => s.status = RunStatus::PlanReview,
        Event::PlanApproved { .. } if matches!(s.status, RunStatus::Draft | RunStatus::PlanReview) => {
            s.status = RunStatus::Ready;
        }
        Event::RunStarted => {
            s.status = RunStatus::Running;
            s.started.get_or_insert(r.ts);
        }
        Event::RunPaused { .. } => s.status = RunStatus::Paused,
        Event::RunResumed => s.status = RunStatus::Running,
        Event::RunStopped { .. } => s.status = RunStatus::Stopped,
        Event::RunFinished { .. } => s.status = RunStatus::Finished,
        Event::RetireCommit { commit, .. } => s.head_commit = commit.clone(),
        Event::RetireRestore { to_commit, .. } => s.head_commit = to_commit.clone(),
        _ => {}
    }
    s.updated = r.ts;
}

/// Incremental fold state. Clone it to checkpoint (replay does).
#[derive(Clone, Debug)]
pub struct Folder {
    summary: RunSummary,
    config: Option<RunConfig>,
    bound: Option<Bound>,
    obligations: Vec<ObligationView>,
    ob_index: HashMap<Oid, usize>,
    episodes: VecDeque<EpisodeView>,
    threads: Vec<ThreadView>,
    thread_index: HashMap<Tid, usize>,
    /// Claim id to (thread, claim) position.
    claim_index: HashMap<Cid, (usize, usize)>,
    /// Attestations that arrived before their claim.
    pending: HashMap<Cid, Attestation>,
    cards: Vec<ReviewCard>,
    knobs: Vec<Knob>,
    steering: Vec<SteerEntry>,
    fuel: Option<Fuel>,
    violations: u32,
    last_seq: u64,
    providers: Vec<ProviderState>,
    ext: Vec<ExtEntry>,
    notes: Vec<NoteEntry>,
    rejected: Vec<(String, String)>,
    pending_plan: Option<PendingPlan>,
}

impl Default for Folder {
    fn default() -> Self {
        Self::new()
    }
}

/// Fold `records` from nothing.
pub fn fold(records: &[Record]) -> RunView {
    let mut f = Folder::new();
    for r in records {
        f.apply(r);
    }
    f.view()
}

/// A draft's check as the plan card shows it before "Test checks".
fn untested(d: &ObligationDraft) -> CheckTest {
    let command = match &d.oracle {
        OracleKind::Command { cmd, .. } => Some(cmd.clone()),
        OracleKind::PanelRubric { .. } | OracleKind::Human { .. } => None,
    };
    let reason = if command.is_some() { "Not tested yet." } else { "Decided by a person or a panel; nothing runs." };
    CheckTest {
        key: d.key.clone(),
        title: d.title.clone(),
        command,
        pinned: d.pinned_paths.clone(),
        verdict: None,
        reason: reason.into(),
        exit_code: None,
        output: String::new(),
        waived: false,
    }
}

fn with_approvable(mut p: PendingPlan) -> PendingPlan {
    p.approvable = p.blocking().is_empty();
    p
}

fn first_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(line.chars().take(FAILURE_CHARS).collect())
}

impl Folder {
    /// The state before any record.
    pub fn new() -> Self {
        Folder {
            summary: empty_summary(),
            config: None,
            bound: None,
            obligations: Vec::new(),
            ob_index: HashMap::new(),
            episodes: VecDeque::new(),
            threads: Vec::new(),
            thread_index: HashMap::new(),
            claim_index: HashMap::new(),
            pending: HashMap::new(),
            cards: Vec::new(),
            knobs: Vec::new(),
            steering: Vec::new(),
            fuel: None,
            violations: 0,
            last_seq: 0,
            providers: Vec::new(),
            ext: Vec::new(),
            notes: Vec::new(),
            rejected: Vec::new(),
            pending_plan: None,
        }
    }

    /// The projection as of the last applied record.
    pub fn view(&self) -> RunView {
        RunView {
            summary: self.summary.clone(),
            config: self.config.clone(),
            obligations: self.obligations.clone(),
            episodes: self.episodes.iter().cloned().collect(),
            threads: self.threads.clone(),
            cards: self.cards.clone(),
            knobs: self.knobs.clone(),
            steering: self.steering.clone(),
            fuel: self.fuel,
            bound: self.bound,
            violations: self.violations,
            last_seq: self.last_seq,
            pending_plan: self.pending_plan.clone(),
        }
    }

    /// `Ext` events in ledger order.
    pub fn ext(&self) -> &[ExtEntry] {
        &self.ext
    }

    /// Provider health and the latest quota sample per window, for every provider the ledger mentions.
    pub fn providers(&self) -> &[ProviderState] {
        &self.providers
    }

    /// `Note` events in ledger order.
    pub fn notes(&self) -> &[NoteEntry] {
        &self.notes
    }

    /// Oracles refused at admission: (draft key, reason).
    pub fn rejected_oracles(&self) -> &[(String, String)] {
        &self.rejected
    }

    fn ob_mut(&mut self, oid: &Oid) -> Option<&mut ObligationView> {
        let i = *self.ob_index.get(oid)?;
        self.obligations.get_mut(i)
    }

    fn episode_mut(&mut self, eid: &Eid) -> Option<&mut EpisodeView> {
        self.episodes.iter_mut().rev().find(|e| &e.eid == eid)
    }

    fn episode_oid(&self, eid: &Eid) -> Option<Oid> {
        self.episodes.iter().rev().find(|e| &e.eid == eid).map(|e| e.oid.clone())
    }

    fn party_oid(&self, p: &Party) -> Option<Oid> {
        match p {
            Party::RoleAt { oid, .. } | Party::Obligation { oid } => Some(oid.clone()),
            Party::Episode { eid } => self.episode_oid(eid),
            Party::Human | Party::Kernel => None,
        }
    }

    fn provider_mut(&mut self, provider: ProviderKind) -> &mut ProviderState {
        let i = match self.providers.iter().position(|p| p.provider == provider) {
            Some(i) => i,
            None => {
                self.providers.push(ProviderState { provider, health: ProviderHealth::Ready, version: None, quota: Vec::new() });
                self.providers.len() - 1
            }
        };
        &mut self.providers[i]
    }

    fn rebuild_children(&mut self) {
        for o in &mut self.obligations {
            o.children.clear();
        }
        for i in 0..self.obligations.len() {
            let child = self.obligations[i].obligation.id.clone();
            let parent = self.obligations[i].obligation.parent.clone();
            if let Some(p) = parent.and_then(|p| self.ob_index.get(&p).copied()) {
                self.obligations[p].children.push(child);
            }
        }
    }

    fn admit(&mut self, obligations: &[Obligation]) {
        for ob in obligations {
            match self.ob_index.get(&ob.id) {
                Some(&i) => self.obligations[i].obligation = ob.clone(),
                None => {
                    self.ob_index.insert(ob.id.clone(), self.obligations.len());
                    self.obligations.push(ObligationView {
                        obligation: ob.clone(),
                        children: Vec::new(),
                        attempts_used: 0,
                        last_episode: None,
                        last_failure: None,
                        discharged_commit: None,
                    });
                }
            }
        }
        self.rebuild_children();
    }

    fn message(&mut self, env: &Envelope) {
        let oid = self.party_oid(&env.to).or_else(|| self.party_oid(&env.from));
        let ti = match self.thread_index.get(&env.thread) {
            Some(&i) => i,
            None => {
                self.thread_index.insert(env.thread.clone(), self.threads.len());
                self.threads.push(ThreadView {
                    thread: env.thread.clone(),
                    oid: None,
                    messages: Vec::new(),
                    claims: Vec::new(),
                    rounds_used: 0,
                    rounds_max: ROUNDS_MAX,
                    open: true,
                });
                self.threads.len() - 1
            }
        };
        for claim in &env.claims {
            if self.claim_index.contains_key(&claim.cid) {
                continue;
            }
            let t = &mut self.threads[ti];
            let outcome = self.pending.remove(&claim.cid);
            self.claim_index.insert(claim.cid.clone(), (ti, t.claims.len()));
            t.claims.push(ClaimStatus { claim: claim.clone(), outcome });
        }
        let t = &mut self.threads[ti];
        if t.oid.is_none() {
            t.oid = oid;
        }
        t.messages.push(env.clone());
        t.rounds_used = t.rounds_used.max(env.round);
        t.open = t.rounds_used < t.rounds_max;
    }

    /// The pending plan's side of an `Ext` record: new drafts (every check untested), test results and waivers for
    /// those drafts. Results for older drafts are ignored, so a new plan always starts untested.
    fn plan_ext(&mut self, seq: u64, kind: &str, data: &Json) {
        #[derive(Deserialize)]
        struct Drafts {
            eid: Eid,
            drafts: Vec<ObligationDraft>,
        }
        match kind {
            EXT_PLAN_DRAFTS => {
                self.pending_plan = match serde_json::from_value::<Drafts>(data.clone()) {
                    Ok(d) if !d.drafts.is_empty() => {
                        let checks = d.drafts.iter().map(untested).collect();
                        Some(with_approvable(PendingPlan { author: d.eid, drafts_seq: seq, drafts: d.drafts, checks, approvable: false }))
                    }
                    _ => None,
                };
            }
            EXT_CHECK_TESTS => {
                let (Some(p), Ok(t)) = (self.pending_plan.as_mut(), serde_json::from_value::<CheckTestsExt>(data.clone())) else { return };
                if t.drafts_seq != p.drafts_seq {
                    return;
                }
                for res in t.results {
                    if let Some(c) = p.checks.iter_mut().find(|c| c.key == res.key) {
                        let waived = c.waived;
                        *c = CheckTest { waived, ..res };
                    }
                }
                *p = with_approvable(p.clone());
            }
            EXT_CHECK_WAIVED => {
                let (Some(p), Ok(w)) = (self.pending_plan.as_mut(), serde_json::from_value::<CheckWaiveExt>(data.clone())) else { return };
                if w.drafts_seq != p.drafts_seq {
                    return;
                }
                if let Some(c) = p.checks.iter_mut().find(|c| c.key == w.key) {
                    c.waived = w.waived;
                }
                *p = with_approvable(p.clone());
            }
            _ => {}
        }
    }

    /// Advance by one record. Every [`Event`] variant is handled; the match has no catch all.
    pub fn apply(&mut self, r: &Record) {
        apply_summary(&mut self.summary, r);
        self.last_seq = r.seq;
        match &r.event {
            Event::RunCreated { config, .. } => {
                self.bound = Some(Bound {
                    episodes: config.caps.max_episodes,
                    tokens: config.caps.max_tokens,
                    wall_minutes: config.caps.max_wall_minutes,
                });
                self.config = Some(config.clone());
            }
            Event::PlanAdmitted { obligations } => self.admit(obligations),
            Event::OracleRejected { key, reason } => self.rejected.push((key.clone(), reason.clone())),
            Event::PlanApproved { .. } => self.pending_plan = None,
            Event::RunStarted
            | Event::RunPaused { .. }
            | Event::RunResumed
            | Event::RunStopped { .. }
            | Event::RunFinished { .. } => {}

            Event::EpisodePlanned { eid, oid, role, model, attempt, .. } => {
                self.episodes.push_back(EpisodeView {
                    eid: eid.clone(),
                    oid: oid.clone(),
                    role: *role,
                    model: model.clone(),
                    attempt: *attempt,
                    state: EpisodeState::Queued,
                    exit: None,
                    started: None,
                    ended: None,
                    usage: Usage::default(),
                    progress: Vec::new(),
                    summary: None,
                });
                while self.episodes.len() > MAX_EPISODES {
                    self.episodes.pop_front();
                }
                if let Some(o) = self.ob_mut(oid) {
                    o.last_episode = Some(eid.clone());
                }
            }
            Event::EpisodeStarted { eid, session } => {
                let oid = self.episode_mut(eid).map(|e| {
                    e.state = EpisodeState::Running;
                    e.started = Some(r.ts);
                    e.oid.clone()
                });
                if let (Some(oid), Some(session)) = (oid, session)
                    && let Some(o) = self.ob_mut(&oid)
                {
                    o.obligation.session = Some(session.clone());
                }
            }
            Event::EpisodeProgress { eid, label, .. } => {
                if let Some(e) = self.episode_mut(eid) {
                    e.progress.push(label.clone());
                    if e.progress.len() > PROGRESS_KEEP {
                        let extra = e.progress.len() - PROGRESS_KEEP;
                        e.progress.drain(..extra);
                    }
                }
            }
            Event::EpisodeEnded { eid, exit, result, usage } => {
                let oid = self.episode_mut(eid).map(|e| {
                    e.state = EpisodeState::Ended;
                    e.exit = Some(exit.clone());
                    e.ended = Some(r.ts);
                    e.usage = usage.clone();
                    e.summary = result.as_ref().map(|res| res.summary.clone());
                    e.oid.clone()
                });
                let failure = match exit {
                    ExitClass::Timeout => Some("The episode ran out of time.".to_string()),
                    ExitClass::Violation { detail } => Some(detail.clone()),
                    _ => None,
                };
                if let Some(o) = oid.and_then(|oid| self.ob_mut(&oid)) {
                    if let Some(res) = result.as_ref().filter(|res| !res.notes_for_next.is_empty()) {
                        o.obligation.notes_for_next = res.notes_for_next.iter().take(5).cloned().collect();
                    }
                    if failure.is_some() {
                        o.last_failure = failure;
                    }
                }
            }

            Event::OracleRun { oid, phase, exit_code, output, .. } => {
                if *phase != OraclePhase::Admission && *exit_code != Some(0) {
                    let why = first_line(output).unwrap_or_else(|| match exit_code {
                        Some(code) => format!("The check failed with exit code {code}."),
                        None => "The check did not finish.".to_string(),
                    });
                    if let Some(o) = self.ob_mut(oid) {
                        o.last_failure = Some(why);
                    }
                }
            }
            Event::RetireCommit { oid, commit, .. } => {
                if let Some(o) = self.ob_mut(oid) {
                    o.discharged_commit = Some(commit.clone());
                    o.last_failure = None;
                }
            }
            Event::RetireRestore { oid, reason, .. } => {
                if let Some(o) = self.ob_mut(oid) {
                    o.discharged_commit = None;
                    o.last_failure = Some(reason.clone());
                }
            }
            Event::Status { oid, status } => {
                if let Some(o) = self.ob_mut(oid) {
                    o.obligation.status = *status;
                }
            }
            Event::BudgetCharged { oid, charge, budget_left, fuel_left } => {
                self.fuel = Some(*fuel_left);
                if let Some(o) = oid.as_ref().and_then(|oid| self.ob_mut(oid)) {
                    if let Some(b) = budget_left {
                        o.obligation.budget = *b;
                    }
                    if *charge == Charge::Attempt {
                        o.attempts_used += 1;
                    }
                }
            }

            Event::Message { envelope } => self.message(envelope),
            Event::Attested { cid, outcome, .. } => match self.claim_index.get(cid) {
                Some(&(t, c)) => self.threads[t].claims[c].outcome = Some(*outcome),
                None => {
                    self.pending.insert(cid.clone(), *outcome);
                }
            },
            Event::Steered { trigger, proposal, verdict, .. } => self.steering.push(SteerEntry {
                seq: r.seq,
                ts: r.ts,
                trigger: trigger.clone(),
                proposal: proposal.clone(),
                verdict: verdict.clone(),
            }),

            Event::Quota { sample } => {
                let p = self.provider_mut(sample.provider);
                match p.quota.iter_mut().find(|q| q.window == sample.window) {
                    Some(q) => *q = sample.clone(),
                    None => p.quota.push(sample.clone()),
                }
            }
            Event::ProviderPaused { provider, until, reason } => {
                self.provider_mut(*provider).health = ProviderHealth::Paused { until: *until, reason: reason.clone() };
            }
            Event::ProviderResumed { provider } => self.provider_mut(*provider).health = ProviderHealth::Ready,

            Event::CardCreated { card } => match self.cards.iter_mut().find(|c| c.id == card.id) {
                Some(c) => *c = card.clone(),
                None => self.cards.push(card.clone()),
            },
            Event::CardResolved { card, .. } => self.cards.retain(|c| &c.id != card),
            Event::KnobSet { knob } => match self.knobs.iter_mut().find(|k| k.id == knob.id) {
                Some(k) => *k = knob.clone(),
                None => self.knobs.push(knob.clone()),
            },

            Event::Violation { .. } => self.violations += 1,
            Event::Note { text } => self.notes.push(NoteEntry { seq: r.seq, ts: r.ts, text: text.clone() }),
            Event::Ext { kind, data } => {
                self.plan_ext(r.seq, kind, data);
                self.ext.push(ExtEntry { seq: r.seq, ts: r.ts, kind: kind.clone(), data: data.clone() });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_line_skips_blank_lines_and_truncates() {
        assert_eq!(first_line("\n  \n  boom  \nx").as_deref(), Some("boom"));
        assert_eq!(first_line(""), None);
        assert_eq!(first_line(&"x".repeat(500)).map(|s| s.len()), Some(FAILURE_CHARS));
    }

    #[test]
    fn plan_approved_does_not_rewind_a_running_run() {
        let mut s = empty_summary();
        let rec = |event| Record { seq: 0, ts: 1, prev: String::new(), event, hash: String::new() };
        apply_summary(&mut s, &rec(Event::RunStarted));
        apply_summary(&mut s, &rec(Event::PlanApproved { by: Actor::Owner }));
        apply_summary(&mut s, &rec(Event::PlanAdmitted { obligations: vec![] }));
        assert_eq!(s.status, RunStatus::Running);
    }
}
