//! Search across past chats: `chat_search(query, limit) -> Vec<ChatHit>`.
//!
//! Scans the Claude Code transcript folders (`<home>/projects/<encoded cwd>/<id>.jsonl`) of every Claude
//! account: the default login and each added account's config folder. READ ONLY: nothing here opens a file
//! for writing, and nothing is logged; the only message text that leaves this module is the short snippet
//! of a hit.
//!
//! Bounded work:
//! - at most [`SearchLimits::max_files`] transcripts, newest first (by file modification time);
//! - files are streamed line by line; a line is only parsed when it can hold what is searched for;
//! - a time box ([`SearchLimits::budget`], 1.5 s in the app): transcripts are not read after it runs out;
//! - an in memory index of each file's title, first prompt, project and last message time, keyed by the
//!   file's modification time, so a repeated search answers title matches without reading any file.
//!
//! Ranking: a match in the title or first prompt first, then a match in the conversation text, then a match
//! in the project path only; newest first inside each group. A session copied to another account (see
//! `chat_continue_on`) shows once: the copy with the newest message wins.

use super::history::parse_rfc3339_ms;
use crate::accounts::{AccountsState, CLAUDE_DEFAULT};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The longest snippet, ellipses included.
pub const SNIPPET_CHARS: usize = 160;
const TITLE_CHARS: usize = 80;
/// What the app scans per search.
pub const APP_LIMITS: SearchLimits = SearchLimits { max_files: 400, budget: Duration::from_millis(1500) };
/// The most hits one search returns.
pub const MAX_HITS: u32 = 50;

/// One past chat that matches.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct ChatHit {
    pub session_id: String,
    /// The custom title, else the AI title, else the first prompt (one line, at most 80 characters).
    pub title: String,
    /// The working folder the chat ran in, as Claude Code recorded it.
    pub project_path: String,
    /// One line around the match, at most 160 characters.
    pub snippet: String,
    /// The last message time, epoch milliseconds.
    pub when: i64,
    /// The account whose transcript folder holds the chat (`claude-default` for the default login).
    pub account_id: String,
}

/// One account's Claude home folder.
#[derive(Clone, Debug)]
pub struct SearchRoot {
    pub account_id: String,
    pub home: PathBuf,
}

#[derive(Clone, Copy, Debug)]
pub struct SearchLimits {
    pub max_files: usize,
    pub budget: Duration,
}

#[derive(Clone, Debug)]
struct Entry {
    mtime: SystemTime,
    title: String,
    first_prompt: String,
    cwd: String,
    when: i64,
    /// No user or assistant message at all: never a hit.
    empty: bool,
}

/// The index of titles and first prompts. One per app (see [`chat_search`]); tests make their own.
#[derive(Default)]
pub struct SearchIndex {
    cache: Mutex<HashMap<PathBuf, Entry>>,
}

