//! The structured episode result.
//!
//! The prompt asks the agent to end its reply with one fenced block labelled `longhaul-result` that
//! holds JSON for [`EpisodeResult`]. [`parse_last_fence`] reads the LAST such block; [`parse_result_value`]
//! is lenient: missing lists become empty, and a malformed message or steer proposal is dropped instead of
//! failing the whole result (the full text is still kept in `final_text`). A plan is the exception: a plan
//! that cannot be used is never dropped silently. It becomes `plan_error`, a [`PlanError`] in plain words.
//!
//! - [`instruction`]: the short text appended to the prompt.
//! - [`episode_result_schema`]: the default JSON shape, passed as `EpisodeRequest::result_schema`. Its plan
//!   items only list the required fields (every token is paid on every episode).
//! - [`planner_result_schema`]: the same with the full plan item shape, for planner episodes.
//! - [`parse_plan`]: a plan value to drafts, or the named [`PlanError`]. Optional fields get defaults (role
//!   builder, risk low, tier t0, weight 1, a 600 second timeout). Each item lists `changes`: the files its task
//!   creates, edits, moves or deletes. A check may pin only files that already exist and that no task changes;
//!   a plan that pins a changed file is refused here (that a pin exists is checked at admission, on the repo).

use std::sync::LazyLock;

use longhaul_core::{Envelope, EpisodeResult, Handoff, ObligationDraft, SteerProposal};
use regex::Regex;
use serde_json::{Value, json};

/// The fence label.
pub const FENCE: &str = "longhaul-result";
/// At most this many `notes_for_next` lines are kept (DESIGN 19.1 C-10).
pub const MAX_NOTES: usize = 5;

static FENCE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?ms)^[ \t]*```longhaul-result[ \t]*\r?\n(.*?)\r?\n[ \t]*```")
        .expect("static regex") // a literal pattern, checked by the unit tests
});

/// Default timeout of a check whose plan item gives none, in seconds.
pub const DEFAULT_CHECK_TIMEOUT_S: u32 = 600;

/// The fields a plan item must have.
pub const PLAN_ITEM_REQUIRED: [&str; 7] = ["key", "title", "spec", "deps", "oracle", "pinned_paths", "changes"];

/// The pin rule, word for word in the planner prompt and in the refusal.
pub const PIN_RULE: &str = "a check may pin only files that already exist and that no task changes";

/// The default result shape: a summary, up to five notes and a handoff. Messages, steer proposals
/// and plans are optional and only asked for by the roles that use them.
pub fn episode_result_schema() -> Value {
    let strings = json!({ "type": "array", "items": { "type": "string" } });
    json!({
        "type": "object",
        "required": ["summary"],
        "properties": {
            "summary": { "type": "string" },
            "notes_for_next": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_NOTES },
            "handoff": {
                "type": "object",
                "properties": {
                    "done": strings, "not_done": strings, "next_step": { "type": "string" },
                    "risks": strings, "refs": strings
                }
            },
            "messages": { "type": "array" },
            "steer": { "type": "array" },
            "plan": { "type": "array", "items": { "type": "object", "required": PLAN_ITEM_REQUIRED } }
        }
    })
}

/// [`episode_result_schema`] with the full plan item shape, for planner episodes.
pub fn planner_result_schema() -> Value {
    let strings = json!({ "type": "array", "items": { "type": "string" } });
    let mut s = episode_result_schema();
    s["properties"]["plan"] = json!({
        "type": "array",
        "items": {
            "type": "object",
            "required": PLAN_ITEM_REQUIRED,
            "properties": {
                "key": { "type": "string", "description": "short unique name; deps refer to it" },
                "title": { "type": "string" },
                "spec": { "type": "string", "description": "what must be true when the task is done" },
                "deps": strings,
                "oracle": {
                    "type": "object",
                    "required": ["cmd"],
                    "properties": {
                        "type": { "const": "command" },
                        "cmd": { "type": "string", "description": "fails on the current commit, passes only when the task is really done" },
                        "cwd": { "type": ["string", "null"] },
                        "timeout_s": { "type": "integer", "minimum": 1 }
                    }
                },
                "pinned_paths": { "type": "array", "items": { "type": "string" }, "description": PIN_RULE },
                "changes": { "type": "array", "items": { "type": "string" }, "description": "files this task creates, edits, moves or deletes" },
                "parent": { "type": ["string", "null"] },
                "risk": { "enum": ["low", "med", "high"] },
                "role": { "enum": ["builder"] },
                "tier": { "enum": ["t0", "t1"] },
                "held_out": { "type": "boolean" },
                "weight": { "type": "number" }
            }
        }
    });
    s
}

