//! Mail: what one role says to another, in the form that may enter a closure (layer 5b).
//!
//! Parley produces [`MailItem`]s ([`deliverable_mail`](crate::deliverable_mail)); the context compiler consumes them.
//! A mail item never carries a model, a family or an episode id: the author is a role label. It never carries an
//! opinion: opinions are shown in the UI and never reach another episode (DESIGN 19.1 C-2).

use longhaul_core::api::ThreadView;
use longhaul_core::{Attestation, Envelope, Mid, Ms, MsgKind, Party, Role, Tid, Verifier};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// One message, ready to be shown to the next episode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailItem {
    /// The envelope it came from.
    pub mid: Mid,
    /// The thread it belongs to.
    pub thread: Tid,
    /// What kind of message it was.
    pub kind: MsgKind,
    /// A role label such as `reviewer` or `builder`. Never a model or family name.
    pub author: String,
    /// The typed body fields, flattened to short lines.
    pub text: String,
    /// Claims the kernel attested (verified). Shown as facts.
    pub facts: Vec<String>,
    /// Claims that have a verifier but have not been attested. Shown as unverified.
    pub unverified: Vec<String>,
    /// When the message was sent. Newest first is the delivery order.
    pub ts: Ms,
}

/// The lower case name of a message kind, as used in prompts.
pub fn kind_label(kind: MsgKind) -> &'static str {
    match kind {
        MsgKind::Ask => "ask",
        MsgKind::Answer => "answer",
        MsgKind::Handoff => "handoff",
        MsgKind::Challenge => "challenge",
        MsgKind::Steer => "steer",
        MsgKind::Claim => "claim",
        MsgKind::Attest => "attest",
    }
}

impl MailItem {
    /// The text the compiler puts in the closure. Facts come before unverified claims.
    pub fn render(&self) -> String {
        let mut out = format!("From {} ({}):\n{}\n", self.author, kind_label(self.kind), self.text.trim_end());
        if !self.facts.is_empty() {
            out.push_str("Checked by the kernel:\n");
            for f in &self.facts {
                out.push_str("- ");
                out.push_str(f);
                out.push('\n');
            }
        }
        if !self.unverified.is_empty() {
            out.push_str("Unverified, do not rely on these:\n");
            for u in &self.unverified {
                out.push_str("- ");
                out.push_str(u);
                out.push('\n');
            }
        }
        out
    }

    /// Length of [`MailItem::render`] in characters.
    pub fn char_len(&self) -> usize {
        self.render().chars().count()
    }
}

/// The lower case name of a role, as used for authors in mail and in prompts.
pub fn role_label(role: Role) -> &'static str {
    match role {
        Role::Planner => "planner",
        Role::Builder => "builder",
        Role::Reviewer => "reviewer",
        Role::Judge => "judge",
        Role::Navigator => "navigator",
        Role::Critic => "critic",
        Role::Researcher => "researcher",
    }
}

/// The first `max` characters of `s`, with a marker when something was cut. Cuts on a character boundary.
pub(crate) fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        None => s.to_string(),
        Some((i, _)) => format!("{} [cut]", &s[..i]),
    }
}

impl MailItem {
    /// Shorten the item until its rendering is at most `cap` characters: first the text, then unverified claims, then
    /// facts. Returns false when even the bare header does not fit.
    pub fn fit_to(&mut self, cap: usize) -> bool {
        const MARKER: usize = 6;
        while self.char_len() > cap {
            let overhead = self.char_len().saturating_sub(self.text.chars().count());
            if cap > overhead + MARKER {
                let room = cap - overhead - MARKER;
                if self.text.chars().count() > room {
                    self.text = clip(&self.text, room);
                    continue;
                }
            }
            if self.unverified.pop().is_none() && self.facts.pop().is_none() {
                return false;
            }
        }
        true
    }
}

