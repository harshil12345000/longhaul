//! Chat: one long lived Claude Code process per chat, speaking stream-json on stdin and stdout (unit P7.1).
//!
//! Public API (Tauri commands, names and arguments match `app/src/lib/ipc/api.ts`):
//! - `chat_start(opts: ChatStartOpts, on_event: Channel<ChatEvent>) -> ChatInfo`
//! - `chat_send(chat_id: String, text: String, images: Vec<ImageAttachment>)`
//! - `chat_interrupt(chat_id: String)`
//! - `chat_permission(chat_id: String, request_id: String, decision: PermissionDecision)`
//! - `chat_close(chat_id: String)`
//! - `chat_sessions(cwd: Option<String>) -> Vec<SessionInfo>` (read only, newest first, at most 200)
//! - `chat_history(session_id: String) -> Vec<ChatEvent>`
//! - `chat_rewind_files(chat_id: String, turn_id: String, confirm: bool) -> RewindResult` (each send
//!   in a git repository records a checkpoint and emits `Raw {"type":"checkpoint","turn_id":...}`)
//! - `chat_continue_on(chat_id, account_id, on_event) -> ChatInfo` (the same conversation on another account of
//!   the same provider: the transcript is copied, then resumed; see [`ChatManager::continue_on`])
//!
//! Project context (`context`): `ChatStartOpts.style_brief` and the project's confirmed memory are
//! appended to the system prompt with `--append-system-prompt`; `ChatInfo.memory_used` says how many facts.
//!
//! Accounts (`crate::accounts`): `ChatStartOpts.account_id` picks the provider account; its config folder is set
//! (`CLAUDE_CONFIG_DIR`) for that child only. `chat_sessions` and `chat_history` take an optional `account_id`.
//!
//! State: manage one [`ChatManager`] (`ChatManager::new(ChatConfig::from_env()).with_usage(usage)`), and
//! call [`ChatManager::close_all`] on app exit. Library API for tests and the integrator: [`ChatManager`],
//! [`args::build_args`], [`normalize::Normalizer`], [`normalize::Coalescer`], [`history`].
//!
//! Protocol facts checked on the real CLI (2.1.334):
//! `--permission-prompt-tool stdio` works (a `can_use_tool` control request per approval, answered with a
//! `control_response`); interrupt is a `control_request` with subtype `interrupt` and ends the turn with an
//! `error_during_execution` result while the process stays alive; `rate_limit_event.resetsAt` is epoch
//! seconds. User text (history prompts, the interrupt notice) arrives as `UserMessage`.

pub mod args;
pub mod assets;
pub mod checkpoint;
pub mod context;
pub mod fork;
pub mod history;
pub mod manage;
pub mod normalize;
pub mod ondemand;
mod process;
pub mod search;

pub use process::{ChatSink, FLUSH_EVERY};

use crate::accounts::{AccountKind, AccountResolver, AccountUsageStore, CLAUDE_DEFAULT, ResolvedAccount, SignInCheck, copy_transcript};
use crate::dto::{ChatEvent, ChatInfo, ChatStartOpts, ImageAttachment, PermissionDecision, SessionInfo};
use crate::system::paths::{claude_home, redact_home};
use crate::system::proc::Launcher;
use crate::system::usage::UsageStore;
use args::{SessionArg, build_chat_args};
use process::{AccountRun, ChatProcess, lock};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::State;
use tauri::ipc::Channel;

/// Checkpoints kept per chat (oldest dropped first).
pub const MAX_CHECKPOINTS: usize = 200;

struct ChatMeta {
    cwd: PathBuf,
    sink: ChatSink,
    /// What the chat was started with, the session it runs and its account (for `continue_on`).
    opts: ChatStartOpts,
    session_id: String,
    account_id: String,
    /// (turn id, snapshot), oldest first.
    checkpoints: Vec<(String, checkpoint::Snapshot)>,
    /// The startup context it began with, reused by `continue_on`. None: the legacy start.
    context: Option<ondemand::ChatContextOpts>,
}

/// What `chat_rewind_files` did.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct RewindResult {
    /// The files that differ from the checkpoint (before the restore, when `restored`).
    pub files: Vec<checkpoint::RewindFile>,
    /// True when the files were restored.
    pub restored: bool,
}