/// Why a returned plan cannot be used. `to_string()` is plain words for the owner.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error("the plan is not a list of tasks")]
    NotAList,
    #[error("the plan has no tasks")]
    Empty,
    /// Item `index` (1 based) is malformed.
    #[error("task {index} ({key}) {problem}")]
    Item { index: usize, key: String, problem: String },
    /// A check pins a file a task changes.
    #[error("the check of task {check} pins {path}, which task {changer} changes; {rule}")]
    PinChanged { check: String, path: String, changer: String, rule: String },
}

fn norm_path(p: &str) -> String {
    let mut s = p.trim().replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    if cfg!(windows) { s.to_lowercase() } else { s }
}

fn str_list(item: &serde_json::Map<String, Value>, field: &str, required: bool) -> Result<Vec<String>, String> {
    match item.get(field) {
        None | Some(Value::Null) if !required => Ok(Vec::new()),
        None | Some(Value::Null) => Err(format!("is missing the field \"{field}\"")),
        Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(str::to_string).ok_or_else(|| format!("has a non text entry in \"{field}\""))).collect(),
        Some(_) => Err(format!("has \"{field}\" that is not a list of text")),
    }
}

fn text(item: &serde_json::Map<String, Value>, field: &str) -> Result<String, String> {
    match item.get(field).and_then(Value::as_str).map(str::trim) {
        Some(t) if !t.is_empty() => Ok(t.to_string()),
        Some(_) => Err(format!("has an empty \"{field}\"")),
        None => Err(format!("is missing the field \"{field}\"")),
    }
}

fn enum_field<T: serde::de::DeserializeOwned>(item: &serde_json::Map<String, Value>, field: &str, default: T) -> Result<T, String> {
    match item.get(field) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| format!("has an unknown \"{field}\" value {v}")),
    }
}

fn oracle_of(item: &serde_json::Map<String, Value>) -> Result<longhaul_core::OracleKind, String> {
    let empty = || "has an empty check command".to_string();
    match item.get("oracle") {
        None | Some(Value::Null) => Err("is missing the field \"oracle\" (the check command)".into()),
        // Shorthand: the command alone.
        Some(Value::String(cmd)) if cmd.trim().is_empty() => Err(empty()),
        Some(Value::String(cmd)) => Ok(longhaul_core::OracleKind::Command { cmd: cmd.trim().to_string(), cwd: None, timeout_s: DEFAULT_CHECK_TIMEOUT_S }),
        Some(Value::Object(o)) => {
            match o.get("type").and_then(Value::as_str) {
                None | Some("command") => {}
                Some(other) => return Err(format!("has a check of type \"{other}\"; a planner's check must be a command")),
            }
            let cmd = o.get("cmd").and_then(Value::as_str).map(str::trim).unwrap_or_default();
            if cmd.is_empty() {
                return Err(empty());
            }
            let cwd = o.get("cwd").and_then(Value::as_str).map(str::trim).filter(|c| !c.is_empty()).map(str::to_string);
            let timeout_s = match o.get("timeout_s") {
                None | Some(Value::Null) => DEFAULT_CHECK_TIMEOUT_S,
                Some(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0).ok_or_else(|| format!("has a timeout_s that is not a positive whole number ({v})"))?,
            };
            Ok(longhaul_core::OracleKind::Command { cmd: cmd.to_string(), cwd, timeout_s })
        }
        Some(_) => Err("has an \"oracle\" that is neither a command nor an object with \"cmd\"".into()),
    }
}

