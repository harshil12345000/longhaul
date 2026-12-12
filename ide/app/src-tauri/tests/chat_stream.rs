//! Chat sessions (unit P7.1): normalization of the real stream-json captures, delta coalescing, the long
//! lived process (send, interrupt, permission, close, crash) against a fake `claude` written in node, and
//! the read only session history.

use longhaul_app_lib::chat::args::{SessionArg, build_args};
use longhaul_app_lib::chat::history::{encode_cwd, list_sessions, load_history};
use longhaul_app_lib::chat::normalize::{Coalescer, Normalizer};
use longhaul_app_lib::chat::{ChatConfig, ChatManager, ChatSink};
use longhaul_app_lib::dto::{ChatEvent, ChatStartOpts, ImageAttachment, PermissionDecision};
use longhaul_app_lib::system::proc::Launcher;
use longhaul_app_lib::system::usage::UsageStore;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/longhaul-provider/tests/fixtures/claude")
}

fn fake_script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/chat_fixtures/fake_claude.mjs")
}

fn fixture_lines(name: &str) -> Vec<String> {
    std::fs::read_to_string(fixtures_dir().join(name))
        .expect("fixture")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect()
}

fn normalize_all(lines: &[String]) -> Vec<ChatEvent> {
    let mut n = Normalizer::default();
    lines.iter().flat_map(|l| n.feed_line(l)).collect()
}

fn kind(e: &ChatEvent) -> &'static str {
    match e {
        ChatEvent::Started { .. } => "started",
        ChatEvent::MessageStart { .. } => "message_start",
        ChatEvent::TextDelta { .. } => "text_delta",
        ChatEvent::ThinkingDelta { .. } => "thinking_delta",
        ChatEvent::ToolUseStart { .. } => "tool_use_start",
        ChatEvent::ToolInputDelta { .. } => "tool_input_delta",
        ChatEvent::ToolUseDone { .. } => "tool_use_done",
        ChatEvent::ToolResult { .. } => "tool_result",
        ChatEvent::MessageDone { .. } => "message_done",
        ChatEvent::PermissionRequest { .. } => "permission_request",
        ChatEvent::TurnResult { .. } => "turn_result",
        ChatEvent::RateLimit { .. } => "rate_limit",
        ChatEvent::ApiRetry { .. } => "api_retry",
        ChatEvent::Status { .. } => "status",
        ChatEvent::Error { .. } => "error",
        ChatEvent::Exited { .. } => "exited",
        ChatEvent::Raw { .. } => "raw",
        ChatEvent::UserMessage { .. } => "user_message",
        ChatEvent::Compacted { .. } => "compacted",
        ChatEvent::CompactSummary { .. } => "compact_summary",
        ChatEvent::CommandOutput { .. } => "command_output",
    }
}

// ------------------------------------------------------------------------------------------------
// Normalization (pure)
// ------------------------------------------------------------------------------------------------

#[test]
fn normalizes_the_real_tool_capture() {
    let events = normalize_all(&fixture_lines("tool-read-streamed.jsonl"));
    let kinds: Vec<&str> = events.iter().map(kind).collect();

    let ChatEvent::Started { session_id, model, tools, version, permission_mode, .. } = &events[0] else {
        panic!("first event must be started, got {kinds:?}");
    };
    assert_eq!(session_id, "00000000-0000-4000-8000-000000000001");
    assert_eq!(model, "claude-haiku-5-5");
    assert_eq!(tools, &vec!["Bash".to_string(), "Read".to_string()]);
    assert_eq!(version.as_deref(), Some("2.1.334"));
    assert_eq!(permission_mode.as_deref(), Some("dontAsk"));

    let order = ["started", "status", "message_start", "tool_use_start", "tool_input_delta", "tool_use_done", "message_done"];
    let mut at = 0;
    for k in &kinds {
        if at < order.len() && *k == order[at] {
            at += 1;
        }
    }
    assert_eq!(at, order.len(), "events out of order: {kinds:?}");

    let input: String = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::ToolInputDelta { tool_id, partial_json } if tool_id == "toolu_000000000000000000000001" => Some(partial_json.as_str()),
            _ => None,
        })
        .collect();
    let parsed: Value = serde_json::from_str(&input).expect("partial json joins into json");
    assert!(parsed["file_path"].as_str().expect("path").ends_with("hello.txt"));

    let done: Vec<_> = events.iter().filter(|e| matches!(e, ChatEvent::ToolUseDone { .. })).collect();
    assert_eq!(done.len(), 1, "a tool call is finished exactly once");
    let ChatEvent::ToolUseDone { name, input, .. } = done[0] else { unreachable!() };
    assert_eq!(name, "Read");
    assert_eq!(input["file_path"], json!("C:\\work\\hello.txt"));

    let result = events.iter().find_map(|e| match e {
        ChatEvent::ToolResult { tool_id, content, is_error } => Some((tool_id.clone(), content.clone(), *is_error)),
        _ => None,
    });
    let (tool_id, content, is_error) = result.expect("tool result");
    assert_eq!(tool_id, "toolu_000000000000000000000001");
    assert!(content.contains("hello from the scratch file"));
    assert!(!is_error);

    let rate = events.iter().find_map(|e| match e {
        ChatEvent::RateLimit { status, window, utilization, resets_at } => Some((status.clone(), window.clone(), *utilization, *resets_at)),
        _ => None,
    });
    assert_eq!(rate, Some(("allowed_warning".into(), Some("seven_day".into()), Some(0.5), Some(1_797_354_000))));

    let text: String = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::TextDelta { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, "The file says \"hello from the scratch file.\"");

    let ChatEvent::TurnResult { ok, cost_usd, turns, usage, stop_reason, error, .. } =
        events.iter().rev().find(|e| matches!(e, ChatEvent::TurnResult { .. })).expect("turn result")
    else {
        unreachable!()
    };
    assert!(*ok);
    assert!(error.is_none());
    assert!(cost_usd.expect("cost") > 0.0);
    assert!(*turns >= 1);
    assert_eq!(stop_reason.as_deref(), Some("end_turn"));
    assert_eq!(usage.cache_read_tokens, 13_388);

    assert!(kinds.contains(&"raw"), "post_turn_summary and task_summary pass through as raw");
    assert_eq!(kinds.last(), Some(&"raw"), "a task_summary after the result is raw: {kinds:?}");
}

