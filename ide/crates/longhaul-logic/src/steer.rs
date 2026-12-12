//! Steering: when to wake a navigator or critic, and what a navigator may do (DESIGN 16.3, 16.4 and 19.1 C-8).
//!
//! Public API:
//! - [`triggers`]: the rules that schedule a navigator (or critic) after a ledger record. Edge triggered: a rule fires only
//!   on the record that causes it, and the ones that describe a lasting situation are skipped once the same trigger appears
//!   in `view.steering`. Each trigger the kernel acts on spends steer fuel.
//! - [`validate_proposal`] and [`validate_ops`]: the kernel's check of a navigator's [`SteerProposal`]. Returns the legal
//!   ops; an illegal op is dropped and reported, never applied.
//! - [`FrozenSet`]: the files a proposal may not touch.
//!
//! Triggers and the record that fires them:
//!
//! | Trigger | Fires on | Condition |
//! |---|---|---|
//! | `TwoParksInSubtree` | `Status` to `Parked` | the nearest ancestor with at least two parked descendants |
//! | `ParentCheckFailedAfterChildren` | `OracleRun` (not admission) with a non zero exit | the obligation has children and all are discharged, provisional or accepted |
//! | `HumanReject` | `CardResolved` by the owner with `Reject` | the card (still in `view.cards`) names an obligation |
//! | `PanelSplit` | `Ext` `panel.split` `{oid}` or `panel.verdict` `{oid, votes: [bool]}` with mixed votes | the obligation exists |
//! | `SameFailureOnSiblings` | `OracleRun` (not admission) with a non zero exit | a sibling's last failure has the same [`failure_hash`](crate::failure_hash) |
//! | `Stalemate` | `Message` | its thread is open and used all of a non zero round cap |
//! | `BoundExceedsQuota` | `PlanApproved`, `RunStarted`, `BudgetCharged` | worst case episodes still needed (attempts plus escalations left of every open, active or stale obligation) exceed `fuel.episodes_left` |
//!
//! Illegal for a navigator, always: raising any budget or cap (no op can; there is none to raise), editing an oracle or a
//! pin, touching a frozen file, discharging anything, removing an oracle without a replacement (a split with no children, a
//! drop that orphans others), adding an obligation without an oracle, a child whose rank is not strictly lower than its
//! parent's (a parent of rank 0 cannot be split or added under, and an add needs a parent), an add with no steer fuel, and
//! dropping, parking or splitting a discharged, provisional, accepted or running obligation.

use crate::attest::normalize_rel;
use crate::compiler::failure_hash;
use longhaul_core::api::{ObligationView, RunView};
use longhaul_core::{
    Actor, CardKind, CardVerdict, Event, Fuel, ObStatus, ObligationDraft, OraclePhase, OracleKind, Oid, Record, SteerOp, SteerProposal, SteerTrigger, Tid,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

/// A note is at most this many characters.
pub const MAX_NOTE_CHARS: usize = 400;

// ---------------------------------------------------------------------------------------------
// frozen files
// ---------------------------------------------------------------------------------------------

/// Files and folders a proposal may not touch: the charter, rubrics, every pinned file, and the kernel's own folders.
/// Comparison ignores case and the kind of slash, as the file system of the owner's machine may.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrozenSet {
    files: BTreeSet<String>,
    dirs: BTreeSet<String>,
}

fn norm(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let slashed = path.replace('\\', "/");
    for p in slashed.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/").to_lowercase()
}

impl Default for FrozenSet {
    fn default() -> Self {
        Self::new()
    }
}

impl FrozenSet {
    /// The kernel's own folders: `.longhaul` (ledger, blobs, held out checks) and `.git`.
    pub fn new() -> Self {
        Self { files: BTreeSet::new(), dirs: BTreeSet::from([".longhaul".to_string(), ".git".to_string()]) }
    }

    /// Freeze one file.
    pub fn add(&mut self, path: &str) {
        let n = norm(path);
        if !n.is_empty() {
            self.files.insert(n);
        }
    }

    /// Freeze a folder and everything under it.
    pub fn add_dir(&mut self, path: &str) {
        let n = norm(path);
        if !n.is_empty() {
            self.dirs.insert(n);
        }
    }

