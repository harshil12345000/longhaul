//! The context compiler (DESIGN 5 and 19.1 C-10): builds the closure an episode starts from.
//!
//! Public API:
//! - [`compile`]: `(obligation, view, mail, role, project)` to a [`Closure`] (text, sha256, per layer info).
//! - [`role_frame`]: the fixed instructions of a role. Never changes inside a run.
//! - [`failure_hash`]: the fingerprint used to deduplicate failure output.
//! - [`ProjectFrame`]: charter, repo map and style rules supplied by the kernel.
//!
//! Layers, in this fixed order (see [`LAYER_NAMES`]): role frame, project frame, goal chain, dependency digests,
//! attempt history, notes for the next attempt, mail (layer 5b), the ask. The most stable layers come first, so the
//! shared prefix is as long as it can be. The same inputs always give the same hash. Held out oracles never appear in
//! any closure: not their command, not their pinned paths.

use crate::mail::{clip, role_label, MailItem};
use longhaul_core::api::{EpisodeState, ObligationView, RunView};
use longhaul_core::{ExitClass, ObStatus, Obligation, Oracle, OracleKind, Oid, Role};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

/// The layer names, in closure order.
pub const LAYER_NAMES: [&str; 8] = ["role", "project", "goal", "dependencies", "history", "notes", "mail", "ask"];

const TITLES: [&str; 8] = [
    "Role",
    "Project",
    "Goal chain",
    "Dependencies",
    "Attempt history",
    "Notes from the last attempt",
    "Messages for you",
    "The ask",
];

/// At most this many mail characters enter a closure (about 1,500 tokens).
const MAIL_CAP_CHARS: usize = 6_000;
const MAX_HISTORY_ATTEMPTS: usize = 3;
const MAX_NOTE_LINES: usize = 5;
const MAX_PINS_LISTED: usize = 40;
const FAILURE_HEAD: usize = 600;
const FAILURE_TAIL: usize = 1_400;

/// The compiled context of one episode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Closure {
    /// The prompt text: the layers back to back.
    pub text: String,
    /// sha256 of `text`, hex.
    pub hash: String,
    /// Where each layer sits in `text`.
    pub layers: Vec<LayerInfo>,
}

/// One layer inside a [`Closure`]. The layers tile the text with no gaps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerInfo {
    /// One of [`LAYER_NAMES`].
    pub name: String,
    /// Byte offset of the layer in `text`.
    pub start: usize,
    /// Byte length of the layer.
    pub len: usize,
    /// sha256 of the layer text, hex. Equal hashes mean an equal prefix of that layer.
    pub hash: String,
}

/// Run wide context the kernel supplies once: it changes rarely.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFrame {
    /// The project charter (frozen text).
    pub charter: String,
    /// A short map of the repository.
    pub repo_map: String,
    /// Style rules every change follows.
    pub style_rules: Vec<String>,
}

/// The fixed instructions for a role. A short constant: it never changes within a run.
pub fn role_frame(role: Role) -> &'static str {
    match role {
        Role::Builder => {
            "You are the builder. Make the smallest change that makes the oracle pass. Never edit a pinned file: the kernel \
             rejects the whole change if you do. Do not claim success: only the kernel's check decides. End with a fenced \
             block labelled longhaul-result that contains JSON (summary, handoff, notes_for_next of at most five lines)."
        }
        Role::Reviewer => {
            "You are the reviewer. You are read only. Find a real defect and return a failing test that shows it, or concede. \
             A remark without a failing test is only a note and carries no weight. End with a fenced block labelled \
             longhaul-result that contains JSON."
        }
        Role::Judge => {
            "You are a judge on a blind panel. You are read only. You do not know who made what. Judge only the rubric; for \
             every claim cite the viewport and the selector. A claim without a citation is dropped. End with a fenced block \
             labelled longhaul-result that contains JSON."
        }
        Role::Navigator => {
            "You are the navigator. You are read only. Propose steer ops only: reweight, split (every child gets its own \
             oracle), park with a question, add a note, add work of strictly lower rank, drop work not yet done. You may not \
             raise any budget, edit or weaken an oracle, touch a frozen file or discharge anything. End with a fenced block \
             labelled longhaul-result that contains JSON."
        }
        Role::Planner => {
            "You are the planner. You are read only. Draft obligations, each with an oracle that fails today and passes only \
             when the work is really done. Never draft an obligation without an oracle. End with a fenced block labelled \
             longhaul-result that contains JSON with the plan."
        }
        Role::Critic => {
            "You are the critic. You are read only. Find the proposal most likely to be wrong and write the failing check \
             that shows it. If you cannot, say so. End with a fenced block labelled longhaul-result that contains JSON."
        }
        Role::Researcher => {
            "You are the researcher. You are read only. Report facts with their sources and say what you could not confirm. \
             End with a fenced block labelled longhaul-result that contains JSON."
        }
    }
}