#[test]
fn message_done_carries_the_whole_text_and_usage() {
    let events = normalize_all(&fixture_lines("pong-streamed.jsonl"));
    let done = events.iter().find_map(|e| match e {
        ChatEvent::MessageDone { message_id, text, model, usage } => Some((message_id.clone(), text.clone(), model.clone(), usage.clone())),
        _ => None,
    });
    let (id, text, model, usage) = done.expect("message done");
    assert_eq!(id, "msg_000000000000000000000002");
    assert_eq!(text, "pong");
    assert_eq!(model, "claude-haiku-5-5");
    assert_eq!(usage.cache_creation_tokens, 82_673);
    let starts = events.iter().filter(|e| matches!(e, ChatEvent::MessageStart { .. })).count();
    assert_eq!(starts, 1, "message_start then assistant for the same id starts one message");
}

#[test]
fn lean_capture_without_partials_still_yields_starts_and_dones() {
    let events = normalize_all(&fixture_lines("pong-lean.jsonl"));
    let kinds: Vec<&str> = events.iter().map(kind).collect();
    let start = kinds.iter().position(|k| *k == "message_start").expect("message start");
    let done = kinds.iter().position(|k| *k == "message_done").expect("message done");
    assert!(start < done, "{kinds:?}");
    assert!(kinds.contains(&"turn_result"));
}