    /// The frozen set of a run: every pinned file of every oracle (held out ones too), the `extra` files (charter,
    /// rubrics), and the kernel's folders.
    pub fn from_view(view: &RunView, extra: &[String]) -> Self {
        let mut f = Self::new();
        for o in &view.obligations {
            for p in &o.obligation.oracle.pinned {
                f.add(&p.path);
            }
        }
        for e in extra {
            f.add(e);
        }
        f
    }

    /// Is this path frozen, or inside a frozen folder?
    pub fn contains(&self, path: &str) -> bool {
        let n = norm(path);
        self.files.contains(&n) || self.dirs.iter().any(|d| n == *d || n.starts_with(&format!("{d}/")))
    }

    /// Does this command text mention a frozen folder? A command that reads or writes the kernel's state is not an oracle.
    fn mentioned_in(&self, text: &str) -> Option<&str> {
        let t = text.replace('\\', "/").to_lowercase();
        self.dirs.iter().find(|d| t.contains(&format!("{d}/"))).map(String::as_str)
    }
}

// ---------------------------------------------------------------------------------------------
// the verdict on a proposal
// ---------------------------------------------------------------------------------------------

/// Why one operation was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RejectReason {
    /// The proposal has no operations.
    EmptyProposal,
    /// The obligation is not in the run.
    UnknownObligation(Oid),
    /// The obligation is discharged, provisional or accepted: finished work is never touched.
    AlreadyDone(Oid),
    /// An episode is working on the obligation.
    Running(Oid),
    /// A child has no usable oracle (an empty command, rubric or question).
    NoOracle {
        /// The draft's key.
        key: String,
    },
    /// A draft has an empty key.
    EmptyKey,
    /// A draft touches a frozen file or folder.
    FrozenFile {
        /// The draft's key.
        key: String,
        /// The path or folder.
        path: String,
    },
    /// A pinned path is not a plain relative path.
    BadPath {
        /// The path as written.
        path: String,
    },
    /// The parent has rank 0: a child cannot have a strictly lower rank.
    RankExhausted(Oid),
    /// An add without a parent has no rank to stay below.
    NoParent,
    /// No steer fuel is left for another add.
    NoSteerFuel,
    /// A split with no children would remove the oracle without a replacement.
    NoChildren(Oid),
    /// Two drafts share a key.
    DuplicateKey(String),
    /// A draft depends on something that does not exist.
    DanglingDependency {
        /// The draft's key.
        key: String,
        /// The missing dependency.
        dep: String,
    },
    /// Drafts depend on each other in a loop.
    DependencyCycle,
    /// A draft names a parent other than the one the operation gives it.
    ParentMismatch {
        /// The draft's key.
        key: String,
    },
    /// Other obligations still depend on, or sit under, the one being dropped.
    DependedOn {
        /// The obligation the drop would remove.
        oid: Oid,
        /// One that still needs it.
        by: Oid,
    },
    /// A weight is not a finite number.
    BadWeight,
    /// A question, note or reason is empty.
    EmptyText,
    /// A note is longer than [`MAX_NOTE_CHARS`].
    NoteTooLong,
}

impl fmt::Display for RejectReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RejectReason::EmptyProposal => f.write_str("the proposal has no operations"),
            RejectReason::UnknownObligation(o) => write!(f, "{o} is not part of this run"),
            RejectReason::AlreadyDone(o) => write!(f, "{o} is already finished and cannot be changed"),
            RejectReason::Running(o) => write!(f, "{o} is being worked on right now"),
            RejectReason::NoOracle { key } => write!(f, "the new obligation {key} has no check"),
            RejectReason::EmptyKey => f.write_str("a new obligation has no key"),
            RejectReason::FrozenFile { key, path } => write!(f, "the new obligation {key} touches {path}, which is frozen"),
            RejectReason::BadPath { path } => write!(f, "{path:?} is not a plain path inside the repository"),
            RejectReason::RankExhausted(o) => write!(f, "{o} cannot be refined any further"),
            RejectReason::NoParent => f.write_str("added work needs a parent obligation"),
            RejectReason::NoSteerFuel => f.write_str("no steer fuel is left to add work"),
            RejectReason::NoChildren(o) => write!(f, "splitting {o} into nothing would remove its check"),
            RejectReason::DuplicateKey(k) => write!(f, "two new obligations use the key {k}"),
            RejectReason::DanglingDependency { key, dep } => write!(f, "the new obligation {key} depends on {dep}, which does not exist"),
            RejectReason::DependencyCycle => f.write_str("the new obligations depend on each other in a loop"),
            RejectReason::ParentMismatch { key } => write!(f, "the new obligation {key} names a different parent"),
            RejectReason::DependedOn { oid, by } => write!(f, "{oid} cannot be dropped while {by} still needs it"),
            RejectReason::BadWeight => f.write_str("a weight must be a finite number"),
            RejectReason::EmptyText => f.write_str("a question, note or reason must not be empty"),
            RejectReason::NoteTooLong => write!(f, "a note is longer than {MAX_NOTE_CHARS} characters"),
        }
    }
}