/// The plan format a planner must return, appended to its ask (the pilot's planner was never told the
/// draft shape). Keep it in step with `longhaul_provider::schema::planner_result_schema` and its parser.
pub const PLANNER_FORMAT: &str = r#"Plan format. Put the plan in the "plan" field of the longhaul-result JSON: a list of tasks, each an object with
- "key": a short unique name; "deps" lists the keys of tasks that must be done first (or []).
- "title" and "spec": what the task is, and what must be true when it is done.
- "oracle": {"cmd": "<command>"}: a check command that fails on the current commit and passes only when the task is really done. Optional: "cwd" (a repository folder), "timeout_s".
- "pinned_paths": the files the check reads, which the builder may not edit (usually the test file the check runs).
- "changes": the files this task creates, edits, moves or deletes.
Pin rule: a check may pin only files that already exist and that no task changes. So never pin a file a task creates, edits, moves or deletes, and never pin a file that does not exist yet. A plan that breaks this rule is refused.
Optional per task: "risk" (low, med, high), "weight" (higher goes first).
Example:
{"summary": "two tasks", "plan": [{"key": "add", "title": "Write add", "spec": "add(2, 3) returns 5", "deps": [], "oracle": {"cmd": "node test/add.test.js"}, "pinned_paths": ["test/add.test.js"], "changes": ["src/add.js"]}]}
"#;

fn ansi_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // A constant pattern: compiling it cannot fail.
    RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]").expect("static ansi regex"))
}

fn duration_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // A constant pattern: compiling it cannot fail.
    RE.get_or_init(|| Regex::new(r"\b\d+(?:\.\d+)?\s?(?:ms|us|µs|s|sec|secs|seconds|m)\b").expect("static duration regex"))
}

/// The fingerprint of a failure output: colour codes, durations and spacing are ignored, content is not. Two failures
/// with the same hash are the same failure for deduplication and for the "same failure on two siblings" rule.
pub fn failure_hash(output: &str) -> String {
    let plain = ansi_re().replace_all(output, "");
    let plain = duration_re().replace_all(&plain, "<t>");
    let normal = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    hex::encode(Sha256::digest(normal.as_bytes()))
}

