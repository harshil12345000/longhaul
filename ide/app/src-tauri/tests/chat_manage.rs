//! Chat management: rename, pin and archive marks kept in our own json (never in Claude's transcript),
//! delete that MOVES the transcript into the app's trash folder, restore that puts it back byte identical, refusals
//! (a path outside the account's projects folder, a running chat, a bad id), purge of items older than 7 days, plus
//! the slim startup flags and the startup counts read from `system/init`. Temp folders and fake transcripts only;
//! no real provider is called.

use longhaul_app_lib::chat::args::{SessionArg, build_args};
use longhaul_app_lib::chat::manage::{ChatManage, DAY_MS, MarkStore, TRASH_DAYS, Trash, ensure_inside};
use longhaul_app_lib::chat::normalize::Normalizer;
use longhaul_app_lib::chat::{ChatConfig, ChatManager, ChatSink};
use longhaul_app_lib::dto::{ChatEvent, ChatStartOpts};
use longhaul_app_lib::system::proc::Launcher;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

const S1: &str = "11111111-1111-4111-8111-111111111111";
const S2: &str = "22222222-2222-4222-8222-222222222222";
const NOW: i64 = 1_800_000_000_000;

/// `<home>/projects/<project>/<id>.jsonl` with some bytes, plus a side folder `<id>/` with one file.
fn fake_transcript(home: &Path, project: &str, id: &str) -> (PathBuf, Vec<u8>) {
    let dir = home.join("projects").join(project);
    std::fs::create_dir_all(dir.join(id).join("subagents")).expect("dirs");
    std::fs::write(dir.join(id).join("subagents").join("a.jsonl"), b"{\"side\":1}\n").expect("side");
    let bytes = format!("{{\"type\":\"user\",\"sessionId\":\"{id}\",\"message\":{{\"content\":\"hi \\u00e9\"}}}}\r\n{{\"x\":[1,2,3]}}\n").into_bytes();
    let path = dir.join(format!("{id}.jsonl"));
    std::fs::write(&path, &bytes).expect("transcript");
    (path, bytes)
}

// ------------------------------------------------------------------------------------------------
// Marks: rename, pin, archive
// ------------------------------------------------------------------------------------------------

#[test]
fn rename_pin_and_archive_survive_a_restart_and_never_touch_the_transcript() {
    let data = tempfile::tempdir().expect("tmp");
    let home = tempfile::tempdir().expect("tmp");
    let (path, bytes) = fake_transcript(home.path(), "C--work", S1);
    {
        let marks = MarkStore::open(data.path());
        let m = marks.rename(S1, Some("  Checkout flow  ")).expect("rename");
        assert_eq!(m.title.as_deref(), Some("Checkout flow"), "trimmed");
        marks.pin(S1, true).expect("pin");
        marks.archive(S2, true).expect("archive");
    }
    let again = MarkStore::open(data.path());
    let list = again.list();
    let a = list.iter().find(|m| m.session_id == S1).expect("S1 kept");
    assert_eq!(a.title.as_deref(), Some("Checkout flow"));
    assert!(a.pinned && !a.archived);
    assert!(list.iter().any(|m| m.session_id == S2 && m.archived && !m.pinned));
    assert_eq!(std::fs::read(&path).expect("read"), bytes, "Claude's own transcript is never edited");
    // An empty title clears the override; a mark with nothing left is dropped.
    again.rename(S1, Some("   ")).expect("clear");
    again.pin(S1, false).expect("unpin");
    assert!(MarkStore::open(data.path()).list().iter().all(|m| m.session_id != S1));
    // No temp file is left behind by the atomic writes.
    let leftovers: Vec<_> = std::fs::read_dir(data.path()).expect("dir").filter_map(Result::ok).filter(|e| e.file_name().to_string_lossy().contains("tmp")).collect();
    assert!(leftovers.is_empty(), "atomic writes leave no temp file");
}

