//! The owner's review queue: provisional retires, questions and taste cards; and the owner's `Retry` and `Park`.
//!
//! Accepting a provisional retire makes it Accepted. Rejecting it reverts its commits and those of every dependent
//! built on it (newest first, with `git revert`, never a reset of history), reopens each (spending a reopen, the most
//! significant part of the measure) with the reason in `notes_for_next`, and parks any that has no reopen left.
//! Going back to a checkpoint ([`RunTask::rewind`]) uses the same revert and reopen path.

use std::collections::HashSet;

use longhaul_core::api::RunStatus;
use longhaul_core::*;
use longhaul_safety::vcs::Git;

use crate::actor::{RunTask, refusal};
use crate::digest::REVERTED;
use crate::error::Refusal;
use crate::util::{blocking, short};

/// The card for a provisional retire.
pub(crate) fn provisional_card(id: CardId, ob: &Obligation, now: Ms) -> ReviewCard {
    let how = match &ob.oracle.kind {
        OracleKind::Human { prompt } => prompt.clone(),
        OracleKind::PanelRubric { rubric, .. } => format!("Judge it against: {rubric}"),
        OracleKind::Command { .. } => "Its check passed; it needs your eye before it counts as done.".into(),
    };
    ReviewCard {
        id,
        kind: CardKind::Provisional { oid: ob.id.clone() },
        title: format!("Accept {}: {}?", ob.id, ob.title),
        detail: how,
        options: vec![
            CardOption { id: "accept".into(), label: "Accept".into(), images: Vec::new(), value: None },
            CardOption { id: "reject".into(), label: "Reject".into(), images: Vec::new(), value: None },
        ],
        priority: 1.0,
        created: now,
    }
}

impl RunTask {
    pub(crate) async fn resolve_card(&mut self, card: CardId, verdict: CardVerdict) -> Result<(), Refusal> {
        let name = "resolve_card";
        let Some(c) = self.view().cards.iter().find(|c| c.id == card).cloned() else {
            return refusal(name, format!("There is no open card {card}."));
        };
        let resolved = Event::CardResolved { card: card.clone(), verdict: verdict.clone(), by: Actor::Owner };
        match (&c.kind, &verdict) {
            (CardKind::Provisional { oid }, CardVerdict::Accept) => {
                self.emit(vec![resolved, Event::Status { oid: oid.clone(), status: ObStatus::Accepted }]).await;
                Ok(())
            }
            (CardKind::Provisional { oid }, CardVerdict::Reject { reason }) => {
                if self.builder_running() {
                    return refusal(name, "An episode is working in the checkout. Answer again when it ends.");
                }
                let oid = oid.clone();
                let reason = reason.clone();
                self.emit(vec![resolved]).await;
                self.reject(&oid, &reason).await;
                Ok(())
            }
            (CardKind::Provisional { .. }, _) => refusal(name, "Answer this card with accept or reject."),
            (CardKind::Question { oid }, v) => {
                let oid = oid.clone();
                let answer = match v {
                    CardVerdict::Accept => "yes".to_string(),
                    CardVerdict::Reject { reason } => format!("no: {reason}"),
                    CardVerdict::Pick { option } => option.clone(),
                    CardVerdict::Neither { reason } => reason.clone(),
                };
                self.emit(vec![resolved]).await;
                if let Some(oid) = oid
                    && !matches!(v, CardVerdict::Reject { .. })
                    && self.ob(&oid).is_some_and(|o| o.status == ObStatus::Parked)
                {
                    let mut notes = self.ob(&oid).map(|o| o.notes_for_next).unwrap_or_default();
                    notes.insert(0, format!("The owner answered: {answer}"));
                    self.set_notes(&oid, notes).await;
                    // Ignore a refusal here (no reopens left): the answer is recorded and the work stays parked.
                    let _ = self.retry(&oid).await;
                }
                Ok(())
            }
            (CardKind::TasteLine { knob }, CardVerdict::Pick { option }) => {
                let value = c.options.iter().find(|o| &o.id == option).and_then(|o| o.value);
                let mut events = vec![resolved];
                if let (Some(v), Some(mut k)) = (value, self.view().knobs.iter().find(|k| &k.id == knob).cloned()) {
                    k.value = v.clamp(k.min, k.max);
                    k.answers += 1;
                    events.push(Event::KnobSet { knob: k });
                }
                self.emit(events).await;
                Ok(())
            }
            (CardKind::TasteLine { .. } | CardKind::CopyPick { .. }, _) => {
                self.emit(vec![resolved]).await;
                Ok(())
            }
        }
    }