/// One refused operation: its position in the proposal and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpRejection {
    /// Index into `proposal.ops`.
    pub index: usize,
    /// Why it was refused.
    pub reason: RejectReason,
}

/// A proposal with nothing legal in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejection {
    /// Every refusal, in proposal order.
    pub reasons: Vec<OpRejection>,
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let all: Vec<String> = self.reasons.iter().map(|r| r.reason.to_string()).collect();
        write!(f, "Nothing in the proposal was allowed: {}.", all.join("; "))
    }
}

impl std::error::Error for Rejection {}

/// The full answer for a proposal: what is legal and what was refused.
#[derive(Clone, Debug, PartialEq)]
pub struct Validation {
    /// The legal ops, in proposal order.
    pub legal: Vec<SteerOp>,
    /// The refused ops with reasons, in proposal order.
    pub rejected: Vec<OpRejection>,
}

struct Facts<'a> {
    by_id: HashMap<&'a Oid, &'a ObligationView>,
    ids: HashSet<&'a str>,
}

impl<'a> Facts<'a> {
    fn new(view: &'a RunView) -> Self {
        Self { by_id: view.obligations.iter().map(|o| (&o.obligation.id, o)).collect(), ids: view.obligations.iter().map(|o| o.obligation.id.as_str()).collect() }
    }

    fn get(&self, oid: &Oid) -> Result<&'a ObligationView, RejectReason> {
        self.by_id.get(oid).copied().ok_or_else(|| RejectReason::UnknownObligation(oid.clone()))
    }

    /// An obligation whose structure may change: it exists, is not finished and is not running.
    fn changeable(&self, oid: &Oid) -> Result<&'a ObligationView, RejectReason> {
        let ov = self.get(oid)?;
        match ov.obligation.status {
            ObStatus::Discharged | ObStatus::Provisional | ObStatus::Accepted => Err(RejectReason::AlreadyDone(oid.clone())),
            ObStatus::Active => Err(RejectReason::Running(oid.clone())),
            ObStatus::Open | ObStatus::Parked | ObStatus::Stale | ObStatus::Blocked => Ok(ov),
        }
    }

    /// A parent that new work may go under: it exists, is not finished, and has rank left.
    fn refinable(&self, oid: &Oid, allow_running: bool) -> Result<&'a ObligationView, RejectReason> {
        let ov = if allow_running && self.get(oid)?.obligation.status == ObStatus::Active { self.get(oid)? } else { self.changeable(oid)? };
        if ov.obligation.rank == 0 {
            return Err(RejectReason::RankExhausted(oid.clone()));
        }
        Ok(ov)
    }
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

fn has_oracle(kind: &OracleKind) -> bool {
    match kind {
        OracleKind::Command { cmd, .. } => !blank(cmd),
        OracleKind::PanelRubric { rubric, viewports } => !blank(rubric) && !viewports.is_empty(),
        OracleKind::Human { prompt } => !blank(prompt),
    }
}

