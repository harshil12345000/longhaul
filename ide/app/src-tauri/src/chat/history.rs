//! Past sessions from Claude Code's transcript folder, `<claude home>/projects/<encoded cwd>/<id>.jsonl`.
//! READ ONLY: nothing here opens a file for writing.
//!
//! - [`list_sessions`]: newest first, at most [`MAX_SESSIONS`]; title is the session's custom title, else
//!   its AI title, else its first prompt.
//! - [`load_history`]: one transcript as [`ChatEvent`]s through the same [`Normalizer`] the live chat uses.
//!   User prompts come out as `UserMessage`. Sidechain (subagent) and meta lines are
//!   skipped.

use super::ChatError;
use super::normalize::{Normalizer, UserText, classify_user_text};
use crate::dto::{ChatEvent, SessionInfo};
use serde_json::Value;
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// At most this many sessions are listed.
pub const MAX_SESSIONS: usize = 200;
const TITLE_CHARS: usize = 80;
const PREVIEW_CHARS: usize = 160;

/// Claude Code's folder name for a working directory: every character that is not a letter or digit
/// becomes `-`.
pub fn encode_cwd(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// Sessions for `cwd` (or every project when `None`), newest first.
pub fn list_sessions(claude_home: &Path, cwd: Option<&str>) -> Result<Vec<SessionInfo>, ChatError> {
    let projects = claude_home.join("projects");
    let dirs: Vec<PathBuf> = match cwd {
        Some(c) => vec![projects.join(encode_cwd(c.trim_end_matches(['/', '\\'])))],
        None => match std::fs::read_dir(&projects) {
            Ok(rd) => rd.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).collect(),
            Err(_) => return Ok(Vec::new()),
        },
    };
    let mut files: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let modified = entry.metadata().and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH);
            files.push((path, modified));
        }
    }
    // Newest files first so the cap keeps the recent ones; the final order uses the transcript times.
    files.sort_by(|a, b| b.1.cmp(&a.1));
    let mut out: Vec<SessionInfo> = files
        .into_iter()
        .filter_map(|(path, modified)| summarize(&path, modified))
        .take(MAX_SESSIONS)
        .collect();
    out.sort_by(|a, b| b.updated_ms.cmp(&a.updated_ms));
    Ok(out)
}

/// One transcript as chat events.
pub fn load_history(claude_home: &Path, session_id: &str) -> Result<Vec<ChatEvent>, ChatError> {
    let path = find_transcript(claude_home, session_id)?;
    let file = std::fs::File::open(&path).map_err(|e| ChatError::Io(format!("Could not open that session: {e}")))?;
    let mut normalizer = Normalizer::default();
    let mut events = Vec::new();
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else { break };
        let Some(v) = conversation_line(&line) else { continue };
        // The live normalizer reads user text the same way: Claude Code's wrappers and the compaction summary
        // never come back as the owner's words.
        events.extend(normalizer.feed(&v, &line));
    }
    Ok(events)
}