    /// The owner rejected `oid`: revert it and everything built on it, reopen them.
    async fn reject(&mut self, oid: &Oid, reason: &str) {
        let set = self.with_dependents(HashSet::from([oid.clone()]));
        let why = format!("{REVERTED}: the owner rejected {oid}: {reason}");
        let note = |o: &Oid| if o == oid { format!("The owner rejected this work: {reason}") } else { format!("Redo: it was built on {oid}, which the owner rejected.") };
        if self.revert_and_reopen(&set, &why, note).await && self.status() == RunStatus::Finished {
            self.emit(vec![Event::RunResumed]).await;
        }
    }

    /// `seed` and every obligation that transitively depends on it.
    fn with_dependents(&mut self, mut set: HashSet<Oid>) -> HashSet<Oid> {
        let obs = self.obligations();
        loop {
            let more: Vec<Oid> = obs.iter().filter(|o| !set.contains(&o.id) && o.deps.iter().any(|d| set.contains(d))).map(|o| o.id.clone()).collect();
            if more.is_empty() {
                return set;
            }
            set.extend(more);
        }
    }

    /// Revert every live retire commit of `set` (newest first, `git revert`, each recorded as a `RetireRestore` with
    /// reason `why`), then reopen each landed obligation of the set with `note(oid)` first in its notes (spending a
    /// reopen), or park it when it has none left. False when a revert failed (the run is then paused for a person).
    async fn revert_and_reopen(&mut self, set: &HashSet<Oid>, why: &str, note: impl Fn(&Oid) -> String) -> bool {
        let obs = self.obligations();
        let commits: Vec<(Oid, Eid, String)> = self.ks.retire_order.iter().rev().filter(|(o, _, _)| set.contains(o)).cloned().collect();
        let repo = self.repo();
        for (o, e, sha) in commits {
            let r = repo.clone();
            let s = sha.clone();
            let reverted = blocking(move || Git::new(&r).and_then(|g| g.revert(&s))).await;
            match reverted {
                Ok(Ok(new_head)) => {
                    self.emit(vec![Event::RetireRestore { oid: o, eid: e, to_commit: new_head, reason: why.to_string() }]).await;
                }
                Ok(Err(err)) => {
                    self.revert_failed(&sha, &err.to_string()).await;
                    return false;
                }
                Err(err) => {
                    self.revert_failed(&sha, &err.to_string()).await;
                    return false;
                }
            }
        }
        let caps = self.ks.caps();
        let mut ordered: Vec<Obligation> = obs.into_iter().filter(|o| set.contains(&o.id)).collect();
        ordered.sort_by(|a, b| a.id.cmp(&b.id));
        for o in ordered {
            if !matches!(o.status, ObStatus::Discharged | ObStatus::Provisional | ObStatus::Accepted) {
                continue;
            }
            let note = note(&o.id);
            let mut notes = o.notes_for_next.clone();
            notes.insert(0, note.clone());
            match longhaul_logic::reopen(o.budget, &caps) {
                Ok(b) => {
                    let fuel = self.fuel();
                    self.emit(vec![
                        Event::BudgetCharged { oid: Some(o.id.clone()), charge: Charge::Reopen, budget_left: Some(b), fuel_left: fuel },
                        Event::Status { oid: o.id.clone(), status: ObStatus::Open },
                    ])
                    .await;
                    self.set_notes(&o.id, notes).await;
                }
                Err(_) => self.park(&o.id, format!("{note} It has no reopens left."), None).await,
            }
            // A dependent's own provisional card no longer describes the tree.
            let stale: Vec<CardId> = self.view().cards.iter().filter(|c| matches!(&c.kind, CardKind::Provisional { oid: x } if *x == o.id)).map(|c| c.id.clone()).collect();
            for c in stale {
                self.emit(vec![Event::CardResolved { card: c, verdict: CardVerdict::Neither { reason: format!("{} was reverted", o.id) }, by: Actor::Kernel }]).await;
            }
        }
        true
    }