fn draft_of(index: usize, v: &Value) -> Result<(ObligationDraft, Vec<String>), PlanError> {
    let bad = |key: &str, problem: String| PlanError::Item { index, key: if key.is_empty() { "no key".into() } else { key.to_string() }, problem };
    let Value::Object(item) = v else { return Err(bad("", "is not an object".into())) };
    let key = item.get("key").and_then(Value::as_str).map(str::trim).unwrap_or_default().to_string();
    if key.is_empty() {
        return Err(bad("", "is missing the field \"key\"".into()));
    }
    let b = |p: String| bad(&key, p);
    let title = text(item, "title").map_err(b)?;
    let spec = text(item, "spec").map_err(b)?;
    let oracle = oracle_of(item).map_err(b)?;
    let deps = str_list(item, "deps", false).map_err(b)?;
    let pinned_paths = str_list(item, "pinned_paths", true).map_err(b)?;
    let changes = str_list(item, "changes", true).map_err(b)?;
    let parent = item.get("parent").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).map(str::to_string);
    let weight = match item.get("weight") {
        None | Some(Value::Null) => 1.0,
        Some(w) => w.as_f64().filter(|w| w.is_finite()).ok_or_else(|| b(format!("has a weight that is not a number ({w})")))?,
    };
    let held_out = item.get("held_out").and_then(Value::as_bool).unwrap_or(false);
    // The changed files are not a draft field: they ride on the spec, so the builder, the plan card and the command
    // line all see which files the task is expected to change.
    let spec = if changes.is_empty() { spec } else { format!("{spec}\nFiles this task changes: {}.", changes.join(", ")) };
    let draft = ObligationDraft {
        key: key.clone(),
        parent,
        title,
        spec,
        deps,
        risk: enum_field(item, "risk", longhaul_core::Risk::Low).map_err(b)?,
        role: enum_field(item, "role", longhaul_core::Role::Builder).map_err(b)?,
        oracle,
        tier: enum_field(item, "tier", longhaul_core::Tier::T0).map_err(b)?,
        pinned_paths,
        held_out,
        weight,
    };
    Ok((draft, changes))
}

/// A plan value to drafts, or why it cannot be used. Checks the shape of every item and the pin rule across
/// items (no check may pin a file that any task, its own included, lists in `changes`).
pub fn parse_plan(v: &Value) -> Result<Vec<ObligationDraft>, PlanError> {
    let Value::Array(items) = v else { return Err(PlanError::NotAList) };
    if items.is_empty() {
        return Err(PlanError::Empty);
    }
    let mut parsed = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        parsed.push(draft_of(i + 1, item)?);
    }
    for (d, _) in &parsed {
        for pin in &d.pinned_paths {
            let p = norm_path(pin);
            if let Some((changer, _)) = parsed.iter().find(|(_, ch)| ch.iter().any(|c| norm_path(c) == p)) {
                return Err(PlanError::PinChanged { check: d.key.clone(), path: pin.trim().to_string(), changer: changer.key.clone(), rule: PIN_RULE.to_string() });
            }
        }
    }
    Ok(parsed.into_iter().map(|(d, _)| d).collect())
}

/// The instruction appended to the prompt. Short on purpose: every token is paid on every episode.
pub fn instruction(schema: &Value) -> String {
    format!(
        "When you are done, end your reply with exactly one fenced block labelled {FENCE} holding one JSON object, and write nothing after it:\n\
         ```{FENCE}\n{{\"summary\": \"what you did, one sentence\", \"notes_for_next\": [\"at most five short lines\"]}}\n```\n\
         The object must match this JSON schema: {}",
        serde_json::to_string(schema).unwrap_or_default()
    )
}

