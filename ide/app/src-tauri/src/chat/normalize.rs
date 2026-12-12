//! stream-json lines in, [`ChatEvent`]s out. Pure: no process, no clock. The same [`Normalizer`] reads
//! live output (with partial messages) and saved transcripts (full messages only), so both look alike to
//! the view.
//!
//! Mapping (shapes from the real captures in `crates/longhaul-provider/tests/fixtures/claude/`):
//! - `system/init` -> `Started`; `system/status` -> `Status`; `system/api_retry` -> `ApiRetry`.
//! - `stream_event`: `message_start` -> `MessageStart`; `content_block_start` (text, thinking, tool_use)
//!   -> `ToolUseStart` and coarse `Status`; `content_block_delta` (`text_delta`, `thinking_delta`,
//!   `input_json_delta`) -> deltas; `content_block_stop` of a tool -> `ToolUseDone` (if the full message
//!   did not already finish it).
//! - `assistant` -> `MessageDone` with the message's text so far (a message can span several lines).
//! - `user` -> `ToolResult` per tool result; user text -> `UserMessage` (id from the line's `uuid`), except
//!   Claude Code's own lines ([`classify_user_text`]): the compaction summary -> `CompactSummary`,
//!   `<command-name>` -> `UserMessage` `/name args`, `<local-command-stdout>` -> `CommandOutput`, the caveat and
//!   the `Compacted` stdout -> nothing.
//! - `system/compact_boundary` -> `Compacted` (trigger and token counts, snake or camel case).
//! - `rate_limit_event` -> `RateLimit` (`resetsAt` is epoch seconds, confirmed on a live event).
//! - `control_request` `can_use_tool` -> `PermissionRequest`; an error `control_response` -> `Error`.
//! - `result` -> `TurnResult` then `Status idle`. Everything else -> `Raw`.
//!
//! [`Coalescer`] merges adjacent deltas so the process loop can send one message per 16 ms tick.

use crate::dto::{ChatEvent, ChatUsage};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// Tool results longer than this are cut, with a note, before they cross IPC.
pub const MAX_TOOL_RESULT_CHARS: usize = 200_000;

#[derive(Clone, Debug)]
enum Block {
    Text,
    Thinking,
    Tool { id: String, name: String, json: String },
    Other,
}

/// Turns stream-json lines into chat events. Keeps just enough state to pair deltas with their message
/// and to finish each tool call exactly once.
#[derive(Debug, Default)]
pub struct Normalizer {
    message_id: Option<String>,
    blocks: HashMap<u64, Block>,
    started_messages: HashSet<String>,
    message_text: HashMap<String, String>,
    tools_started: HashSet<String>,
    tools_done: HashSet<String>,
    status: Option<String>,
}