fn has_cycle(drafts: &[ObligationDraft]) -> bool {
    let keys: HashSet<&str> = drafts.iter().map(|d| d.key.as_str()).collect();
    let edges: HashMap<&str, Vec<&str>> =
        drafts.iter().map(|d| (d.key.as_str(), d.deps.iter().map(String::as_str).filter(|k| keys.contains(k)).collect())).collect();
    // Kahn: whatever cannot be peeled off sits on a cycle.
    let mut indegree: HashMap<&str, usize> = keys.iter().map(|k| (*k, 0)).collect();
    for tos in edges.values() {
        for t in tos {
            *indegree.entry(t).or_insert(0) += 1;
        }
    }
    let mut ready: Vec<&str> = indegree.iter().filter(|(_, n)| **n == 0).map(|(k, _)| *k).collect();
    let mut peeled = 0;
    while let Some(k) = ready.pop() {
        peeled += 1;
        for t in &edges[k] {
            if let Some(n) = indegree.get_mut(t) {
                *n -= 1;
                if *n == 0 {
                    ready.push(t);
                }
            }
        }
    }
    peeled < keys.len()
}

/// Checks that apply to every new obligation.
fn check_draft(d: &ObligationDraft, parent: &Oid, siblings: &HashSet<&str>, facts: &Facts<'_>, frozen: &FrozenSet) -> Result<(), RejectReason> {
    if blank(&d.key) {
        return Err(RejectReason::EmptyKey);
    }
    if !d.weight.is_finite() {
        return Err(RejectReason::BadWeight);
    }
    if !has_oracle(&d.oracle) {
        return Err(RejectReason::NoOracle { key: d.key.clone() });
    }
    if d.parent.as_deref().is_some_and(|p| p != parent.as_str()) {
        return Err(RejectReason::ParentMismatch { key: d.key.clone() });
    }
    for p in &d.pinned_paths {
        let clean = normalize_rel(p).map_err(|_| RejectReason::BadPath { path: p.clone() })?;
        if frozen.contains(&clean) {
            return Err(RejectReason::FrozenFile { key: d.key.clone(), path: clean });
        }
    }
    if let OracleKind::Command { cmd, cwd, .. } = &d.oracle {
        if let Some(dir) = frozen.mentioned_in(cmd) {
            return Err(RejectReason::FrozenFile { key: d.key.clone(), path: format!("{dir}/") });
        }
        if let Some(c) = cwd
            && frozen.contains(c)
        {
            return Err(RejectReason::FrozenFile { key: d.key.clone(), path: c.clone() });
        }
    }
    for dep in &d.deps {
        if dep == &d.key {
            return Err(RejectReason::DependencyCycle);
        }
        if !siblings.contains(dep.as_str()) && !facts.ids.contains(dep.as_str()) {
            return Err(RejectReason::DanglingDependency { key: d.key.clone(), dep: dep.clone() });
        }
    }
    Ok(())
}

/// Checks for a group of drafts going under `parent`; `used` holds the keys of earlier legal ops.
fn check_drafts(drafts: &[ObligationDraft], parent: &Oid, used: &HashSet<String>, facts: &Facts<'_>, frozen: &FrozenSet) -> Result<(), RejectReason> {
    let mut keys: HashSet<&str> = HashSet::new();
    for d in drafts {
        if used.contains(&d.key) || !keys.insert(d.key.as_str()) {
            return Err(RejectReason::DuplicateKey(d.key.clone()));
        }
    }
    for d in drafts {
        check_draft(d, parent, &keys, facts, frozen)?;
    }
    if has_cycle(drafts) {
        return Err(RejectReason::DependencyCycle);
    }
    Ok(())
}

fn check_text(s: &str) -> Result<(), RejectReason> {
    if blank(s) {
        Err(RejectReason::EmptyText)
    } else {
        Ok(())
    }
}

