//! Conversation rewind and fork.
//!
//! - `chat_fork(opts: ForkOpts, on_event: Channel<ChatEvent>) -> ForkResult`: copies the chat's saved
//!   transcript up to a user message into a NEW session file (new session id, same project folder, same
//!   account), opens that session as a new chat with `--resume <new id>` and the same options, and, when
//!   `rewind_turn` is set, puts the project files back to that turn's checkpoint with the existing rewind
//!   logic ([`ChatManager::rewind_files`]).
//! - `chat_fork_undo(chat_id) -> bool`: the toast's Undo. Closes a fork made in this app run and deletes its
//!   file only while it is exactly as written (true when deleted). It never touches the original.
//!
//! Why a copy and not `--resume <id> --fork-session`: the CLI's flag forks the WHOLE session, and there is
//! no CLI flag to fork at an earlier message. The Agent SDK's `forkSession(sessionId, { upToMessageId })`
//! does the same thing as this module: it copies the transcript up to a message into a new session and
//! "the original stays unchanged" (code.claude.com/docs/en/agent-sdk/typescript, `forkSession()`). Claude
//! Code finds a session by id in any project folder (code.claude.com/docs/en/sessions, "Resume by session
//! ID or name"), so the copy sits beside the original.
//!
//! Safety rules: the original is only ever opened for reading; the copy is written to a temp file in the
//! same folder (`create_new`), flushed, then renamed into place, so a half written fork never exists under
//! a session name; only a transcript found under `<account home>/projects/` is read (symlinks out of it are
//! refused); files over [`MAX_TRANSCRIPT_BYTES`] are refused; the cut is only ever made at the start of a
//! user prompt of the main conversation, so a turn's tool calls and their results (user lines with
//! `tool_result` blocks), meta lines and subagent (`isSidechain`) lines always stay with their turn. Only the
//! `"sessionId":"<old>"` field of each copied line changes; a `custom-title` line names the fork.
//! The side folder of the session (`<id>/`: subagent transcripts, large tool results) is NOT copied: copied
//! lines that point into it keep pointing at the original's folder, which stays.
//!
//! Which message: the UI does not know the transcript's line ids of messages typed live, so a message is
//! named by its text and which occurrence of that text it is among the prompts (0 for the first).

use super::{ChatError, ChatManager, ChatSink, blocking, lock};
use crate::accounts::find_transcript;
use crate::dto::ChatEvent;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::State;
use tauri::ipc::Channel;

/// Transcripts larger than this are not forked (256 MB).
pub const MAX_TRANSCRIPT_BYTES: u64 = 256 * 1024 * 1024;
const TITLE_CHARS: usize = 72;

/// What to fork, and how.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct ForkOpts {
    /// The open chat whose conversation is forked.
    pub chat_id: String,
    /// The text of the chosen user message, as the chat shows it.
    pub text: String,
    /// Which message with that exact text, among the conversation's prompts (0 = the first).
    pub occurrence: u32,
    /// false: "Rewind conversation to here", the fork ends just before the message. true: "Fork from here",
    /// the fork keeps the message and its whole reply.
    pub keep_turn: bool,
    /// "Also put the files back": the checkpoint (turn id) to restore the project files to.
    pub rewind_turn: Option<String>,
}

/// What `chat_fork` made.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct ForkResult {
    /// The new chat (its process runs `--resume <session_id>`).
    pub chat_id: String,
    /// The fork's new session id.
    pub session_id: String,
    /// The fork's title: the conversation's title followed by "(fork)".
    pub title: String,
    /// How many of your messages the fork keeps.
    pub prompts: u32,
    /// How many project files were put back (0 without `rewind_turn`).
    pub files_restored: u32,
}

/// Where a transcript is cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cut {
    /// Byte offset: the fork keeps `text[..end]`.
    pub end: usize,
    /// Prompts kept.
    pub prompts: u32,
    /// The conversation's title (its last title line anywhere in the file, else its first prompt).
    pub title: String,
}