impl Normalizer {
    /// One line of output. Blank lines produce nothing; a line that is not JSON comes back as `Raw`.
    pub fn feed_line(&mut self, line: &str) -> Vec<ChatEvent> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        match serde_json::from_str::<Value>(trimmed) {
            Ok(v) => self.feed(&v, trimmed),
            Err(_) => vec![ChatEvent::Raw { json: trimmed.to_string() }],
        }
    }

    /// One parsed line. `raw` is the original text, used for `Raw` events.
    pub fn feed(&mut self, v: &Value, raw: &str) -> Vec<ChatEvent> {
        let mut out = Vec::new();
        match str_at(v, "type") {
            "system" => self.system(v, raw, &mut out),
            "stream_event" => self.stream_event(v.get("event").unwrap_or(&Value::Null), raw, &mut out),
            "assistant" => self.assistant(v.get("message").unwrap_or(&Value::Null), &mut out),
            "user" => self.user(v, &mut out),
            "result" => self.result(v, &mut out),
            "rate_limit_event" => out.push(rate_limit(v.get("rate_limit_info").unwrap_or(&Value::Null))),
            "control_request" => control_request(v, raw, &mut out),
            "control_response" => {
                let r = v.get("response").unwrap_or(&Value::Null);
                if str_at(r, "subtype") == "error" {
                    let why = r.get("error").and_then(Value::as_str).unwrap_or("Claude Code refused the request.");
                    out.push(ChatEvent::Error { message: why.to_string() });
                }
            }
            "keep_alive" => {}
            _ => out.push(ChatEvent::Raw { json: raw.to_string() }),
        }
        out
    }

    fn set_status(&mut self, state: &str, out: &mut Vec<ChatEvent>) {
        if self.status.as_deref() != Some(state) {
            self.status = Some(state.to_string());
            out.push(ChatEvent::Status { state: state.to_string() });
        }
    }

    fn system(&mut self, v: &Value, raw: &str, out: &mut Vec<ChatEvent>) {
        match str_at(v, "subtype") {
            "init" => out.push(ChatEvent::Started {
                session_id: str_at(v, "session_id").to_string(),
                model: str_at(v, "model").to_string(),
                cwd: str_at(v, "cwd").to_string(),
                tools: v
                    .get("tools")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default(),
                version: opt_str(v, "claude_code_version"),
                permission_mode: opt_str(v, "permissionMode"),
                setup: Some(startup_setup(v)),
            }),
            "status" => {
                if let Some(state) = v.get("status").and_then(Value::as_str) {
                    self.set_status(state, out);
                }
            }
            "api_retry" => out.push(ChatEvent::ApiRetry {
                attempt: u64_at(v, "attempt") as u32,
                max_retries: u64_at(v, "max_retries") as u32,
                delay_ms: u64_at(v, "retry_delay_ms"),
                error: v
                    .get("error")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .or_else(|| v.get("error_status").map(|s| format!("status {s}")))
                    .unwrap_or_else(|| "unknown".into()),
            }),
            "compact_boundary" => out.push(compacted(v)),
            _ => out.push(ChatEvent::Raw { json: raw.to_string() }),
        }
    }

    fn current_message(&self) -> String {
        self.message_id.clone().unwrap_or_default()
    }

    fn start_message(&mut self, id: &str, out: &mut Vec<ChatEvent>) {
        if self.started_messages.insert(id.to_string()) {
            out.push(ChatEvent::MessageStart { message_id: id.to_string() });
        }
    }

    fn stream_event(&mut self, e: &Value, raw: &str, out: &mut Vec<ChatEvent>) {
        match str_at(e, "type") {
            "message_start" => {
                let id = e.pointer("/message/id").and_then(Value::as_str).unwrap_or_default().to_string();
                self.blocks.clear();
                self.start_message(&id, out);
                self.message_id = Some(id);
            }
            "content_block_start" => {
                let index = u64_at(e, "index");
                let cb = e.get("content_block").unwrap_or(&Value::Null);
                let block = match str_at(cb, "type") {
                    "text" => Block::Text,
                    "thinking" => {
                        self.set_status("thinking", out);
                        Block::Thinking
                    }
                    "tool_use" | "server_tool_use" => {
                        let id = str_at(cb, "id").to_string();
                        let name = str_at(cb, "name").to_string();
                        if self.tools_started.insert(id.clone()) {
                            out.push(ChatEvent::ToolUseStart { message_id: self.current_message(), tool_id: id.clone(), name: name.clone() });
                        }
                        self.set_status("tool", out);
                        Block::Tool { id, name, json: String::new() }
                    }
                    _ => Block::Other,
                };
                self.blocks.insert(index, block);
            }
            "content_block_delta" => {
                let index = u64_at(e, "index");
                let d = e.get("delta").unwrap_or(&Value::Null);
                match str_at(d, "type") {
                    "text_delta" => out.push(ChatEvent::TextDelta { message_id: self.current_message(), text: str_at(d, "text").to_string() }),
                    "thinking_delta" => {
                        out.push(ChatEvent::ThinkingDelta { message_id: self.current_message(), text: str_at(d, "thinking").to_string() })
                    }
                    "input_json_delta" => {
                        let part = str_at(d, "partial_json");
                        if let Some(Block::Tool { id, json, .. }) = self.blocks.get_mut(&index) {
                            json.push_str(part);
                            out.push(ChatEvent::ToolInputDelta { tool_id: id.clone(), partial_json: part.to_string() });
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let index = u64_at(e, "index");
                if let Some(Block::Tool { id, name, json }) = self.blocks.remove(&index)
                    && self.tools_done.insert(id.clone())
                {
                    let input = if json.trim().is_empty() { json!({}) } else { serde_json::from_str(&json).unwrap_or(Value::String(json)) };
                    out.push(ChatEvent::ToolUseDone { tool_id: id, name, input });
                }
            }
            "message_delta" | "message_stop" | "ping" => {}
            _ => out.push(ChatEvent::Raw { json: raw.to_string() }),
        }
    }

    fn assistant(&mut self, m: &Value, out: &mut Vec<ChatEvent>) {
        let id = str_at(m, "id").to_string();
        self.start_message(&id, out);
        let mut added = String::new();
        for block in m.get("content").and_then(Value::as_array).into_iter().flatten() {
            match str_at(block, "type") {
                "text" => added.push_str(str_at(block, "text")),
                "tool_use" | "server_tool_use" => {
                    let tool_id = str_at(block, "id").to_string();
                    let name = str_at(block, "name").to_string();
                    if self.tools_started.insert(tool_id.clone()) {
                        out.push(ChatEvent::ToolUseStart { message_id: id.clone(), tool_id: tool_id.clone(), name: name.clone() });
                    }
                    if self.tools_done.insert(tool_id.clone()) {
                        out.push(ChatEvent::ToolUseDone { tool_id, name, input: block.get("input").cloned().unwrap_or(json!({})) });
                    }
                }
                _ => {}
            }
        }
        let text = self.message_text.entry(id.clone()).or_default();
        text.push_str(&added);
        out.push(ChatEvent::MessageDone { message_id: id, text: text.clone(), model: str_at(m, "model").to_string(), usage: usage(m.get("usage")) });
    }

    fn user(&mut self, line: &Value, out: &mut Vec<ChatEvent>) {
        let m = line.get("message").unwrap_or(&Value::Null);
        let id = str_at(line, "uuid");
        let summary = line.get("isCompactSummary").and_then(Value::as_bool).unwrap_or(false);
        match m.get("content") {
            Some(Value::String(s)) => out.extend(user_line(id, s, summary)),
            Some(Value::Array(blocks)) => {
                let mut text = Vec::new();
                for b in blocks {
                    match str_at(b, "type") {
                        "tool_result" => out.push(ChatEvent::ToolResult {
                            tool_id: str_at(b, "tool_use_id").to_string(),
                            content: flatten_content(b.get("content")),
                            is_error: b.get("is_error").and_then(Value::as_bool).unwrap_or(false),
                        }),
                        "text" => text.push(str_at(b, "text").to_string()),
                        "image" => text.push("[image]".to_string()),
                        _ => {}
                    }
                }
                if !text.is_empty() {
                    out.extend(user_line(id, &text.join("\n"), summary));
                }
            }
            _ => {}
        }
    }

    fn result(&mut self, v: &Value, out: &mut Vec<ChatEvent>) {
        let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(false);
        let error = is_error.then(|| {
            let errors: Vec<String> = v
                .get("errors")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                .unwrap_or_default();
            if errors.is_empty() { str_at(v, "subtype").replace('_', " ") } else { errors.join("\n") }
        });
        out.push(ChatEvent::TurnResult {
            ok: !is_error,
            text: str_at(v, "result").to_string(),
            cost_usd: v.get("total_cost_usd").and_then(Value::as_f64),
            duration_ms: u64_at(v, "duration_ms"),
            turns: u64_at(v, "num_turns") as u32,
            usage: usage(v.get("usage")),
            stop_reason: opt_str(v, "stop_reason"),
            error,
            // The largest window of the models the turn used (the main model; a subagent's smaller one never wins).
            context_window: v
                .get("modelUsage")
                .and_then(Value::as_object)
                .and_then(|m| m.values().filter_map(|u| u.get("contextWindow").and_then(Value::as_u64)).max()),
        });
        // A turn is over: forget per-turn bookkeeping so a long chat does not grow without bound.
        self.blocks.clear();
        self.message_id = None;
        self.started_messages.clear();
        self.message_text.clear();
        self.tools_started.clear();
        self.tools_done.clear();
        self.set_status("idle", out);
    }
}

fn control_request(v: &Value, raw: &str, out: &mut Vec<ChatEvent>) {
    let r = v.get("request").unwrap_or(&Value::Null);
    if str_at(r, "subtype") == "can_use_tool" {
        out.push(ChatEvent::PermissionRequest {
            request_id: str_at(v, "request_id").to_string(),
            tool_id: opt_str(r, "tool_use_id"),
            tool_name: str_at(r, "tool_name").to_string(),
            input: r.get("input").cloned().unwrap_or(json!({})),
            suggestions: r.get("permission_suggestions").and_then(Value::as_array).cloned().unwrap_or_default(),
        });
    } else {
        out.push(ChatEvent::Raw { json: raw.to_string() });
    }
}

/// Counts of what `system/init` says the chat loaded (tools, MCP servers and their tools, skills, plugins, agents,
/// slash commands). Missing lists count as zero.
fn startup_setup(v: &Value) -> crate::dto::StartupSetup {
    let list = |k: &str| v.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let n = |k: &str| list(k).len() as u32;
    crate::dto::StartupSetup {
        tools: n("tools"),
        mcp_tools: list("tools").iter().filter(|t| t.as_str().is_some_and(|s| s.starts_with("mcp__"))).count() as u32,
        mcp_servers: n("mcp_servers"),
        mcp_connected: list("mcp_servers").iter().filter(|s| str_at(s, "status") == "connected").count() as u32,
        skills: n("skills"),
        plugins: n("plugins"),
        agents: n("agents"),
        slash_commands: n("slash_commands"),
    }
}

fn rate_limit(info: &Value) -> ChatEvent {
    let window = opt_str(info, "rateLimitType");
    let in_window = window.as_deref().and_then(|w| info.pointer(&format!("/unifiedWindows/{w}")));
    let utilization = info
        .get("utilization")
        .and_then(Value::as_f64)
        .or_else(|| in_window.and_then(|w| w.get("utilization")).and_then(Value::as_f64));
    let resets_at = info
        .get("resetsAt")
        .and_then(Value::as_i64)
        .or_else(|| in_window.and_then(|w| w.get("resetsAt")).and_then(Value::as_i64));
    ChatEvent::RateLimit { status: str_at(info, "status").to_string(), window, utilization, resets_at }
}

/// The owner's text as `UserMessage`. `message_id` is the transcript line's `uuid` (empty when the CLI
/// gives none, as for the live interrupt notice).
pub fn user_text(message_id: &str, text: &str) -> ChatEvent {
    ChatEvent::UserMessage { message_id: message_id.to_string(), text: text.to_string() }
}

/// `system/compact_boundary`: live stream-json writes `compact_metadata.pre_tokens`, saved transcripts write
/// `compactMetadata.preTokens` (and `postTokens`). Both are read.
fn compacted(v: &Value) -> ChatEvent {
    let meta = v.get("compact_metadata").or_else(|| v.get("compactMetadata")).unwrap_or(&Value::Null);
    let n = |snake: &str, camel: &str| meta.get(snake).or_else(|| meta.get(camel)).and_then(Value::as_u64);
    let trigger = str_at(meta, "trigger");
    ChatEvent::Compacted {
        trigger: if trigger.is_empty() { "manual".into() } else { trigger.to_string() },
        pre_tokens: n("pre_tokens", "preTokens"),
        post_tokens: n("post_tokens", "postTokens"),
    }
}

/// How the summary Claude Code writes at a compaction starts (sometimes after a short notice line).
pub const COMPACT_SUMMARY_START: &str = "This session is being continued from a previous conversation";

/// What a user line's text really is once Claude Code's own wrappers are read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UserText {
    /// Words the owner typed, or a built in command they ran shown as `/name args`.
    Prompt(String),
    /// The compaction summary Claude wrote.
    Summary(String),
    /// What a built in command printed, tags removed.
    CommandOutput(String),
    /// Bookkeeping for the model only (`<local-command-caveat>`, an empty output, the `Compacted` line that the
    /// compaction row already says).
    Skip,
}

/// Reads a user line's text. `summary_flag` is the line's `isCompactSummary`.
pub fn classify_user_text(text: &str, summary_flag: bool) -> UserText {
    let t = text.trim();
    if summary_flag || t.find(COMPACT_SUMMARY_START).is_some_and(|i| i < 600 && (i == 0 || t.starts_with('<'))) {
        return UserText::Summary(t.to_string());
    }
    if t.contains("<local-command-caveat>") {
        return UserText::Skip;
    }
    if let Some(name) = tag(t, "command-name") {
        let name = name.trim();
        let name = if name.starts_with('/') { name.to_string() } else { format!("/{name}") };
        let args = tag(t, "command-args").map(str::trim).unwrap_or_default();
        return UserText::Prompt(if args.is_empty() { name } else { format!("{name} {args}") });
    }
    if let Some(cmd) = tag(t, "bash-input") {
        return UserText::Prompt(format!("!{}", cmd.trim()));
    }
    let printed: Vec<String> = ["local-command-stdout", "local-command-stderr", "bash-stdout", "bash-stderr"]
        .iter()
        .filter_map(|k| tag(t, k))
        .map(|s| strip_ansi(s).trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let wrapped = ["<local-command-stdout>", "<local-command-stderr>", "<bash-stdout>", "<bash-stderr>"].iter().any(|k| t.contains(k));
    if wrapped {
        let joined = printed.join("\n");
        if joined.is_empty() || joined.starts_with("Compacted") {
            return UserText::Skip;
        }
        return UserText::CommandOutput(joined);
    }
    UserText::Prompt(text.to_string())
}

/// A user line's text as chat events (none for bookkeeping).
pub fn user_line(message_id: &str, text: &str, summary_flag: bool) -> Option<ChatEvent> {
    match classify_user_text(text, summary_flag) {
        UserText::Prompt(p) => Some(user_text(message_id, &p)),
        UserText::Summary(s) => Some(ChatEvent::CompactSummary { text: s }),
        UserText::CommandOutput(o) => Some(ChatEvent::CommandOutput { text: o }),
        UserText::Skip => None,
    }
}

/// The text between `<name>` and `</name>`, when both are there.
fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(&text[start..end])
}

/// Drops terminal colour codes (`ESC [ ... letter`).
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for d in chars.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn flatten_content(content: Option<&Value>) -> String {
    let text = match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .map(|p| match str_at(p, "type") {
                "text" => str_at(p, "text").to_string(),
                "image" => "[image]".to_string(),
                other => format!("[{other}]"),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    if text.chars().count() > MAX_TOOL_RESULT_CHARS {
        let cut: String = text.chars().take(MAX_TOOL_RESULT_CHARS).collect();
        format!("{cut}\n[cut: the full result is in the session transcript]")
    } else {
        text
    }
}

fn usage(u: Option<&Value>) -> ChatUsage {
    let u = u.unwrap_or(&Value::Null);
    ChatUsage {
        input_tokens: u64_at(u, "input_tokens"),
        output_tokens: u64_at(u, "output_tokens"),
        cache_read_tokens: u64_at(u, "cache_read_input_tokens"),
        cache_creation_tokens: u64_at(u, "cache_creation_input_tokens"),
    }
}

fn str_at<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(String::from)
}

fn u64_at(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// Holds text, thinking and tool input deltas until the next tick, merging neighbours that belong to the
/// same message or tool. Any other event flushes what is held first, so order is kept.
#[derive(Debug, Default)]
pub struct Coalescer {
    held: Vec<ChatEvent>,
}

impl Coalescer {
    /// Offers one event. Returns what must be sent now (nothing when a delta was held).
    pub fn push(&mut self, event: ChatEvent) -> Vec<ChatEvent> {
        if !is_delta(&event) {
            let mut out = std::mem::take(&mut self.held);
            out.push(event);
            return out;
        }
        if let Some(last) = self.held.last_mut()
            && merge(last, &event)
        {
            return Vec::new();
        }
        self.held.push(event);
        Vec::new()
    }

    /// Everything held, merged.
    pub fn flush(&mut self) -> Vec<ChatEvent> {
        std::mem::take(&mut self.held)
    }

    /// True when nothing waits for a tick.
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }
}

fn is_delta(e: &ChatEvent) -> bool {
    matches!(e, ChatEvent::TextDelta { .. } | ChatEvent::ThinkingDelta { .. } | ChatEvent::ToolInputDelta { .. })
}

fn merge(into: &mut ChatEvent, next: &ChatEvent) -> bool {
    match (into, next) {
        (ChatEvent::TextDelta { message_id: a, text }, ChatEvent::TextDelta { message_id: b, text: more })
        | (ChatEvent::ThinkingDelta { message_id: a, text }, ChatEvent::ThinkingDelta { message_id: b, text: more })
            if a == b =>
        {
            text.push_str(more);
            true
        }
        (ChatEvent::ToolInputDelta { tool_id: a, partial_json }, ChatEvent::ToolInputDelta { tool_id: b, partial_json: more }) if a == b => {
            partial_json.push_str(more);
            true
        }
        _ => false,
    }
}
