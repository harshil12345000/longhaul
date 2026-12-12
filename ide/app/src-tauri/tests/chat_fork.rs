//! Conversation rewind and fork: a NEW session file holds the transcript of a chat up to a user
//! message (cut only at a user prompt, never inside a turn's tool results), the original file stays byte
//! identical, the new session is resumed with `--resume <new id>` (fake claude), bad requests are refused in
//! plain words, and "Also put the files back" uses the chat's own checkpoint. Temp folders only; the fake CLI
//! in `tests/chat_fixtures/fake_claude.mjs` stands in for Claude Code. No real provider is called.

use longhaul_app_lib::chat::fork::{ForkOpts, MAX_TRANSCRIPT_BYTES, plan_cut, write_fork};
use longhaul_app_lib::chat::history::encode_cwd;
use longhaul_app_lib::chat::{ChatConfig, ChatManager, ChatSink};
use longhaul_app_lib::dto::{ChatEvent, ChatStartOpts};
use longhaul_app_lib::system::proc::Launcher;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

const S1: &str = "11111111-1111-4111-8111-111111111111";
const CWD: &str = "C:\\work\\demo shop";

fn line(v: Value) -> String {
    let mut base = json!({"cwd": CWD, "sessionId": S1, "isSidechain": false, "userType": "external"});
    base.as_object_mut().expect("obj").extend(v.as_object().expect("obj").clone());
    base.to_string()
}

fn prompt(uuid: &str, text: &str) -> String {
    line(json!({"type":"user","uuid":uuid,"message":{"role":"user","content":text}}))
}

fn reply(id: &str, text: &str) -> String {
    line(json!({"type":"assistant","message":{"id":id,"role":"assistant","content":[{"type":"text","text":text}],"usage":{}}}))
}

/// Three prompts; the second and third have the same text. Turn one has a tool call, its result (a user line
/// that is NOT a prompt), a subagent line and a meta line.
fn transcript() -> Vec<String> {
    vec![
        json!({"type":"queue-operation","operation":"enqueue","sessionId":S1}).to_string(),
        prompt("u1", "Add a login page"),
        line(json!({"type":"user","isMeta":true,"message":{"role":"user","content":"<local-command-caveat>meta</local-command-caveat>"}})),
        line(json!({"type":"assistant","message":{"id":"m1","role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"a.txt"}}],"usage":{}}})),
        line(json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"hello"}]}})),
        line(json!({"type":"user","isSidechain":true,"message":{"role":"user","content":"Make it blue"}})),
        reply("m2", "Login page added."),
        prompt("u2", "Make it blue"),
        reply("m3", "It is blue."),
        prompt("u3", "Make  it\nblue"),
        reply("m4", "Still blue."),
        json!({"type":"custom-title","customTitle":"Login page","sessionId":S1}).to_string(),
    ]
}

fn joined(lines: &[String]) -> String {
    lines.join("\n") + "\n"
}

/// Byte offset where line `i` starts.
fn start_of(lines: &[String], i: usize) -> usize {
    lines[..i].iter().map(|l| l.len() + 1).sum()
}

// ------------------------------------------------------------------------------------------------
// The cut (pure)
// ------------------------------------------------------------------------------------------------

#[test]
fn rewind_cuts_just_before_the_chosen_prompt() {
    let lines = transcript();
    let text = joined(&lines);
    let cut = plan_cut(&text, "Make it blue", 0, false).expect("cut");
    assert_eq!(cut.end, start_of(&lines, 7), "everything before the second prompt, tool result and subagent line included");
    assert_eq!(cut.prompts, 1, "the meta line, the tool result and the subagent line are not prompts");
    assert_eq!(cut.title, "Login page", "the conversation's own title, even when it was set after the cut");
}

