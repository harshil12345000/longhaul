//! The kernel's public surface: commands in, projections and events out. The desktop app forwards these
//! over Tauri channels; the CLI and the tests call them directly.
//!
//! A [`RunView`] is a pure fold over the ledger (see `view::fold`, owned by the ledger module). The UI
//! never mutates it; it sends [`Command`]s, and every command that changes state becomes ledger events.

use crate::ids::*;
use crate::model::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RunStatus {
    /// Created, no plan yet.
    Draft,
    /// A plan exists and waits for the owner to approve its oracles (DESIGN 19.1 C-1 item 5).
    PlanReview,
    Ready,
    Running,
    Paused,
    Stopped,
    Finished,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RunSummary {
    pub run: RunId,
    pub goal: String,
    pub status: RunStatus,
    pub repo_path: String,
    pub branch: String,
    pub base_commit: String,
    /// Last green commit on the run branch.
    pub head_commit: String,
    pub created: Ms,
    pub started: Option<Ms>,
    pub updated: Ms,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ObligationView {
    pub obligation: Obligation,
    pub children: Vec<Oid>,
    pub attempts_used: u32,
    pub last_episode: Option<Eid>,
    pub last_failure: Option<String>,
    pub discharged_commit: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EpisodeState {
    Queued,
    Running,
    /// The oracle is running on the result.
    Checking,
    Retiring,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EpisodeView {
    pub eid: Eid,
    pub oid: Oid,
    pub role: Role,
    pub model: ModelSpec,
    pub attempt: u32,
    pub state: EpisodeState,
    pub exit: Option<ExitClass>,
    pub started: Option<Ms>,
    pub ended: Option<Ms>,
    pub usage: Usage,
    /// The last few coarse progress labels.
    pub progress: Vec<String>,
    pub summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClaimStatus {
    pub claim: Claim,
    pub outcome: Option<Attestation>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ThreadView {
    pub thread: Tid,
    pub oid: Option<Oid>,
    pub messages: Vec<Envelope>,
    pub claims: Vec<ClaimStatus>,
    /// Rounds used out of the cap.
    pub rounds_used: u32,
    pub rounds_max: u32,
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderHealth {
    Ready,
    Paused { until: Option<Ms>, reason: String },
    NeedsLogin,
    Missing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderState {
    pub provider: ProviderKind,
    pub health: ProviderHealth,
    pub version: Option<String>,
    pub quota: Vec<QuotaSample>,
}

/// The worst case the run can cost, printed before the owner approves the plan (DESIGN 19.1 C-5).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Bound {
    pub episodes: u32,
    pub tokens: u64,
    pub wall_minutes: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SteerEntry {
    pub seq: u64,
    pub ts: Ms,
    pub trigger: Option<SteerTrigger>,
    pub proposal: SteerProposal,
    pub verdict: SteerVerdict,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RunView {
    pub summary: RunSummary,
    pub config: Option<RunConfig>,
    pub obligations: Vec<ObligationView>,
    /// Newest last. The kernel keeps the most recent 300.
    pub episodes: Vec<EpisodeView>,
    pub threads: Vec<ThreadView>,
    pub cards: Vec<ReviewCard>,
    pub knobs: Vec<Knob>,
    pub steering: Vec<SteerEntry>,
    pub fuel: Option<Fuel>,
    pub bound: Option<Bound>,
    pub violations: u32,
    pub last_seq: u64,
    /// A planner's plan waiting for the owner: every check command as text, and what "Test checks" found. `None`
    /// when no model written plan waits (an owner plan is admitted at once). Older callers leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pending_plan: Option<PendingPlan>,
}

/// `Ext` kind: a planner's drafts, waiting for the owner (none of their checks has run). An empty list means the
/// pending drafts were used. Data: `{ "eid": Eid, "drafts": [ObligationDraft] }`.
pub const EXT_PLAN_DRAFTS: &str = "kernel.drafts";
/// `Ext` kind: the owner tested the pending plan's checks on the base commit. Data: [`CheckTestsExt`].
pub const EXT_CHECK_TESTS: &str = "kernel.check_tests";
/// `Ext` kind: the owner waived (or un-waived) testing one pending check. Data: [`CheckWaiveExt`].
pub const EXT_CHECK_WAIVED: &str = "kernel.check_waived";

/// What testing one check on the base commit found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CheckVerdict {
    /// Fails now, as it should: red on the base commit, twice the same, pins hashed.
    FailsNow,
    /// Already passes, so passing it later proves nothing: not a real check.
    AlreadyPasses,
    /// The check could not be used: the command could not run, it was flaky, a pin is missing, it changed files.
    Broken,
}

/// One check of a pending plan, as the plan card shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CheckTest {
    /// The draft's key.
    pub key: String,
    pub title: String,
    /// The command exactly as the planner wrote it; `None` when a person or a panel decides.
    pub command: Option<String>,
    pub pinned: Vec<String>,
    /// `None` until the owner presses "Test checks" (and for checks that are not commands).
    pub verdict: Option<CheckVerdict>,
    /// Plain words: why it is broken or not a real check, or the first line of the failure.
    pub reason: String,
    pub exit_code: Option<i32>,
    /// The tail of the first run's output (redacted and capped like every check run).
    pub output: String,
    /// The owner chose to approve without this check being tested; approval still runs it before admitting it.
    pub waived: bool,
}

/// A planner's plan waiting for the owner's "Test checks" and approval.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PendingPlan {
    /// The planner episode that wrote it.
    pub author: Eid,
    /// The ledger record that holds the drafts; tests and waivers name it, so a newer plan starts untested.
    pub drafts_seq: u64,
    pub drafts: Vec<ObligationDraft>,
    /// One per draft, in draft order.
    pub checks: Vec<CheckTest>,
    /// Every command check was tested and fails now, or is waived: approval is allowed.
    pub approvable: bool,
}

impl PendingPlan {
    /// The command checks that block approval: not tested red and not waived.
    pub fn blocking(&self) -> Vec<&CheckTest> {
        self.checks.iter().filter(|c| c.command.is_some() && !c.waived && c.verdict != Some(CheckVerdict::FailsNow)).collect()
    }
}

/// Data of an [`EXT_CHECK_TESTS`] record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CheckTestsExt {
    pub drafts_seq: u64,
    pub results: Vec<CheckTest>,
}

/// Data of an [`EXT_CHECK_WAIVED`] record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CheckWaiveExt {
    pub drafts_seq: u64,
    pub key: String,
    pub waived: bool,
}

/// Owner commands. Each one that changes state becomes ledger events.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Command {
    CreateRun {
        goal: String,
        repo_path: String,
        caps: Option<Caps>,
        routing: Option<Routing>,
        /// What the chat already settled (the last Plan turn and a short summary), so the goal is never explained
        /// twice. Given to the planner, cut to about 2k tokens. Optional: older callers leave it out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        context: Option<String>,
        /// The chat this run was started from, so a reopened chat finds its job (`run_for_chat`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        origin_chat: Option<String>,
    },
    /// Owner supplied plan (or a planner episode produced it and the owner edited it).
    SubmitPlan { run: RunId, drafts: Vec<ObligationDraft> },
    /// Ask a planner episode to draft the plan from the goal.
    DraftPlan { run: RunId },
    /// The plan gate: the owner approves the oracles.
    ApprovePlan { run: RunId },
    Start { run: RunId },
    Pause { run: RunId, reason: String },
    Resume { run: RunId },
    Stop { run: RunId, reason: String },
    ResolveCard { run: RunId, card: CardId, verdict: CardVerdict },
    /// Free note for the next navigator or builder, from the owner.
    Steer { run: RunId, note: String },
    /// Budgets can only be tightened while a run is live.
    TightenCaps { run: RunId, caps: Caps },
    SetKnob { run: RunId, knob: Knob },
    /// Retry a parked obligation (spends a reopen) or park a live one.
    Retry { run: RunId, oid: Oid },
    Park { run: RunId, oid: Oid, question: String },
    /// Go back to an earlier checkpoint of the run branch (git revert, never a reset, never touches main).
    /// The run stays paused afterwards so the owner decides what happens next.
    Rewind { run: RunId, to_commit: String, reason: String },
}

/// What the kernel pushes to the UI.
#[allow(clippy::large_enum_variant)] // a whole RunView is the point of the View variant
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum KernelEvent {
    /// A new ledger record (for the live log).
    Record { record: Record },
    /// A fresh projection, coalesced to at most 10 per second.
    View { view: RunView },
    Providers { providers: Vec<ProviderState> },
    /// A command failed (a refused plan, a bad state).
    Refused { command: String, reason: String },
}
