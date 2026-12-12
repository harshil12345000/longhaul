//! Search across past chats: `chat::search` scans the Claude Code transcript folders of every
//! account, read only, newest first, with a file cap, a time box and an in memory index of titles and first
//! prompts keyed by file modification time. Everything runs on fake transcripts in temp folders.

use longhaul_app_lib::chat::search::{ChatHit, SNIPPET_CHARS, SearchIndex, SearchLimits, SearchRoot};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const PROJECT: &str = "C:/dev/tideline-mobile";

fn limits() -> SearchLimits {
    SearchLimits { max_files: 500, budget: Duration::from_secs(5) }
}

fn user(text: &str, ts: &str) -> String {
    json!({"type":"user","cwd":PROJECT,"timestamp":ts,"uuid":"u1","message":{"role":"user","content":text}}).to_string()
}

fn assistant(text: &str, ts: &str) -> String {
    json!({"type":"assistant","cwd":PROJECT,"timestamp":ts,"message":{"id":"m1","role":"assistant","content":[{"type":"text","text":text}]}})
        .to_string()
}

fn tool_result(text: &str, ts: &str) -> String {
    json!({"type":"user","cwd":PROJECT,"timestamp":ts,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":text}]}})
        .to_string()
}

fn ai_title(title: &str) -> String {
    json!({"type":"ai-title","aiTitle":title}).to_string()
}

/// Writes `<home>/projects/<folder>/<id>.jsonl` and sets its modification time `age_s` seconds in the past.
fn transcript(home: &Path, id: &str, lines: &[String], age_s: u64) -> PathBuf {
    let dir = home.join("projects").join("C--dev-tideline-mobile");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{id}.jsonl"));
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    set_age(&path, age_s);
    path
}

fn set_age(path: &Path, age_s: u64) {
    let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(age_s)).unwrap();
}

fn root(home: &Path, account: &str) -> SearchRoot {
    SearchRoot { account_id: account.into(), home: home.to_path_buf() }
}

fn ids(hits: &[ChatHit]) -> Vec<&str> {
    hits.iter().map(|h| h.session_id.as_str()).collect()
}

#[test]
fn finds_a_chat_by_its_title_with_project_time_and_account() {
    let tmp = tempfile::tempdir().unwrap();
    transcript(
        tmp.path(),
        "s-title",
        &[user("Fix the streak badge", "2026-12-10T09:00:00Z"), assistant("Done.", "2026-12-10T09:05:00Z"), ai_title("Streak badge colours")],
        10,
    );
    let hits = SearchIndex::default().search(&[root(tmp.path(), "claude-default")], "BADGE colours", 20, limits());
    assert_eq!(ids(&hits), vec!["s-title"]);
    let h = &hits[0];
    assert_eq!(h.title, "Streak badge colours");
    assert_eq!(h.project_path, PROJECT);
    assert_eq!(h.account_id, "claude-default");
    assert_eq!(h.when, 1_796_893_500_000, "the newest message time");
    assert!(!h.snippet.is_empty());
}

#[test]
fn finds_text_deep_in_a_transcript_with_a_short_snippet_around_the_match() {
    let tmp = tempfile::tempdir().unwrap();
    let long = format!("{} the quiet hours rule now blocks reminders after 22:00 {}", "word ".repeat(200), "tail ".repeat(200));
    transcript(
        tmp.path(),
        "s-body",
        &[user("Look at the reminders", "2026-12-10T09:00:00Z"), assistant("Reading.", "2026-12-10T09:01:00Z"), assistant(&long, "2026-12-10T09:02:00Z")],
        10,
    );
    let hits = SearchIndex::default().search(&[root(tmp.path(), "claude-default")], "quiet hours", 20, limits());
    assert_eq!(ids(&hits), vec!["s-body"]);
    let snip = &hits[0].snippet;
    assert!(snip.to_lowercase().contains("quiet hours"), "{snip}");
    assert!(snip.chars().count() <= SNIPPET_CHARS, "snippet has {} chars", snip.chars().count());
    assert!(!snip.contains('\n'));
}

#[test]
fn a_prompt_match_collapses_whitespace() {
    let tmp = tempfile::tempdir().unwrap();
    transcript(tmp.path(), "s-prompt", &[user("Please   check\nthe weekly   summary", "2026-12-10T09:00:00Z")], 10);
    let hits = SearchIndex::default().search(&[root(tmp.path(), "a")], "weekly summary", 20, limits());
    assert_eq!(ids(&hits), vec!["s-prompt"]);
    assert!(hits[0].snippet.contains("check the weekly summary"), "{}", hits[0].snippet);
}

#[test]
fn tool_output_and_subagent_lines_are_not_searched() {
    let tmp = tempfile::tempdir().unwrap();
    let side = json!({"type":"assistant","isSidechain":true,"cwd":PROJECT,"timestamp":"2026-12-10T09:03:00Z","message":{"id":"m9","content":[{"type":"text","text":"zebra crossing"}]}}).to_string();
    transcript(
        tmp.path(),
        "s-tools",
        &[user("hello", "2026-12-10T09:00:00Z"), tool_result("zebra crossing in a file", "2026-12-10T09:01:00Z"), side],
        10,
    );
    let hits = SearchIndex::default().search(&[root(tmp.path(), "a")], "zebra", 20, limits());
    assert!(hits.is_empty(), "{hits:?}");
}

#[test]
fn empty_query_and_missing_folders_return_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    transcript(tmp.path(), "s1", &[user("anything", "2026-12-10T09:00:00Z")], 10);
    let index = SearchIndex::default();
    assert!(index.search(&[root(tmp.path(), "a")], "   ", 20, limits()).is_empty());
    assert!(index.search(&[root(&tmp.path().join("nope"), "a")], "anything", 20, limits()).is_empty());
}