/// A fork file that was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forked {
    pub session_id: String,
    pub path: PathBuf,
    /// Its size when written (Undo deletes it only while it still has this size).
    pub len: u64,
    pub title: String,
    pub prompts: u32,
}

/// The text of a user prompt of the main conversation, or None for anything else: assistant lines, tool
/// results, meta and subagent lines, bookkeeping.
fn prompt_text(line: &str) -> Option<String> {
    let head = line.trim_start();
    if !head.contains("\"user\"") {
        return None;
    }
    let v: Value = serde_json::from_str(head.trim_end()).ok()?;
    if v.get("type").and_then(Value::as_str) != Some("user") {
        return None;
    }
    let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    if flag("isSidechain") || flag("isMeta") {
        return None;
    }
    match v.pointer("/message/content")? {
        Value::String(s) => Some(s.clone()),
        Value::Array(blocks) => {
            let kind = |b: &Value| b.get("type").and_then(Value::as_str).unwrap_or_default().to_string();
            if blocks.iter().any(|b| kind(b) == "tool_result") {
                return None;
            }
            let texts: Vec<&str> = blocks.iter().filter(|b| kind(b) == "text").filter_map(|b| b.get("text").and_then(Value::as_str)).collect();
            if texts.is_empty() { None } else { Some(texts.join("\n")) }
        }
        _ => None,
    }
}

fn title_of(line: &str) -> Option<String> {
    let head = line.trim_start();
    if !(head.contains("\"custom-title\"") || head.contains("\"ai-title\"")) {
        return None;
    }
    let v: Value = serde_json::from_str(head.trim_end()).ok()?;
    v.get("customTitle").or_else(|| v.get("aiTitle")).and_then(Value::as_str).map(String::from)
}

fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn short(text: &str) -> String {
    let f = flat(text);
    if f.chars().count() <= TITLE_CHARS {
        return f;
    }
    let mut s: String = f.chars().take(TITLE_CHARS - 1).collect();
    s = s.trim_end().to_string();
    s.push('…');
    s
}

/// Where to cut `text` (a whole transcript) for the prompt `wanted` (its `occurrence`-th appearance).
/// `keep_turn` false: just before that prompt; true: just before the next prompt (or the end).
pub fn plan_cut(text: &str, wanted: &str, occurrence: u32, keep_turn: bool) -> Result<Cut, ChatError> {
    let want = flat(wanted);
    if want.is_empty() {
        return Err(ChatError::Invalid("Say which message to go back to.".into()));
    }
    let mut offset = 0usize;
    let mut prompts = 0u32;
    let mut seen = 0u32;
    let mut first: Option<String> = None;
    // The conversation's own title (its last title line anywhere in the file), else its first prompt.
    let titled: Option<String> = text.lines().filter_map(title_of).next_back();
    let mut chosen: Option<(usize, u32)> = None; // (start of the prompt, prompts before it)
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if title_of(line).is_some() {
            continue;
        }
        let Some(p) = prompt_text(line) else { continue };
        if let Some((_, before)) = &chosen {
            // The next prompt after the chosen one: a kept turn ends here.
            let title = titled.clone().or(first.clone()).unwrap_or_default();
            return Ok(Cut { end: start, prompts: before + 1, title: short(&title) });
        }
        if first.is_none() {
            first = Some(p.clone());
        }
        if flat(&p) == want {
            if seen == occurrence {
                if !keep_turn {
                    if prompts == 0 {
                        return Err(ChatError::Invalid(
                            "This is the first message, so nothing would be left before it. Start a new chat instead.".into(),
                        ));
                    }
                    let title = titled.clone().or(first.clone()).unwrap_or_default();
                    return Ok(Cut { end: start, prompts, title: short(&title) });
                }
                chosen = Some((start, prompts));
            }
            seen += 1;
        }
        prompts += 1;
    }
    match chosen {
        Some((_, before)) => {
            let title = titled.or(first).unwrap_or_default();
            Ok(Cut { end: text.len(), prompts: before + 1, title: short(&title) })
        }
        None => Err(ChatError::NotFound(
            "That message was not found in the saved conversation, so nothing was changed. If it was just sent, wait for the reply and try again.".into(),
        )),
    }
}