#[test]
fn normalizes_thinking_retry_permission_control_and_unknown_lines() {
    let mut n = Normalizer::default();
    let mut feed = |v: Value| n.feed_line(&v.to_string());

    feed(json!({"type":"stream_event","event":{"type":"message_start","message":{"id":"m1","model":"x"}}}));
    let ev = feed(json!({"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}}));
    assert!(ev.iter().any(|e| matches!(e, ChatEvent::Status { state } if state == "thinking")), "{ev:?}");
    let ev = feed(json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}}}));
    assert!(matches!(&ev[..], [ChatEvent::ThinkingDelta { message_id, text }] if message_id == "m1" && text == "hmm"), "{ev:?}");
    let ev = feed(json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"abc"}}}));
    assert!(ev.is_empty(), "signatures are not shown: {ev:?}");

    let ev = feed(json!({"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"retry_delay_ms":1200,"error_status":529,"error":"overloaded"}));
    assert!(matches!(&ev[..], [ChatEvent::ApiRetry { attempt: 2, max_retries: 10, delay_ms: 1200, error }] if error == "overloaded"), "{ev:?}");

    let ev = feed(json!({"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Edit","input":{"file_path":"a.txt"},"permission_suggestions":[{"type":"setMode","mode":"acceptEdits"}],"tool_use_id":"toolu_9"}}));
    let [ChatEvent::PermissionRequest { request_id, tool_id, tool_name, input, suggestions }] = &ev[..] else {
        panic!("{ev:?}");
    };
    assert_eq!((request_id.as_str(), tool_id.as_deref(), tool_name.as_str()), ("r1", Some("toolu_9"), "Edit"));
    assert_eq!(input["file_path"], json!("a.txt"));
    assert_eq!(suggestions.len(), 1);

    let ev = feed(json!({"type":"control_response","response":{"subtype":"error","request_id":"i1","error":"no turn to interrupt"}}));
    assert!(matches!(&ev[..], [ChatEvent::Error { message }] if message.contains("no turn to interrupt")), "{ev:?}");
    let ev = feed(json!({"type":"control_response","response":{"subtype":"success","request_id":"i1","response":{}}}));
    assert!(ev.is_empty());

    let ev = feed(json!({"type":"something_new","x":1}));
    assert!(matches!(&ev[..], [ChatEvent::Raw { json }] if json.contains("something_new")), "{ev:?}");
    let ev = n.feed_line("not json at all");
    assert!(matches!(&ev[..], [ChatEvent::Raw { json }] if json == "not json at all"), "{ev:?}");
    assert!(n.feed_line("   ").is_empty());

    let ev = n.feed_line(&json!({"type":"user","uuid":"u-9","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]}}).to_string());
    assert!(
        matches!(&ev[..], [ChatEvent::UserMessage { message_id, text }] if message_id == "u-9" && text == "[Request interrupted by user]"),
        "{ev:?}"
    );

    let ev = n.feed_line(&json!({"type":"result","subtype":"error_during_execution","is_error":true,"result":"","duration_ms":5,"num_turns":2,"errors":["aborted"],"usage":{}}).to_string());
    let turn = ev.iter().find_map(|e| match e {
        ChatEvent::TurnResult { ok, error, .. } => Some((*ok, error.clone())),
        _ => None,
    });
    let (ok, error) = turn.expect("turn result");
    assert!(!ok);
    assert!(error.expect("error text").contains("aborted"));
    assert!(ev.iter().any(|e| matches!(e, ChatEvent::Status { state } if state == "idle")));
}

#[test]
fn coalescer_merges_adjacent_deltas_and_keeps_order() {
    let mut c = Coalescer::default();
    let mut sent = Vec::new();
    for i in 0..1000 {
        sent.extend(c.push(ChatEvent::TextDelta { message_id: "m".into(), text: format!("{i},") }));
    }
    assert!(sent.is_empty(), "deltas wait for the tick");
    sent.extend(c.push(ChatEvent::ToolUseStart { message_id: "m".into(), tool_id: "t".into(), name: "Read".into() }));
    sent.extend(c.push(ChatEvent::ToolInputDelta { tool_id: "t".into(), partial_json: "{\"a\"".into() }));
    sent.extend(c.push(ChatEvent::ToolInputDelta { tool_id: "t".into(), partial_json: ":1}".into() }));
    sent.extend(c.push(ChatEvent::ThinkingDelta { message_id: "m".into(), text: "x".into() }));
    sent.extend(c.flush());
    let kinds: Vec<&str> = sent.iter().map(kind).collect();
    assert_eq!(kinds, vec!["text_delta", "tool_use_start", "tool_input_delta", "thinking_delta"]);
    let ChatEvent::TextDelta { text, .. } = &sent[0] else { unreachable!() };
    assert_eq!(text, &(0..1000).map(|i| format!("{i},")).collect::<String>());
    let ChatEvent::ToolInputDelta { partial_json, .. } = &sent[2] else { unreachable!() };
    assert_eq!(partial_json, "{\"a\":1}");
    assert!(c.is_empty());
}

// ------------------------------------------------------------------------------------------------
// Arguments
// ------------------------------------------------------------------------------------------------

fn opts(cwd: &Path) -> ChatStartOpts {
    ChatStartOpts {
        cwd: cwd.to_string_lossy().into_owned(),
        model: Some("haiku".into()),
        effort: Some("low".into()),
        permission_mode: Some("default".into()),
        resume_session: None,
        append_system_prompt: None,
        allowed_tools: vec![],
        add_dirs: vec![],
        lean: false,
        account_id: None,
        style_brief: None,
    }
}

#[test]
fn args_use_stream_json_stdio_permissions_and_never_bypass() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut o = opts(dir.path());
    o.allowed_tools = vec!["Read".into(), "Bash(git status)".into()];
    o.add_dirs = vec!["D:/other".into()];
    o.append_system_prompt = Some("Be brief.".into());
    let args = build_args(&o, &SessionArg::New("11111111-1111-4111-8111-111111111111".into())).expect("args");
    let joined = args.join(" ");
    for needle in [
        "-p --input-format stream-json --output-format stream-json --verbose --include-partial-messages",
        "--session-id 11111111-1111-4111-8111-111111111111",
        "--model haiku",
        "--effort low",
        "--permission-mode default",
        "--permission-prompt-tool stdio",
        "--add-dir D:/other",
        "--append-system-prompt Be brief.",
        "--allowedTools Read,Bash(git status)",
    ] {
        assert!(joined.contains(needle), "missing `{needle}` in `{joined}`");
    }
    assert!(!joined.contains("--strict-mcp-config"), "chat keeps the owner's setup unless lean");
    assert!(!joined.contains("dangerously") && !joined.contains("bypassPermissions"));

    o.lean = true;
    let lean = build_args(&o, &SessionArg::Resume("22222222-2222-4222-8222-222222222222".into())).expect("lean args").join(" ");
    assert!(lean.contains("--resume 22222222-2222-4222-8222-222222222222"));
    assert!(!lean.contains("--session-id"));
    assert!(lean.contains("--strict-mcp-config") && lean.contains("--setting-sources project"));
    assert!(!lean.contains("--disable-slash-commands"), "/compact and /context pass through to the CLI");

    for bad in ["bypassPermissions", "yolo", ""] {
        o.permission_mode = Some(bad.into());
        assert!(build_args(&o, &SessionArg::New("x".into())).is_err(), "permission mode `{bad}` must be refused");
    }
    o.permission_mode = None;
    o.effort = Some("ultra; rm".into());
    assert!(build_args(&o, &SessionArg::New("x".into())).is_err(), "unknown effort is refused");
    o.effort = None;
    o.model = Some("--dangerously-skip-permissions".into());
    assert!(build_args(&o, &SessionArg::New("x".into())).is_err(), "a model cannot smuggle a flag");
}

// ------------------------------------------------------------------------------------------------
// The long lived process, against the fake CLI
// ------------------------------------------------------------------------------------------------

struct Harness {
    mgr: ChatManager,
    rx: mpsc::UnboundedReceiver<ChatEvent>,
    log: PathBuf,
    _dir: tempfile::TempDir,
    cwd: PathBuf,
    usage: Arc<UsageStore>,
}

fn harness(mode: &str) -> (Harness, ChatSink) {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("fake.log");
    let cwd = dir.path().join("work");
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
    let usage = Arc::new(UsageStore::new());
    let mgr = ChatManager::new(ChatConfig { launcher: Some(launcher), claude_home: dir.path().join("claude-home") }).with_usage(usage.clone());
    let (tx, rx) = mpsc::unbounded_channel();
    let sink: ChatSink = Arc::new(move |e| {
        let _ = tx.send(e);
    });
    (Harness { mgr, rx, log, _dir: dir, cwd, usage }, sink)
}

/// Generous: a quiet run of the fake answers in about 150 ms on a typical machine; node start is the slow part.
const WAIT: Duration = Duration::from_secs(20);

async fn until(rx: &mut mpsc::UnboundedReceiver<ChatEvent>, seen: &mut Vec<ChatEvent>, pred: impl Fn(&ChatEvent) -> bool) -> ChatEvent {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let e = tokio::time::timeout_at(deadline, rx.recv())
            .await
            .unwrap_or_else(|_| panic!("timed out; saw {:?}", seen.iter().map(kind).collect::<Vec<_>>()))
            .expect("channel open");
        seen.push(e.clone());
        if pred(&e) {
            return e;
        }
    }
}

fn logged_stdin(log: &Path) -> Vec<Value> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v.get("stdin").cloned())
        .collect()
}