#[test]
fn title_matches_come_first_then_newest_and_the_limit_holds() {
    let tmp = tempfile::tempdir().unwrap();
    transcript(tmp.path(), "old-title", &[user("Checkout flow", "2026-12-01T09:00:00Z")], 500);
    transcript(tmp.path(), "new-body", &[user("start", "2026-12-10T09:00:00Z"), assistant("the checkout page is fine", "2026-12-10T09:01:00Z")], 10);
    transcript(tmp.path(), "mid-body", &[user("start", "2026-12-05T09:00:00Z"), assistant("checkout again", "2026-12-05T09:01:00Z")], 100);
    let index = SearchIndex::default();
    let hits = index.search(&[root(tmp.path(), "a")], "checkout", 20, limits());
    assert_eq!(ids(&hits), vec!["old-title", "new-body", "mid-body"]);
    let two = index.search(&[root(tmp.path(), "a")], "checkout", 2, limits());
    assert_eq!(ids(&two), vec!["old-title", "new-body"]);
}

#[test]
fn every_account_is_searched_and_a_copied_session_shows_once() {
    let work = tempfile::tempdir().unwrap();
    let personal = tempfile::tempdir().unwrap();
    transcript(work.path(), "shared", &[user("rota for reminders", "2026-12-09T09:00:00Z")], 200);
    transcript(personal.path(), "shared", &[user("rota for reminders", "2026-12-09T09:00:00Z"), assistant("ok", "2026-12-10T10:00:00Z")], 5);
    transcript(personal.path(), "only-personal", &[user("reminders rota v2", "2026-12-08T09:00:00Z")], 300);
    let hits = SearchIndex::default().search(&[root(work.path(), "work"), root(personal.path(), "personal")], "rota", 20, limits());
    let mut got: Vec<(&str, &str)> = hits.iter().map(|h| (h.session_id.as_str(), h.account_id.as_str())).collect();
    got.sort();
    assert_eq!(got, vec![("only-personal", "personal"), ("shared", "personal")], "the newest copy wins");
}

#[test]
fn the_file_cap_keeps_the_newest_files() {
    let tmp = tempfile::tempdir().unwrap();
    transcript(tmp.path(), "newest", &[user("lantern", "2026-12-10T09:00:00Z")], 1);
    transcript(tmp.path(), "older", &[user("lantern", "2026-12-09T09:00:00Z")], 1000);
    let hits = SearchIndex::default().search(&[root(tmp.path(), "a")], "lantern", 20, SearchLimits { max_files: 1, budget: Duration::from_secs(5) });
    assert_eq!(ids(&hits), vec!["newest"]);
}

#[test]
fn with_no_time_left_only_indexed_titles_answer_and_a_changed_file_is_reindexed() {
    let tmp = tempfile::tempdir().unwrap();
    let path = transcript(
        tmp.path(),
        "s-cache",
        &[user("Rewrite the hero", "2026-12-10T09:00:00Z"), assistant("the copy mentions harbour views", "2026-12-10T09:01:00Z")],
        100,
    );
    let index = SearchIndex::default();
    assert_eq!(ids(&index.search(&[root(tmp.path(), "a")], "hero", 20, limits())), vec!["s-cache"], "warms the index");
    let none = SearchLimits { max_files: 500, budget: Duration::ZERO };
    assert_eq!(ids(&index.search(&[root(tmp.path(), "a")], "hero", 20, none)), vec!["s-cache"], "titles come from the index");
    assert!(index.search(&[root(tmp.path(), "a")], "harbour", 20, none).is_empty(), "no time to read transcripts");

    std::fs::write(&path, [user("Rename the lighthouse page", "2026-12-10T11:00:00Z"), ai_title("Lighthouse page")].join("\n")).unwrap();
    set_age(&path, 1);
    let hits = index.search(&[root(tmp.path(), "a")], "lighthouse", 20, limits());
    assert_eq!(ids(&hits), vec!["s-cache"]);
    assert_eq!(hits[0].title, "Lighthouse page");
}