/// Validate one operation on its own. `adds_left` is the steer fuel not yet spent by earlier legal adds.
fn check_op(op: &SteerOp, facts: &Facts<'_>, frozen: &FrozenSet, used: &HashSet<String>, adds_left: u32) -> Result<(), RejectReason> {
    match op {
        SteerOp::Reweight { oid, weight } => {
            facts.get(oid)?;
            if weight.is_finite() {
                Ok(())
            } else {
                Err(RejectReason::BadWeight)
            }
        }
        SteerOp::Note { oid, text } => {
            facts.get(oid)?;
            check_text(text)?;
            if text.chars().count() > MAX_NOTE_CHARS {
                return Err(RejectReason::NoteTooLong);
            }
            Ok(())
        }
        SteerOp::Park { oid, question } => {
            facts.changeable(oid)?;
            check_text(question)
        }
        SteerOp::Drop { oid, reason } => {
            facts.changeable(oid)?;
            check_text(reason)
        }
        SteerOp::Split { oid, children } => {
            facts.refinable(oid, false)?;
            if children.is_empty() {
                return Err(RejectReason::NoChildren(oid.clone()));
            }
            check_drafts(children, oid, used, facts, frozen)
        }
        SteerOp::Add { parent, draft } => {
            let Some(parent) = parent else { return Err(RejectReason::NoParent) };
            facts.refinable(parent, true)?;
            if adds_left == 0 {
                return Err(RejectReason::NoSteerFuel);
            }
            check_drafts(std::slice::from_ref(draft), parent, used, facts, frozen)
        }
    }
}

/// Validate every operation of a proposal and say what is legal and what is not.
///
/// Each operation stands or falls on its own, except that a split is all or nothing, adds are paid for one steer fuel
/// each in order, keys must be unique across the whole proposal, and a drop is only legal when nothing that stays still
/// depends on, or sits under, what it removes.
pub fn validate_ops(p: &SteerProposal, view: &RunView, fuel: &Fuel, frozen: &FrozenSet) -> Validation {
    let facts = Facts::new(view);
    let mut used: HashSet<String> = HashSet::new();
    let mut adds_left = fuel.steer_fuel;
    let mut verdicts: Vec<Result<(), RejectReason>> = Vec::with_capacity(p.ops.len());
    for op in &p.ops {
        let verdict = check_op(op, &facts, frozen, &used, adds_left);
        if verdict.is_ok() {
            match op {
                SteerOp::Split { children, .. } => used.extend(children.iter().map(|c| c.key.clone())),
                SteerOp::Add { draft, .. } => {
                    used.insert(draft.key.clone());
                    adds_left -= 1;
                }
                _ => {}
            }
        }
        verdicts.push(verdict);
    }

    // A drop may only remove what nothing that stays still needs. Removing one drop can strand another, so repeat.
    let mut dropping: BTreeSet<&Oid> = p
        .ops
        .iter()
        .zip(&verdicts)
        .filter_map(|(op, v)| match op {
            SteerOp::Drop { oid, .. } if v.is_ok() => Some(oid),
            _ => None,
        })
        .collect();
    let mut stranded: BTreeMap<&Oid, Oid> = BTreeMap::new();
    loop {
        let blocked = dropping.iter().find_map(|oid| {
            view.obligations
                .iter()
                .find(|x| &x.obligation.id != *oid && !dropping.contains(&x.obligation.id) && (x.obligation.deps.contains(oid) || x.obligation.parent.as_ref() == Some(*oid)))
                .map(|x| (*oid, x.obligation.id.clone()))
        });
        match blocked {
            Some((oid, by)) => {
                dropping.remove(oid);
                stranded.insert(oid, by);
            }
            None => break,
        }
    }

    let mut out = Validation { legal: Vec::new(), rejected: Vec::new() };
    for (index, (op, verdict)) in p.ops.iter().zip(verdicts).enumerate() {
        let verdict = match (&verdict, op) {
            (Ok(()), SteerOp::Drop { oid, .. }) if !dropping.contains(oid) => {
                let by = stranded.get(oid).cloned().unwrap_or_else(|| oid.clone());
                Err(RejectReason::DependedOn { oid: oid.clone(), by })
            }
            _ => verdict,
        };
        match verdict {
            Ok(()) => out.legal.push(op.clone()),
            Err(reason) => out.rejected.push(OpRejection { index, reason }),
        }
    }
    out
}