#[test]
fn fork_keeps_the_chosen_turn_and_stops_at_the_next_prompt() {
    let lines = transcript();
    let text = joined(&lines);
    let cut = plan_cut(&text, "Make it blue", 0, true).expect("cut");
    assert_eq!(cut.end, start_of(&lines, 9), "the second prompt and its reply, not the third prompt");
    assert_eq!(cut.prompts, 2);
    let last = plan_cut(&text, "Make it blue", 1, true).expect("last turn");
    assert_eq!(last.end, text.len(), "forking the last turn keeps the whole file");
    assert_eq!(last.title, "Login page", "the conversation's own title wins");
}

#[test]
fn the_same_text_twice_is_told_apart_by_its_occurrence() {
    let lines = transcript();
    let text = joined(&lines);
    let second = plan_cut(&text, "Make it blue", 1, false).expect("second occurrence");
    assert_eq!(second.end, start_of(&lines, 9), "white space differences do not matter, the occurrence does");
    let err = plan_cut(&text, "Make it blue", 2, false).expect_err("no third").to_string();
    assert!(err.contains("not found"), "{err}");
}

#[test]
fn bad_points_are_refused_in_plain_words() {
    let text = joined(&transcript());
    let err = plan_cut(&text, "Something never said", 0, false).expect_err("unknown").to_string();
    assert!(err.contains("not found in the saved conversation"), "{err}");
    let err = plan_cut(&text, "Add a login page", 0, false).expect_err("first").to_string();
    assert!(err.contains("first message"), "{err}");
    assert!(plan_cut(&text, "Add a login page", 0, true).is_ok(), "forking after the first turn is fine");
    let err = plan_cut(&text, "   ", 0, false).expect_err("empty").to_string();
    assert!(err.contains("which message"), "{err}");
}

// ------------------------------------------------------------------------------------------------
// The file (temp home)
// ------------------------------------------------------------------------------------------------

fn home_with_transcript() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("claude-home");
    let project = home.join("projects").join(encode_cwd(CWD));
    std::fs::create_dir_all(&project).expect("project");
    let original = project.join(format!("{S1}.jsonl"));
    std::fs::write(&original, joined(&transcript())).expect("write");
    (dir, home, original)
}

#[test]
fn write_fork_makes_a_new_session_beside_the_original_and_never_touches_it() {
    let (_dir, home, original) = home_with_transcript();
    let before = std::fs::read(&original).expect("read");
    let modified = std::fs::metadata(&original).expect("meta").modified().expect("mtime");

    let forked = write_fork(&home, S1, "Make it blue", 0, false).expect("fork");
    assert_ne!(forked.session_id, S1);
    assert_eq!(forked.path.parent(), original.parent(), "same project folder, so --resume finds it");
    assert_eq!(forked.path.file_name().and_then(|n| n.to_str()), Some(format!("{}.jsonl", forked.session_id).as_str()));
    assert_eq!(std::fs::read(&original).expect("read again"), before, "the original is byte identical");
    assert_eq!(std::fs::metadata(&original).expect("meta").modified().expect("mtime"), modified);

    let text = std::fs::read_to_string(&forked.path).expect("fork text");
    let got: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).expect("json line")).collect();
    let want = &transcript()[..7];
    assert_eq!(got.len(), want.len() + 1, "the lines before the cut and one title line");
    for (g, w) in got.iter().zip(want) {
        let mut w: Value = serde_json::from_str(w).expect("json");
        if w.get("sessionId").is_some() {
            w["sessionId"] = json!(forked.session_id);
        }
        assert_eq!(g, &w, "lines are copied as they were, only the session id changes");
    }
    let title = got.last().expect("title line");
    assert_eq!(title["type"], "custom-title");
    assert_eq!(title["customTitle"], "Login page (fork)");
    assert_eq!(title["sessionId"], json!(forked.session_id));
    assert!(!text.contains(S1), "no line still claims the old session");
    assert_eq!(forked.len, std::fs::metadata(&forked.path).expect("meta").len());
    let leftovers: Vec<_> = std::fs::read_dir(original.parent().expect("dir"))
        .expect("list")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.ends_with(".jsonl"))
        .collect();
    assert!(leftovers.is_empty(), "no temp file is left behind: {leftovers:?}");
}

