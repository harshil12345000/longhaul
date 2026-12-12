//! The morning digest: a pure read of a run's ledger for the owner.
//!
//! - [`TaskProof`] per obligation: the commit the checks were admitted on and the failing output there (recorded at
//!   admission), the commit that landed the work, and the passing check output on it.
//! - [`Actuals`]: episodes, tokens and reported cost spent, retires, restores, provider pauses and the latest observed
//!   quota.
//! - [`WhyEntry`]: every decision that carries a reason (a kept change, a restore, a park, a pause, a steering
//!   verdict, a refused check), in ledger order, for a "Why?" view.
//! - [`Checkpoint`]: every retire commit on the run branch, oldest first, and whether it is still in the tree. A
//!   checkpoint is a real git commit; [`crate::Kernel::rewind`] goes back to one with `git revert`.
//! - [`SAFETY_CLAIMS`]: the exact safety claims the Safety card shows, each one enforced by the kernel and tested.

use std::collections::HashMap;

use longhaul_core::*;
use serde::{Deserialize, Serialize};

/// Evidence that one obligation is done.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskProof {
    pub oid: Oid,
    pub title: String,
    /// The commit the check was admitted on (where it failed).
    pub base_sha: String,
    pub red_on_base: bool,
    /// The check's failing run on the base commit, recorded at admission (O3): its exit code and output.
    /// `None` for a check admitted before admission runs were recorded, or one that is not a command.
    pub base_exit: Option<i32>,
    pub base_output: Option<String>,
    /// The commit that landed the work, if it was retired and not reverted since.
    pub head_sha: Option<String>,
    /// The candidate check run that let it retire.
    pub head_exit: Option<i32>,
    pub head_output: Option<String>,
    pub retired_by: Option<Eid>,
}

/// What a run spent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Actuals {
    pub episodes: u32,
    pub tokens: u64,
    /// The sum of what the episodes reported they cost, in US dollars. `None` when no episode reported a cost
    /// (the mock, or a provider that does not say), so the screen can say "cost not reported" instead of $0.
    pub cost_usd: Option<f64>,
    pub retires: u32,
    pub restores: u32,
    pub provider_pauses: u32,
    /// The latest observed sample per provider and window.
    pub quota: Vec<QuotaSample>,
    /// From the first to the last record.
    pub wall_ms: i64,
    /// Episodes and tokens per provider, in the order each provider was first used ("Last job: 31 steps").
    pub per_provider: Vec<ProviderActuals>,
    /// Every wait for a provider's usage window, with its start and (once resumed) its end.
    pub waits: Vec<UsageWait>,
}

/// What one provider spent in a run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderActuals {
    pub provider: ProviderKind,
    pub episodes: u32,
    pub tokens: u64,
}

/// A provider pause, from `ProviderPaused` to `ProviderResumed`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageWait {
    pub provider: ProviderKind,
    pub start: Ms,
    /// When the provider was resumed; `None` while it still waits.
    pub end: Option<Ms>,
    /// The reset time the provider reported, when it reported one.
    pub until: Option<Ms>,
    pub reason: String,
}

/// One retire commit on the run branch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub seq: u64,
    pub ts: Ms,
    pub oid: Oid,
    pub eid: Eid,
    pub commit: String,
    pub files: Vec<String>,
    /// False once the commit has been reverted (an owner reject or a rewind).
    pub live: bool,
}

/// One decision with its reason.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WhyEntry {
    pub seq: u64,
    pub ts: Ms,
    pub oid: Option<Oid>,
    /// `restored`, `paused provider`, `steered`, `refused check`, `run paused`, `run stopped`, `parked`.
    pub what: String,
    pub reason: String,
}

/// Everything above for one run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Digest {
    pub proofs: Vec<TaskProof>,
    pub actuals: Actuals,
    pub why: Vec<WhyEntry>,
    pub checkpoints: Vec<Checkpoint>,
}

/// The reason prefix of a `RetireRestore` that reverted a landed commit (owner reject or rewind).
pub const REVERTED: &str = "Reverted";

/// The Safety card's claims, word for word. Each is enforced by the kernel and covered by a kernel test.
pub const SAFETY_CLAIMS: &[&str] = &[
    "A run never moves your branch. It works on its own branch, longhaul/<run>, made from the commit you started on, and commits only there.",
    "Undo is a new commit (git revert) on the run branch. Longhaul never rewrites history and never pushes.",
    "A run will not start, admit checks or resume on a checkout with uncommitted changes, or when its branch has moved.",
    "Builders may run only the plan's checks, the approved test command, git rm, git mv and read only git commands. Reviewers, planners and judges run none.",
    "No episode may open .env files, .secrets/, .ssh/ or key files: one that tries is stopped and its change thrown away.",
    "A change that touches a check, or a file a check depends on, is thrown away. Only Longhaul's own run of the check marks work done.",
    "Every check and episode runs as a process tree that is killed as a whole when its time is up.",
];