fn logged_argv(log: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(log).expect("log");
    let first: Value = serde_json::from_str(text.lines().next().expect("argv line")).expect("json");
    serde_json::from_value(first["argv"].clone()).expect("argv")
}

#[tokio::test]
async fn send_streams_a_turn_and_the_process_stays_alive_for_the_next() {
    let (mut h, sink) = harness("pong");
    let info = h.mgr.start(opts(&h.cwd), sink).await.expect("start");
    let session = info.session_id.clone().expect("longhaul owns the session id");
    let mut seen = Vec::new();
    let started = until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::Started { .. })).await;
    let ChatEvent::Started { session_id, .. } = started else { unreachable!() };
    assert_eq!(session_id, session, "the CLI got our --session-id");

    for round in 0..2 {
        h.mgr.send(&info.chat_id, "say pong", vec![]).await.expect("send");
        let turn = until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::TurnResult { .. })).await;
        let ChatEvent::TurnResult { ok, text, .. } = turn else { unreachable!() };
        assert!(ok, "round {round}");
        assert_eq!(text, "pong");
    }
    let texts: String = seen
        .iter()
        .filter_map(|e| match e {
            ChatEvent::TextDelta { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, "pongpong");
    assert!(seen.iter().all(|e| !matches!(e, ChatEvent::Exited { .. })), "still alive after two results");

    let quota = h.usage.snapshot();
    assert_eq!(quota.len(), 1, "the rate limit event feeds the usage store");
    assert_eq!(quota[0].window, "seven_day");
    assert_eq!(quota[0].resets_at, Some(1_797_354_000));

    let sent = logged_stdin(&h.log);
    assert_eq!(sent[0], json!({"type":"user","message":{"role":"user","content":"say pong"},"parent_tool_use_id":null}));
    let argv = logged_argv(&h.log);
    assert!(argv.windows(2).any(|w| w[0] == "--permission-prompt-tool" && w[1] == "stdio"));
    assert!(argv.windows(2).any(|w| w[0] == "--session-id" && w[1] == session));

    h.mgr.close(&info.chat_id).await.expect("close");
    until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::Exited { .. })).await;
    assert!(h.mgr.send(&info.chat_id, "again", vec![]).await.is_err(), "a closed chat refuses input");
}