fn find_transcript(claude_home: &Path, session_id: &str) -> Result<PathBuf, ChatError> {
    let valid = !session_id.is_empty() && session_id.len() <= 64 && session_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !valid {
        return Err(ChatError::Invalid("That session id is not valid.".into()));
    }
    let name = format!("{session_id}.jsonl");
    let projects = claude_home.join("projects");
    if let Ok(rd) = std::fs::read_dir(&projects) {
        for entry in rd.filter_map(Result::ok) {
            let candidate = entry.path().join(&name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(ChatError::NotFound("That session is no longer on this computer.".into()))
}

/// A user or assistant line of the main conversation (not a subagent's, not bookkeeping), or a compaction
/// boundary (`system/compact_boundary`, which has no `message`).
fn conversation_line(line: &str) -> Option<Value> {
    let quick = line.trim_start();
    let boundary = quick.contains("\"compact_boundary\"");
    if !(boundary || quick.contains("\"type\":\"user\"") || quick.contains("\"type\":\"assistant\"")) {
        return None;
    }
    let v: Value = serde_json::from_str(quick).ok()?;
    let kind = str_at(&v, "type");
    let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    if kind == "system" && str_at(&v, "subtype") == "compact_boundary" {
        return (!flag("isSidechain")).then_some(v);
    }
    if kind != "user" && kind != "assistant" {
        return None;
    }
    if flag("isSidechain") || flag("isMeta") || v.get("message").is_none() {
        return None;
    }
    Some(v)
}

fn summarize(path: &Path, modified: std::time::SystemTime) -> Option<SessionInfo> {
    let session_id = path.file_stem()?.to_str()?.to_string();
    let file = std::fs::File::open(path).ok()?;
    let mut custom_title: Option<String> = None;
    let mut ai_title: Option<String> = None;
    let mut first_prompt: Option<String> = None;
    let mut last_text: Option<String> = None;
    let mut cwd: Option<String> = None;
    let mut updated: Option<i64> = None;
    let mut created: Option<i64> = None;
    let mut prompts = 0u32;
    let mut assistant_ids: HashSet<String> = HashSet::new();

    for line in BufReader::new(file).lines() {
        let Ok(line) = line else { break };
        let head = line.trim_start();
        if head.contains("\"type\":\"custom-title\"") || head.contains("\"type\":\"ai-title\"") {
            if let Ok(v) = serde_json::from_str::<Value>(head) {
                if let Some(t) = v.get("customTitle").and_then(Value::as_str) {
                    custom_title = Some(t.to_string());
                }
                if let Some(t) = v.get("aiTitle").and_then(Value::as_str) {
                    ai_title = Some(t.to_string());
                }
            }
            continue;
        }
        let Some(v) = conversation_line(&line) else { continue };
        if str_at(&v, "type") == "system" {
            continue;
        }
        if cwd.is_none() {
            cwd = v.get("cwd").and_then(Value::as_str).map(String::from);
        }
        if let Some(ts) = v.get("timestamp").and_then(Value::as_str).and_then(parse_rfc3339_ms) {
            updated = Some(updated.map_or(ts, |u| u.max(ts)));
            created = Some(created.map_or(ts, |c| c.min(ts)));
        }
        if str_at(&v, "type") == "user" {
            if let Some(Value::String(s)) = v.pointer("/message/content") {
                let flag = v.get("isCompactSummary").and_then(Value::as_bool).unwrap_or(false);
                // The compaction summary and command output are not prompts; a command counts as `/name args`.
                if let UserText::Prompt(p) = classify_user_text(s, flag) {
                    prompts += 1;
                    if first_prompt.is_none() {
                        first_prompt = Some(p);
                    }
                }
            }
        } else {
            let id = v.pointer("/message/id").and_then(Value::as_str).unwrap_or_default();
            assistant_ids.insert(id.to_string());
            let text: String = v
                .pointer("/message/content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|b| str_at(b, "type") == "text")
                .map(|b| str_at(b, "text"))
                .collect();
            if !text.trim().is_empty() {
                last_text = Some(text);
            }
        }
    }
    let messages = prompts + assistant_ids.len() as u32;
    if messages == 0 {
        return None;
    }
    let fallback_ms = modified.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let title = custom_title.or(ai_title).or(first_prompt).unwrap_or_else(|| "Untitled session".into());
    Some(SessionInfo {
        session_id,
        cwd: cwd.unwrap_or_default(),
        title: one_line(&title, TITLE_CHARS),
        preview: last_text.map(|t| one_line(&t, PREVIEW_CHARS)).unwrap_or_default(),
        updated_ms: updated.unwrap_or(fallback_ms),
        messages,
        created_ms: created,
    })
}

/// Collapses whitespace and cuts to `max` characters (with an ellipsis when cut).
fn one_line(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut cut: String = flat.chars().take(max - 1).collect();
    cut = cut.trim_end().to_string();
    cut.push('…');
    cut
}

fn str_at<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// `2026-12-10T09:00:03.123Z` (or with an offset) to epoch milliseconds.
pub fn parse_rfc3339_ms(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, sec) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?, num(17..19)?);
    let mut i = 19;
    let mut ms = 0i64;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let frac = &s[start..i];
        let padded: String = frac.chars().chain("000".chars()).take(3).collect();
        ms = padded.parse().ok()?;
    }
    let offset_min = match b.get(i) {
        Some(b'Z') | Some(b'z') => 0,
        Some(&sign @ (b'+' | b'-')) => {
            let oh = num(i + 1..i + 3)?;
            let om = num(i + 4..i + 6)?;
            let m = oh * 60 + om;
            if sign == b'+' { m } else { -m }
        }
        _ => return None,
    };
    let days = days_from_civil(y, mo, d);
    Some(((days * 86_400 + h * 3_600 + mi * 60 + sec) - offset_min * 60) * 1_000 + ms)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_transcript_timestamps() {
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339_ms("2026-12-10T09:00:03.000Z"), Some(1_796_893_203_000));
        assert_eq!(parse_rfc3339_ms("2026-12-10T09:00:03.5Z"), Some(1_796_893_203_500));
        assert_eq!(parse_rfc3339_ms("2026-12-10T10:00:03+01:00"), Some(1_796_893_203_000));
        assert_eq!(parse_rfc3339_ms("yesterday"), None);
    }

    #[test]
    fn one_line_collapses_and_cuts() {
        assert_eq!(one_line("a\n  b", 10), "a b");
        assert_eq!(one_line("abcdefghijkl", 5), "abcd…");
    }
}