#[test]
fn write_fork_refuses_bad_ids_missing_sessions_and_huge_files() {
    let (_dir, home, original) = home_with_transcript();
    for bad in ["../../etc/passwd", "", "a b"] {
        let err = write_fork(&home, bad, "Make it blue", 0, false).expect_err("bad id").to_string();
        assert!(err.contains("not valid"), "{bad}: {err}");
    }
    let err = write_fork(&home, "99999999-9999-4999-8999-999999999999", "Make it blue", 0, false).expect_err("missing").to_string();
    assert!(err.contains("not on this computer"), "{err}");
    let count = || std::fs::read_dir(original.parent().expect("dir")).expect("list").count();
    let n = count();
    assert!(write_fork(&home, S1, "never said", 0, false).is_err());
    assert_eq!(count(), n, "a refused fork writes nothing");

    let big = std::fs::OpenOptions::new().write(true).open(&original).expect("open");
    big.set_len(MAX_TRANSCRIPT_BYTES + 1).expect("grow");
    let err = write_fork(&home, S1, "Make it blue", 0, false).expect_err("huge").to_string();
    assert!(err.contains("too large"), "{err}");
}

// ------------------------------------------------------------------------------------------------
// The command path, against the fake CLI
// ------------------------------------------------------------------------------------------------

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/longhaul-provider/tests/fixtures/claude")
}

fn fake_script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/chat_fixtures/fake_claude.mjs")
}

struct Harness {
    mgr: ChatManager,
    log: PathBuf,
    home: PathBuf,
    cwd: PathBuf,
    _dir: tempfile::TempDir,
}

fn harness(mode: &str) -> Harness {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("fake.log");
    let cwd = dir.path().join("work");
    let home = dir.path().join("claude-home");
    std::fs::create_dir_all(&cwd).expect("cwd");
    let launcher = Launcher {
        program: PathBuf::from("node"),
        prefix_args: vec![
            fake_script().to_string_lossy().into_owned(),
            mode.to_string(),
            fixtures_dir().to_string_lossy().into_owned(),
            log.to_string_lossy().into_owned(),
            "--".to_string(),
        ],
    };
    let mgr = ChatManager::new(ChatConfig { launcher: Some(launcher), claude_home: home.clone() });
    Harness { mgr, log, home, cwd, _dir: dir }
}

fn opts(cwd: &Path, resume: Option<&str>) -> ChatStartOpts {
    ChatStartOpts {
        cwd: cwd.to_string_lossy().into_owned(),
        model: Some("haiku".into()),
        effort: Some("low".into()),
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

fn collector() -> (ChatSink, mpsc::UnboundedReceiver<ChatEvent>) {
    let (tx, rx) = mpsc::unbounded_channel();
    (Arc::new(move |e| {
        let _ = tx.send(e);
    }), rx)
}

async fn until(rx: &mut mpsc::UnboundedReceiver<ChatEvent>, pred: impl Fn(&ChatEvent) -> bool) -> ChatEvent {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let e = tokio::time::timeout_at(deadline, rx.recv()).await.expect("timed out").expect("channel open");
        if pred(&e) {
            return e;
        }
    }
}

fn argvs(log: &Path) -> Vec<Vec<String>> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| serde_json::from_value(v.get("argv")?.clone()).ok())
        .collect()
}

fn fork_opts(chat_id: &str, text: &str, keep_turn: bool) -> ForkOpts {
    ForkOpts { chat_id: chat_id.into(), text: text.into(), occurrence: 0, keep_turn, rewind_turn: None }
}

