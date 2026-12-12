//! Parley: typed messages that the kernel routes, bounds and records (DESIGN 15, R3 section 2, 19.1 C-2).
//!
//! Public API:
//! - [`validate`]: may this envelope enter a thread? Topology allow list, `to` is a role or an obligation (never an
//!   agent by name), only the kernel emits `Attest`, rounds and message caps, duplicates, body size, and the challenge rule.
//! - [`demote_challenge`] and [`admit`]: a challenge without a target claim and a non opinion verifier becomes a note
//!   (a `Claim` whose verifiers are all `Opinion`, which carries no weight and is never mailed).
//! - [`ThreadCtx`]: what the kernel knows about the thread and the sender when it validates.
//! - Re-exported here for one import: [`attest`](crate::attest), [`safe_join`](crate::safe_join),
//!   [`deliverable_mail`](crate::deliverable_mail) and the [`CollapseDetector`](crate::CollapseDetector).
//!
//! The topology (anything else is refused):
//!
//! ```text
//! planner  -> builder:  handoff, steer        builder -> planner:  ask, steer
//! builder  -> the next attempt on the same obligation: handoff only
//! reviewer, judge -> builder: challenge        builder -> reviewer: answer, claim
//! any      -> human:    ask                    human   -> any:      answer, steer
//! kernel   -> any:      attest
//! ```
//!
//! Builders on different obligations never message each other. The kernel and the owner are not held to the chatter caps.

use crate::mail::kind_label;
use longhaul_core::{Cid, Envelope, Mid, MsgKind, Oid, Party, Role, Verifier};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fmt;

pub use crate::attest::{attest, attest_detailed, safe_join, AttestResult, ObligationLookup, PathError};
pub use crate::collapse::{CollapseConfig, CollapseDetector, CollapseSignal, RoundSummary, Turn};
pub use crate::mail::{deliverable_mail, MailItem};

/// The body of an envelope is at most about 400 tokens: 1,600 characters of JSON.
pub const MAX_BODY_CHARS: usize = 1_600;
/// An evidence quote is at most 200 characters.
pub const MAX_QUOTE_CHARS: usize = 200;
/// Default rounds per thread.
pub const DEFAULT_ROUNDS_MAX: u32 = 3;
/// Default messages per obligation.
pub const DEFAULT_MESSAGES_MAX: u32 = 12;

/// What the kernel knows when it validates one envelope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadCtx {
    /// The role of the episode that wrote the envelope (needed when `from` is an episode).
    pub sender_role: Option<Role>,
    /// The obligation the sender works on (used to keep builders on different obligations apart).
    pub sender_oid: Option<Oid>,
    /// The role that normally works on `to` when `to` is a bare obligation. Builder when absent.
    pub recipient_role: Option<Role>,
    /// Rounds used so far in this thread.
    pub rounds_used: u32,
    /// Rounds allowed in this thread.
    pub rounds_max: u32,
    /// Messages used so far on this obligation.
    pub messages_used: u32,
    /// Messages allowed on this obligation.
    pub messages_max: u32,
    /// Message ids already seen (a repeat is dropped).
    pub seen: HashSet<Mid>,
    /// True while an ask is already open on the obligation (only one at a time).
    pub open_ask: bool,
    /// The claims a challenge may name. `None` means the kernel cannot check the name.
    pub known_claims: Option<HashSet<Cid>>,
}

impl Default for ThreadCtx {
    fn default() -> Self {
        Self {
            sender_role: None,
            sender_oid: None,
            recipient_role: None,
            rounds_used: 0,
            rounds_max: DEFAULT_ROUNDS_MAX,
            messages_used: 0,
            messages_max: DEFAULT_MESSAGES_MAX,
            seen: HashSet::new(),
            open_ask: false,
            known_claims: None,
        }
    }
}

impl ThreadCtx {
    /// A fresh thread for a sender of `role` working on `oid`, with the default caps.
    pub fn new(role: Role, oid: Oid) -> Self {
        Self { sender_role: Some(role), sender_oid: Some(oid), ..Self::default() }
    }
}

