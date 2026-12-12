//! The kernel's private projection: the facts the scheduler needs that `RunView` does not carry (id counters,
//! attempt counts per obligation, open episodes, live retire commits, guard snapshots). Like the view it is a pure
//! fold over the ledger, so it is rebuilt exactly on reopen and ids stay deterministic.

use std::collections::{BTreeSet, HashMap};

use longhaul_core::*;
use serde::{Deserialize, Serialize};

use crate::util::id_number;

/// `Ext` kind: the owner tightened the caps. Data: [`CapsExt`].
pub(crate) const EXT_CAPS: &str = "kernel.caps";
/// `Ext` kind: the untracked files that existed before a builder episode. Data: [`GuardExt`].
pub(crate) const EXT_GUARD: &str = "kernel.guard";
/// `Ext` kind: a navigator or critic episode was started for a trigger. Data: [`SteerExt`].
pub(crate) const EXT_STEER: &str = "kernel.steer";
/// `Ext` kind: a builder episode is a relay turn answering a challenge. Data: [`RelayExt`].
pub(crate) const EXT_RELAY: &str = "kernel.relay";
/// `Ext` kind: a planner's drafts, waiting for the owner's approval before any of their checks runs (DESIGN 19.1
/// C-1 rule 5). An empty list means the pending drafts were used. Data: [`DraftsExt`].
pub(crate) const EXT_DRAFTS: &str = longhaul_core::api::EXT_PLAN_DRAFTS;
/// `Ext` kind: where the run came from: the chat that started it and the chat's context for the planner (already
/// cut to [`crate::CONTEXT_MAX_CHARS`]). Written once, right after `RunCreated`. Data: [`OriginExt`].
pub(crate) const EXT_ORIGIN: &str = "kernel.origin";
/// `Ext` kind: a builder's change was rejected and restored. What the retry is shown. Data: [`RejectedExt`].
pub(crate) const EXT_REJECTED: &str = "kernel.rejected";
/// `Ext` kind: the repository's own test command, found at plan time; `approved` once it passed on the approval
/// commit after the owner approved the plan. Data: [`RepoTestsExt`].
pub(crate) const EXT_REPO_TESTS: &str = "kernel.repo_tests";
/// `Ext` kind: drafts whose check files a check writer must write first, and (once written) the commit holding them.
/// An empty draft list means they were admitted. Data: [`CheckWriterExt`].
pub(crate) const EXT_CHECK_WRITER: &str = "kernel.check_writer";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct OriginExt {
    #[serde(default)]
    pub origin_chat: Option<String>,
    #[serde(default)]
    pub context: Option<String>,
    /// The project's Style brief, for UI work (cut to [`crate::kernel::STYLE_BRIEF_MAX_CHARS`]).
    #[serde(default)]
    pub style_brief: Option<String>,
    /// The owner's test command for the repository: `Some("")` turns detection off.
    #[serde(default)]
    pub test_command: Option<String>,
    /// Repository relative folders a check writer may write test files in.
    #[serde(default)]
    pub check_dirs: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RejectedExt {
    pub eid: Eid,
    pub oid: Oid,
    /// Why, as recorded in the restore.
    pub reason: String,
    /// The rejected change as the builder left it (capped).
    pub change: String,
    pub files: Vec<String>,
    /// The failing check output (its last lines).
    pub output: String,
    /// A hash of the rejected change, to name a repeat.
    pub hash: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RepoTestsExt {
    pub cmd: String,
    pub approved: bool,
    /// It already failed on the approval commit, so it is not used.
    #[serde(default)]
    pub refused: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CheckWriterExt {
    pub drafts: Vec<ObligationDraft>,
    pub dirs: Vec<String>,
    /// The planner that wrote the drafts, if any.
    #[serde(default)]
    pub author: Option<Eid>,
    /// The commit holding the written checks, once written.
    #[serde(default)]
    pub commit: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DraftsExt {
    pub eid: Eid,
    pub drafts: Vec<ObligationDraft>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CapsExt {
    pub caps: Caps,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct GuardExt {
    pub eid: Eid,
    pub untracked: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SteerExt {
    pub eid: Eid,
    pub trigger: Option<SteerTrigger>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RelayExt {
    pub eid: Eid,
    pub oid: Oid,
    pub thread: Tid,
    pub challenge: Mid,
    /// A reviewer's findings relayed without a message (its notes and the failing test it wrote).
    #[serde(default)]
    pub findings: Option<String>,
}

/// The private fold.
#[derive(Clone, Debug, Default)]
pub(crate) struct KState {
    pub config: Option<RunConfig>,
    /// Effective caps (tightened by the owner over time).
    pub caps: Option<Caps>,
    /// The latest run level fuel.
    pub fuel: Option<Fuel>,
    pub started_ts: Option<Ms>,
    next_e: u32,
    next_o: u32,
    next_t: u32,
    next_c: u32,
    next_card: u32,
    /// Builder episodes per obligation (all of them, relays included).
    pub builder_episodes: HashMap<Oid, u32>,
    /// The provider of the last builder episode per obligation (a session resumes only on the same provider).
    pub last_provider: HashMap<Oid, ProviderKind>,
    /// Episodes planned and not ended.
    pub open: BTreeSet<Eid>,
    /// Commits retired for each obligation since it was last reopened, oldest first.
    pub live_commits: HashMap<Oid, Vec<(Eid, String)>>,
    /// Every retire commit in ledger order, with its obligation.
    pub retire_order: Vec<(Oid, Eid, String)>,
    pub guard_untracked: HashMap<Eid, Vec<String>>,
    pub provider_failures: HashMap<ProviderKind, u32>,
    /// Free notes from the owner, newest last.
    pub owner_notes: Vec<String>,
    /// Navigator and critic episodes and the trigger each serves.
    pub steer_episodes: HashMap<Eid, Option<SteerTrigger>>,
    /// Relay turns: builder episode to (obligation, thread, challenge).
    pub relay_episodes: HashMap<Eid, (Oid, Tid, Mid)>,
    /// Messages per obligation (the parley cap).
    pub messages_per_oid: HashMap<Oid, u32>,
    /// The latest builder episode whose retire or restore is not recorded yet: after a crash, its checkout state
    /// is unknown.
    pub unsettled_builder: Option<(Eid, Oid)>,
    /// A planner's drafts waiting for the owner's approval (none of their checks has run).
    pub pending_drafts: Option<(Eid, Vec<ObligationDraft>)>,
    /// The chat that started the run and its context for the planner.
    pub origin: OriginExt,
    /// Relay turns that carry a reviewer's findings instead of a message: builder episode to the findings.
    pub relay_findings: HashMap<Eid, String>,
    /// The latest rejected change per obligation, until it retires.
    pub last_rejected: HashMap<Oid, RejectedExt>,
    /// The repository's own test command, once found.
    pub repo_tests: Option<RepoTestsExt>,
    /// Drafts waiting for their check files, and the commit that holds them once written.
    pub check_writer: Option<CheckWriterExt>,
}

fn initial_fuel(caps: &Caps) -> Fuel {
    Fuel {
        episodes_left: caps.max_episodes,
        tokens_left: caps.max_tokens,
        steer_fuel: caps.max_steer_fuel,
        wall_ms_left: caps.max_wall_minutes.map(|m| i64::from(m) * 60_000),
    }
}

impl KState {
    pub fn apply(&mut self, r: &Record) {
        match &r.event {
            Event::RunCreated { config, .. } => {
                self.caps = Some(config.caps.clone());
                self.config = Some(config.clone());
            }
            Event::RunStarted => {
                self.started_ts.get_or_insert(r.ts);
            }
            Event::PlanApproved { .. } => {
                self.pending_drafts = None;
            }
            Event::PlanAdmitted { obligations } => {
                for o in obligations {
                    if let Some(n) = id_number(o.id.as_str(), 'O') {
                        self.next_o = self.next_o.max(n);
                    }
                }
            }
            Event::EpisodePlanned { eid, oid, role, model, .. } => {
                if let Some(n) = id_number(eid.as_str(), 'E') {
                    self.next_e = self.next_e.max(n);
                }
                if *role == Role::Builder {
                    self.unsettled_builder = Some((eid.clone(), oid.clone()));
                    *self.builder_episodes.entry(oid.clone()).or_default() += 1;
                    self.last_provider.insert(oid.clone(), model.provider);
                }
                self.open.insert(eid.clone());
            }
            Event::EpisodeEnded { eid, .. } => {
                self.open.remove(eid);
            }
            Event::RetireRestore { eid, .. } => {
                if self.unsettled_builder.as_ref().is_some_and(|(e, _)| e == eid) {
                    self.unsettled_builder = None;
                }
            }
            Event::RetireCommit { oid, eid, commit, .. } => {
                if self.unsettled_builder.as_ref().is_some_and(|(e, _)| e == eid) {
                    self.unsettled_builder = None;
                }
                self.live_commits.entry(oid.clone()).or_default().push((eid.clone(), commit.clone()));
                self.retire_order.push((oid.clone(), eid.clone(), commit.clone()));
                self.last_rejected.remove(oid);
            }
            Event::Status { oid, status: ObStatus::Open | ObStatus::Parked } => {
                if let Some(c) = self.live_commits.remove(oid) {
                    self.retire_order.retain(|(o, e, s)| !(o == oid && c.iter().any(|(ce, cs)| ce == e && cs == s)));
                }
            }
            Event::BudgetCharged { charge, fuel_left, .. } => {
                self.fuel = Some(*fuel_left);
                if let Charge::Provider { provider } = charge {
                    *self.provider_failures.entry(*provider).or_default() += 1;
                }
            }
            Event::Message { envelope } => {
                if let Some(n) = id_number(envelope.thread.as_str(), 'T') {
                    self.next_t = self.next_t.max(n);
                }
                for c in &envelope.claims {
                    if let Some(n) = id_number(c.cid.as_str(), 'C') {
                        self.next_c = self.next_c.max(n);
                    }
                }
                let oid = match &envelope.to {
                    Party::RoleAt { oid, .. } | Party::Obligation { oid } => Some(oid.clone()),
                    _ => None,
                };
                if let Some(oid) = oid {
                    *self.messages_per_oid.entry(oid).or_default() += 1;
                }
            }
            Event::CardCreated { .. } => self.next_card += 1,
            Event::Note { text } => {
                if let Some(t) = text.strip_prefix(OWNER_NOTE) {
                    self.owner_notes.push(t.to_string());
                }
            }
            Event::Ext { kind, data } => match kind.as_str() {
                EXT_CAPS => {
                    if let Ok(c) = serde_json::from_value::<CapsExt>(data.clone()) {
                        self.caps = Some(c.caps);
                    }
                }
                EXT_GUARD => {
                    if let Ok(g) = serde_json::from_value::<GuardExt>(data.clone()) {
                        self.guard_untracked.insert(g.eid, g.untracked);
                    }
                }
                EXT_STEER => {
                    if let Ok(s) = serde_json::from_value::<SteerExt>(data.clone()) {
                        self.steer_episodes.insert(s.eid, s.trigger);
                    }
                }
                EXT_RELAY => {
                    if let Ok(x) = serde_json::from_value::<RelayExt>(data.clone()) {
                        if let Some(f) = x.findings {
                            self.relay_findings.insert(x.eid.clone(), f);
                        }
                        self.relay_episodes.insert(x.eid, (x.oid, x.thread, x.challenge));
                    }
                }
                EXT_DRAFTS => {
                    if let Ok(x) = serde_json::from_value::<DraftsExt>(data.clone()) {
                        self.pending_drafts = (!x.drafts.is_empty()).then_some((x.eid, x.drafts));
                    }
                }
                EXT_ORIGIN => {
                    if let Ok(x) = serde_json::from_value::<OriginExt>(data.clone()) {
                        self.origin = x;
                    }
                }
                EXT_REJECTED => {
                    if let Ok(x) = serde_json::from_value::<RejectedExt>(data.clone()) {
                        self.last_rejected.insert(x.oid.clone(), x);
                    }
                }
                EXT_REPO_TESTS => {
                    if let Ok(x) = serde_json::from_value::<RepoTestsExt>(data.clone()) {
                        self.repo_tests = Some(x);
                    }
                }
                EXT_CHECK_WRITER => {
                    if let Ok(x) = serde_json::from_value::<CheckWriterExt>(data.clone()) {
                        self.check_writer = (!x.drafts.is_empty()).then_some(x);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    pub fn caps(&self) -> Caps {
        self.caps.clone().or_else(|| self.config.as_ref().map(|c| c.caps.clone())).unwrap_or_else(crate::config::default_caps)
    }

    /// The fuel left now: the latest charge (or the caps before any), with the wall clock recomputed at `now`.
    pub fn fuel(&self, now: Ms) -> Fuel {
        let caps = self.caps();
        let mut f = self.fuel.unwrap_or_else(|| initial_fuel(&caps));
        f.wall_ms_left = match (caps.max_wall_minutes, self.started_ts) {
            (Some(m), Some(start)) => Some(start + i64::from(m) * 60_000 - now),
            (Some(m), None) => Some(i64::from(m) * 60_000),
            (None, _) => None,
        };
        f
    }

    pub fn next_eid(&self) -> Eid {
        Eid::new(format!("E{}", self.next_e + 1))
    }

    /// The next `n` obligation ids.
    pub fn next_oids(&self, n: usize) -> Vec<Oid> {
        (1..=n as u32).map(|i| Oid::new(format!("O{}", self.next_o + i))).collect()
    }

    pub fn next_tid(&self) -> Tid {
        Tid::new(format!("T{}", self.next_t + 1))
    }

    pub fn next_cid(&self, offset: u32) -> Cid {
        Cid::new(format!("C{}", self.next_c + 1 + offset))
    }

    pub fn next_card(&self) -> CardId {
        CardId::new(format!("K{}", self.next_card + 1))
    }

    /// How many escalations the obligation has spent.
    pub fn escalations_used(&self, ob: &Obligation) -> u32 {
        self.caps().escalations_per_obligation.saturating_sub(ob.budget.escalations_left)
    }
}

/// Prefix of a `Note` that carries the owner's free steering note.
pub(crate) const OWNER_NOTE: &str = "Owner note: ";

/// The fuel after tightening the caps from `old` to `new`: what was used stays used.
pub(crate) fn tightened_fuel(f: Fuel, old: &Caps, new: &Caps) -> Fuel {
    let used_e = old.max_episodes.saturating_sub(f.episodes_left);
    let used_t = old.max_tokens.saturating_sub(f.tokens_left);
    let used_s = old.max_steer_fuel.saturating_sub(f.steer_fuel);
    Fuel {
        episodes_left: f.episodes_left.min(new.max_episodes.saturating_sub(used_e)),
        tokens_left: f.tokens_left.min(new.max_tokens.saturating_sub(used_t)),
        steer_fuel: f.steer_fuel.min(new.max_steer_fuel.saturating_sub(used_s)),
        wall_ms_left: f.wall_ms_left,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(e: u32) -> Caps {
        Caps {
            max_episodes: e,
            max_tokens: 100,
            max_wall_minutes: None,
            max_steer_fuel: 3,
            attempts_per_obligation: 2,
            escalations_per_obligation: 1,
            reopens_per_obligation: 1,
        }
    }

    #[test]
    fn tightening_keeps_what_was_used() {
        let f = Fuel { episodes_left: 6, tokens_left: 100, steer_fuel: 3, wall_ms_left: None };
        let t = tightened_fuel(f, &caps(10), &caps(5));
        assert_eq!(t.episodes_left, 1, "4 used of a new cap of 5");
        let t = tightened_fuel(f, &caps(10), &caps(2));
        assert_eq!(t.episodes_left, 0);
    }
}