fn valid_session(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Writes the fork of session `session_id` under `home` (an account's config folder) and returns it. Reads
/// the original only; see the module notes for every safety rule.
pub fn write_fork(home: &Path, session_id: &str, wanted: &str, occurrence: u32, keep_turn: bool) -> Result<Forked, ChatError> {
    if !valid_session(session_id) {
        return Err(ChatError::Invalid("That session id is not valid.".into()));
    }
    let source = find_transcript(home, session_id)
        .ok_or_else(|| ChatError::NotFound("This conversation is not on this computer (or was not saved yet), so it cannot be forked.".into()))?;
    let io = |e: std::io::Error| ChatError::Io(format!("Could not fork this conversation: {e}"));
    let projects = std::fs::canonicalize(home.join("projects")).map_err(io)?;
    let dir = source.parent().ok_or_else(|| ChatError::Io("The conversation has no project folder.".into()))?.to_path_buf();
    let real = std::fs::canonicalize(&source).map_err(io)?;
    if !real.starts_with(&projects) || real.parent() != std::fs::canonicalize(&dir).ok().as_deref() {
        return Err(ChatError::Invalid("That conversation file is outside the account's projects folder, so it is not forked.".into()));
    }
    let size = std::fs::metadata(&real).map_err(io)?.len();
    if size > MAX_TRANSCRIPT_BYTES {
        return Err(ChatError::Invalid(format!(
            "This conversation is too large to fork ({} MB, the limit is {} MB).",
            size / (1024 * 1024),
            MAX_TRANSCRIPT_BYTES / (1024 * 1024)
        )));
    }
    let bytes = std::fs::read(&real).map_err(io)?;
    let text = String::from_utf8(bytes).map_err(|_| ChatError::Invalid("This conversation file could not be read as text, so it is not forked.".into()))?;
    let cut = plan_cut(&text, wanted, occurrence, keep_turn)?;

    let new_id = uuid::Uuid::new_v4().to_string();
    let mut body = text[..cut.end].to_string();
    if !body.is_empty() && !body.ends_with('\n') {
        body.push('\n');
    }
    let body = body.replace(&format!("\"sessionId\":\"{session_id}\""), &format!("\"sessionId\":\"{new_id}\""));
    let title = format!("{} (fork)", if cut.title.is_empty() { "Conversation" } else { cut.title.as_str() });
    let mut out = body;
    out.push_str(&json!({"type": "custom-title", "customTitle": title, "sessionId": new_id}).to_string());
    out.push('\n');

    let dest = dir.join(format!("{new_id}.jsonl"));
    let tmp = dir.join(format!(".{new_id}.longhaul-fork"));
    if dest.exists() {
        return Err(ChatError::Io("A session with the new id already exists. Try again.".into()));
    }
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(out.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, &dest)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(io(e));
    }
    Ok(Forked { session_id: new_id, path: dest, len: out.len() as u64, title, prompts: cut.prompts })
}

/// Forks made in this app run, by their chat id: (file, size when written). Only these can be undone.
fn made() -> &'static Mutex<HashMap<String, (PathBuf, u64)>> {
    static MADE: OnceLock<Mutex<HashMap<String, (PathBuf, u64)>>> = OnceLock::new();
    MADE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Deletes `path` only while it still has `len` bytes (a fork nobody wrote to yet).
fn remove_if_untouched(path: &Path, len: u64) -> bool {
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() && m.len() == len => std::fs::remove_file(path).is_ok(),
        _ => false,
    }
}