/// Why an envelope was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The message id was already seen: drop it silently.
    Duplicate(Mid),
    /// Only the kernel may send an `Attest`.
    AttestNotFromKernel,
    /// The kernel sends nothing but `Attest`.
    KernelOnlyAttests,
    /// `to` names an agent. Messages go to a role or an obligation.
    FreeAgentRecipient,
    /// `from` is an episode and the kernel does not know its role.
    UnknownSender,
    /// An episode wrote the envelope but `from` names the owner, the kernel, or another role or obligation.
    SenderMismatch,
    /// The edge (kind, sender, recipient) is not in the topology.
    NotAllowed {
        /// The message kind.
        kind: MsgKind,
        /// The sender, as a role label (`builder`, `human`, `kernel`).
        from: String,
        /// The recipient, as a role label.
        to: String,
    },
    /// A builder tried to reach a builder on another obligation.
    CrossObligation,
    /// The thread has used all its rounds.
    RoundsExhausted {
        /// The cap.
        max: u32,
    },
    /// The obligation has used all its messages.
    MessagesExhausted {
        /// The cap.
        max: u32,
    },
    /// The body is longer than [`MAX_BODY_CHARS`].
    BodyTooLarge {
        /// Characters in the serialised body.
        chars: usize,
        /// The cap.
        max: usize,
    },
    /// An evidence quote is longer than [`MAX_QUOTE_CHARS`].
    QuoteTooLong,
    /// An ask is already open on this obligation.
    AskAlreadyOpen,
    /// A challenge has no target claim or no verifier that is not an opinion. Not fatal: see [`demote_challenge`].
    ChallengeNeedsTest,
}

impl Refusal {
    /// True for the one refusal that turns the message into a note instead of dropping it.
    pub fn is_demotion(&self) -> bool {
        matches!(self, Refusal::ChallengeNeedsTest)
    }

    /// True when the message was simply seen before.
    pub fn is_duplicate(&self) -> bool {
        matches!(self, Refusal::Duplicate(_))
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Duplicate(m) => write!(f, "message {m} was already delivered"),
            Refusal::AttestNotFromKernel => f.write_str("only the kernel may attest"),
            Refusal::KernelOnlyAttests => f.write_str("the kernel sends nothing but attests"),
            Refusal::FreeAgentRecipient => f.write_str("a message goes to a role or an obligation, never to an agent by name"),
            Refusal::UnknownSender => f.write_str("the sender's role is not known"),
            Refusal::SenderMismatch => f.write_str("an agent cannot speak as the owner, the kernel or another role"),
            Refusal::NotAllowed { kind, from, to } => write!(f, "a {} from {from} to {to} is not allowed", kind_label(*kind)),
            Refusal::CrossObligation => f.write_str("builders on different obligations never message each other"),
            Refusal::RoundsExhausted { max } => write!(f, "the thread used all {max} rounds"),
            Refusal::MessagesExhausted { max } => write!(f, "the obligation used all {max} messages"),
            Refusal::BodyTooLarge { chars, max } => write!(f, "the body has {chars} characters, the limit is {max}"),
            Refusal::QuoteTooLong => write!(f, "an evidence quote is longer than {MAX_QUOTE_CHARS} characters"),
            Refusal::AskAlreadyOpen => f.write_str("an ask is already open on this obligation"),
            Refusal::ChallengeNeedsTest => f.write_str("a challenge needs a target claim and a test the kernel can check"),
        }
    }
}

impl std::error::Error for Refusal {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Role(Role),
    Human,
    Kernel,
}

impl Side {
    fn label(self) -> String {
        match self {
            Side::Role(r) => crate::mail::role_label(r).to_string(),
            Side::Human => "human".to_string(),
            Side::Kernel => "kernel".to_string(),
        }
    }
}

fn not_allowed(kind: MsgKind, from: &str, to: &str) -> Refusal {
    Refusal::NotAllowed { kind, from: from.to_string(), to: to.to_string() }
}