#[test]
fn marks_refuse_bad_ids_and_overlong_titles() {
    let data = tempfile::tempdir().expect("tmp");
    let marks = MarkStore::open(data.path());
    assert!(marks.rename("../evil", Some("x")).is_err());
    assert!(marks.pin("", true).is_err());
    assert!(marks.rename(S1, Some(&"a".repeat(201))).is_err(), "titles are at most 200 characters");
    assert!(marks.rename(S1, Some("line\nbreak")).is_ok(), "a line break becomes a space");
    assert_eq!(marks.list()[0].title.as_deref(), Some("line break"));
}

#[test]
fn a_damaged_marks_file_starts_empty_instead_of_failing() {
    let data = tempfile::tempdir().expect("tmp");
    std::fs::write(data.path().join("chat-marks.json"), b"{not json").expect("write");
    let marks = MarkStore::open(data.path());
    assert!(marks.list().is_empty());
    marks.pin(S1, true).expect("still works");
}

// ------------------------------------------------------------------------------------------------
// Read and unread
// ------------------------------------------------------------------------------------------------

#[test]
fn the_unread_flag_survives_a_restart_and_a_read_chat_with_no_other_mark_is_dropped() {
    let data = tempfile::tempdir().expect("tmp");
    {
        let marks = MarkStore::open(data.path());
        let m = marks.unread(S1, true).expect("unread");
        assert!(m.unread && !m.pinned && !m.archived && m.title.is_none());
        marks.pin(S2, true).expect("pin");
        marks.unread(S2, true).expect("unread");
    }
    let again = MarkStore::open(data.path());
    assert!(again.list().iter().any(|m| m.session_id == S1 && m.unread), "unread is kept across a restart");
    // Read again: S1 had nothing else, so its entry goes; S2 stays pinned.
    let m = again.unread(S1, false).expect("read");
    assert!(!m.unread);
    let list = MarkStore::open(data.path()).list();
    assert!(list.iter().all(|m| m.session_id != S1), "a read chat with no other mark has no entry");
    assert!(list.iter().any(|m| m.session_id == S2 && m.pinned && m.unread));
    assert!(again.unread("../evil", true).is_err(), "bad ids are refused");
}

#[test]
fn mark_all_read_clears_every_given_chat_in_one_write_and_skips_bad_ids() {
    let data = tempfile::tempdir().expect("tmp");
    let marks = MarkStore::open(data.path());
    marks.unread(S1, true).expect("unread");
    marks.unread(S2, true).expect("unread");
    marks.archive(S2, true).expect("archive");
    let changed = marks.read_all(&[S1.to_string(), S2.to_string(), "../evil".to_string()]).expect("read all");
    assert_eq!(changed.len(), 2, "only the chats that were unread change");
    let list = MarkStore::open(data.path()).list();
    assert!(list.iter().all(|m| !m.unread));
    assert!(list.iter().any(|m| m.session_id == S2 && m.archived), "other marks stay");
}

#[test]
fn a_marks_file_from_before_the_unread_flag_still_loads() {
    let data = tempfile::tempdir().expect("tmp");
    let old = format!("[{{\"session_id\":\"{S1}\",\"title\":\"Old\",\"pinned\":true,\"archived\":false}}]");
    std::fs::write(data.path().join("chat-marks.json"), old).expect("write");
    let list = MarkStore::open(data.path()).list();
    assert_eq!(list.len(), 1);
    assert!(list[0].pinned && !list[0].unread);
}

// ------------------------------------------------------------------------------------------------
// Trash: delete moves, restore puts back, refusals, purge
// ------------------------------------------------------------------------------------------------