/// Image types Claude accepts.
pub const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// Everything that can go wrong in a chat command. The text is shown to the owner.
#[derive(Debug, thiserror::Error)]
pub enum ChatError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    NotFound(String),
    #[error("Claude Code was not found. Install it, or set its path in Settings.")]
    NotInstalled,
    #[error("Claude Code could not start: {0}")]
    Spawn(String),
    #[error("This chat has ended. Start a new one or resume it from history.")]
    Ended,
    /// The chosen account's CLI says it is not signed in. Never falls back to another account.
    #[error("{0} is not signed in, so this chat did not start. It will not use another account instead. Sign in to it, then send again.")]
    NotSignedIn(String),
    #[error("{0}")]
    Io(String),
}

impl ChatError {
    /// The message for the UI, with the home folder redacted.
    pub fn for_ui(&self) -> String {
        redact_home(&self.to_string())
    }
}

/// How chats are started.
#[derive(Clone, Debug)]
pub struct ChatConfig {
    /// The CLI to run. `None` finds Claude Code on each start (see [`Launcher::claude`]).
    pub launcher: Option<Launcher>,
    /// `~/.claude`, or `LONGHAUL_CLAUDE_HOME`. History is read from `<claude_home>/projects`.
    pub claude_home: PathBuf,
}

impl ChatConfig {
    /// The live configuration: find the CLI on start, read history from the real (or overridden) home.
    pub fn from_env() -> Self {
        Self { launcher: None, claude_home: claude_home() }
    }
}

/// Owns every running chat.
pub struct ChatManager {
    config: ChatConfig,
    chats: Mutex<HashMap<String, Arc<ChatProcess>>>,
    meta: Mutex<HashMap<String, ChatMeta>>,
    usage: Option<Arc<UsageStore>>,
    notifier: Option<crate::system::webhook::Notifier>,
    accounts: Option<AccountResolver>,
    account_usage: Option<Arc<AccountUsageStore>>,
    memory: Option<Arc<crate::memory::MemoryStore>>,
    /// Asked before a chat starts on an added account; None: no check (tests, the legacy setup).
    sign_in: Option<SignInCheck>,
    /// Accounts the CLI said are signed in, and when (a yes is reused for [`SIGNED_IN_TTL`]).
    signed_in_at: Mutex<HashMap<String, std::time::Instant>>,
}

/// How long a "signed in" answer is trusted before the CLI is asked again.
pub const SIGNED_IN_TTL: std::time::Duration = std::time::Duration::from_secs(120);

impl ChatManager {
    pub fn new(config: ChatConfig) -> Self {
        Self {
            config,
            chats: Mutex::new(HashMap::new()),
            meta: Mutex::new(HashMap::new()),
            usage: None,
            notifier: None,
            accounts: None,
            account_usage: None,
            memory: None,
            sign_in: None,
            signed_in_at: Mutex::new(HashMap::new()),
        }
    }

    /// Refuses a chat on an added account whose CLI says it is not signed in (never a silent fallback).
    pub fn with_sign_in_check(mut self, check: SignInCheck) -> Self {
        self.sign_in = Some(check);
        self
    }

