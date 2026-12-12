//! The static routing ladder and the ready set (DESIGN 19.1 C-7: a static ladder, critical path first, no learning).
//!
//! Public API:
//! - [`pick`]: the model for a role. The first ladder entry by default, later entries as escalations are spent.
//! - [`judge_pair`]: the two judges of a defect panel, always from different families.
//! - [`next_ready`]: open obligations whose dependencies are all satisfied, heaviest first.

use longhaul_core::{ModelSpec, ObStatus, Obligation, Oid, Role, Routing};
use std::collections::HashMap;

/// The model family of a spec. A provider is the family: Claude models share one, Codex models another.
fn family(spec: &ModelSpec) -> longhaul_core::ProviderKind {
    spec.provider
}

fn ladder_for(role: Role, routing: &Routing) -> Option<&[ModelSpec]> {
    match role {
        Role::Planner => Some(&routing.planner),
        Role::Builder => Some(&routing.builder),
        Role::Reviewer => Some(&routing.reviewer),
        Role::Judge => Some(&routing.judge),
        Role::Navigator => Some(&routing.navigator),
        Role::Critic => Some(&routing.critic),
        Role::Researcher => None,
    }
}

/// The two judges of a defect panel: the first ladder entry, and the first later entry from a different family.
/// `None` when the judge ladder has fewer than two families (the panel cannot run unanimous across families).
pub fn judge_pair(routing: &Routing) -> Option<(ModelSpec, ModelSpec)> {
    let first = routing.judge.first()?;
    let second = routing.judge.iter().find(|s| family(s) != family(first))?;
    Some((first.clone(), second.clone()))
}

/// The model for a role.
///
/// - Planner, builder, reviewer, navigator and critic: the ladder entry at index `escalations_used`, clamped to the
///   last entry. `attempt` does not change the model: a retry keeps it so the Claude session can be resumed (C-10);
///   only a spent escalation moves up.
/// - Judge: the two members of [`judge_pair`], `attempt` even for the first and odd for the second, so consecutive
///   judge episodes alternate families. `None` when no pair of different families exists.
/// - Researcher: no ladder, `None`.
///
/// An empty ladder also gives `None`.
pub fn pick(role: Role, attempt: u32, escalations_used: u32, routing: &Routing) -> Option<ModelSpec> {
    if role == Role::Judge {
        let (a, b) = judge_pair(routing)?;
        return Some(if attempt.is_multiple_of(2) { a } else { b });
    }
    let ladder = ladder_for(role, routing)?;
    let last = ladder.len().checked_sub(1)?;
    ladder.get((escalations_used as usize).min(last)).cloned()
}

fn satisfied(status: ObStatus) -> bool {
    matches!(status, ObStatus::Discharged | ObStatus::Provisional | ObStatus::Accepted)
}

/// Ids of the obligations that may start now: status `Open` and every dependency `Discharged`, `Provisional` or
/// `Accepted`. A dependency that is parked, blocked, stale, running, still open or unknown blocks. Heaviest first
/// (critical path), ties by id, so the order is deterministic.
pub fn next_ready(obligations: &[Obligation]) -> Vec<Oid> {
    let status: HashMap<&Oid, ObStatus> = obligations.iter().map(|o| (&o.id, o.status)).collect();
    let mut ready: Vec<&Obligation> = obligations
        .iter()
        .filter(|o| o.status == ObStatus::Open && o.deps.iter().all(|d| status.get(d).is_some_and(|s| satisfied(*s))))
        .collect();
    ready.sort_by(|a, b| b.weight.total_cmp(&a.weight).then_with(|| a.id.cmp(&b.id)));
    ready.into_iter().map(|o| o.id.clone()).collect()
}