/// The legal ops of a proposal, or the reasons nothing was legal.
///
/// An illegal op is dropped, not applied, and the legal ones go through (see [`validate_ops`] for the refusals of a partly
/// legal proposal). `fuel.steer_fuel` pays for the adds, one each.
pub fn validate_proposal(p: &SteerProposal, view: &RunView, fuel: &Fuel, frozen: &FrozenSet) -> Result<Vec<SteerOp>, Rejection> {
    if p.ops.is_empty() {
        return Err(Rejection { reasons: vec![OpRejection { index: 0, reason: RejectReason::EmptyProposal }] });
    }
    let v = validate_ops(p, view, fuel, frozen);
    if v.legal.is_empty() {
        Err(Rejection { reasons: v.rejected })
    } else {
        Ok(v.legal)
    }
}

// ---------------------------------------------------------------------------------------------
// triggers
// ---------------------------------------------------------------------------------------------

struct Tree<'a> {
    by_id: BTreeMap<&'a Oid, &'a ObligationView>,
    children: BTreeMap<&'a Oid, Vec<&'a Oid>>,
}

impl<'a> Tree<'a> {
    fn new(view: &'a RunView) -> Self {
        let by_id: BTreeMap<&Oid, &ObligationView> = view.obligations.iter().map(|o| (&o.obligation.id, o)).collect();
        let mut children: BTreeMap<&Oid, Vec<&Oid>> = BTreeMap::new();
        for o in &view.obligations {
            if let Some(p) = &o.obligation.parent {
                let list = children.entry(p).or_default();
                if !list.contains(&&o.obligation.id) {
                    list.push(&o.obligation.id);
                }
            }
            for c in &o.children {
                if by_id.contains_key(c) {
                    let list = children.entry(&o.obligation.id).or_default();
                    if !list.contains(&c) {
                        list.push(c);
                    }
                }
            }
        }
        Self { by_id, children }
    }

    fn status(&self, oid: &Oid) -> Option<ObStatus> {
        self.by_id.get(oid).map(|o| o.obligation.status)
    }

    fn parent_of(&self, oid: &Oid) -> Option<&'a Oid> {
        self.by_id.get(oid).and_then(|o| o.obligation.parent.as_ref())
    }

    /// Everything strictly below `oid`.
    fn descendants(&self, oid: &Oid) -> Vec<&'a Oid> {
        let mut out = Vec::new();
        let mut seen: HashSet<&Oid> = HashSet::new();
        let mut stack: Vec<&Oid> = self.children.get(oid).cloned().unwrap_or_default();
        while let Some(n) = stack.pop() {
            if !seen.insert(n) {
                continue;
            }
            out.push(n);
            stack.extend(self.children.get(n).cloned().unwrap_or_default());
        }
        out
    }
}

fn handled(view: &RunView, t: &SteerTrigger) -> bool {
    view.steering.iter().any(|e| e.trigger.as_ref() == Some(t))
}

fn two_parks(tree: &Tree<'_>, parked: &Oid) -> Option<SteerTrigger> {
    let mut ancestor = tree.parent_of(parked);
    let mut hops = 0;
    while let Some(a) = ancestor {
        let n = tree.descendants(a).into_iter().filter(|d| *d == parked || tree.status(d) == Some(ObStatus::Parked)).count();
        if n >= 2 {
            return Some(SteerTrigger::TwoParksInSubtree { parent: a.clone() });
        }
        hops += 1;
        if hops > tree.by_id.len() {
            break; // a parent loop in a broken view
        }
        ancestor = tree.parent_of(a);
    }
    None
}

fn is_done(s: ObStatus) -> bool {
    matches!(s, ObStatus::Discharged | ObStatus::Provisional | ObStatus::Accepted)
}

fn parent_failed(tree: &Tree<'_>, oid: &Oid) -> Option<SteerTrigger> {
    let kids = tree.children.get(oid)?;
    (!kids.is_empty() && kids.iter().all(|k| tree.status(k).is_some_and(is_done))).then(|| SteerTrigger::ParentCheckFailedAfterChildren { parent: oid.clone() })
}

fn same_failure(tree: &Tree<'_>, oid: &Oid, output: &str) -> Option<SteerTrigger> {
    let own = if output.trim().is_empty() { tree.by_id.get(oid)?.last_failure.clone().unwrap_or_default() } else { output.to_string() };
    if own.trim().is_empty() {
        return None;
    }
    let parent = tree.parent_of(oid)?;
    let hash = failure_hash(&own);
    let shared = tree.children.get(parent)?.iter().filter(|s| **s != oid).filter_map(|s| tree.by_id.get(*s)).any(|s| {
        s.last_failure.as_deref().filter(|f| !f.trim().is_empty()).is_some_and(|f| failure_hash(f) == hash)
    });
    shared.then_some(SteerTrigger::SameFailureOnSiblings { hash })
}