struct File {
    path: PathBuf,
    mtime: SystemTime,
    account_id: String,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tier {
    Title,
    Text,
    Project,
}

impl SearchIndex {
    /// Chats matching `query` (case insensitive, whitespace collapsed), at most `limit`.
    pub fn search(&self, roots: &[SearchRoot], query: &str, limit: usize, limits: SearchLimits) -> Vec<ChatHit> {
        let q = Folded::new(query);
        if q.chars.is_empty() || limit == 0 {
            return Vec::new();
        }
        let deadline = Instant::now() + limits.budget;
        let mut files = list_files(roots);
        let seen: HashSet<PathBuf> = files.iter().map(|f| f.path.clone()).collect();
        files.sort_by(|a, b| b.mtime.cmp(&a.mtime));
        files.truncate(limits.max_files);

        let mut hits: Vec<(Tier, ChatHit)> = Vec::new();
        let mut pending: Vec<&File> = Vec::new();
        {
            let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            for f in &files {
                match cache.get(&f.path) {
                    Some(e) if e.mtime == f.mtime => match title_hit(f, e, &q) {
                        Some(Tier::Title) => hits.push((Tier::Title, hit(f, e, prompt_snippet(e, &q)))),
                        // A project match may still be a text match: read it if there is time.
                        _ if !e.empty => pending.push(f),
                        _ => {}
                    },
                    _ => pending.push(f),
                }
            }
        }

        for f in pending {
            if Instant::now() >= deadline {
                break;
            }
            let Some((entry, text_snippet)) = scan(&f.path, f.mtime, &q, deadline) else { continue };
            let tier = title_hit(f, &entry, &q);
            match (tier, text_snippet) {
                (Some(Tier::Title), _) => hits.push((Tier::Title, hit(f, &entry, prompt_snippet(&entry, &q)))),
                (_, Some(s)) => hits.push((Tier::Text, hit(f, &entry, s))),
                (Some(t), None) => hits.push((t, hit(f, &entry, prompt_snippet(&entry, &q)))),
                (None, None) => {}
            }
            self.cache.lock().unwrap_or_else(|e| e.into_inner()).insert(f.path.clone(), entry);
        }
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).retain(|p, _| seen.contains(p));

        // One hit per session: the copy with the newest message.
        let mut best: HashMap<String, (Tier, ChatHit)> = HashMap::new();
        for (tier, h) in hits {
            match best.get(&h.session_id) {
                Some((_, b)) if b.when >= h.when => {}
                _ => {
                    best.insert(h.session_id.clone(), (tier, h));
                }
            }
        }
        let mut out: Vec<(Tier, ChatHit)> = best.into_values().collect();
        out.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.when.cmp(&a.1.when)).then(a.1.session_id.cmp(&b.1.session_id)));
        out.into_iter().take(limit).map(|(_, h)| h).collect()
    }
}

fn list_files(roots: &[SearchRoot]) -> Vec<File> {
    let mut out = Vec::new();
    for root in roots {
        let Ok(projects) = std::fs::read_dir(root.home.join("projects")) else { continue };
        for dir in projects.filter_map(Result::ok) {
            let Ok(rd) = std::fs::read_dir(dir.path()) else { continue };
            for entry in rd.filter_map(Result::ok) {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                    continue;
                }
                let Ok(meta) = entry.metadata() else { continue };
                if !meta.is_file() {
                    continue;
                }
                out.push(File { path, mtime: meta.modified().unwrap_or(UNIX_EPOCH), account_id: root.account_id.clone() });
            }
        }
    }
    out
}

fn title_hit(f: &File, e: &Entry, q: &Folded) -> Option<Tier> {
    if e.empty {
        return None;
    }
    if q.find(&e.title).is_some() || q.find(&e.first_prompt).is_some() {
        Some(Tier::Title)
    } else if q.find(&e.cwd).is_some() || q.find(&f.path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).is_some() {
        Some(Tier::Project)
    } else {
        None
    }
}

fn hit(f: &File, e: &Entry, snippet: String) -> ChatHit {
    ChatHit {
        session_id: f.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        title: e.title.clone(),
        project_path: e.cwd.clone(),
        snippet,
        when: e.when,
        account_id: f.account_id.clone(),
    }
}

/// The first prompt around the match (or its start), else the title.
fn prompt_snippet(e: &Entry, q: &Folded) -> String {
    let src = if e.first_prompt.trim().is_empty() { &e.title } else { &e.first_prompt };
    window(src, q)
}