/// When `ctx.sender_role` is set, an episode wrote the envelope, whatever `from` says. A model controls the text of its
/// envelope, so `from` cannot be trusted: it must not name the owner, the kernel, another role or another obligation.
fn forged(env: &Envelope, ctx: &ThreadCtx) -> bool {
    let Some(role) = ctx.sender_role else { return false };
    match &env.from {
        Party::Human | Party::Kernel => true,
        Party::RoleAt { role: r, oid } => *r != role || ctx.sender_oid.as_ref().is_some_and(|o| o != oid),
        Party::Episode { .. } | Party::Obligation { .. } => false,
    }
}

fn sender_side(env: &Envelope, ctx: &ThreadCtx) -> Result<Side, Refusal> {
    if forged(env, ctx) {
        return Err(Refusal::SenderMismatch);
    }
    match &env.from {
        Party::Episode { .. } => ctx.sender_role.map(Side::Role).ok_or(Refusal::UnknownSender),
        Party::RoleAt { role, .. } => Ok(Side::Role(*role)),
        Party::Human => Ok(Side::Human),
        Party::Kernel => Ok(Side::Kernel),
        Party::Obligation { .. } => Err(not_allowed(env.kind, "obligation", &party_label(&env.to))),
    }
}

fn party_label(p: &Party) -> String {
    match p {
        Party::Episode { .. } => "agent".to_string(),
        Party::RoleAt { role, .. } => crate::mail::role_label(*role).to_string(),
        Party::Obligation { .. } => "obligation".to_string(),
        Party::Human => "human".to_string(),
        Party::Kernel => "kernel".to_string(),
    }
}

/// The recipient's side and the obligation it is addressed at, if any.
fn recipient_side(env: &Envelope, ctx: &ThreadCtx, from: Side) -> Result<(Side, Option<Oid>), Refusal> {
    match &env.to {
        Party::RoleAt { role, oid } => Ok((Side::Role(*role), Some(oid.clone()))),
        Party::Obligation { oid } => Ok((Side::Role(ctx.recipient_role.unwrap_or(Role::Builder)), Some(oid.clone()))),
        Party::Human => Ok((Side::Human, None)),
        Party::Kernel => Err(not_allowed(env.kind, &from.label(), "kernel")),
        Party::Episode { .. } => Err(Refusal::FreeAgentRecipient),
    }
}

/// The allow list. `Kernel` as a recipient never reaches here.
fn allowed(kind: MsgKind, from: Side, to: Side) -> bool {
    use MsgKind::{Answer, Ask, Attest, Challenge, Claim, Handoff, Steer};
    match (from, to) {
        (Side::Kernel, _) => kind == Attest,
        (Side::Human, Side::Human) => false,
        (Side::Human, _) => matches!(kind, Answer | Steer),
        (_, Side::Human) => kind == Ask,
        (Side::Role(Role::Planner), Side::Role(Role::Builder)) => matches!(kind, Handoff | Steer),
        (Side::Role(Role::Builder), Side::Role(Role::Planner)) => matches!(kind, Ask | Steer),
        (Side::Role(Role::Builder), Side::Role(Role::Builder)) => kind == Handoff,
        (Side::Role(Role::Reviewer | Role::Judge), Side::Role(Role::Builder)) => kind == Challenge,
        (Side::Role(Role::Builder), Side::Role(Role::Reviewer)) => matches!(kind, Answer | Claim),
        _ => false,
    }
}

fn challenge_has_test(env: &Envelope, ctx: &ThreadCtx) -> bool {
    let target = env.body.get("target").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
    let named = match (target, &ctx.known_claims) {
        (None, _) => false,
        (Some(_), None) => true,
        (Some(t), Some(known)) => known.contains(&Cid::new(t)),
    };
    named && env.claims.iter().any(|c| c.verifier != Verifier::Opinion)
}

