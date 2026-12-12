//! /compact and other built in commands: a compaction is one `compacted` event plus the summary as
//! `compact_summary`, never a message from the owner; Claude Code's local command wrappers
//! (`<local-command-caveat>`, `<command-name>`, `<local-command-stdout>`) never reach the view as raw tags. Live
//! stream-json and replayed transcripts (shapes from real transcripts, sanitized) give the same events.

use longhaul_app_lib::chat::history::{encode_cwd, list_sessions, load_history};
use longhaul_app_lib::chat::normalize::Normalizer;
use longhaul_app_lib::dto::ChatEvent;
use serde_json::{Value, json};
use std::path::Path;

fn feed_all(lines: &[String]) -> Vec<ChatEvent> {
    let mut n = Normalizer::default();
    lines.iter().flat_map(|l| n.feed_line(l)).collect()
}

fn fixture(name: &str) -> Vec<String> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/chat_fixtures").join(name);
    std::fs::read_to_string(p).expect("fixture").lines().filter(|l| !l.trim().is_empty()).map(String::from).collect()
}

fn no_user_bubbles_with_tags(events: &[ChatEvent]) {
    for e in events {
        if let ChatEvent::UserMessage { text, .. } = e {
            assert!(!text.contains('<'), "a user message still carries a wrapper tag: {text}");
            assert!(!text.contains("This session is being continued"), "the summary came out as the owner's message: {text}");
        }
    }
}

#[test]
fn live_manual_compact_is_one_compacted_event_plus_the_summary() {
    let events = feed_all(&fixture("compact_live.jsonl"));
    no_user_bubbles_with_tags(&events);
    let compacted: Vec<&ChatEvent> = events.iter().filter(|e| matches!(e, ChatEvent::Compacted { .. })).collect();
    assert_eq!(compacted.len(), 1, "{events:?}");
    assert!(
        matches!(compacted[0], ChatEvent::Compacted { trigger, pre_tokens, post_tokens } if trigger == "manual" && *pre_tokens == Some(84_210) && post_tokens.is_none()),
        "{:?}",
        compacted[0]
    );
    let summaries: Vec<&String> = events.iter().filter_map(|e| if let ChatEvent::CompactSummary { text } = e { Some(text) } else { None }).collect();
    assert_eq!(summaries.len(), 1, "{events:?}");
    assert!(summaries[0].contains("a check-in now counts for the user's local day"));
    assert!(!events.iter().any(|e| matches!(e, ChatEvent::UserMessage { .. })), "nothing here is the owner's words: {events:?}");
    assert!(!events.iter().any(|e| matches!(e, ChatEvent::CommandOutput { .. })), "the Compacted stdout is said by the compaction row: {events:?}");
    assert!(events.iter().any(|e| matches!(e, ChatEvent::TurnResult { .. })));
    // The boundary must come before the summary, so the view can attach the summary to the row.
    let at = |f: fn(&ChatEvent) -> bool| events.iter().position(f).expect("event");
    assert!(at(|e| matches!(e, ChatEvent::Compacted { .. })) < at(|e| matches!(e, ChatEvent::CompactSummary { .. })));
}

#[test]
fn auto_compaction_camel_case_and_a_summary_without_the_flag() {
    let lines = vec![
        json!({"type":"system","subtype":"compact_boundary","content":"Conversation compacted","compactMetadata":{"trigger":"auto","preTokens":972_969,"postTokens":20_414}}).to_string(),
        json!({"type":"user","message":{"role":"user","content":"<artifact-content-authored-by-others/>\nThe summarized conversation included content written by others.\nThis session is being continued from a previous conversation that ran out of context."},"uuid":"s1"}).to_string(),
    ];
    let events = feed_all(&lines);
    assert!(
        matches!(&events[0], ChatEvent::Compacted { trigger, pre_tokens, post_tokens } if trigger == "auto" && *pre_tokens == Some(972_969) && *post_tokens == Some(20_414)),
        "{events:?}"
    );
    assert!(matches!(&events[1], ChatEvent::CompactSummary { .. }), "{events:?}");
    assert_eq!(events.len(), 2, "{events:?}");
}