#[tokio::test]
async fn a_burst_of_a_thousand_deltas_arrives_as_a_few_messages() {
    let (mut h, sink) = harness("burst");
    let info = h.mgr.start(opts(&h.cwd), sink).await.expect("start");
    h.mgr.send(&info.chat_id, "go", vec![]).await.expect("send");
    let mut seen = Vec::new();
    until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::TurnResult { .. })).await;
    let deltas: Vec<&str> = seen
        .iter()
        .filter_map(|e| match e {
            ChatEvent::TextDelta { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let expected: String = (0..1000).map(|i| format!("w{i} ")).collect();
    assert_eq!(deltas.concat(), expected, "nothing lost or reordered");
    // Measured: 1 to 3 messages (the whole burst lands in one or two 16 ms ticks). Bound is generous.
    assert!(deltas.len() <= 20, "{} TextDelta messages for 1000 deltas", deltas.len());
    let done_at = seen.iter().position(|e| matches!(e, ChatEvent::MessageDone { .. })).expect("done");
    let last_delta = seen.iter().rposition(|e| matches!(e, ChatEvent::TextDelta { .. })).expect("delta");
    assert!(last_delta < done_at, "pending deltas flush before the final message");
    h.mgr.close(&info.chat_id).await.expect("close");
}

#[tokio::test]
async fn images_go_out_as_base64_blocks_after_the_text() {
    let (mut h, sink) = harness("echo");
    let info = h.mgr.start(opts(&h.cwd), sink).await.expect("start");
    let img = ImageAttachment { media_type: "image/png".into(), data: "iVBORw0KGgo=".into() };
    h.mgr.send(&info.chat_id, "what is this", vec![img]).await.expect("send");
    let mut seen = Vec::new();
    let ChatEvent::TurnResult { text, .. } = until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::TurnResult { .. })).await else {
        unreachable!()
    };
    let content: Value = serde_json::from_str(&text).expect("echoed content");
    assert_eq!(
        content,
        json!([
            {"type":"text","text":"what is this"},
            {"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgo="}}
        ])
    );
    for slash in ["/compact", "/context"] {
        h.mgr.send(&info.chat_id, slash, vec![]).await.expect("slash command");
        let ChatEvent::TurnResult { text, .. } = until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::TurnResult { .. })).await else {
            unreachable!()
        };
        assert_eq!(text, serde_json::to_string(slash).expect("json"), "slash commands reach the CLI unchanged");
    }
    let bad = ImageAttachment { media_type: "application/x-msdownload".into(), data: "AA==".into() };
    assert!(h.mgr.send(&info.chat_id, "x", vec![bad]).await.is_err(), "only image types are sent");
    assert!(h.mgr.send(&info.chat_id, "  ", vec![]).await.is_err(), "an empty message is refused");
    h.mgr.close(&info.chat_id).await.expect("close");
}

#[tokio::test]
async fn interrupt_ends_the_turn_and_the_chat_continues() {
    let (mut h, sink) = harness("slow");
    let info = h.mgr.start(opts(&h.cwd), sink).await.expect("start");
    h.mgr.send(&info.chat_id, "count", vec![]).await.expect("send");
    let mut seen = Vec::new();
    until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::TextDelta { .. })).await;
    h.mgr.interrupt(&info.chat_id).await.expect("interrupt");
    let ChatEvent::TurnResult { ok, .. } = until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::TurnResult { .. })).await else {
        unreachable!()
    };
    assert!(!ok, "an interrupted turn is not ok");
    let sent = logged_stdin(&h.log);
    let interrupt = sent.iter().find(|v| v["type"] == "control_request").expect("interrupt written");
    assert_eq!(interrupt["request"], json!({"subtype":"interrupt"}));
    assert!(interrupt["request_id"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(seen.iter().all(|e| !matches!(e, ChatEvent::Error { .. })), "the success response is silent: {seen:?}");

    h.mgr.send(&info.chat_id, "count again", vec![]).await.expect("send after interrupt");
    until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::TextDelta { .. })).await;
    h.mgr.close(&info.chat_id).await.expect("close");
    until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::Exited { .. })).await;
}

async fn permission_round(decision: PermissionDecision) -> (Value, Vec<ChatEvent>) {
    let (mut h, sink) = harness("permission");
    let info = h.mgr.start(opts(&h.cwd), sink).await.expect("start");
    h.mgr.send(&info.chat_id, "make a folder", vec![]).await.expect("send");
    let mut seen = Vec::new();
    let ChatEvent::PermissionRequest { request_id, tool_name, tool_id, .. } =
        until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::PermissionRequest { .. })).await
    else {
        unreachable!()
    };
    assert_eq!(tool_name, "Bash");
    assert_eq!(tool_id.as_deref(), Some("toolu_perm_1"));
    assert!(h.mgr.permission(&info.chat_id, "nope", decision.clone()).await.is_err(), "unknown request id");
    h.mgr.permission(&info.chat_id, &request_id, decision.clone()).await.expect("answer");
    assert!(h.mgr.permission(&info.chat_id, &request_id, decision).await.is_err(), "answered once only");
    until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::TurnResult { .. })).await;
    let sent = logged_stdin(&h.log);
    let response = sent.iter().find(|v| v["type"] == "control_response").expect("response written").clone();
    h.mgr.close(&info.chat_id).await.expect("close");
    (response, seen)
}