fn reject_target(view: &RunView, card: &longhaul_core::CardId) -> Option<Oid> {
    match &view.cards.iter().find(|c| &c.id == card)?.kind {
        CardKind::Provisional { oid } => Some(oid.clone()),
        CardKind::Question { oid } => oid.clone(),
        CardKind::TasteLine { .. } | CardKind::CopyPick { .. } => None,
    }
}

fn panel_split(tree: &Tree<'_>, kind: &str, data: &Value) -> Option<SteerTrigger> {
    let oid = Oid::new(data.get("oid")?.as_str()?);
    if !tree.by_id.contains_key(&oid) {
        return None;
    }
    let split = match kind {
        "panel.split" => true,
        "panel.verdict" => {
            let votes: Vec<bool> = data.get("votes")?.as_array()?.iter().filter_map(Value::as_bool).collect();
            votes.contains(&true) && votes.contains(&false)
        }
        _ => false,
    };
    split.then_some(SteerTrigger::PanelSplit { oid })
}

fn stalemate(view: &RunView, thread: &Tid) -> Option<SteerTrigger> {
    let t = view.threads.iter().find(|t| &t.thread == thread)?;
    (t.open && t.rounds_max > 0 && t.rounds_used >= t.rounds_max).then(|| SteerTrigger::Stalemate { thread: thread.clone() })
}

/// The most episodes the remaining work can still use: attempts and escalations left on every open, running or stale
/// obligation. Parked and blocked work waits for a person and costs nothing until then.
fn episodes_needed(view: &RunView) -> u64 {
    view.obligations
        .iter()
        .filter(|o| matches!(o.obligation.status, ObStatus::Open | ObStatus::Active | ObStatus::Stale))
        .map(|o| u64::from(o.obligation.budget.attempts_left) + u64::from(o.obligation.budget.escalations_left))
        .sum()
}

/// The rules that schedule a navigator or critic, evaluated on the record that was just appended (`view` already
/// includes it). Returns the triggers in a fixed order; usually none.
pub fn triggers(view: &RunView, last: &Record) -> Vec<SteerTrigger> {
    let tree = Tree::new(view);
    let mut out: Vec<SteerTrigger> = Vec::new();
    match &last.event {
        Event::Status { oid, status: ObStatus::Parked } => out.extend(two_parks(&tree, oid)),
        Event::OracleRun { oid, phase, exit_code: Some(code), output, .. } if *phase != OraclePhase::Admission && *code != 0 => {
            out.extend(parent_failed(&tree, oid));
            out.extend(same_failure(&tree, oid, output));
        }
        Event::CardResolved { card, verdict: CardVerdict::Reject { .. }, by: Actor::Owner } => {
            out.extend(reject_target(view, card).map(|oid| SteerTrigger::HumanReject { oid }));
        }
        Event::Ext { kind, data } => out.extend(panel_split(&tree, kind, data)),
        Event::Message { envelope } => out.extend(stalemate(view, &envelope.thread)),
        Event::PlanApproved { .. } | Event::RunStarted | Event::BudgetCharged { .. } => {
            if view.fuel.as_ref().is_some_and(|f| episodes_needed(view) > u64::from(f.episodes_left)) {
                out.push(SteerTrigger::BoundExceedsQuota);
            }
        }
        _ => {}
    }
    // Rules about a lasting situation fire once: the navigator that handled them is on the record.
    out.retain(|t| match t {
        SteerTrigger::TwoParksInSubtree { .. }
        | SteerTrigger::SameFailureOnSiblings { .. }
        | SteerTrigger::Stalemate { .. }
        | SteerTrigger::BoundExceedsQuota => !handled(view, t),
        SteerTrigger::ParentCheckFailedAfterChildren { .. } | SteerTrigger::HumanReject { .. } | SteerTrigger::PanelSplit { .. } => true,
    });
    out
}