/// Reads one transcript: its index entry and, when the conversation text matches, a snippet. Stops reading
/// text (but not the index fields) once a match is found; gives up at the deadline (nothing is cached then).
fn scan(path: &Path, mtime: SystemTime, q: &Folded, deadline: Instant) -> Option<(Entry, Option<String>)> {
    let file = std::fs::File::open(path).ok()?;
    let mut custom_title: Option<String> = None;
    let mut ai_title: Option<String> = None;
    let mut first_prompt: Option<String> = None;
    let mut cwd: Option<String> = None;
    let mut when: Option<i64> = None;
    let mut any = false;
    let mut snippet: Option<String> = None;
    for (n, line) in BufReader::new(file).lines().enumerate() {
        if n % 256 == 255 && Instant::now() >= deadline {
            return None;
        }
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
        let is_user = head.contains("\"type\":\"user\"");
        if !is_user && !head.contains("\"type\":\"assistant\"") {
            continue;
        }
        if let Some(ts) = quick_str(head, "\"timestamp\":\"").and_then(parse_rfc3339_ms) {
            when = Some(when.map_or(ts, |w| w.max(ts)));
        }
        let needs_prompt = is_user && first_prompt.is_none();
        let needs_cwd = cwd.is_none();
        let may_match = snippet.is_none() && q.may_be_in_raw(head);
        if !(needs_prompt || needs_cwd || may_match) {
            any = true;
            continue;
        }
        let Some(v) = conversation_value(head) else { continue };
        any = true;
        if needs_cwd {
            cwd = v.get("cwd").and_then(Value::as_str).map(String::from);
        }
        if needs_prompt && let Some(Value::String(s)) = v.pointer("/message/content") {
            first_prompt = Some(s.clone());
        }
        if may_match {
            let text = message_text(&v);
            if q.find(&text).is_some() {
                snippet = Some(window(&text, q));
            }
        }
    }
    let first = first_prompt.map(|p| one_line(&p, 4 * SNIPPET_CHARS)).unwrap_or_default();
    let title = custom_title.or(ai_title).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| if first.is_empty() { "Untitled chat".into() } else { first.clone() });
    let fallback = mtime.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let entry = Entry { mtime, title: one_line(&title, TITLE_CHARS), first_prompt: first, cwd: cwd.unwrap_or_default(), when: when.unwrap_or(fallback), empty: !any };
    Some((entry, snippet))
}

/// A user or assistant line of the main conversation (not a subagent's, not bookkeeping).
fn conversation_value(line: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(line).ok()?;
    let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
    if kind != "user" && kind != "assistant" {
        return None;
    }
    let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    if flag("isSidechain") || flag("isMeta") || v.get("message").is_none() {
        return None;
    }
    Some(v)
}

/// What the person wrote or the assistant said: prompt text and text blocks. Tool calls, tool output and
/// thinking are not searched.
fn message_text(v: &Value) -> String {
    match v.pointer("/message/content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

/// The string value after `key` (for example `"timestamp":"`), without parsing the line.
fn quick_str<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let start = line.find(key)? + key.len();
    let len = line[start..].find('"')?;
    Some(&line[start..start + len])
}

/// The query, folded for case insensitive matching (one lower case char per char, so positions line up).
struct Folded {
    chars: Vec<char>,
    /// The longest word, ASCII only and free of JSON escapes: a quick raw line filter. None: no filter.
    probe: Option<Vec<u8>>,
}

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

impl Folded {
    fn new(query: &str) -> Self {
        let flat = query.split_whitespace().collect::<Vec<_>>().join(" ");
        let chars: Vec<char> = flat.chars().map(fold).collect();
        let probe = flat
            .split(' ')
            .max_by_key(|w| w.len())
            .filter(|w| !w.is_empty() && w.is_ascii() && !w.contains(['"', '\\']) && w.bytes().all(|b| b >= 0x20))
            .map(|w| w.to_ascii_lowercase().into_bytes());
        Self { chars, probe }
    }

    /// Where the query starts in `text` after whitespace is collapsed, as a char index into that flat text.
    fn find(&self, text: &str) -> Option<usize> {
        let flat: Vec<char> = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().map(fold).collect();
        let n = self.chars.len();
        if n == 0 || flat.len() < n {
            return None;
        }
        (0..=flat.len() - n).find(|&i| flat[i..i + n] == self.chars[..])
    }

    /// False only when the raw JSON line cannot contain the query.
    fn may_be_in_raw(&self, line: &str) -> bool {
        let Some(p) = &self.probe else { return true };
        line.as_bytes().windows(p.len()).any(|w| w.eq_ignore_ascii_case(p))
    }
}

/// One line around the match, at most [`SNIPPET_CHARS`] characters, with an ellipsis where it was cut.
fn window(text: &str, q: &Folded) -> String {
    let flat: Vec<char> = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    if flat.len() <= SNIPPET_CHARS {
        return flat.into_iter().collect();
    }
    let at = q.find(text).unwrap_or(0);
    let room = SNIPPET_CHARS - 2;
    let lead = room.saturating_sub(q.chars.len()) / 3;
    let mut start = at.saturating_sub(lead);
    if start + room > flat.len() {
        start = flat.len() - room;
    }
    let (pre, end) = if start == 0 { (false, SNIPPET_CHARS - 1) } else { (true, start + room) };
    let end = end.min(flat.len());
    let mut s = String::new();
    if pre {
        s.push('…');
    }
    s.extend(&flat[start..end]);
    if end < flat.len() {
        s.push('…');
    }
    s
}

fn one_line(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut cut: String = flat.chars().take(max - 1).collect::<String>().trim_end().to_string();
    cut.push('…');
    cut
}

// ------------------------------------------------------------------------------------------------
// Tauri command
// ------------------------------------------------------------------------------------------------

fn app_index() -> &'static SearchIndex {
    static INDEX: OnceLock<SearchIndex> = OnceLock::new();
    INDEX.get_or_init(SearchIndex::default)
}