#[tokio::test]
async fn permission_allow_echoes_the_input() {
    let (response, seen) =
        permission_round(PermissionDecision { allow: true, message: None, always: false, updated_input: None }).await;
    assert_eq!(response["response"]["subtype"], json!("success"));
    assert_eq!(response["response"]["request_id"], json!("perm-1"));
    assert_eq!(response["response"]["response"], json!({"behavior":"allow","updatedInput":{"command":"mkdir probe"}}));
    assert!(seen.iter().any(|e| matches!(e, ChatEvent::ToolResult { is_error: false, .. })));
}

#[tokio::test]
async fn permission_always_echoes_the_suggestions() {
    let (response, _) =
        permission_round(PermissionDecision { allow: true, message: None, always: true, updated_input: Some(json!({"command":"mkdir other"})) }).await;
    let r = &response["response"]["response"];
    assert_eq!(r["behavior"], json!("allow"));
    assert_eq!(r["updatedInput"], json!({"command":"mkdir other"}));
    assert_eq!(r["updatedPermissions"][0]["type"], json!("addRules"));
}

#[tokio::test]
async fn permission_deny_sends_the_reason() {
    let (response, seen) =
        permission_round(PermissionDecision { allow: false, message: Some("Not in this folder".into()), always: false, updated_input: None }).await;
    assert_eq!(response["response"]["response"], json!({"behavior":"deny","message":"Not in this folder","interrupt":false}));
    assert!(seen.iter().any(|e| matches!(e, ChatEvent::ToolResult { is_error: true, content, .. } if content == "Not in this folder")));
}

#[tokio::test]
async fn interrupt_while_a_permission_waits_denies_it_first() {
    let (mut h, sink) = harness("permission");
    let info = h.mgr.start(opts(&h.cwd), sink).await.expect("start");
    h.mgr.send(&info.chat_id, "make a folder", vec![]).await.expect("send");
    let mut seen = Vec::new();
    until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::PermissionRequest { .. })).await;
    h.mgr.interrupt(&info.chat_id).await.expect("interrupt");
    until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::TurnResult { .. })).await;
    let sent = logged_stdin(&h.log);
    let types: Vec<&str> = sent.iter().filter_map(|v| v["type"].as_str()).collect();
    assert_eq!(types, vec!["user", "control_response", "control_request"], "deny the waiting tool, then interrupt");
    assert_eq!(sent[1]["response"]["response"]["behavior"], json!("deny"));
    assert_eq!(sent[1]["response"]["response"]["interrupt"], json!(true));
    h.mgr.close(&info.chat_id).await.expect("close");
}

#[tokio::test]
async fn close_while_a_permission_waits_kills_the_process() {
    let (mut h, sink) = harness("permission");
    let info = h.mgr.start(opts(&h.cwd), sink).await.expect("start");
    h.mgr.send(&info.chat_id, "make a folder", vec![]).await.expect("send");
    let mut seen = Vec::new();
    until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::PermissionRequest { .. })).await;
    h.mgr.close(&info.chat_id).await.expect("close");
    until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::Exited { .. })).await;
    assert!(h.mgr.close(&info.chat_id).await.is_ok(), "closing twice is harmless");
}

#[tokio::test]
async fn a_crash_reports_the_exit_code_and_a_redacted_reason() {
    let (mut h, sink) = harness("crash");
    let info = h.mgr.start(opts(&h.cwd), sink).await.expect("start");
    let mut seen = Vec::new();
    let ChatEvent::Exited { code } = until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::Exited { .. })).await else {
        unreachable!()
    };
    assert_eq!(code, Some(3));
    let message = seen
        .iter()
        .find_map(|e| match e {
            ChatEvent::Error { message } => Some(message.clone()),
            _ => None,
        })
        .expect("an error explains the crash");
    assert!(message.contains("settings.json"), "{message}");
    if let Some(home) = dirs::home_dir() {
        assert!(!message.contains(&*home.to_string_lossy()), "home folder is redacted: {message}");
    }
    assert!(h.mgr.send(&info.chat_id, "hello", vec![]).await.is_err());
}

#[tokio::test]
async fn start_refuses_a_missing_folder_and_a_bypass_mode() {
    let (h, sink) = harness("pong");
    let mut o = opts(&h.cwd.join("does-not-exist"));
    assert!(h.mgr.start(o.clone(), sink.clone()).await.is_err());
    o.cwd = h.cwd.to_string_lossy().into_owned();
    o.permission_mode = Some("bypassPermissions".into());
    assert!(h.mgr.start(o, sink).await.is_err());
}

// ------------------------------------------------------------------------------------------------
// History (read only)
// ------------------------------------------------------------------------------------------------

const S1: &str = "11111111-1111-4111-8111-111111111111";
const S2: &str = "22222222-2222-4222-8222-222222222222";
const S3: &str = "33333333-3333-4333-8333-333333333333";