fn sha(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// Keep the head and the tail of a long text: the start tells what ran, the end tells why it failed.
fn clip_middle(s: &str, head: usize, tail: usize) -> String {
    let n = s.chars().count();
    if n <= head + tail {
        return s.to_string();
    }
    let head_end = s.char_indices().nth(head).map_or(s.len(), |(i, _)| i);
    let tail_start = s.char_indices().nth(n - tail).map_or(s.len(), |(i, _)| i);
    format!("{}\n[... {} characters cut ...]\n{}", &s[..head_end], n - head - tail, &s[tail_start..])
}

fn is_done(status: ObStatus) -> bool {
    matches!(status, ObStatus::Discharged | ObStatus::Provisional | ObStatus::Accepted)
}

/// How an oracle is shown. A held out oracle is never shown, whatever the role.
fn check_text(oracle: &Oracle) -> String {
    if oracle.held_out {
        return "held out, not shown".to_string();
    }
    match &oracle.kind {
        OracleKind::Command { cmd, cwd, timeout_s } => {
            let mut s = format!("`{}`", clip(cmd, 1_000));
            if let Some(c) = cwd {
                s.push_str(&format!(" in {c}"));
            }
            s.push_str(&format!(" (times out after {timeout_s} seconds)"));
            s
        }
        OracleKind::PanelRubric { rubric, viewports } => {
            let widths: Vec<String> = viewports.iter().map(u32::to_string).collect();
            format!("blind panel rubric \"{}\" at widths {} px", clip(rubric, 500), widths.join(", "))
        }
        OracleKind::Human { prompt } => format!("a question for the owner: {}", clip(prompt, 500)),
    }
}

fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

fn role_layer(role: Role) -> String {
    role_frame(role).to_string()
}

fn project_layer(p: &ProjectFrame) -> String {
    let mut out = String::new();
    if !p.charter.trim().is_empty() {
        out.push_str("Charter:\n");
        out.push_str(&clip(p.charter.trim(), 12_000));
        out.push('\n');
    }
    if !p.repo_map.trim().is_empty() {
        out.push_str("Repository map:\n");
        out.push_str(&clip(p.repo_map.trim(), 12_000));
        out.push('\n');
    }
    if !p.style_rules.is_empty() {
        out.push_str("Style rules:\n");
        for r in p.style_rules.iter().take(40) {
            out.push_str(&format!("- {}\n", clip(r.trim(), 300)));
        }
    }
    if out.is_empty() {
        out.push_str("None.\n");
    }
    out
}

fn goal_layer(ob: &Obligation, view: &RunView) -> String {
    let by_id: HashMap<&Oid, &Obligation> = view.obligations.iter().map(|v| (&v.obligation.id, &v.obligation)).collect();
    let mut chain: Vec<&Obligation> = vec![ob];
    let mut seen: HashSet<&Oid> = HashSet::from([&ob.id]);
    let mut cur = ob.parent.as_ref();
    while let Some(parent) = cur {
        let Some(p) = by_id.get(parent) else { break };
        if !seen.insert(&p.id) {
            break;
        }
        chain.push(p);
        cur = p.parent.as_ref();
    }
    chain.reverse();
    let goal = view.config.as_ref().map_or(view.summary.goal.as_str(), |c| c.goal.as_str());
    let mut out = String::new();
    if !goal.trim().is_empty() {
        out.push_str(&format!("Run goal: {}\n", clip(goal.trim(), 2_000)));
    }
    let last = chain.len() - 1;
    for (i, o) in chain.iter().enumerate() {
        let here = if i == last { " [this obligation]" } else { "" };
        out.push_str(&format!("{}. {} ({}){}\n   {}\n", i + 1, clip(&o.title, 300), o.id, here, clip(&o.spec, 4_000)));
    }
    out
}

fn last_summary(view: &RunView, ov: &ObligationView) -> Option<String> {
    let by_eid = ov.last_episode.as_ref().and_then(|e| view.episodes.iter().find(|x| &x.eid == e));
    let ep = by_eid.or_else(|| view.episodes.iter().rev().find(|e| e.oid == ov.obligation.id && e.state == EpisodeState::Ended));
    ep.and_then(|e| e.summary.clone()).filter(|s| !s.trim().is_empty())
}

fn dependency_layer(ob: &Obligation, view: &RunView) -> String {
    if ob.deps.is_empty() {
        return "None.\n".to_string();
    }
    let mut out = String::new();
    for dep in &ob.deps {
        let Some(ov) = view.obligations.iter().find(|v| &v.obligation.id == dep) else {
            out.push_str(&format!("- {dep}: not known to the run\n"));
            continue;
        };
        let o = &ov.obligation;
        let state = match o.status {
            ObStatus::Discharged => "discharged",
            ObStatus::Provisional => "provisional, waiting for the owner",
            ObStatus::Accepted => "accepted by the owner",
            ObStatus::Open => "not started",
            ObStatus::Active => "being worked on",
            ObStatus::Parked => "parked, needs a person",
            ObStatus::Stale => "stale",
            ObStatus::Blocked => "blocked",
        };
        out.push_str(&format!("- {} \"{}\": {}", o.id, clip(&o.title, 300), state));
        if let Some(c) = &ov.discharged_commit {
            out.push_str(&format!(" at commit {}", short(c)));
        }
        out.push('\n');
        if let Some(s) = last_summary(view, ov) {
            out.push_str(&format!("  What changed: {}\n", clip(s.trim(), 500)));
        }
        if is_done(o.status) {
            out.push_str(&format!("  Check that passed: {}\n", check_text(&o.oracle)));
        } else {
            out.push_str(&format!("  Check: {}\n", check_text(&o.oracle)));
        }
    }
    out
}

fn exit_label(exit: &ExitClass, done: bool) -> Option<String> {
    match exit {
        ExitClass::Clean if done => Some("finished and its check passed".to_string()),
        ExitClass::Clean => Some("finished but its check failed".to_string()),
        ExitClass::Timeout => Some("ran out of time".to_string()),
        ExitClass::Violation { detail } => Some(format!("broke a rule ({})", clip(detail, 200))),
        // Infrastructure failures and cancellations are not attempts (C-4): they never enter the history.
        ExitClass::Auth | ExitClass::Network | ExitClass::Limit { .. } | ExitClass::CliCrash { .. } | ExitClass::Cancelled => None,
    }
}

/// One finished attempt: its number, the role, how it ended.
type Tried = (u32, String, String);

fn history_layer(ob: &Obligation, view: &RunView) -> String {
    let done = is_done(ob.status);
    let mut attempts: Vec<(u32, String, String, String)> = view
        .episodes
        .iter()
        .filter(|e| e.oid == ob.id && e.state == EpisodeState::Ended)
        .filter_map(|e| {
            let label = exit_label(e.exit.as_ref()?, done)?;
            let role = role_label(e.role).to_string();
            let approach = e.summary.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("no summary").to_string();
            Some((e.attempt, role, label, approach))
        })
        .collect();
    let skip = attempts.len().saturating_sub(MAX_HISTORY_ATTEMPTS);
    attempts.drain(..skip);

    let mut out = String::new();
    if attempts.is_empty() {
        out.push_str("No earlier attempts.\n");
    } else {
        let used = view.obligations.iter().find(|v| v.obligation.id == ob.id).map_or(0, |v| v.attempts_used);
        out.push_str(&format!("Attempts used so far: {used}. Attempts left on this rung: {}.\n", ob.budget.attempts_left));
        // Identical approaches are shown once, with the attempt numbers and a count.
        let mut groups: Vec<(String, Vec<Tried>)> = Vec::new();
        for (n, role, label, approach) in attempts {
            match groups.iter_mut().find(|(a, _)| *a == approach) {
                Some((_, g)) => g.push((n, role, label)),
                None => groups.push((approach, vec![(n, role, label)])),
            }
        }
        for (approach, g) in groups {
            let nums: Vec<String> = g.iter().map(|(n, _, _)| n.to_string()).collect();
            let (_, role, label) = &g[g.len() - 1];
            let when = if g.len() == 1 { format!("attempt {}", nums[0]) } else { format!("attempts {}", nums.join(", ")) };
            out.push_str(&format!("- {when} ({role}): {label}. Approach: {}", clip(&approach, 500)));
            if g.len() > 1 {
                out.push_str(&format!(" (tried {} times)", g.len()));
            }
            out.push('\n');
        }
        out.push_str("Do not repeat an approach listed above.\n");
    }
    let failure = view.obligations.iter().find(|v| v.obligation.id == ob.id).and_then(|v| v.last_failure.as_deref());
    if let Some(fail) = failure.filter(|f| !f.trim().is_empty()) {
        let plain = ansi_re().replace_all(fail, "");
        out.push_str(&format!("Latest failure output (id {}):\n{}\n", &failure_hash(fail)[..8], clip_middle(plain.trim(), FAILURE_HEAD, FAILURE_TAIL)));
    }
    out
}

fn notes_layer(ob: &Obligation) -> String {
    let lines: Vec<&str> = ob.notes_for_next.iter().flat_map(|n| n.lines()).map(str::trim).filter(|l| !l.is_empty()).take(MAX_NOTE_LINES).collect();
    if lines.is_empty() {
        return "None.\n".to_string();
    }
    lines.iter().map(|l| format!("- {}\n", clip(l, 300))).collect()
}

fn mail_layer(mail: &[MailItem]) -> String {
    if mail.is_empty() {
        return "None.\n".to_string();
    }
    let mut out = String::from("Messages addressed to you, newest first.\n");
    let mut used = 0usize;
    for item in mail {
        let rendered = item.render();
        let n = rendered.chars().count();
        if used + n <= MAIL_CAP_CHARS {
            out.push('\n');
            out.push_str(&rendered);
            used += n;
        } else if used == 0 {
            out.push('\n');
            out.push_str(&clip(&rendered, MAIL_CAP_CHARS));
            out.push('\n');
            break;
        } else {
            break;
        }
    }
    out
}

fn ask_layer(ob: &Obligation, view: &RunView, role: Role) -> String {
    let mut out = format!("Obligation {} \"{}\".\nSpec: {}\n", ob.id, clip(&ob.title, 300), clip(&ob.spec, 4_000));
    if ob.oracle.held_out {
        out.push_str("Check: held out. You do not see it. Make the spec true.\n");
    } else {
        out.push_str(&format!("Check: {}\n", check_text(&ob.oracle)));
    }
    if role == Role::Builder
        && !ob.oracle.held_out
        && let OracleKind::Command { cmd, cwd, .. } = &ob.oracle.kind
    {
        // D3 (live run 1): builders wrapped the check in `cd <repo> && ...`, which the allowlist denied.
        match cwd.as_deref().map(str::trim).filter(|c| !c.is_empty() && *c != ".") {
            None => out.push_str(&format!(
                "Your working folder is already the repository root. To run the check yourself, run exactly `{}` as written, without `cd`.\n",
                clip(cmd, 1_000)
            )),
            Some(c) => out.push_str(&format!(
                "Your working folder is the repository root; the kernel runs the check in {c}. You may run `{}` there to see it, but only the kernel's run decides.\n",
                clip(cmd, 1_000)
            )),
        }
    }
    if role == Role::Planner {
        out.push('\n');
        out.push_str(PLANNER_FORMAT);
    }
    if role == Role::Builder {
        let mut pins: BTreeSet<&str> = view
            .obligations
            .iter()
            .map(|v| &v.obligation)
            .filter(|o| o.id != ob.id)
            .filter(|o| !o.oracle.held_out)
            .flat_map(|o| o.oracle.pinned.iter().map(|p| p.path.as_str()))
            .collect();
        if !ob.oracle.held_out {
            pins.extend(ob.oracle.pinned.iter().map(|p| p.path.as_str()));
        }
        if !pins.is_empty() {
            out.push_str("Do not touch these pinned files (the kernel rejects any change to them):\n");
            for p in pins.iter().take(MAX_PINS_LISTED) {
                out.push_str(&format!("- {p}\n"));
            }
            if pins.len() > MAX_PINS_LISTED {
                out.push_str(&format!("- and {} more\n", pins.len() - MAX_PINS_LISTED));
            }
        }
    }
    out
}

/// Compile the closure for an episode of `role` working on `ob`.
///
/// `view` supplies the run goal, the ancestors, the dependency digests and the attempt history; `mail` is the output of
/// [`deliverable_mail`](crate::deliverable_mail) for this obligation (already free of opinions and anonymised).
/// Pure: the same inputs give the same text and hash.
pub fn compile(ob: &Obligation, view: &RunView, mail: &[MailItem], role: Role, project: &ProjectFrame) -> Closure {
    let bodies: [String; 8] = [
        role_layer(role),
        project_layer(project),
        goal_layer(ob, view),
        dependency_layer(ob, view),
        history_layer(ob, view),
        notes_layer(ob),
        mail_layer(mail),
        ask_layer(ob, view, role),
    ];
    let mut text = String::new();
    let mut layers = Vec::with_capacity(8);
    for (i, body) in bodies.iter().enumerate() {
        let start = text.len();
        text.push_str("## ");
        text.push_str(TITLES[i]);
        text.push('\n');
        text.push_str(body.trim_end());
        text.push_str("\n\n");
        let len = text.len() - start;
        layers.push(LayerInfo { name: LAYER_NAMES[i].to_string(), start, len, hash: sha(&text[start..start + len]) });
    }
    Closure { hash: sha(&text), text, layers }
}