    /// Errors with [`ChatError::NotSignedIn`] when `account` is an added account its CLI calls signed out.
    async fn ensure_signed_in(&self, account: &ResolvedAccount) -> Result<(), ChatError> {
        let Some(check) = &self.sign_in else { return Ok(()) };
        if account.is_default() {
            return Ok(());
        }
        let fresh = lock(&self.signed_in_at).get(&account.id).is_some_and(|t| t.elapsed() < SIGNED_IN_TTL);
        if fresh {
            return Ok(());
        }
        match check(account.clone()).await {
            Some(false) => {
                lock(&self.signed_in_at).remove(&account.id);
                Err(ChatError::NotSignedIn(account.display()))
            }
            Some(true) => {
                lock(&self.signed_in_at).insert(account.id.clone(), std::time::Instant::now());
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// Appends the project's confirmed memory to each chat's system prompt (see [`context`]).
    pub fn with_memory(mut self, memory: Arc<crate::memory::MemoryStore>) -> Self {
        self.memory = Some(memory);
        self
    }

    /// Lets chats run on provider accounts (`ChatStartOpts.account_id`) and records usage per account.
    pub fn with_accounts(mut self, resolver: AccountResolver, usage: Arc<AccountUsageStore>) -> Self {
        self.accounts = Some(resolver);
        self.account_usage = Some(usage);
        self
    }

    /// The account for `id` (None or empty: Claude Code's default login).
    fn account(&self, id: Option<&str>) -> Result<ResolvedAccount, ChatError> {
        let Some(id) = id.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(ResolvedAccount::default_of(AccountKind::Claude));
        };
        let account = match (&self.accounts, id) {
            (Some(resolve), _) => resolve(id).map_err(ChatError::NotFound)?,
            (None, CLAUDE_DEFAULT) => ResolvedAccount::default_of(AccountKind::Claude),
            (None, _) => return Err(ChatError::NotFound("That account is no longer set up. Pick another one.".into())),
        };
        if account.kind != AccountKind::Claude {
            return Err(ChatError::Invalid(format!(
                "Chats run on Claude Code for now, and {} is a Codex account. Pick a Claude account for this chat.",
                account.display()
            )));
        }
        Ok(account)
    }

    /// Feeds `RateLimit` events into the shared usage store (`usage_get`).
    pub fn with_usage(mut self, usage: Arc<UsageStore>) -> Self {
        self.usage = Some(usage);
        self
    }

    /// Sends "needs you" webhooks for tool approvals.
    pub fn with_notifier(mut self, notifier: crate::system::webhook::Notifier) -> Self {
        self.notifier = Some(notifier);
        self
    }

    /// Starts a Claude Code process in `opts.cwd`. Events go to `sink` until the process exits.
    pub async fn start(&self, opts: ChatStartOpts, sink: ChatSink) -> Result<ChatInfo, ChatError> {
        self.start_with(opts, sink, Vec::new()).await
    }

    /// [`ChatManager::start`] with arguments appended after the built list (the browser pane's
    /// `--mcp-config`, made by the backend, never by the UI).
    pub async fn start_with(&self, opts: ChatStartOpts, sink: ChatSink, extra_args: Vec<String>) -> Result<ChatInfo, ChatError> {
        self.start_ctx(opts, sink, extra_args, None).await
    }

    /// [`ChatManager::start_with`] with a startup context (Smart startup, added MCP servers, Load
    /// everything). `None` keeps the legacy start: only `opts.lean` decides, and no environment is added.
    pub async fn start_ctx(
        &self,
        opts: ChatStartOpts,
        sink: ChatSink,
        extra_args: Vec<String>,
        context: Option<ondemand::ChatContextOpts>,
    ) -> Result<ChatInfo, ChatError> {
        let cwd = PathBuf::from(opts.cwd.trim());
        if opts.cwd.trim().is_empty() || !cwd.is_dir() {
            return Err(ChatError::Invalid("That folder does not exist. Pick another one.".into()));
        }
        let session = match opts.resume_session.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => SessionArg::Resume(id.to_string()),
            None => SessionArg::New(uuid::Uuid::new_v4().to_string()),
        };
        let (memory_block, memory_used) = self.memory_block(&opts.cwd).await;
        let mut with_context = opts.clone();
        with_context.append_system_prompt =
            context::compose_append(opts.append_system_prompt.as_deref(), opts.style_brief.as_deref(), &memory_block);
        let (mut args, context_env) = match &context {
            Some(ctx) => {
                let startup = ctx.mode(with_context.lean)?;
                (build_chat_args(&with_context, &session, ctx)?, ondemand::context_env(startup, |k| std::env::var_os(k).is_some()))
            }
            None => (args::build_args(&with_context, &session)?, Vec::new()),
        };
        args.extend(extra_args);
        let account = self.account(opts.account_id.as_deref())?;
        self.ensure_signed_in(&account).await?;
        let launcher = match &self.config.launcher {
            Some(l) => l.clone(),
            None => tauri::async_runtime::spawn_blocking(Launcher::claude).await.ok().flatten().ok_or(ChatError::NotInstalled)?,
        };
        let chat_id = uuid::Uuid::new_v4().to_string();
        let sink: ChatSink = match &self.notifier {
            None => sink,
            Some(n) => {
                let (n, id, inner) = (n.clone(), chat_id.clone(), sink);
                Arc::new(move |e: ChatEvent| {
                    n.observe_chat(&id, &e);
                    inner(e)
                })
            }
        };
        let mut env = account.env();
        env.extend(context_env);
        let run = AccountRun { id: account.id.clone(), env, remove: account.removes(), usage: self.account_usage.clone() };
        let process = process::spawn(&launcher, &args, &cwd, sink.clone(), self.usage.clone(), run)?;
        let mut chats = lock(&self.chats);
        chats.retain(|_, p| p.is_alive());
        chats.insert(chat_id.clone(), Arc::new(process));
        drop(chats);
        let meta = ChatMeta {
            cwd: cwd.clone(),
            sink,
            opts,
            session_id: session.id().to_string(),
            account_id: account.id.clone(),
            checkpoints: Vec::new(),
            context,
        };
        lock(&self.meta).insert(chat_id.clone(), meta);
        Ok(ChatInfo { chat_id, session_id: Some(session.id().to_string()), memory_used: Some(memory_used), account_id: Some(account.id) })
    }

    /// The "Project memory" block for a chat in `cwd` and how many facts are in it. Memory that cannot be read
    /// never stops a chat: it then starts without it.
    async fn memory_block(&self, cwd: &str) -> (String, u32) {
        let Some(memory) = self.memory.clone() else { return (String::new(), 0) };
        let project = cwd.trim().to_string();
        match tokio::task::spawn_blocking(move || memory.for_prompt(&project)).await {
            Ok(Ok(block)) => (block.text, block.used),
            Ok(Err(e)) => {
                tracing::warn!("chat starts without project memory: {e}");
                (String::new(), 0)
            }
            Err(e) => {
                tracing::warn!("chat starts without project memory: {e}");
                (String::new(), 0)
            }
        }
    }

    /// "Continue on <account>": the conversation of `chat_id` goes on under another account of the same
    /// provider. The session transcript is COPIED into that account's folder (same project folder name) and
    /// a new chat resumes it there with the same options; the original chat and its files are left alone.
    /// Events of the new chat go to `sink`.
    pub async fn continue_on(&self, chat_id: &str, account_id: &str, sink: ChatSink) -> Result<ChatInfo, ChatError> {
        let (opts, session_id, from_id, context) = {
            let meta = lock(&self.meta);
            let m = meta.get(chat_id).ok_or_else(|| ChatError::NotFound("That chat is no longer open. Resume it from history first.".into()))?;
            (m.opts.clone(), m.session_id.clone(), m.account_id.clone(), m.context.clone())
        };
        if from_id == account_id.trim() {
            return Err(ChatError::Invalid("This chat already runs on that account.".into()));
        }
        let from = self.account(Some(&from_id))?;
        let to = match &self.accounts {
            Some(resolve) => resolve(account_id).map_err(ChatError::NotFound)?,
            None => return Err(ChatError::NotFound("That account is no longer set up. Pick another one.".into())),
        };
        if to.kind != from.kind {
            return Err(ChatError::Invalid(format!(
                "A conversation cannot move from Claude to Codex. Start a new chat on {} with your last request instead.",
                to.display()
            )));
        }
        let home = &self.config.claude_home;
        let (src, dst) = (from.home(home), to.home(home));
        let src_for_copy = src.clone();
        let dst_for_copy = dst.clone();
        let sid = session_id.clone();
        blocking(move || copy_transcript(&src_for_copy, &dst_for_copy, &sid).map(|_| ()).map_err(|e| ChatError::Io(e.to_string())))
            .await
            .map_err(|e| ChatError::Io(format!("Could not move this conversation to {}: {e} You can start a fresh chat with the last messages instead.", to.display())))?;
        let mut next = opts;
        next.resume_session = Some(session_id);
        next.account_id = Some(to.id.clone());
        self.start_ctx(next, sink, Vec::new(), context).await
    }

    fn get(&self, chat_id: &str) -> Result<Arc<ChatProcess>, ChatError> {
        lock(&self.chats).get(chat_id).cloned().ok_or(ChatError::Ended)
    }

    /// Sends one user message (text, then images as base64 blocks).
    pub async fn send(&self, chat_id: &str, text: &str, images: Vec<ImageAttachment>) -> Result<(), ChatError> {
        let chat = self.get(chat_id)?;
        if text.trim().is_empty() && images.is_empty() {
            return Err(ChatError::Invalid("Write a message first.".into()));
        }
        let content = if images.is_empty() {
            Value::String(text.to_string())
        } else {
            let mut blocks = Vec::with_capacity(images.len() + 1);
            if !text.trim().is_empty() {
                blocks.push(json!({"type": "text", "text": text}));
            }
            for img in images {
                if !IMAGE_TYPES.contains(&img.media_type.as_str()) {
                    return Err(ChatError::Invalid("Only PNG, JPEG, GIF and WebP images can be sent.".into()));
                }
                let data = img.data.split_once("base64,").map(|(_, d)| d.to_string()).unwrap_or(img.data);
                blocks.push(json!({"type": "image", "source": {"type": "base64", "media_type": img.media_type, "data": data}}));
            }
            Value::Array(blocks)
        };
        self.checkpoint(chat_id).await;
        chat.write(&json!({"type": "user", "message": {"role": "user", "content": content}, "parent_tool_use_id": null}))
    }

    /// Stops the current turn. A tool approval that is still waiting is denied first, because the CLI
    /// would otherwise keep waiting for it.
    pub async fn interrupt(&self, chat_id: &str) -> Result<(), ChatError> {
        let chat = self.get(chat_id)?;
        let waiting: Vec<String> = lock(&chat.pending).drain().map(|(id, _)| id).collect();
        for id in waiting {
            chat.write(&control_response(&id, json!({"behavior": "deny", "message": "The owner stopped this turn.", "interrupt": true})))?;
        }
        let id = chat.request_id("interrupt");
        chat.write(&json!({"type": "control_request", "request_id": id, "request": {"subtype": "interrupt"}}))
    }

    /// Answers a tool approval. Each request can be answered once.
    pub async fn permission(&self, chat_id: &str, request_id: &str, decision: PermissionDecision) -> Result<(), ChatError> {
        let chat = self.get(chat_id)?;
        let pending = lock(&chat.pending)
            .remove(request_id)
            .ok_or_else(|| ChatError::NotFound("That approval is no longer waiting.".into()))?;
        let body = if decision.allow {
            let mut allow = json!({"behavior": "allow", "updatedInput": decision.updated_input.unwrap_or(pending.input)});
            if decision.always && !pending.suggestions.is_empty() {
                allow["updatedPermissions"] = Value::Array(pending.suggestions);
            }
            allow
        } else {
            let message = decision.message.filter(|m| !m.trim().is_empty()).unwrap_or_else(|| "The owner denied this.".into());
            json!({"behavior": "deny", "message": message, "interrupt": false})
        };
        chat.write(&control_response(request_id, body))
    }

    /// Snapshots the working tree before a turn and tells the view the turn's id with
    /// `Raw {"type":"checkpoint","turn_id":...}`. Outside a git repository, or if git fails, the turn simply
    /// has no checkpoint.
    async fn checkpoint(&self, chat_id: &str) {
        let Some((cwd, sink)) = lock(&self.meta).get(chat_id).map(|m| (m.cwd.clone(), m.sink.clone())) else { return };
        let snap = match checkpoint::snapshot(&cwd).await {
            Ok(Some(s)) => s,
            Ok(None) => return,
            Err(e) => {
                tracing::warn!("checkpoint skipped: {e}");
                return;
            }
        };
        let turn_id = uuid::Uuid::new_v4().to_string();
        if let Some(m) = lock(&self.meta).get_mut(chat_id) {
            m.checkpoints.push((turn_id.clone(), snap));
            if m.checkpoints.len() > MAX_CHECKPOINTS {
                m.checkpoints.remove(0);
            }
        }
        sink(ChatEvent::Raw { json: json!({"type": "checkpoint", "turn_id": turn_id}).to_string() });
    }

    /// Rewind files to the start of `turn_id`: without `confirm`, only the list of files that differ (for the
    /// confirm dialog); with `confirm`, restores them and deletes files added since.
    pub async fn rewind_files(&self, chat_id: &str, turn_id: &str, confirm: bool) -> Result<RewindResult, ChatError> {
        let (cwd, snap) = {
            let meta = lock(&self.meta);
            let m = meta.get(chat_id).ok_or(ChatError::Ended)?;
            let snap = m
                .checkpoints
                .iter()
                .find(|(t, _)| t == turn_id)
                .map(|(_, s)| s.clone())
                .ok_or_else(|| ChatError::NotFound("That checkpoint is no longer available.".into()))?;
            (m.cwd.clone(), snap)
        };
        let files = checkpoint::plan_rewind(&cwd, &snap).await.map_err(|e| ChatError::Io(e.to_string()))?;
        if confirm && !files.is_empty() {
            checkpoint::apply_rewind(&cwd, &snap, &files).await.map_err(|e| ChatError::Io(e.to_string()))?;
        }
        Ok(RewindResult { restored: confirm, files })
    }

    /// Kills the chat's process tree. Closing an unknown or closed chat is fine.
    pub async fn close(&self, chat_id: &str) -> Result<(), ChatError> {
        lock(&self.meta).remove(chat_id);
        if let Some(chat) = lock(&self.chats).remove(chat_id) {
            chat.kill();
        }
        Ok(())
    }

    /// Kills every chat (app exit).
    pub fn close_all(&self) {
        for (_, chat) in lock(&self.chats).drain() {
            chat.kill();
        }
    }

    /// Past sessions, read only.
    pub async fn sessions(&self, cwd: Option<String>) -> Result<Vec<SessionInfo>, ChatError> {
        self.sessions_on(cwd, None).await
    }

    /// Past sessions of one account (None: the default login), read only.
    pub async fn sessions_on(&self, cwd: Option<String>, account_id: Option<String>) -> Result<Vec<SessionInfo>, ChatError> {
        let home = self.account(account_id.as_deref())?.home(&self.config.claude_home);
        blocking(move || history::list_sessions(&home, cwd.as_deref())).await
    }

    /// One past session as events.
    pub async fn history(&self, session_id: String) -> Result<Vec<ChatEvent>, ChatError> {
        self.history_on(session_id, None).await
    }

    /// One past session of one account (None: the default login) as events.
    pub async fn history_on(&self, session_id: String, account_id: Option<String>) -> Result<Vec<ChatEvent>, ChatError> {
        let home = self.account(account_id.as_deref())?.home(&self.config.claude_home);
        blocking(move || history::load_history(&home, &session_id)).await
    }

    /// The folder history is read from.
    pub fn claude_home(&self) -> &Path {
        &self.config.claude_home
    }
}

fn control_response(request_id: &str, response: Value) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": response}})
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, ChatError> + Send + 'static) -> Result<T, ChatError> {
    tokio::task::spawn_blocking(f).await.map_err(|e| ChatError::Io(e.to_string()))?
}