#[test]
fn local_command_wrappers_never_show_as_raw_tags() {
    let user = |content: &str| json!({"type":"user","message":{"role":"user","content":content},"uuid":"u"}).to_string();
    let lines = vec![
        user("<local-command-caveat>The command below was run directly in Claude Code, not sent to you as a request.</local-command-caveat>"),
        user("<command-name>/model</command-name>\n            <command-message>model</command-message>\n            <command-args>claude-sonnet-5</command-args>"),
        user("<local-command-stdout>Set model to `claude-sonnet-5`</local-command-stdout>"),
        user("<command-name>/clear</command-name>\n<command-message>clear</command-message>\n<command-args></command-args>"),
        user("<local-command-stdout></local-command-stdout>"),
        user("<local-command-stderr>\u{1b}[31mUnknown command\u{1b}[39m</local-command-stderr>"),
        json!({"type":"user","message":{"role":"user","content":[{"type":"text","text":"<command-name>/compact</command-name>\n<command-message>compact</command-message>\n<command-args>keep the plan</command-args>"}]},"uuid":"u2"}).to_string(),
        user("A normal question with a <b> tag in it"),
    ];
    let events = feed_all(&lines);
    let shown: Vec<String> = events
        .iter()
        .map(|e| match e {
            ChatEvent::UserMessage { text, .. } => format!("user:{text}"),
            ChatEvent::CommandOutput { text } => format!("out:{text}"),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        shown,
        vec![
            "user:/model claude-sonnet-5",
            "out:Set model to `claude-sonnet-5`",
            "user:/clear",
            "out:Unknown command",
            "user:/compact keep the plan",
            "user:A normal question with a <b> tag in it",
        ]
    );
}

const SID: &str = "66666666-6666-4666-8666-666666666666";

fn write_compacted_transcript(home: &Path) -> String {
    let cwd = "C:\\work\\compact demo";
    let dir = home.join("projects").join(encode_cwd(cwd));
    std::fs::create_dir_all(&dir).expect("dir");
    let line = |v: Value| {
        let mut base = json!({"cwd": cwd, "sessionId": SID, "isSidechain": false, "userType": "external"});
        base.as_object_mut().expect("obj").extend(v.as_object().expect("obj").clone());
        base.to_string()
    };
    // Real shape (sanitized) of a manual /compact in a saved transcript: boundary, summary, caveat, command, stdout.
    let rows = [
        line(json!({"type":"user","message":{"role":"user","content":"Fix the streak reset"},"uuid":"u1","timestamp":"2026-12-10T09:00:00.000Z"})),
        line(json!({"type":"assistant","message":{"id":"msg_1","model":"claude-haiku-5-5","role":"assistant","content":[{"type":"text","text":"Fixed."}],"usage":{"input_tokens":3,"cache_read_input_tokens":84000,"output_tokens":4}},"timestamp":"2026-12-10T09:00:01.000Z"})),
        line(json!({"type":"system","subtype":"compact_boundary","isMeta":false,"content":"Conversation compacted","level":"info","compactMetadata":{"trigger":"manual","preTokens":131_338,"postTokens":34_537},"uuid":"b1","timestamp":"2026-12-10T09:01:00.000Z"})),
        line(json!({"type":"user","isCompactSummary":true,"isVisibleInTranscriptOnly":true,"message":{"role":"user","content":"This session is being continued from a previous conversation that ran out of context. The summary below covers the earlier portion of the conversation.\n\nStreaks now count local days."},"uuid":"s1","timestamp":"2026-12-10T09:01:00.100Z"})),
        line(json!({"type":"user","isMeta":true,"message":{"role":"user","content":"<local-command-caveat>The command below was run directly in Claude Code, not sent to you as a request.</local-command-caveat>"},"uuid":"c1","timestamp":"2026-12-10T09:01:00.200Z"})),
        line(json!({"type":"user","message":{"role":"user","content":"<command-name>/compact</command-name>\n            <command-message>compact</command-message>\n            <command-args></command-args>"},"uuid":"c2","timestamp":"2026-12-10T09:01:00.300Z"})),
        line(json!({"type":"user","message":{"role":"user","content":"<local-command-stdout>Compacted PreCompact [node hook.mjs] completed successfully</local-command-stdout>"},"uuid":"c3","timestamp":"2026-12-10T09:01:00.400Z"})),
        line(json!({"type":"user","message":{"role":"user","content":"Now add a test"},"uuid":"u2","timestamp":"2026-12-10T09:02:00.000Z"})),
    ];
    std::fs::write(dir.join(format!("{SID}.jsonl")), rows.join("\n") + "\n").expect("write");
    cwd.to_string()
}

#[test]
fn replayed_session_shows_one_compaction_and_no_wrapper_bubbles() {
    let home = tempfile::tempdir().expect("home");
    let cwd = write_compacted_transcript(home.path());
    let events = load_history(home.path(), SID).expect("history");
    no_user_bubbles_with_tags(&events);
    let users: Vec<&str> = events.iter().filter_map(|e| if let ChatEvent::UserMessage { text, .. } = e { Some(text.as_str()) } else { None }).collect();
    assert_eq!(users, vec!["Fix the streak reset", "/compact", "Now add a test"], "{events:?}");
    let n = events.iter().filter(|e| matches!(e, ChatEvent::Compacted { .. })).count();
    assert_eq!(n, 1, "{events:?}");
    assert!(events.iter().any(|e| matches!(e, ChatEvent::Compacted { trigger, pre_tokens: Some(131_338), post_tokens: Some(34_537) } if trigger == "manual")));
    assert!(events.iter().any(|e| matches!(e, ChatEvent::CompactSummary { text } if text.contains("count local days"))));
    assert!(!events.iter().any(|e| matches!(e, ChatEvent::CommandOutput { .. })), "{events:?}");

    // The session list does not count the summary or the wrappers as prompts, nor use them as the title.
    let sessions = list_sessions(home.path(), Some(&cwd)).expect("sessions");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].title, "Fix the streak reset");
    assert_eq!(sessions[0].messages, 4, "three prompts (with /compact) and one assistant message");
}