/// Read the digest out of a run's records.
pub fn digest(records: &[Record]) -> Digest {
    let view = longhaul_store::fold::fold(records);
    let mut a = Actuals::default();
    let mut why = Vec::new();
    let mut last_pass: HashMap<Oid, (Option<i32>, String)> = HashMap::new();
    let mut landed: HashMap<Oid, (String, Eid)> = HashMap::new();
    // The latest admission run per obligation (a re-admission after a split replaces it).
    let mut red: HashMap<Oid, (Option<i32>, String)> = HashMap::new();
    let mut quota: Vec<QuotaSample> = Vec::new();
    let mut provider_of: HashMap<Eid, ProviderKind> = HashMap::new();
    let mut checkpoints: Vec<Checkpoint> = Vec::new();
    let mut add_why = |r: &Record, oid: Option<&Oid>, what: &str, reason: &str| {
        why.push(WhyEntry { seq: r.seq, ts: r.ts, oid: oid.cloned(), what: what.into(), reason: reason.into() });
    };
    for r in records {
        match &r.event {
            Event::EpisodePlanned { eid, model, .. } => {
                provider_of.insert(eid.clone(), model.provider);
            }
            Event::EpisodeEnded { eid, usage, .. } => {
                let tokens = usage.input_tokens + usage.output_tokens + usage.cache_creation_tokens;
                a.episodes += 1;
                a.tokens += tokens;
                if let Some(c) = usage.cost_usd.filter(|c| c.is_finite()) {
                    a.cost_usd = Some(a.cost_usd.unwrap_or(0.0) + c);
                }
                if let Some(p) = provider_of.get(eid).copied() {
                    match a.per_provider.iter_mut().find(|x| x.provider == p) {
                        Some(x) => {
                            x.episodes += 1;
                            x.tokens += tokens;
                        }
                        None => a.per_provider.push(ProviderActuals { provider: p, episodes: 1, tokens }),
                    }
                }
            }
            Event::OracleRun { oid, phase: OraclePhase::Candidate, exit_code, output, .. } if *exit_code == Some(0) => {
                last_pass.insert(oid.clone(), (*exit_code, output.clone()));
            }
            Event::OracleRun { oid, phase: OraclePhase::Admission, exit_code, output, .. } => {
                red.insert(oid.clone(), (*exit_code, output.clone()));
            }
            Event::RetireCommit { oid, eid, commit, files } => {
                a.retires += 1;
                landed.insert(oid.clone(), (commit.clone(), eid.clone()));
                checkpoints.push(Checkpoint { seq: r.seq, ts: r.ts, oid: oid.clone(), eid: eid.clone(), commit: commit.clone(), files: files.clone(), live: true });
                let why = match last_pass.get(oid) {
                    Some(_) => format!("its check passed and every earlier check still passed; committed {}", short_sha(commit)),
                    None => format!("committed {}", short_sha(commit)),
                };
                add_why(r, Some(oid), "kept", &why);
            }
            Event::RetireRestore { oid, reason, .. } => {
                a.restores += 1;
                if reason.starts_with(REVERTED) {
                    landed.remove(oid);
                    // Every live checkpoint of this obligation is undone by the revert chain.
                    for c in checkpoints.iter_mut().filter(|c| &c.oid == oid) {
                        c.live = false;
                    }
                }
                add_why(r, Some(oid), "restored", reason);
            }
            Event::ProviderPaused { provider, until, reason } => {
                a.provider_pauses += 1;
                a.waits.push(UsageWait { provider: *provider, start: r.ts, end: None, until: *until, reason: reason.clone() });
                add_why(r, None, "paused provider", reason);
            }
            Event::ProviderResumed { provider } => {
                if let Some(w) = a.waits.iter_mut().rev().find(|w| w.provider == *provider && w.end.is_none()) {
                    w.end = Some(r.ts);
                }
            }
            Event::Steered { proposal, verdict, .. } => {
                let reason = match verdict {
                    SteerVerdict::Applied => format!("applied: {}", proposal.rationale),
                    SteerVerdict::Rejected { reason } => format!("rejected: {reason}"),
                };
                add_why(r, None, "steered", &reason);
            }
            Event::OracleRejected { key, reason } => add_why(r, None, "refused check", &format!("{key}: {reason}")),
            Event::RunPaused { reason } => add_why(r, None, "run paused", reason),
            Event::RunStopped { reason } => add_why(r, None, "run stopped", reason),
            Event::Quota { sample } if sample.source == QuotaSource::Observed => {
                quota.retain(|q| !(q.provider == sample.provider && q.window == sample.window));
                quota.push(sample.clone());
            }
            _ => {}
        }
    }
    for o in &view.obligations {
        if o.obligation.status == ObStatus::Parked {
            let reason = o.obligation.notes_for_next.first().cloned().unwrap_or_default();
            let seq = view.last_seq;
            why.push(WhyEntry { seq, ts: view.summary.updated, oid: Some(o.obligation.id.clone()), what: "parked".into(), reason });
        }
    }
    a.quota = quota;
    a.wall_ms = match (records.first(), records.last()) {
        (Some(f), Some(l)) => l.ts - f.ts,
        _ => 0,
    };
    let proofs = view
        .obligations
        .iter()
        .map(|o| {
            let ob = &o.obligation;
            let landed = landed.get(&ob.id);
            let pass = landed.and_then(|_| last_pass.get(&ob.id));
            TaskProof {
                oid: ob.id.clone(),
                title: ob.title.clone(),
                base_sha: ob.oracle.admission.as_ref().map(|x| x.base_commit.clone()).unwrap_or_default(),
                red_on_base: ob.oracle.admission.as_ref().is_some_and(|x| x.red_on_base),
                base_exit: red.get(&ob.id).and_then(|(c, _)| *c),
                base_output: red.get(&ob.id).map(|(_, out)| out.clone()),
                head_sha: landed.map(|(c, _)| c.clone()),
                head_exit: pass.and_then(|(c, _)| *c),
                head_output: pass.map(|(_, out)| out.clone()),
                retired_by: landed.map(|(_, e)| e.clone()),
            }
        })
        .collect();
    Digest { proofs, actuals: a, why, checkpoints }
}