#[test]
fn delete_moves_the_transcript_and_restore_puts_it_back_byte_identical() {
    let data = tempfile::tempdir().expect("tmp");
    let home = tempfile::tempdir().expect("tmp");
    let (path, bytes) = fake_transcript(home.path(), "C--work-demo-shop", S1);
    let side = path.parent().expect("dir").join(S1).join("subagents").join("a.jsonl");
    let trash = Trash::open(data.path());

    let item = trash.delete(home.path(), "claude-default", S1, "Checkout flow", false, NOW).expect("delete");
    assert!(!path.exists(), "the transcript left the projects folder");
    assert!(!side.exists(), "its side folder moved with it");
    assert_eq!(item.session_id, S1);
    assert_eq!(item.title, "Checkout flow");
    assert_eq!(item.purge_ms, NOW + TRASH_DAYS as i64 * DAY_MS);
    // Moved, not erased: the same bytes sit in the trash folder.
    let in_trash: Vec<PathBuf> = walk(&data.path().join("chat-trash")).into_iter().filter(|p| p.extension().is_some_and(|e| e == "jsonl")).collect();
    assert!(in_trash.iter().any(|p| std::fs::read(p).ok().as_deref() == Some(&bytes[..])), "the bytes are kept in the trash");
    assert_eq!(trash.list().len(), 1);

    // The list survives a restart.
    let trash = Trash::open(data.path());
    assert_eq!(trash.list()[0].id, item.id);
    let back = trash.restore(&item.id).expect("restore");
    assert_eq!(back.session_id, S1);
    assert_eq!(std::fs::read(&path).expect("back"), bytes, "byte identical after restore");
    assert_eq!(std::fs::read(&side).expect("side back"), b"{\"side\":1}\n");
    assert!(trash.list().is_empty());
    assert!(trash.restore(&item.id).is_err(), "restoring twice is refused in plain words");
}

#[test]
fn restore_refuses_when_a_file_is_already_back_in_place() {
    let data = tempfile::tempdir().expect("tmp");
    let home = tempfile::tempdir().expect("tmp");
    let (path, _) = fake_transcript(home.path(), "C--work", S1);
    let trash = Trash::open(data.path());
    let item = trash.delete(home.path(), "claude-default", S1, "Chat", false, NOW).expect("delete");
    std::fs::write(&path, b"new").expect("someone wrote a new one");
    let err = trash.restore(&item.id).expect_err("refused");
    assert!(err.to_string().contains("already"), "{err}");
    assert_eq!(std::fs::read(&path).expect("kept"), b"new", "the newer file is left alone");
    assert_eq!(trash.list().len(), 1, "the trashed copy stays in the trash");
}

#[test]
fn a_path_outside_the_projects_folder_is_refused() {
    let home = tempfile::tempdir().expect("tmp");
    let elsewhere = tempfile::tempdir().expect("tmp");
    std::fs::create_dir_all(home.path().join("projects")).expect("projects");
    let outside = elsewhere.path().join("notes.jsonl");
    std::fs::write(&outside, b"keep me").expect("write");
    let err = ensure_inside(&home.path().join("projects"), &outside).expect_err("refused");
    assert!(err.to_string().contains("outside"), "{err}");
    let sneaky = home.path().join("projects").join("..").join("..").join(elsewhere.path().file_name().expect("name")).join("notes.jsonl");
    assert!(ensure_inside(&home.path().join("projects"), &sneaky).is_err(), "dot dot is resolved before the check");
    assert_eq!(std::fs::read(&outside).expect("kept"), b"keep me");

    // Through delete: ids that try to leave the folder are refused before any file is looked at.
    let data = tempfile::tempdir().expect("tmp");
    let trash = Trash::open(data.path());
    for bad in ["../notes", "..\\notes", "a/b", "", "C:\\x"] {
        assert!(trash.delete(home.path(), "claude-default", bad, "x", false, NOW).is_err(), "{bad:?} refused");
    }
    assert!(trash.delete(home.path(), "claude-default", S2, "x", false, NOW).is_err(), "a chat that is not there is refused");
    assert!(trash.list().is_empty());
}

#[test]
fn a_running_chat_is_refused_and_left_in_place() {
    let data = tempfile::tempdir().expect("tmp");
    let home = tempfile::tempdir().expect("tmp");
    let (path, bytes) = fake_transcript(home.path(), "C--work", S1);
    let trash = Trash::open(data.path());
    let err = trash.delete(home.path(), "claude-default", S1, "Chat", true, NOW).expect_err("refused");
    assert!(err.to_string().contains("running"), "{err}");
    assert_eq!(std::fs::read(&path).expect("kept"), bytes);
    assert!(trash.list().is_empty());
}