    /// Go back to a checkpoint: `to` is the run's base commit or one of its live retire commits (a unique prefix of
    /// at least 7 characters is enough). Every retire after it is reverted with `git revert` (newest first, never a
    /// history rewrite, the owner's branch is never touched), together with every obligation built on that work, and
    /// each reverted obligation is reopened. The run must be paused or finished, with no episode in the checkout and a
    /// clean checkout on the run branch; it is left Paused so the owner decides when to redo the work.
    pub(crate) async fn rewind(&mut self, to: &str, reason: &str) -> Result<(), Refusal> {
        let name = "rewind";
        let status = self.status();
        if !matches!(status, RunStatus::Paused | RunStatus::Finished) {
            return refusal(name, "Pause the run before going back to a checkpoint.");
        }
        if !self.live.is_empty() {
            return refusal(name, "An episode is still finishing; go back when it ends.");
        }
        let to = to.trim();
        if to.len() < 7 {
            return refusal(name, "Name the checkpoint by its commit (at least 7 characters).");
        }
        let base = self.config().base_commit;
        let order = self.ks.retire_order.clone();
        let target = if base.starts_with(to) {
            None
        } else {
            let hits: Vec<usize> = order.iter().enumerate().filter(|(_, (_, _, c))| c.starts_with(to)).map(|(i, _)| i).collect();
            match hits.as_slice() {
                [i] => Some(*i),
                [] => return refusal(name, format!("{to} is not a checkpoint of this run (it is not its start or a kept change that is still in place).")),
                _ => return refusal(name, format!("{to} names more than one checkpoint; give more of the commit.")),
            }
        };
        let after: HashSet<Oid> = order.iter().skip(target.map_or(0, |i| i + 1)).map(|(o, _, _)| o.clone()).collect();
        if after.is_empty() {
            return refusal(name, "The run is already at that checkpoint.");
        }
        if let Err(why) = self.checkout_ready().await {
            return refusal(name, why);
        }
        let label = target.map_or_else(|| format!("the start ({})", short(&base)), |i| short(&order[i].2).to_string());
        let reason = if reason.trim().is_empty() { "asked by the owner".to_string() } else { reason.trim().to_string() };
        let set = self.with_dependents(after);
        let why = format!("{REVERTED}: rewound to {label}: {reason}");
        let note = |_: &Oid| format!("The owner went back to {label} before this work: {reason}");
        if !self.revert_and_reopen(&set, &why, note).await {
            return Ok(());
        }
        if self.status() == RunStatus::Finished {
            self.emit(vec![Event::RunPaused { reason: format!("Went back to {label}. Resume to redo the reopened work.") }]).await;
        }
        Ok(())
    }

    async fn revert_failed(&mut self, sha: &str, err: &str) {
        let mut events = vec![Event::Note { text: format!("Could not revert {}: {err}", short(sha)) }];
        if matches!(self.status(), RunStatus::Running | RunStatus::Finished) {
            events.push(Event::RunPaused { reason: format!("A revert of {} failed; the checkout needs a person.", short(sha)) });
        }
        self.emit(events).await;
    }

    /// `Retry`: a parked obligation spends a reopen and is open again; blocked work behind it opens too.
    pub(crate) async fn retry(&mut self, oid: &Oid) -> Result<(), Refusal> {
        let name = "retry";
        let Some(o) = self.ob(oid) else { return refusal(name, format!("There is no obligation {oid}.")) };
        if matches!(self.status(), RunStatus::Stopped) {
            return refusal(name, "The run has been stopped.");
        }
        let mut events = Vec::new();
        match o.status {
            ObStatus::Parked => match longhaul_logic::reopen(o.budget, &self.ks.caps()) {
                Ok(b) => {
                    let fuel = self.fuel();
                    events.push(Event::BudgetCharged { oid: Some(oid.clone()), charge: Charge::Reopen, budget_left: Some(b), fuel_left: fuel });
                    events.push(Event::Status { oid: oid.clone(), status: ObStatus::Open });
                }
                Err(_) => return refusal(name, format!("{oid} has no reopens left.")),
            },
            ObStatus::Blocked => events.push(Event::Status { oid: oid.clone(), status: ObStatus::Open }),
            _ => return refusal(name, format!("{oid} is not parked or blocked.")),
        }
        // Unblock what waited on it (block_stuck blocks it again if another dependency is still stuck).
        for d in self.obligations().iter().filter(|d| d.status == ObStatus::Blocked && d.deps.contains(oid)) {
            events.push(Event::Status { oid: d.id.clone(), status: ObStatus::Open });
        }
        self.emit(events).await;
        if self.status() == RunStatus::Finished {
            self.emit(vec![Event::RunResumed]).await;
        }
        Ok(())
    }

    /// `Park`: the owner parks open work with a question.
    pub(crate) async fn park_cmd(&mut self, oid: &Oid, question: String) -> Result<(), Refusal> {
        let name = "park";
        let Some(o) = self.ob(oid) else { return refusal(name, format!("There is no obligation {oid}.")) };
        if !matches!(o.status, ObStatus::Open | ObStatus::Blocked) {
            return refusal(name, format!("{oid} is not open; only open or blocked work can be parked."));
        }
        let q = if question.trim().is_empty() { "Parked by the owner.".to_string() } else { question };
        self.park(oid, format!("Parked by the owner: {q}"), Some(q)).await;
        Ok(())
    }
}