fn short_sha(s: &str) -> &str {
    s.get(..7).unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_ledger_digests() {
        let d = digest(&longhaul_store::demo::demo_records());
        assert!(d.actuals.episodes > 0);
        assert!(d.actuals.retires >= 2);
        assert!(d.proofs.iter().filter(|p| p.head_sha.is_some()).count() >= 2);
        assert!(d.why.iter().any(|w| w.what == "steered"));
        assert!(d.why.iter().any(|w| w.what == "paused provider"));
        assert!(d.why.iter().any(|w| w.what == "kept"));
    }

    #[test]
    fn actuals_split_by_provider_and_waits_have_an_end() {
        let d = digest(&longhaul_store::demo::demo_records());
        let per: u32 = d.actuals.per_provider.iter().map(|p| p.episodes).sum();
        assert_eq!(per, d.actuals.episodes, "every episode is counted under its provider");
        let tok: u64 = d.actuals.per_provider.iter().map(|p| p.tokens).sum();
        assert_eq!(tok, d.actuals.tokens);
        assert_eq!(d.actuals.waits.len() as u32, d.actuals.provider_pauses);
        let codex = d.actuals.waits.iter().find(|w| w.provider == ProviderKind::Codex).expect("the demo pauses codex");
        let end = codex.end.expect("the demo resumes codex");
        assert!(end > codex.start);
    }

    #[test]
    fn checkpoints_list_every_retire_and_a_revert_marks_them_dead() {
        let mut records = longhaul_store::demo::demo_records();
        let d = digest(&records);
        assert_eq!(d.checkpoints.len() as u32, d.actuals.retires);
        assert!(d.checkpoints.iter().all(|c| c.live));
        let first = d.checkpoints[0].clone();
        let last = records.last().cloned().expect("demo has records");
        records.push(Record {
            seq: last.seq + 1,
            ts: last.ts + 1,
            event: Event::RetireRestore { oid: first.oid.clone(), eid: first.eid.clone(), to_commit: "f".repeat(40), reason: format!("{REVERTED}: test") },
            ..last
        });
        let d2 = digest(&records);
        assert!(d2.checkpoints.iter().filter(|c| c.oid == first.oid).all(|c| !c.live));
        assert!(d2.proofs.iter().find(|p| p.oid == first.oid).is_some_and(|p| p.head_sha.is_none()));
    }

    #[test]
    fn safety_claims_are_plain_and_present() {
        assert!(SAFETY_CLAIMS.len() >= 5);
        assert!(SAFETY_CLAIMS.iter().any(|c| c.contains("never moves your branch")));
        assert!(SAFETY_CLAIMS.iter().all(|c| c.len() < 200));
    }
}