#[tokio::test]
async fn chat_fork_opens_the_new_session_with_resume_and_undo_removes_it() {
    let h = harness("pong");
    let project = h.home.join("projects").join(encode_cwd(CWD));
    std::fs::create_dir_all(&project).expect("project");
    let original = project.join(format!("{S1}.jsonl"));
    std::fs::write(&original, joined(&transcript())).expect("write");
    let before = std::fs::read(&original).expect("read");

    let (sink, _rx) = collector();
    let info = h.mgr.start(opts(&h.cwd, Some(S1)), sink).await.expect("start");
    let (sink2, mut rx2) = collector();
    let forked = h.mgr.fork(fork_opts(&info.chat_id, "Make it blue", true), sink2).await.expect("fork");
    assert_ne!(forked.chat_id, info.chat_id, "a new chat");
    assert_ne!(forked.session_id, S1, "a new session");
    assert_eq!(forked.prompts, 2);
    assert_eq!(forked.files_restored, 0);
    assert_eq!(forked.title, "Login page (fork)");
    until(&mut rx2, |e| matches!(e, ChatEvent::Started { session_id, .. } if *session_id == forked.session_id)).await;

    let resumed = argvs(&h.log)
        .into_iter()
        .any(|a| a.windows(2).any(|w| w[0] == "--resume" && w[1] == forked.session_id));
    assert!(resumed, "the fork's process gets --resume <new id>: {:?}", argvs(&h.log));
    assert_eq!(std::fs::read(&original).expect("read"), before, "the original is byte identical");
    let fork_file = project.join(format!("{}.jsonl", forked.session_id));
    assert!(fork_file.is_file());

    let removed = h.mgr.fork_undo(&forked.chat_id).await.expect("undo");
    assert!(removed, "an untouched fork file is removed on Undo");
    assert!(!fork_file.exists());
    assert!(original.is_file(), "the original stays");
    let err = h.mgr.fork_undo(&forked.chat_id).await.expect_err("twice").to_string();
    assert!(err.contains("made just now"), "{err}");
    let err = h.mgr.fork_undo(&info.chat_id).await.expect_err("not a fork").to_string();
    assert!(err.contains("made just now"), "the original chat is never undone: {err}");
    h.mgr.close(&info.chat_id).await.expect("close");
}

#[tokio::test]
async fn undo_keeps_a_fork_that_already_has_new_messages() {
    let h = harness("pong");
    let project = h.home.join("projects").join(encode_cwd(CWD));
    std::fs::create_dir_all(&project).expect("project");
    std::fs::write(project.join(format!("{S1}.jsonl")), joined(&transcript())).expect("write");
    let (sink, _rx) = collector();
    let info = h.mgr.start(opts(&h.cwd, Some(S1)), sink).await.expect("start");
    let (sink2, _rx2) = collector();
    let forked = h.mgr.fork(fork_opts(&info.chat_id, "Make it blue", false), sink2).await.expect("fork");
    let fork_file = project.join(format!("{}.jsonl", forked.session_id));
    let mut f = std::fs::OpenOptions::new().append(true).open(&fork_file).expect("open");
    std::io::Write::write_all(&mut f, prompt("u9", "A new message in the fork").as_bytes()).expect("append");
    drop(f);
    assert!(!h.mgr.fork_undo(&forked.chat_id).await.expect("undo"), "a fork with new messages is kept");
    assert!(fork_file.is_file());
    h.mgr.close(&info.chat_id).await.expect("close");
}

#[tokio::test]
async fn chat_fork_refuses_unknown_chats_and_messages_without_writing() {
    let h = harness("pong");
    let project = h.home.join("projects").join(encode_cwd(CWD));
    std::fs::create_dir_all(&project).expect("project");
    std::fs::write(project.join(format!("{S1}.jsonl")), joined(&transcript())).expect("write");
    let (sink, _rx) = collector();
    let err = h.mgr.fork(fork_opts("no-such-chat", "Make it blue", false), sink.clone()).await.expect_err("unknown chat").to_string();
    assert!(err.contains("no longer open"), "{err}");

    let info = h.mgr.start(opts(&h.cwd, Some(S1)), sink.clone()).await.expect("start");
    let err = h.mgr.fork(fork_opts(&info.chat_id, "never said", false), sink.clone()).await.expect_err("unknown text").to_string();
    assert!(err.contains("not found in the saved conversation"), "{err}");
    assert_eq!(std::fs::read_dir(&project).expect("list").count(), 1, "nothing was written");

    // A brand new chat has no saved conversation yet.
    let fresh = h.mgr.start(opts(&h.cwd, None), sink.clone()).await.expect("fresh");
    let err = h.mgr.fork(fork_opts(&fresh.chat_id, "Make it blue", false), sink).await.expect_err("nothing saved").to_string();
    assert!(err.contains("not on this computer") || err.contains("saved"), "{err}");
    h.mgr.close(&info.chat_id).await.expect("close");
    h.mgr.close(&fresh.chat_id).await.expect("close");
}