fn write_transcripts(home: &Path) -> String {
    let cwd = "C:\\work\\demo app";
    let dir = home.join("projects").join(encode_cwd(cwd));
    std::fs::create_dir_all(&dir).expect("project dir");
    let meta = |extra: Value| {
        let mut base = json!({"cwd": cwd, "sessionId": S1, "isSidechain": false, "userType": "external"});
        base.as_object_mut().expect("obj").extend(extra.as_object().expect("obj").clone());
        base.to_string()
    };
    let s1 = [
        json!({"type":"queue-operation","operation":"enqueue","timestamp":"2026-12-10T08:59:59.000Z","sessionId":S1}).to_string(),
        meta(json!({"type":"user","message":{"role":"user","content":"Please read hello.txt"},"uuid":"u1","timestamp":"2026-12-10T09:00:00.000Z"})),
        meta(json!({"type":"user","isMeta":true,"message":{"role":"user","content":"<local-command-caveat>meta</local-command-caveat>"},"timestamp":"2026-12-10T09:00:00.500Z"})),
        meta(json!({"type":"assistant","message":{"id":"msg_h1","model":"claude-haiku-5-5","role":"assistant","content":[{"type":"text","text":"Reading it now."}],"usage":{"input_tokens":3,"output_tokens":4}},"timestamp":"2026-12-10T09:00:01.000Z"})),
        meta(json!({"type":"assistant","message":{"id":"msg_h1","model":"claude-haiku-5-5","role":"assistant","content":[{"type":"tool_use","id":"toolu_h1","name":"Read","input":{"file_path":"hello.txt"}}],"usage":{"input_tokens":3,"output_tokens":9}},"timestamp":"2026-12-10T09:00:01.100Z"})),
        meta(json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_h1","content":[{"type":"text","text":"hello"}],"is_error":false}]},"timestamp":"2026-12-10T09:00:02.000Z"})),
        meta(json!({"type":"assistant","isSidechain":true,"message":{"id":"msg_side","model":"claude-haiku-5-5","role":"assistant","content":[{"type":"text","text":"SIDECHAIN"}],"usage":{}},"timestamp":"2026-12-10T09:00:02.500Z"})),
        meta(json!({"type":"assistant","message":{"id":"msg_h2","model":"claude-haiku-5-5","role":"assistant","content":[{"type":"text","text":"The file says hello."}],"usage":{"input_tokens":5,"output_tokens":6}},"timestamp":"2026-12-10T09:00:03.000Z"})),
        json!({"type":"custom-title","customTitle":"Read the hello file","sessionId":S1}).to_string(),
        "{ this line is broken".to_string(),
    ];
    std::fs::write(dir.join(format!("{S1}.jsonl")), s1.join("\n") + "\n").expect("s1");

    let s2 = [
        json!({"type":"user","message":{"role":"user","content":"An older question about the build that is long enough to be cut off in a title because titles are short and this one keeps going"},"timestamp":"2026-12-09T09:00:00.000Z","cwd":cwd,"sessionId":S2}).to_string(),
        json!({"type":"assistant","message":{"id":"msg_o1","model":"claude-haiku-5-5","role":"assistant","content":[{"type":"text","text":"Answer."}],"usage":{}},"timestamp":"2026-12-09T09:00:05.000Z","cwd":cwd,"sessionId":S2}).to_string(),
    ];
    std::fs::write(dir.join(format!("{S2}.jsonl")), s2.join("\n") + "\n").expect("s2");
    // Only bookkeeping: not a conversation, not listed.
    std::fs::write(dir.join(format!("{S3}.jsonl")), json!({"type":"last-prompt","sessionId":S3}).to_string() + "\n").expect("s3");

    let other = home.join("projects").join(encode_cwd("C:\\elsewhere"));
    std::fs::create_dir_all(&other).expect("other dir");
    std::fs::write(
        other.join("44444444-4444-4444-8444-444444444444.jsonl"),
        json!({"type":"user","message":{"role":"user","content":"elsewhere"},"timestamp":"2026-12-11T09:00:00.000Z","cwd":"C:\\elsewhere"}).to_string() + "\n",
    )
    .expect("other");
    cwd.to_string()
}

#[test]
fn encodes_cwd_like_claude_code() {
    assert_eq!(encode_cwd("C:\\Users\\you\\Desktop\\My Project"), "C--Users-you-Desktop-My-Project");
    assert_eq!(encode_cwd("/home/a.b/c_d"), "-home-a-b-c-d");
}

#[test]
fn sessions_list_titles_counts_and_newest_first() {
    let home = tempfile::tempdir().expect("home");
    let cwd = write_transcripts(home.path());
    let before = snapshot_tree(home.path());

    let sessions = list_sessions(home.path(), Some(&cwd)).expect("sessions");
    let ids: Vec<&str> = sessions.iter().map(|s| s.session_id.as_str()).collect();
    assert_eq!(ids, vec![S1, S2], "newest first, bookkeeping only files skipped");
    assert_eq!(sessions[0].title, "Read the hello file", "a custom title wins");
    assert_eq!(sessions[0].cwd, cwd);
    assert_eq!(sessions[0].messages, 3, "one prompt and two assistant messages (meta and sidechain skipped)");
    assert_eq!(sessions[0].updated_ms, 1_796_893_203_000, "2026-12-10T09:00:03Z");
    assert_eq!(sessions[0].created_ms, Some(1_796_893_200_000), "the first message, 2026-12-10T09:00:00Z (sort by date created)");
    assert_eq!(sessions[1].created_ms, Some(1_796_806_800_000), "2026-12-09T09:00:00Z");
    assert_eq!(sessions[0].preview, "The file says hello.");
    assert!(sessions[1].title.starts_with("An older question about the build"));
    assert!(sessions[1].title.chars().count() <= 80, "titles are short: {}", sessions[1].title);

    let all = list_sessions(home.path(), None).expect("all sessions");
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].session_id, "44444444-4444-4444-8444-444444444444");
    assert!(list_sessions(home.path(), Some("C:\\never\\used")).expect("none").is_empty());
    assert!(list_sessions(&home.path().join("missing"), None).expect("missing home").is_empty());

    assert_eq!(snapshot_tree(home.path()), before, "history is read only");
}