/// May this envelope enter its thread? Checks run in a fixed order, so the first refusal is deterministic:
/// duplicate, attest rules, recipient, sender, topology, caps, body size, quotes, open ask, challenge test.
///
/// The kernel must treat `from`, `round` and `mid` of a model written envelope as untrusted and overwrite them before it
/// calls this (`from` as the episode, `round` from the thread, `mid` as the hash of the body). When `ctx.sender_role` is
/// set the envelope is known to come from an episode, and a `from` that names anyone else is refused.
pub fn validate(env: &Envelope, ctx: &ThreadCtx) -> Result<(), Refusal> {
    if ctx.seen.contains(&env.mid) {
        return Err(Refusal::Duplicate(env.mid.clone()));
    }
    match (env.kind, &env.from) {
        (MsgKind::Attest, Party::Kernel) => {}
        (MsgKind::Attest, _) => return Err(Refusal::AttestNotFromKernel),
        (_, Party::Kernel) => return Err(Refusal::KernelOnlyAttests),
        _ => {}
    }
    if matches!(env.to, Party::Episode { .. }) {
        return Err(Refusal::FreeAgentRecipient);
    }
    let from = sender_side(env, ctx)?;
    let (to, to_oid) = recipient_side(env, ctx, from)?;

    if from == Side::Role(Role::Builder) && to == Side::Role(Role::Builder) {
        let sender_oid = ctx.sender_oid.clone().or_else(|| if let Party::RoleAt { oid, .. } = &env.from { Some(oid.clone()) } else { None });
        if sender_oid.is_none() || sender_oid != to_oid {
            return Err(Refusal::CrossObligation);
        }
    }
    if !allowed(env.kind, from, to) {
        return Err(not_allowed(env.kind, &from.label(), &to.label()));
    }

    if matches!(from, Side::Role(_)) {
        if ctx.rounds_used >= ctx.rounds_max {
            return Err(Refusal::RoundsExhausted { max: ctx.rounds_max });
        }
        if ctx.messages_used >= ctx.messages_max {
            return Err(Refusal::MessagesExhausted { max: ctx.messages_max });
        }
    }
    let chars = serde_json::to_string(&env.body).map_or(usize::MAX, |s| s.chars().count());
    if chars > MAX_BODY_CHARS {
        return Err(Refusal::BodyTooLarge { chars, max: MAX_BODY_CHARS });
    }
    let quote_too_long = env.claims.iter().flat_map(|c| &c.evidence).filter_map(|e| e.quote.as_deref()).any(|q| q.chars().count() > MAX_QUOTE_CHARS);
    if quote_too_long {
        return Err(Refusal::QuoteTooLong);
    }
    if env.kind == MsgKind::Ask && ctx.open_ask {
        return Err(Refusal::AskAlreadyOpen);
    }
    if env.kind == MsgKind::Challenge && !challenge_has_test(env, ctx) {
        return Err(Refusal::ChallengeNeedsTest);
    }
    Ok(())
}

/// Turn a challenge into a note: kind `Claim`, every verifier `Opinion` (recorded and shown, never mailed, no weight),
/// the body kept and marked `demoted_from: challenge`. Anything that is not a challenge comes back unchanged.
pub fn demote_challenge(mut env: Envelope) -> Envelope {
    if env.kind != MsgKind::Challenge {
        return env;
    }
    env.kind = MsgKind::Claim;
    for c in &mut env.claims {
        c.verifier = Verifier::Opinion;
    }
    env.body = match env.body {
        Value::Object(mut m) => {
            m.insert("demoted_from".to_string(), json!("challenge"));
            Value::Object(m)
        }
        Value::Null => json!({ "demoted_from": "challenge" }),
        Value::String(s) => json!({ "note": s, "demoted_from": "challenge" }),
        other => json!({ "note": other.to_string(), "demoted_from": "challenge" }),
    };
    env
}

/// An envelope the kernel will record, and whether it had to be demoted first.
#[derive(Clone, Debug, PartialEq)]
pub struct Admitted {
    /// The envelope to record: the original, or its demoted form.
    pub envelope: Envelope,
    /// True when a challenge without a test was turned into a note.
    pub demoted: bool,
}

/// [`validate`], and on the one demotable refusal return the demoted envelope instead of an error.
pub fn admit(env: &Envelope, ctx: &ThreadCtx) -> Result<Admitted, Refusal> {
    match validate(env, ctx) {
        Ok(()) => Ok(Admitted { envelope: env.clone(), demoted: false }),
        Err(Refusal::ChallengeNeedsTest) => Ok(Admitted { envelope: demote_challenge(env.clone()), demoted: true }),
        Err(other) => Err(other),
    }
}
