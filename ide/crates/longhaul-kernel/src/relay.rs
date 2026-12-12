//! Relay and Parley-lite (DESIGN 15, 19.1 C-2 and C-10).
//!
//! Messages a model writes are untrusted: the kernel overwrites `from` (the episode's role at its obligation),
//! `round` (from the thread), `mid` (a hash of the content), the claim ids and the time, then runs
//! `longhaul_logic::admit` (topology, caps, the challenge rule). Admitted messages are recorded; their claims are
//! attested against the closed verifier set and the outcome recorded as `Attested`. A reviewer's challenge that
//! names a falsifying test becomes the builder session's next user turn: a relay turn on the same obligation that
//! resumes its session, whose change must again pass the candidate and regression oracles to be committed.

use std::collections::HashSet;

use longhaul_core::*;
use longhaul_logic::{ThreadCtx, admit, attest_detailed, pick};
use sha2::{Digest, Sha256};

use crate::actor::{Relay, RunTask};
use crate::util::blocking;

/// At most this many messages from one episode are considered.
const MAX_MESSAGES_PER_EPISODE: usize = 4;
/// Messages per obligation (the parley cap).
const MESSAGES_PER_OBLIGATION: u32 = 12;

fn mid_of(env: &Envelope) -> Mid {
    let mut h = Sha256::new();
    h.update(format!("{:?}", env.kind).as_bytes());
    h.update(serde_json::to_string(&env.body).unwrap_or_default().as_bytes());
    h.update(serde_json::to_string(&env.claims.iter().map(|c| (&c.proposition, &c.verifier)).collect::<Vec<_>>()).unwrap_or_default().as_bytes());
    Mid::new(format!("M{}", &hex::encode(h.finalize())[..12]))
}

impl RunTask {
    /// Record the messages an episode returned, after making them trustworthy where the kernel can.
    pub(crate) async fn route_messages(&mut self, eid: &Eid, role: Role, ob: &Obligation, result: Option<&EpisodeResult>) {
        let Some(result) = result else { return };
        for raw in result.messages.iter().take(MAX_MESSAGES_PER_EPISODE) {
            self.route_one(eid, role, ob, raw.clone()).await;
        }
    }

    async fn route_one(&mut self, eid: &Eid, role: Role, ob: &Obligation, mut env: Envelope) {
        let view = self.view().clone();
        // The thread: the one named, if it is about this obligation; a new one otherwise.
        let thread = view.threads.iter().find(|t| t.thread == env.thread && t.oid.as_ref() == Some(&ob.id));
        let (tid, rounds_used, rounds_max, seen) = match thread {
            Some(t) => (t.thread.clone(), t.rounds_used, t.rounds_max, t.messages.iter().map(|m| m.mid.clone()).collect::<HashSet<_>>()),
            None => (self.ks.next_tid(), 0, longhaul_store::fold::ROUNDS_MAX, HashSet::new()),
        };
        env.thread = tid.clone();
        env.from = Party::RoleAt { role, oid: ob.id.clone() };
        // A reviewer challenges the builder of the obligation it reviewed; a builder answers the reviewer.
        env.to = match (role, &env.to) {
            (Role::Reviewer | Role::Judge, _) => Party::RoleAt { role: Role::Builder, oid: ob.id.clone() },
            (_, Party::Human) => Party::Human,
            (Role::Builder, _) => Party::RoleAt { role: Role::Reviewer, oid: ob.id.clone() },
            (_, other) => other.clone(),
        };
        env.round = rounds_used + 1;
        env.ts = self.now();
        let known: Option<HashSet<Cid>> = None;
        for (i, c) in env.claims.iter_mut().enumerate() {
            c.cid = self.ks.next_cid(i as u32);
        }
        if env.reply_to.as_ref().is_some_and(|r| !seen.contains(r)) {
            env.reply_to = None;
        }
        env.mid = mid_of(&env);
        let ctx = ThreadCtx {
            sender_role: Some(role),
            sender_oid: Some(ob.id.clone()),
            recipient_role: Some(Role::Builder),
            rounds_used,
            rounds_max,
            messages_used: self.ks.messages_per_oid.get(&ob.id).copied().unwrap_or(0),
            messages_max: MESSAGES_PER_OBLIGATION,
            seen,
            open_ask: false,
            known_claims: known,
        };
        let admitted = match admit(&env, &ctx) {
            Ok(a) => a,
            Err(refusal) => {
                self.emit(vec![Event::Note { text: format!("A message from {eid} was refused: {refusal:?}") }]).await;
                return;
            }
        };
        let env = admitted.envelope;
        self.emit(vec![Event::Message { envelope: env.clone() }]).await;
        // Attest every claim the kernel can check (opinions are shown, never attested).
        let repo = self.repo();
        let view = self.view().clone();
        let claims: Vec<Claim> = env.claims.iter().filter(|c| c.verifier != Verifier::Opinion).cloned().collect();
        if !claims.is_empty() {
            let results = blocking(move || claims.iter().map(|c| (c.cid.clone(), attest_detailed(c, &repo, &view))).collect::<Vec<_>>()).await.unwrap_or_default();
            let events: Vec<Event> = results.into_iter().map(|(cid, r)| Event::Attested { cid, outcome: r.outcome, evidence: r.evidence }).collect();
            self.emit(events).await;
        }
        if env.kind == MsgKind::Challenge && !admitted.demoted {
            self.pending_relay.push_back(Relay { oid: ob.id.clone(), thread: tid, challenge: env.mid.clone(), findings: None });
        }
    }

    /// Start the relay turn for a challenge. False when the challenge no longer applies (nothing started).
    pub(crate) async fn start_relay(&mut self, r: Relay) -> bool {
        let Some(ob) = self.ob(&r.oid) else { return false };
        if !matches!(ob.status, ObStatus::Discharged | ObStatus::Provisional | ObStatus::Accepted) {
            return false;
        }
        let routing = self.config().routing;
        let used = self.ks.escalations_used(&ob);
        let attempt = self.ks.builder_episodes.get(&ob.id).copied().unwrap_or(0) + 1;
        let Some(model) = pick(Role::Builder, attempt, used, &routing) else { return false };
        if self.ctx.cfg.providers.get(model.provider).is_none() {
            return false;
        }
        if self.paused(model.provider) {
            self.pending_relay.push_front(r);
            // Nothing can start until the provider resumes; the unpause timer wakes the task.
            return true;
        }
        if self.pause_on_outside_change().await {
            // The challenge waits for the owner; it is relayed after Resume.
            self.pending_relay.push_front(r);
            return true;
        }
        self.start_builder(ob, model, Some(r)).await;
        true
    }
}