#[test]
fn history_replays_a_transcript_as_events() {
    let home = tempfile::tempdir().expect("home");
    write_transcripts(home.path());
    let events = load_history(home.path(), S1).expect("history");
    let kinds: Vec<&str> = events.iter().map(kind).collect();
    assert_eq!(
        kinds,
        vec!["user_message", "message_start", "message_done", "tool_use_start", "tool_use_done", "message_done", "tool_result", "message_start", "message_done"],
        "{events:?}"
    );
    assert!(
        matches!(&events[0], ChatEvent::UserMessage { message_id, text } if message_id == "u1" && text == "Please read hello.txt"),
        "{:?}",
        events[0]
    );
    let ChatEvent::MessageDone { text, .. } = &events[5] else { unreachable!() };
    assert_eq!(text, "Reading it now.", "a message split over lines keeps its text");
    let ChatEvent::ToolResult { content, .. } = &events[6] else { unreachable!() };
    assert_eq!(content, "hello");
    assert!(!format!("{events:?}").contains("SIDECHAIN"));

    assert!(load_history(home.path(), "../../etc/passwd").is_err(), "ids are validated");
    assert!(load_history(home.path(), "99999999-9999-4999-8999-999999999999").is_err(), "unknown id");
}

fn snapshot_tree(root: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read dir") {
            let entry = entry.expect("entry");
            let meta = entry.metadata().expect("meta");
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                out.push((entry.path(), meta.len(), meta.modified().expect("mtime")));
            }
        }
    }
    out.sort();
    out
}

#[tokio::test]
async fn each_send_in_a_repository_records_a_checkpoint_that_rewinds_files() {
    let (mut h, sink) = harness("echo");
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").args(args).current_dir(&h.cwd).output().expect("git");
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    // Pin line endings: Git for Windows turns on core.autocrlf system wide.
    git(&["config", "core.autocrlf", "false"]);
    std::fs::write(h.cwd.join("a.txt"), "before\n").expect("a");
    let info = h.mgr.start(opts(&h.cwd), sink).await.expect("start");
    h.mgr.send(&info.chat_id, "edit a.txt", vec![]).await.expect("send");
    let mut seen = Vec::new();
    let ChatEvent::Raw { json } = until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::Raw { json } if json.contains("checkpoint"))).await else {
        unreachable!()
    };
    let turn: Value = serde_json::from_str(&json).expect("json");
    let turn_id = turn["turn_id"].as_str().expect("turn id").to_string();
    until(&mut h.rx, &mut seen, |e| matches!(e, ChatEvent::TurnResult { .. })).await;

    std::fs::write(h.cwd.join("a.txt"), "after\n").expect("edit");
    std::fs::write(h.cwd.join("b.txt"), "new\n").expect("add");
    let preview = h.mgr.rewind_files(&info.chat_id, &turn_id, false).await.expect("preview");
    assert!(!preview.restored);
    let names: Vec<&str> = preview.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(names, vec!["a.txt", "b.txt"]);
    assert_eq!(std::fs::read_to_string(h.cwd.join("a.txt")).expect("a"), "after\n", "a preview changes nothing");
    let done = h.mgr.rewind_files(&info.chat_id, &turn_id, true).await.expect("rewind");
    assert!(done.restored);
    assert_eq!(std::fs::read_to_string(h.cwd.join("a.txt")).expect("a"), "before\n");
    assert!(!h.cwd.join("b.txt").exists());
    assert!(h.mgr.rewind_files(&info.chat_id, "no-such-turn", false).await.is_err());
    h.mgr.close(&info.chat_id).await.expect("close");
}