#[test]
fn purge_removes_only_trashed_items_older_than_seven_days() {
    let data = tempfile::tempdir().expect("tmp");
    let home = tempfile::tempdir().expect("tmp");
    let (_p1, _) = fake_transcript(home.path(), "C--work", S1);
    let (p2, b2) = fake_transcript(home.path(), "C--work", S2);
    let keep = home.path().join("projects").join("C--work").join("33333333-3333-4333-8333-333333333333.jsonl");
    std::fs::write(&keep, b"live chat").expect("live");
    let trash = Trash::open(data.path());
    let old = trash.delete(home.path(), "claude-default", S1, "Old", false, NOW - 8 * DAY_MS).expect("old");
    let young = trash.delete(home.path(), "claude-default", S2, "Young", false, NOW - 6 * DAY_MS).expect("young");
    assert_eq!(trash.purge_older(NOW).expect("purge"), 1);
    let left = trash.list();
    assert_eq!(left.iter().map(|t| t.id.clone()).collect::<Vec<_>>(), vec![young.id.clone()]);
    assert!(!data.path().join("chat-trash").join(&old.id).exists(), "the old item's files are gone");
    assert_eq!(std::fs::read(&keep).expect("live kept"), b"live chat", "chats that were never deleted are untouched");
    trash.restore(&young.id).expect("young still restorable");
    assert_eq!(std::fs::read(&p2).expect("back"), b2);
    assert_eq!(trash.purge_older(NOW).expect("purge again"), 0);
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------
// Through the ChatManager: a live chat of this app counts as running
// ------------------------------------------------------------------------------------------------

fn fake_launcher(log: &Path) -> Launcher {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    Launcher {
        program: PathBuf::from("node"),
        prefix_args: vec![
            root.join("tests/chat_fixtures/fake_claude.mjs").to_string_lossy().into_owned(),
            "pong".into(),
            root.join("../../crates/longhaul-provider/tests/fixtures/claude").to_string_lossy().into_owned(),
            log.to_string_lossy().into_owned(),
            "--".into(),
        ],
    }
}

fn opts(cwd: &Path, resume: Option<&str>) -> ChatStartOpts {
    ChatStartOpts {
        cwd: cwd.to_string_lossy().into_owned(),
        model: Some("haiku".into()),
        effort: None,
        permission_mode: Some("default".into()),
        resume_session: resume.map(String::from),
        append_system_prompt: None,
        allowed_tools: vec![],
        add_dirs: vec![],
        lean: false,
        account_id: None,
        style_brief: None,
    }
}

#[tokio::test]
async fn the_manager_refuses_to_delete_a_chat_it_is_running_and_allows_it_after_close() {
    let dir = tempfile::tempdir().expect("tmp");
    let home = dir.path().join("claude-home");
    let cwd = dir.path().join("work");
    std::fs::create_dir_all(&cwd).expect("cwd");
    let (path, bytes) = fake_transcript(&home, "C--work", S1);
    let mgr = ChatManager::new(ChatConfig { launcher: Some(fake_launcher(&dir.path().join("fake.log"))), claude_home: home.clone() });
    let manage = ChatManage::open(&dir.path().join("data"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let sink: ChatSink = Arc::new(move |e| {
        let _ = tx.send(e);
    });
    let info = mgr.start(opts(&cwd, Some(S1)), sink).await.expect("start");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let e = tokio::time::timeout_at(deadline, rx.recv()).await.expect("timed out").expect("open");
        if matches!(e, ChatEvent::Started { .. }) {
            break;
        }
    }
    assert!(mgr.is_running(S1));
    let shown = manage.transcript_path(&mgr, S1, None).expect("path for Reveal");
    assert!(shown.ends_with(format!("{S1}.jsonl")));
    assert!(manage.transcript_path(&mgr, "../x", None).is_err());
    let err = manage.delete(&mgr, S1, None, "Chat", NOW).await.expect_err("running refused");
    assert!(err.to_string().contains("running"), "{err}");
    assert_eq!(std::fs::read(&path).expect("kept"), bytes);
    mgr.close(&info.chat_id).await.expect("close");
    assert!(!mgr.is_running(S1));
    let item = manage.delete(&mgr, S1, None, "Chat", NOW).await.expect("deleted after close");
    assert!(!path.exists());
    manage.trash.restore(&item.id).expect("restore");
    assert_eq!(std::fs::read(&path).expect("back"), bytes);
}

// ------------------------------------------------------------------------------------------------
// Slim startup flags and the startup counts
// ------------------------------------------------------------------------------------------------

#[test]
fn slim_startup_adds_the_lean_flags_and_keeps_slash_commands() {
    let session = SessionArg::New(S1.into());
    let mut o = opts(Path::new("C:\\work"), None);
    let off = build_args(&o, &session).expect("args");
    for flag in ["--strict-mcp-config", "--setting-sources", "--disable-slash-commands"] {
        assert!(!off.iter().any(|a| a == flag), "{flag} absent when slim is off");
    }
    o.lean = true;
    let on = build_args(&o, &session).expect("args");
    assert!(on.iter().any(|a| a == "--strict-mcp-config"), "global MCP servers skipped");
    let i = on.iter().position(|a| a == "--setting-sources").expect("setting sources");
    assert_eq!(on[i + 1], "project", "only the project's own settings");
    assert!(!on.iter().any(|a| a == "--disable-slash-commands"), "/compact must still reach the CLI");
    assert!(on.iter().any(|a| a == "--session-id"), "the chat keeps its session for history and resume");
    assert!(!on.iter().any(|a| a == "--no-session-persistence"));
}

#[test]
fn the_result_event_carries_the_context_window_the_cli_reports() {
    // Shape of a real 2.1.334 result (measured 11 Dec on claude-haiku-5-5: contextWindow 1000000).
    let line = serde_json::json!({
        "type": "result", "subtype": "success", "is_error": false, "result": "Hi", "duration_ms": 10, "num_turns": 1,
        "usage": {"input_tokens": 2, "output_tokens": 5, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 98574},
        "modelUsage": {"claude-haiku-5-5": {"inputTokens": 2, "contextWindow": 1000000, "maxOutputTokens": 128000}}
    })
    .to_string();
    let events = Normalizer::default().feed_line(&line);
    let Some(ChatEvent::TurnResult { context_window, .. }) = events.iter().find(|e| matches!(e, ChatEvent::TurnResult { .. })) else { panic!("{events:?}") };
    assert_eq!(*context_window, Some(1_000_000));
    let bare = serde_json::json!({"type": "result", "subtype": "success", "is_error": false, "result": "", "usage": {}}).to_string();
    let ev = Normalizer::default().feed_line(&bare);
    let Some(ChatEvent::TurnResult { context_window, .. }) = ev.iter().find(|e| matches!(e, ChatEvent::TurnResult { .. })) else { panic!("{ev:?}") };
    assert_eq!(*context_window, None, "no report, no guess");
}

#[test]
fn the_init_event_carries_the_startup_counts() {
    let line = serde_json::json!({
        "type": "system", "subtype": "init", "session_id": S1, "model": "claude-haiku-5-5", "cwd": "C:\\work",
        "tools": ["Bash", "Read", "mcp__a__x", "mcp__a__y", "mcp__b__z"],
        "mcp_servers": [{"name": "a", "status": "connected"}, {"name": "b", "status": "failed"}, {"name": "c", "status": "needs-auth"}],
        "slash_commands": ["compact", "review", "x"], "skills": ["s1", "s2"], "plugins": [{"name": "p"}], "agents": ["a1", "a2", "a3", "a4"]
    })
    .to_string();
    let events = Normalizer::default().feed_line(&line);
    let ChatEvent::Started { setup: Some(s), tools, .. } = &events[0] else { panic!("started with setup: {events:?}") };
    assert_eq!(tools.len(), 5);
    assert_eq!((s.tools, s.mcp_tools, s.mcp_servers, s.mcp_connected), (5, 3, 3, 1));
    assert_eq!((s.skills, s.plugins, s.agents, s.slash_commands), (2, 1, 4, 3));
    // An init without those lists (older CLI) still starts, with zero counts.
    let bare = serde_json::json!({"type": "system", "subtype": "init", "session_id": S1, "model": "m", "cwd": "c"}).to_string();
    let ev = Normalizer::default().feed_line(&bare);
    let ChatEvent::Started { setup: Some(s), .. } = &ev[0] else { panic!("started") };
    assert_eq!(s.mcp_servers, 0);
}
