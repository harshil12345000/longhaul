//! The shared model: obligations, oracles, episodes, messages, steering, review cards, quota and the
//! ledger event enum. Every kernel module and the UI speak these types. TypeScript bindings are generated
//! from them by ts-rs (`cargo test -p longhaul-core` writes `app/src/lib/ipc/gen/`).
//!
//! A module-private payload goes through [`Event::Ext`] instead of a new core variant.
//!
//! See DESIGN.md section 19 for why the shapes are what they are.

use crate::ids::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use ts_rs::TS;

/// Epoch milliseconds.
pub type Ms = i64;

// ---------------------------------------------------------------------------------------------
// Providers, roles, routing
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderKind {
    Claude,
    Codex,
    /// A scripted fake used in tests and in the replay demo.
    Mock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelSpec {
    pub provider: ProviderKind,
    /// Alias or full model id, passed through to the CLI (`opus`, `sonnet`, `haiku`, `fable`, a codex model).
    pub model: String,
    pub effort: Option<Effort>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Role {
    Planner,
    Builder,
    /// Read only. Must return a failing test or concede.
    Reviewer,
    /// Read only. Part of the defect panel (2 families x 2 orders, unanimous).
    Judge,
    Navigator,
    Critic,
    Researcher,
}

impl Role {
    /// Roles that must never change the checkout. The kernel hashes the whole tree around them.
    pub fn read_only(self) -> bool {
        !matches!(self, Role::Builder)
    }
}

/// Static routing ladder per role: first entry is the default, later entries are escalations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Routing {
    pub planner: Vec<ModelSpec>,
    pub builder: Vec<ModelSpec>,
    pub reviewer: Vec<ModelSpec>,
    pub judge: Vec<ModelSpec>,
    pub navigator: Vec<ModelSpec>,
    pub critic: Vec<ModelSpec>,
}

// ---------------------------------------------------------------------------------------------
// Oracles
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Tier {
    /// Tests, typecheck, build.
    T0,
    /// Invariants that need no reference (contrast, overflow, token conformance). Still commands.
    T1,
    /// Panel of judges used only to reject defects and large regressions.
    T3,
    /// The owner.
    T4,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PinnedFile {
    /// Repository relative path with forward slashes.
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum OracleKind {
    /// Exit code 0 means true. Only oracles admitted by the kernel are ever shell commands.
    Command { cmd: String, cwd: Option<String>, timeout_s: u32 },
    /// Blind panel on screenshots at the given viewport widths.
    PanelRubric { rubric: String, viewports: Vec<u32> },
    /// A question for the owner.
    Human { prompt: String },
}

/// Evidence that an oracle is allowed to judge (DESIGN 19.1 C-1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Admission {
    /// Failed on the base commit. A check that already passes discharges nothing.
    pub red_on_base: bool,
    /// Gave the same answer twice.
    pub stable: bool,
    /// The episode that wrote it. Never the one that builds against it.
    pub author: Option<Eid>,
    pub base_commit: String,
    pub at: Ms,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Oracle {
    pub id: OracleId,
    pub tier: Tier,
    pub kind: OracleKind,
    /// Files the oracle depends on. A changeset that touches one is rejected.
    pub pinned: Vec<PinnedFile>,
    /// None until the kernel has admitted it.
    pub admission: Option<Admission>,
    /// Builders never see a held-out oracle.
    pub held_out: bool,
}

// ---------------------------------------------------------------------------------------------
// Obligations
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Risk {
    Low,
    Med,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ObStatus {
    /// Waiting for its dependencies or a slot.
    Open,
    /// An episode is working on it.
    Active,
    /// A hard oracle passed and the work is committed.
    Discharged,
    /// Soft work retired, waiting for the owner. Revocable.
    Provisional,
    /// The owner accepted it. Strongest evidence.
    Accepted,
    /// Needs a person or ran out of budget. Reported, never silent.
    Parked,
    /// An assumption it stood on changed. Deferred in v1; the status exists for the UI.
    Stale,
    /// Depends on something parked.
    Blocked,
}

/// Per obligation budget. Lexicographic, most significant first (DESIGN 19.1 C-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Budget {
    pub reopens_left: u32,
    pub escalations_left: u32,
    pub attempts_left: u32,
}

/// Run level budget, printed before the run starts and never loosened during it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Fuel {
    pub episodes_left: u32,
    pub tokens_left: u64,
    /// Spent by navigator proposals that add work.
    pub steer_fuel: u32,
    /// Milliseconds until the wall clock cap, if one is set.
    pub wall_ms_left: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Obligation {
    pub id: Oid,
    pub parent: Option<Oid>,
    pub title: String,
    /// What must become true, in words.
    pub spec: String,
    pub deps: Vec<Oid>,
    /// Refinement depth left. Children get rank - 1.
    pub rank: u8,
    pub risk: Risk,
    pub oracle: Oracle,
    /// Which role normally works on it.
    pub role: Role,
    pub status: ObStatus,
    pub budget: Budget,
    /// Claude session id kept across attempts (resumable), if any.
    pub session: Option<String>,
    /// At most five lines, written by the previous attempt (DESIGN 19.1 C-10).
    pub notes_for_next: Vec<String>,
    /// Higher goes first among ready obligations (critical path weight, set by the planner or a navigator).
    pub weight: f64,
}

/// What a planner or a navigator proposes. The kernel turns it into an [`Obligation`] after admission.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ObligationDraft {
    /// Draft-local id, rewritten to a real [`Oid`] on admission. `deps` refer to these.
    pub key: String,
    pub parent: Option<String>,
    pub title: String,
    pub spec: String,
    pub deps: Vec<String>,
    pub risk: Risk,
    pub role: Role,
    pub oracle: OracleKind,
    pub tier: Tier,
    /// Repository files the oracle depends on (hashed at admission).
    pub pinned_paths: Vec<String>,
    pub held_out: bool,
    pub weight: f64,
}

// ---------------------------------------------------------------------------------------------
// Run configuration
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Caps {
    pub max_episodes: u32,
    pub max_tokens: u64,
    pub max_wall_minutes: Option<u32>,
    pub max_steer_fuel: u32,
    pub attempts_per_obligation: u32,
    pub escalations_per_obligation: u32,
    pub reopens_per_obligation: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RunConfig {
    pub goal: String,
    pub repo_path: String,
    /// The run branch, `longhaul/<run>`.
    pub branch: String,
    pub base_commit: String,
    pub routing: Routing,
    pub caps: Caps,
    /// Bash command patterns builders may run, for example `cargo test*`. Everything else is denied.
    pub allowed_commands: Vec<String>,
    /// Extra regexes redacted from anything that reaches the ledger, blobs or the screen.
    pub redact: Vec<String>,
    pub keep_awake: bool,
}

// ---------------------------------------------------------------------------------------------
// Episodes
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cost_usd: Option<f64>,
}

/// How an episode ended. Only `Clean` can charge an obligation's attempts (DESIGN 19.1 C-4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ExitClass {
    /// The CLI returned a result. The oracle decides whether it worked.
    Clean,
    /// Login expired or missing. Pauses the provider.
    Auth,
    Network,
    /// A usage limit. `resets_at` is epoch seconds from the structured `rate_limit_event`.
    Limit { resets_at: Option<i64> },
    CliCrash { detail: String },
    /// The lease expired and the process tree was killed.
    Timeout,
    /// The episode broke a rule (touched a pinned file, wrote in a read only role, wrote outside scope).
    Violation { detail: String },
    Cancelled,
}

/// What a clean episode returns, parsed from its structured output.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EpisodeResult {
    pub summary: String,
    pub handoff: Option<Handoff>,
    pub messages: Vec<Envelope>,
    pub steer: Vec<SteerProposal>,
    /// At most five lines for the next attempt.
    pub notes_for_next: Vec<String>,
    /// A planner returns its plan here.
    pub plan: Option<Vec<ObligationDraft>>,
    /// Why the returned plan could not be used, in plain words (a missing field, a pin a task changes). Set
    /// instead of `plan`: a malformed plan is never dropped silently. Older ledgers have no such field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub plan_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Handoff {
    pub done: Vec<String>,
    pub not_done: Vec<String>,
    pub next_step: String,
    pub risks: Vec<String>,
    /// Blob hashes or file@hash references.
    pub refs: Vec<String>,
}