// ------------------------------------------------------------------------------------------------
// Tauri commands
// ------------------------------------------------------------------------------------------------

#[tauri::command]
pub async fn chat_start(
    state: State<'_, ChatManager>,
    agents: State<'_, crate::browser::AgentState>,
    opts: ChatStartOpts,
    on_event: Channel<ChatEvent>,
    browser_chat: Option<String>,
    context: Option<ondemand::ChatContextOpts>,
) -> Result<ChatInfo, String> {
    let sink: ChatSink = Arc::new(move |e| {
        let _ = on_event.send(e);
    });
    // A chat whose "Let Claude use this browser" switch is on gets the local browser MCP server.
    let (opts, extra) = crate::browser::agent::chat_extras(&agents.0, browser_chat.as_deref(), opts);
    // Smart startup, servers added to this chat, Load everything (None: the legacy start).
    state.start_ctx(opts, sink, extra, context).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_send(state: State<'_, ChatManager>, chat_id: String, text: String, images: Vec<ImageAttachment>) -> Result<(), String> {
    state.send(&chat_id, &text, images).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_interrupt(state: State<'_, ChatManager>, chat_id: String) -> Result<(), String> {
    state.interrupt(&chat_id).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_permission(
    state: State<'_, ChatManager>,
    chat_id: String,
    request_id: String,
    decision: PermissionDecision,
) -> Result<(), String> {
    state.permission(&chat_id, &request_id, decision).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_close(state: State<'_, ChatManager>, chat_id: String) -> Result<(), String> {
    state.close(&chat_id).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_sessions(state: State<'_, ChatManager>, cwd: Option<String>, account_id: Option<String>) -> Result<Vec<SessionInfo>, String> {
    state.sessions_on(cwd, account_id).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_history(state: State<'_, ChatManager>, session_id: String, account_id: Option<String>) -> Result<Vec<ChatEvent>, String> {
    state.history_on(session_id, account_id).await.map_err(|e| e.for_ui())
}

/// `chat_continue_on(chat_id, account_id, on_event) -> ChatInfo`: see [`ChatManager::continue_on`].
#[tauri::command]
pub async fn chat_continue_on(
    state: State<'_, ChatManager>,
    chat_id: String,
    account_id: String,
    on_event: Channel<ChatEvent>,
) -> Result<ChatInfo, String> {
    let sink: ChatSink = Arc::new(move |e| {
        let _ = on_event.send(e);
    });
    state.continue_on(&chat_id, &account_id, sink).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_rewind_files(state: State<'_, ChatManager>, chat_id: String, turn_id: String, confirm: bool) -> Result<RewindResult, String> {
    state.rewind_files(&chat_id, &turn_id, confirm).await.map_err(|e| e.for_ui())
}