/// Who a message is shown as. Never an episode id, a model or a family.
fn author_label(from: &Party) -> &'static str {
    match from {
        Party::RoleAt { role, .. } => role_label(*role),
        Party::Human => "owner",
        Party::Kernel => "kernel",
        // The kernel stores a role for admitted messages; a bare episode or obligation is shown generically.
        Party::Episode { .. } | Party::Obligation { .. } => "agent",
    }
}

fn value_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.trim().to_string(),
        Value::Array(items) => items.iter().map(value_text).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("; "),
        other => other.to_string(),
    }
}

/// The typed body fields as short lines (`key: value`), keys in sorted order, empty values left out.
fn body_text(body: &Value) -> String {
    match body {
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| (k, value_text(v)))
            .filter(|(_, t)| !t.is_empty())
            .map(|(k, t)| format!("{k}: {}", clip(&t, 400)))
            .collect::<Vec<_>>()
            .join("\n"),
        other => clip(&value_text(other), 400),
    }
}

/// Is a message addressed to `target`? A message to a bare obligation reaches every role working on that obligation.
fn addressed_to(msg_to: &Party, target: &Party) -> bool {
    msg_to == target || matches!((msg_to, target), (Party::Obligation { oid: a }, Party::RoleAt { oid: b, .. }) if a == b)
}

fn mail_item(thread: &ThreadView, env: &Envelope) -> Option<MailItem> {
    let outcome: HashMap<_, _> = thread.claims.iter().map(|c| (&c.claim.cid, c.outcome)).collect();
    let mut facts = Vec::new();
    let mut unverified = Vec::new();
    for c in &env.claims {
        if c.verifier == Verifier::Opinion {
            continue;
        }
        match outcome.get(&c.cid).copied().flatten() {
            Some(Attestation::Verified) => facts.push(c.proposition.clone()),
            // A refuted proposition is false: it must not cascade through another episode's context.
            Some(Attestation::Refuted) => {}
            Some(Attestation::Unverifiable) | None => unverified.push(c.proposition.clone()),
        }
    }
    // A claim message is its claims; its body would be unattested prose.
    let text = if env.kind == MsgKind::Claim { String::new() } else { body_text(&env.body) };
    if text.is_empty() && facts.is_empty() && unverified.is_empty() {
        return None;
    }
    Some(MailItem { mid: env.mid.clone(), thread: env.thread.clone(), kind: env.kind, author: author_label(&env.from).to_string(), text, facts, unverified, ts: env.ts })
}

/// The mail an episode may see, newest first, within `cap_chars` characters of rendered text (about 4 per token).
///
/// - Only messages addressed to `to` (or to its obligation) are included. Kernel `Attest` envelopes are not mailed:
///   their result rides on the claim as a fact.
/// - Opinions never: opinion claims are dropped, and a message that is only opinions (a demoted challenge) is dropped.
/// - Authors are anonymised to a role label (`reviewer`, `builder`, `owner`); an episode with no role is `agent`.
/// - Claims the kernel verified are facts; claims with a verifier that are not yet attested are listed as unverified;
///   refuted claims are omitted.
/// - If the newest message alone is longer than the cap it is shortened to fit; older messages that do not fit are left out.
pub fn deliverable_mail(threads: &[ThreadView], to: &Party, cap_chars: usize) -> Vec<MailItem> {
    if cap_chars == 0 {
        return Vec::new();
    }
    let mut items: Vec<MailItem> = threads
        .iter()
        .flat_map(|t| t.messages.iter().map(move |m| (t, m)))
        .filter(|(_, m)| m.kind != MsgKind::Attest && addressed_to(&m.to, to))
        .filter_map(|(t, m)| mail_item(t, m))
        .collect();
    items.sort_by(|a, b| b.ts.cmp(&a.ts).then_with(|| b.mid.cmp(&a.mid)));
    let mut out: Vec<MailItem> = Vec::new();
    let mut used = 0usize;
    for mut item in items {
        let n = item.char_len();
        if used + n <= cap_chars {
            used += n;
            out.push(item);
        } else {
            if out.is_empty() && item.fit_to(cap_chars) {
                out.push(item);
            }
            break;
        }
    }
    out
}