/// The default Claude login and every added Claude account.
pub fn roots_of(state: &AccountsState) -> Vec<SearchRoot> {
    let mut roots = vec![SearchRoot { account_id: CLAUDE_DEFAULT.into(), home: state.core.claude_home.clone() }];
    for a in state.core.list(state.settings.store()) {
        if a.kind == "claude"
            && let Some(dir) = a.config_dir
        {
            let home = PathBuf::from(dir);
            if !roots.iter().any(|r| r.home == home) {
                roots.push(SearchRoot { account_id: a.id, home });
            }
        }
    }
    roots
}

/// `chat_search(query, limit) -> Vec<ChatHit>`: past chats of every Claude account that match, read only.
#[tauri::command]
pub async fn chat_search(accounts: tauri::State<'_, AccountsState>, query: String, limit: u32) -> Result<Vec<ChatHit>, String> {
    let state = accounts.inner().clone();
    let limit = limit.clamp(1, MAX_HITS) as usize;
    tokio::task::spawn_blocking(move || app_index().search(&roots_of(&state), &query, limit, APP_LIMITS))
        .await
        .map_err(|_| "Could not search past chats.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_keeps_the_match_and_the_cap() {
        let q = Folded::new("needle");
        let text = format!("{}needle{}", "a ".repeat(300), " b".repeat(300));
        let w = window(&text, &q);
        assert!(w.contains("needle"));
        assert!(w.chars().count() <= SNIPPET_CHARS);
        assert!(w.starts_with('…') && w.ends_with('…'));
        let start = window(&format!("needle {}", "c ".repeat(300)), &q);
        assert!(start.starts_with("needle") && start.chars().count() <= SNIPPET_CHARS);
        let end = window(&format!("{} needle", "d ".repeat(300)), &q);
        assert!(end.ends_with("needle") && end.chars().count() <= SNIPPET_CHARS);
    }

    #[test]
    fn raw_probe_skips_lines_without_the_longest_word() {
        let q = Folded::new("the Quiet  hours");
        assert!(q.may_be_in_raw(r#"{"text":"QUIET\nhours"}"#));
        assert!(!q.may_be_in_raw(r#"{"text":"loud"}"#));
        assert!(Folded::new("café").may_be_in_raw("anything"), "no filter for non ASCII words");
    }
}