/// The body of the last `longhaul-result` fence in `text`, parsed as JSON.
pub fn parse_last_fence(text: &str) -> Option<EpisodeResult> {
    let body = FENCE_RE.captures_iter(text).last()?.get(1)?.as_str();
    let value: Value = serde_json::from_str(body.trim()).ok()?;
    parse_result_value(value)
}

/// Build an [`EpisodeResult`] from loose JSON. `None` unless it is an object.
pub fn parse_result_value(value: Value) -> Option<EpisodeResult> {
    let Value::Object(map) = value else {
        return None;
    };
    let summary = map
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let handoff = map.get("handoff").and_then(|v| loose_handoff(v.clone()));
    let messages = items::<Envelope>(map.get("messages"));
    let steer = items::<SteerProposal>(map.get("steer"));
    let notes_for_next = map
        .get("notes_for_next")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .take(MAX_NOTES)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let (plan, plan_error) = match map.get("plan").filter(|v| !v.is_null()) {
        None => (None, None),
        Some(v) => match parse_plan(v) {
            Ok(drafts) => (Some(drafts), None),
            Err(e) => (None, Some(format!("The plan could not be used: {e}."))),
        },
    };
    Some(EpisodeResult {
        summary,
        handoff,
        messages,
        steer,
        notes_for_next,
        plan,
        plan_error,
    })
}

fn loose_handoff(v: Value) -> Option<Handoff> {
    let Value::Object(mut m) = v else { return None };
    for key in ["done", "not_done", "risks", "refs"] {
        m.entry(key).or_insert_with(|| json!([]));
    }
    m.entry("next_step").or_insert_with(|| json!(""));
    serde_json::from_value(Value::Object(m)).ok()
}

fn items<T: serde::de::DeserializeOwned>(v: Option<&Value>) -> Vec<T> {
    let Some(Value::Array(a)) = v else {
        return Vec::new();
    };
    let parsed: Vec<T> = a
        .iter()
        .filter_map(|x| serde_json::from_value(x.clone()).ok())
        .collect();
    if parsed.len() < a.len() {
        tracing::debug!(
            dropped = a.len() - parsed.len(),
            "dropped malformed result items"
        );
    }
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_fence_wins() {
        let text = "first\n```longhaul-result\n{\"summary\":\"old\"}\n```\nthen\n```longhaul-result\n{\"summary\":\"new\",\"notes_for_next\":[\"a\",\"b\",\"c\",\"d\",\"e\",\"f\"]}\n```\n";
        let r = parse_last_fence(text).unwrap();
        assert_eq!(r.summary, "new");
        assert_eq!(r.notes_for_next.len(), MAX_NOTES);
    }

    #[test]
    fn no_fence_or_bad_json_is_none() {
        assert!(parse_last_fence("no block here").is_none());
        assert!(parse_last_fence("```longhaul-result\nnot json\n```").is_none());
        assert!(parse_last_fence("```json\n{\"summary\":\"x\"}\n```").is_none());
    }

    #[test]
    fn crlf_and_partial_handoff() {
        let text = "```longhaul-result\r\n{\"summary\":\"s\",\"handoff\":{\"next_step\":\"run tests\"}}\r\n```";
        let r = parse_last_fence(text).unwrap();
        let h = r.handoff.unwrap();
        assert_eq!(h.next_step, "run tests");
        assert!(h.done.is_empty());
    }

    #[test]
    fn malformed_items_are_dropped_not_fatal() {
        let v = json!({"summary": "s", "messages": [{"nope": 1}], "steer": [{"ops": [], "rationale": "r"}], "plan": "bad"});
        let r = parse_result_value(v).unwrap();
        assert!(r.messages.is_empty());
        assert_eq!(r.steer.len(), 1);
        assert!(r.plan.is_none());
    }

    #[test]
    fn instruction_is_short_and_names_the_fence() {
        let text = instruction(&episode_result_schema());
        assert!(text.contains("```longhaul-result"));
        assert!(text.len() < 1500, "instruction is {} bytes", text.len());
    }
}