// ---------------------------------------------------------------------------------------------
// Parley: typed messages between roles, routed by the kernel
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MsgKind {
    Ask,
    Answer,
    Handoff,
    /// Must cite a claim and propose the test that would falsify it. Without a test it is only a note.
    Challenge,
    Steer,
    Claim,
    /// Emitted by the kernel only.
    Attest,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Party {
    Episode { eid: Eid },
    RoleAt { role: Role, oid: Oid },
    Obligation { oid: Oid },
    Human,
    Kernel,
}

/// The closed verifier set (DESIGN 19.1 C-2). A message can never carry a command for the kernel to run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Verifier {
    FileHashEquals { path: String, sha256: String },
    TextInFile { path: String, needle: String },
    ObligationCheck { oid: Oid },
    NamedTest { oid: Oid },
    /// Recorded and shown. Never placed in another episode's closure.
    Opinion,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Evidence {
    pub reference: String,
    pub locator: Option<String>,
    /// At most 200 characters. The kernel drops a quote that does not match its source.
    pub quote: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Claim {
    pub cid: Cid,
    pub proposition: String,
    pub evidence: Vec<Evidence>,
    pub verifier: Verifier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Attestation {
    Verified,
    Refuted,
    Unverifiable,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Envelope {
    pub mid: Mid,
    pub kind: MsgKind,
    pub from: Party,
    pub to: Party,
    pub thread: Tid,
    pub reply_to: Option<Mid>,
    /// Set by the kernel, never by a model.
    pub round: u32,
    /// Typed fields, at most 400 tokens. Prose only in a `note` field.
    pub body: Json,
    pub claims: Vec<Claim>,
    /// Blob hashes or file@hash references.
    pub refs: Vec<String>,
    pub ts: Ms,
}

// ---------------------------------------------------------------------------------------------
// Steering
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum SteerOp {
    /// Replace an obligation by children (each with an oracle). Spends rank.
    Split { oid: Oid, children: Vec<ObligationDraft> },
    Park { oid: Oid, question: String },
    Reweight { oid: Oid, weight: f64 },
    Note { oid: Oid, text: String },
    /// Add work of strictly lower rank than its parent. Spends steer fuel.
    Add { parent: Option<Oid>, draft: ObligationDraft },
    Drop { oid: Oid, reason: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SteerProposal {
    pub ops: Vec<SteerOp>,
    pub rationale: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum SteerVerdict {
    Applied,
    Rejected { reason: String },
}

/// Why a navigator or critic was scheduled (DESIGN 19.1 C-8).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum SteerTrigger {
    TwoParksInSubtree { parent: Oid },
    ParentCheckFailedAfterChildren { parent: Oid },
    HumanReject { oid: Oid },
    PanelSplit { oid: Oid },
    SameFailureOnSiblings { hash: String },
    Stalemate { thread: Tid },
    BoundExceedsQuota,
}

// ---------------------------------------------------------------------------------------------
// Review queue and the taste loop
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CardOption {
    pub id: String,
    pub label: String,
    /// Blob hashes of images (screenshots) for this option.
    pub images: Vec<String>,
    /// For a line search, the knob value this option stands for.
    pub value: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum CardKind {
    /// Accept or reject a provisional retire.
    Provisional { oid: Oid },
    /// Pick the best position along one knob.
    TasteLine { knob: KnobId },
    /// Pick the best copy variant.
    CopyPick { key: String },
    Question { oid: Option<Oid> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReviewCard {
    pub id: CardId,
    pub kind: CardKind,
    pub title: String,
    pub detail: String,
    pub options: Vec<CardOption>,
    /// Expected information per second of the owner's time. Higher first.
    pub priority: f64,
    pub created: Ms,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum CardVerdict {
    Accept,
    Reject { reason: String },
    /// Chose option `id`.
    Pick { option: String },
    /// "Neither, because".
    Neither { reason: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum KnobKind {
    Continuous,
    Ordinal { steps: u32 },
    Categorical { options: Vec<String> },
}

/// One typed style parameter, exposed as a CSS custom property.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Knob {
    pub id: KnobId,
    pub label: String,
    /// For example `--radius-base`.
    pub css_var: String,
    pub unit: String,
    pub kind: KnobKind,
    pub min: f64,
    pub max: f64,
    pub value: f64,
    /// The plausible range, narrowed by the owner's answers.
    pub range_lo: f64,
    pub range_hi: f64,
    /// How many times the owner has answered about this knob.
    pub answers: u32,
    /// Owner set importance in [0, 1], or inferred.
    pub importance: f64,
}

// ---------------------------------------------------------------------------------------------
// Quota
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum QuotaSource {
    /// Read from a structured provider event.
    Observed,
    /// Computed by the kernel. Always labelled as an estimate in the UI.
    Estimated,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QuotaSample {
    pub provider: ProviderKind,
    /// `five_hour`, `seven_day`, ... as the provider names it.
    pub window: String,
    /// 0..1 when the provider gives it.
    pub utilization: Option<f64>,
    /// Epoch seconds.
    pub resets_at: Option<i64>,
    /// `allowed`, `allowed_warning`, `rejected`, ...
    pub status: String,
    pub source: QuotaSource,
    pub at: Ms,
}

// ---------------------------------------------------------------------------------------------
// The ledger
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Actor {
    Owner,
    Kernel,
    Episode { eid: Eid },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum OraclePhase {
    /// Before the plan is approved: red on base, stable.
    Admission,
    /// On the episode's result, before retire.
    Candidate,
    /// All discharged oracles, after applying.
    Regression,
    HeldOut,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Charge {
    Attempt,
    Escalation,
    Reopen,
    Episode,
    SteerFuel { amount: u32 },
    Provider { provider: ProviderKind },
}

/// One ledger event. The ledger stores these in order; every projection is a fold over them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Event {
    RunCreated { run: RunId, config: RunConfig },
    /// A planner's draft after the kernel admitted its oracles. Obligations carry real ids.
    PlanAdmitted { obligations: Vec<Obligation> },
    OracleRejected { key: String, reason: String },
    PlanApproved { by: Actor },
    RunStarted,
    RunPaused { reason: String },
    RunResumed,
    RunStopped { reason: String },
    RunFinished { summary: String },

    EpisodePlanned { eid: Eid, oid: Oid, role: Role, model: ModelSpec, attempt: u32, lease_s: u32, closure: String },
    EpisodeStarted { eid: Eid, session: Option<String> },
    /// Coarse progress for the UI (a tool call, a file touched). Never per token.
    EpisodeProgress { eid: Eid, label: String, detail: Option<String> },
    EpisodeEnded { eid: Eid, exit: ExitClass, result: Option<EpisodeResult>, usage: Usage },

    OracleRun { oid: Oid, oracle: OracleId, phase: OraclePhase, exit_code: Option<i32>, output: String, duration_ms: u64 },
    RetireCommit { oid: Oid, eid: Eid, commit: String, files: Vec<String> },
    RetireRestore { oid: Oid, eid: Eid, to_commit: String, reason: String },
    Status { oid: Oid, status: ObStatus },
    BudgetCharged { oid: Option<Oid>, charge: Charge, budget_left: Option<Budget>, fuel_left: Fuel },

    Message { envelope: Envelope },
    Attested { cid: Cid, outcome: Attestation, evidence: String },
    Steered { trigger: Option<SteerTrigger>, by: Option<Eid>, proposal: SteerProposal, verdict: SteerVerdict },

    Quota { sample: QuotaSample },
    ProviderPaused { provider: ProviderKind, until: Option<Ms>, reason: String },
    ProviderResumed { provider: ProviderKind },

    CardCreated { card: ReviewCard },
    CardResolved { card: CardId, verdict: CardVerdict, by: Actor },
    KnobSet { knob: Knob },

    /// A rule was broken (a pinned file touched, a write by a read only role, a secret found).
    Violation { eid: Option<Eid>, kind: String, detail: String },
    Note { text: String },

    /// Module private payload. `kind` is namespaced, for example `taste.query`. The UI shows unknown kinds generically.
    Ext { kind: String, data: Json },
}

/// A ledger row: an [`Event`] plus its place in the hash chain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Record {
    pub seq: u64,
    pub ts: Ms,
    /// Hash of the previous record, empty for seq 0.
    pub prev: String,
    pub event: Event,
    /// sha256 over `prev`, `seq`, `ts` and the canonical JSON of `event`.
    pub hash: String,
}