#[tokio::test]
async fn rewind_with_files_puts_the_files_back_to_that_turns_checkpoint() {
    let h = harness("echo");
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").args(args).current_dir(&h.cwd).output().expect("git");
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "core.autocrlf", "false"]);
    std::fs::write(h.cwd.join("a.txt"), "before\n").expect("a");

    let (sink, mut rx) = collector();
    let info = h.mgr.start(opts(&h.cwd, None), sink).await.expect("start");
    let session = info.session_id.clone().expect("session");
    h.mgr.send(&info.chat_id, "first", vec![]).await.expect("send 1");
    until(&mut rx, |e| matches!(e, ChatEvent::TurnResult { .. })).await;
    h.mgr.send(&info.chat_id, "edit a.txt", vec![]).await.expect("send 2");
    let ChatEvent::Raw { json } = until(&mut rx, |e| matches!(e, ChatEvent::Raw { json } if json.contains("checkpoint"))).await else {
        unreachable!()
    };
    let turn: Value = serde_json::from_str(&json).expect("json");
    let turn_id = turn["turn_id"].as_str().expect("turn id").to_string();
    until(&mut rx, |e| matches!(e, ChatEvent::TurnResult { .. })).await;

    // The fake CLI writes no transcript: write the one Claude Code would have written.
    let cwd = h.cwd.to_string_lossy().into_owned();
    let project = h.home.join("projects").join(encode_cwd(&cwd));
    std::fs::create_dir_all(&project).expect("project");
    let t = |v: Value| {
        let mut base = json!({"cwd": cwd, "sessionId": session});
        base.as_object_mut().expect("obj").extend(v.as_object().expect("obj").clone());
        base.to_string()
    };
    let lines = [
        t(json!({"type":"user","uuid":"a","message":{"role":"user","content":"first"}})),
        t(json!({"type":"assistant","message":{"id":"x","role":"assistant","content":[{"type":"text","text":"ok"}]}})),
        t(json!({"type":"user","uuid":"b","message":{"role":"user","content":"edit a.txt"}})),
        t(json!({"type":"assistant","message":{"id":"y","role":"assistant","content":[{"type":"text","text":"edited"}]}})),
    ];
    std::fs::write(project.join(format!("{session}.jsonl")), lines.join("\n") + "\n").expect("transcript");

    std::fs::write(h.cwd.join("a.txt"), "after\n").expect("edit");
    std::fs::write(h.cwd.join("b.txt"), "new\n").expect("add");
    let (sink2, _rx2) = collector();
    let mut o = fork_opts(&info.chat_id, "edit a.txt", false);
    o.rewind_turn = Some(turn_id.clone());
    let forked = h.mgr.fork(o, sink2).await.expect("rewind with files");
    assert_eq!(forked.files_restored, 2);
    assert_eq!(forked.prompts, 1);
    assert_eq!(std::fs::read_to_string(h.cwd.join("a.txt")).expect("a"), "before\n");
    assert!(!h.cwd.join("b.txt").exists());

    // An unknown checkpoint: refused, and the fork it made is taken back.
    let before = std::fs::read_dir(&project).expect("list").count();
    let (sink3, _rx3) = collector();
    let mut bad = fork_opts(&info.chat_id, "edit a.txt", false);
    bad.rewind_turn = Some("no-such-turn".into());
    let err = h.mgr.fork(bad, sink3).await.expect_err("bad checkpoint").to_string();
    assert!(err.contains("files"), "{err}");
    assert_eq!(std::fs::read_dir(&project).expect("list").count(), before, "the half made fork is removed");
    h.mgr.close(&info.chat_id).await.expect("close");
    h.mgr.close(&forked.chat_id).await.expect("close");
    drop(rx);
}