impl ChatManager {
    /// "Rewind conversation to here" and "Fork from here": see the module notes. Events of the new chat go
    /// to `sink`. The original chat, its process and its file are left alone.
    pub async fn fork(&self, opts: ForkOpts, sink: ChatSink) -> Result<ForkResult, ChatError> {
        let (start_opts, session_id, account_id, has_turn) = {
            let meta = lock(&self.meta);
            let m = meta
                .get(&opts.chat_id)
                .ok_or_else(|| ChatError::NotFound("That chat is no longer open. Open it again, then try once more.".into()))?;
            let has_turn = opts.rewind_turn.as_ref().map(|t| m.checkpoints.iter().any(|(id, _)| id == t));
            (m.opts.clone(), m.session_id.clone(), m.account_id.clone(), has_turn)
        };
        if has_turn == Some(false) {
            return Err(ChatError::NotFound(
                "The files cannot be put back: that message's checkpoint is no longer available (the chat was restarted since). Nothing was changed.".into(),
            ));
        }
        let home = self.account(Some(&account_id))?.home(&self.config.claude_home);
        let (text, occurrence, keep) = (opts.text.clone(), opts.occurrence, opts.keep_turn);
        let sid = session_id.clone();
        let forked = blocking(move || write_fork(&home, &sid, &text, occurrence, keep)).await?;

        let mut next = start_opts;
        next.resume_session = Some(forked.session_id.clone());
        next.account_id = Some(account_id);
        let info = match self.start(next, sink).await {
            Ok(info) => info,
            Err(e) => {
                remove_if_untouched(&forked.path, forked.len);
                return Err(e);
            }
        };
        let mut files_restored = 0;
        if let Some(turn) = &opts.rewind_turn {
            match self.rewind_files(&opts.chat_id, turn, true).await {
                Ok(r) => files_restored = r.files.len() as u32,
                Err(e) => {
                    let _ = self.close(&info.chat_id).await;
                    remove_if_untouched(&forked.path, forked.len);
                    return Err(ChatError::Io(format!("The files could not be put back: {e} The fork was removed, so nothing changed.")));
                }
            }
        }
        lock(made()).insert(info.chat_id.clone(), (forked.path.clone(), forked.len));
        Ok(ForkResult { chat_id: info.chat_id, session_id: forked.session_id, title: forked.title, prompts: forked.prompts, files_restored })
    }

    /// Undo of a fork made in this app run: closes its chat, and deletes its file only while nobody has
    /// written to it (true when deleted). Files put back by the fork stay as they are.
    pub async fn fork_undo(&self, chat_id: &str) -> Result<bool, ChatError> {
        let (path, len) = lock(made())
            .remove(chat_id)
            .ok_or_else(|| ChatError::NotFound("Only a fork made just now can be undone.".into()))?;
        self.close(chat_id).await?;
        blocking(move || Ok(remove_if_untouched(&path, len))).await
    }
}

// ------------------------------------------------------------------------------------------------
// Tauri commands
// ------------------------------------------------------------------------------------------------

/// `chat_fork(opts, on_event) -> ForkResult`: see [`ChatManager::fork`].
#[tauri::command]
pub async fn chat_fork(state: State<'_, ChatManager>, opts: ForkOpts, on_event: Channel<ChatEvent>) -> Result<ForkResult, String> {
    let sink: ChatSink = Arc::new(move |e| {
        let _ = on_event.send(e);
    });
    state.fork(opts, sink).await.map_err(|e| e.for_ui())
}

/// `chat_fork_undo(chat_id) -> bool`: see [`ChatManager::fork_undo`].
#[tauri::command]
pub async fn chat_fork_undo(state: State<'_, ChatManager>, chat_id: String) -> Result<bool, String> {
    state.fork_undo(&chat_id).await.map_err(|e| e.for_ui())
}
