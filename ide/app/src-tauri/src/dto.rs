//! IPC data types between the Tauri backend and the Svelte frontend. TypeScript bindings are generated
//! from these by ts-rs: `cargo test -p longhaul-app` writes `app/src/lib/ipc/gen/`.
//!
//! A command module with a type of its own keeps it in its own file with `#[derive(TS)] #[ts(export)]`.
//! The command names and argument names are mirrored by `app/src/lib/ipc/api.ts`.

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use ts_rs::TS;

// ------------------------------------------------------------------------------------------------
// Chat: one long lived `claude -p` stream-json process per chat (DESIGN R2 section 3)
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ChatStartOpts {
    pub cwd: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// `default`, `acceptEdits`, `plan`, `auto`, `dontAsk`. Never `bypassPermissions`.
    pub permission_mode: Option<String>,
    /// Resume an existing session id instead of starting a new one.
    pub resume_session: Option<String>,
    pub append_system_prompt: Option<String>,
    pub allowed_tools: Vec<String>,
    pub add_dirs: Vec<String>,
    /// Lean mode: no user hooks, plugins or MCP servers (DESIGN 19.1 C-12). Default false for chat.
    pub lean: bool,
    /// The provider account this chat runs on (`accounts_list`). None or absent: the CLI's default login.
    #[serde(default)]
    #[ts(optional)]
    pub account_id: Option<String>,
    /// The project's Style brief (`style_brief`), appended to this chat's system prompt (bounded, no secrets).
    #[serde(default)]
    #[ts(optional)]
    pub style_brief: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ChatInfo {
    pub chat_id: String,
    pub session_id: Option<String>,
    /// How many confirmed project memory facts this chat got in its system prompt.
    #[serde(default)]
    #[ts(optional)]
    pub memory_used: Option<u32>,
    /// The provider account the chat process really runs on (`claude-default` for the CLI's own login), as
    /// `chat_start` applied it. The composer pill shows this, not the picker's selection.
    #[serde(default)]
    #[ts(optional)]
    pub account_id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ChatUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
}

/// Counts from Claude Code's `system/init`: what a chat loads before the first message ("why so much
/// context"). Counts only, no names or paths.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StartupSetup {
    pub tools: u32,
    /// Tools that come from MCP servers (`mcp__*`).
    pub mcp_tools: u32,
    pub mcp_servers: u32,
    pub mcp_connected: u32,
    pub skills: u32,
    pub plugins: u32,
    pub agents: u32,
    pub slash_commands: u32,
}

/// Everything the chat view needs, normalized from stream-json. Unknown events arrive as `raw`.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ChatEvent {
    Started {
        session_id: String,
        model: String,
        cwd: String,
        tools: Vec<String>,
        version: Option<String>,
        permission_mode: Option<String>,
        /// What the owner's Claude setup loads into this chat, counted from `system/init`.
        #[serde(default)]
        #[ts(optional)]
        setup: Option<StartupSetup>,
    },
    /// The owner's message, echoed so a replayed or resumed transcript shows both sides.
    UserMessage { message_id: String, text: String },
    /// A new assistant message begins (a turn can have several).
    MessageStart { message_id: String },
    TextDelta { message_id: String, text: String },
    ThinkingDelta { message_id: String, text: String },
    /// A tool call began. `input` fills in through `tool_input_delta`, then is final in `tool_use_done`.
    ToolUseStart { message_id: String, tool_id: String, name: String },
    ToolInputDelta { tool_id: String, partial_json: String },
    ToolUseDone { tool_id: String, name: String, input: Json },
    ToolResult { tool_id: String, content: String, is_error: bool },
    /// The finalized assistant message (replaces the streamed parts when the view reconciles).
    MessageDone { message_id: String, text: String, model: String, usage: ChatUsage },
    PermissionRequest { request_id: String, tool_id: Option<String>, tool_name: String, input: Json, suggestions: Vec<Json> },
    /// End of a turn. The process stays alive for the next one.
    TurnResult {
        ok: bool,
        text: String,
        cost_usd: Option<f64>,
        duration_ms: u64,
        turns: u32,
        usage: ChatUsage,
        stop_reason: Option<String>,
        error: Option<String>,
        /// The context window the CLI reports for the model it ran (`modelUsage.<model>.contextWindow`).
        #[serde(default)]
        #[ts(optional)]
        context_window: Option<u64>,
    },
    RateLimit { status: String, window: Option<String>, utilization: Option<f64>, resets_at: Option<i64> },
    ApiRetry { attempt: u32, max_retries: u32, delay_ms: u64, error: String },
    /// Coarse state: `requesting`, `thinking`, `tool`, `idle`.
    Status { state: String },
    Error { message: String },
    Exited { code: Option<i32> },
    /// Claude Code compacted the conversation (`system/compact_boundary`). `trigger` is `manual` (/compact) or
    /// `auto`; the token counts are there when the CLI reports them.
    Compacted { trigger: String, pre_tokens: Option<u64>, post_tokens: Option<u64> },
    /// The summary Claude wrote at a compaction (a user line marked `isCompactSummary`). Never the owner's words.
    CompactSummary { text: String },
    /// What a built in command printed inside Claude Code (`<local-command-stdout>`), wrapper tags removed.
    CommandOutput { text: String },
    Raw { json: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PermissionDecision {
    pub allow: bool,
    pub message: Option<String>,
    /// Echo a suggestion so the tool is allowed from now on.
    pub always: bool,
    pub updated_input: Option<Json>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ImageAttachment {
    pub media_type: String,
    /// Base64, no data: prefix.
    pub data: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionInfo {
    pub session_id: String,
    pub cwd: String,
    pub title: String,
    pub preview: String,
    pub updated_ms: i64,
    pub messages: u32,
    /// When the chat began: the first message's time (sort by date created). None when no line has a
    /// time; the app then uses `updated_ms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub created_ms: Option<i64>,
}

// ------------------------------------------------------------------------------------------------
// Terminal: portable-pty (ConPTY) + xterm.js
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TermOpts {
    pub cwd: String,
    /// Shell executable, or None for the default (pwsh, powershell, then cmd).
    pub shell: Option<String>,
    pub cols: u16,
    pub rows: u16,
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TermInfo {
    pub term_id: String,
    pub shell: String,
    pub pid: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TermExit {
    pub code: Option<i32>,
}

// ------------------------------------------------------------------------------------------------
// Browser pane: a child webview positioned over a placeholder div
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BrowserAction {
    Back,
    Forward,
    Reload,
    Stop,
}

/// Emitted as the Tauri event `browser://nav`.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BrowserNav {
    pub label: String,
    pub url: String,
    pub title: Option<String>,
    pub loading: bool,
}

// ------------------------------------------------------------------------------------------------
// Files and git
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified_ms: i64,
    pub ignored: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FileContent {
    pub path: String,
    pub text: Option<String>,
    pub size: u64,
    pub binary: bool,
    /// Only the first 2 MB are returned.
    pub truncated: bool,
    pub language: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SearchHit {
    pub path: String,
    pub line: u32,
    pub column: u32,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum FsEvent {
    Created { path: String },
    Modified { path: String },
    Removed { path: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GitFile {
    pub path: String,
    /// One letter as git prints it: M, A, D, R, ?, U or a space.
    pub index: String,
    pub worktree: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GitStatus {
    pub is_repo: bool,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<GitFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GitCommit {
    pub hash: String,
    pub short: String,
    pub subject: String,
    pub author: String,
    pub time_ms: i64,
}

// ------------------------------------------------------------------------------------------------
// Settings (every group the owner can change)
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GeneralSettings {
    pub restore_session: bool,
    pub confirm_quit_with_run: bool,
    pub keep_awake_while_running: bool,
    pub tray_icon: bool,
    pub check_providers_on_start: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AppearanceSettings {
    /// `dark`, `light`, `system`.
    pub theme: String,
    /// `comfortable` or `compact`.
    pub density: String,
    pub ui_font_size: f64,
    pub code_font_size: f64,
    pub reduce_motion: bool,
    pub accent_hue: f64,
    pub zoom: f64,
}

fn smart_startup_default() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderSettings {
    pub claude_path: String,
    pub codex_path: String,
    pub default_chat_model: String,
    pub default_effort: String,
    pub default_permission_mode: String,
    pub fallback_model: String,
    /// Slim startup: chats start without the owner's global MCP servers, skills, plugins and hooks
    /// (`--strict-mcp-config --setting-sources project`). Off by default; a chat can override it. Old files load off.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub slim_startup: bool,
    /// Smart startup: chats start without MCP servers and skill descriptions, which load when needed or
    /// called (`chat::ondemand`). On by default, also for old settings files; Slim wins when both are on.
    #[serde(default = "smart_startup_default")]
    #[ts(as = "Option<bool>", optional)]
    pub smart_startup: bool,
    /// Extra provider accounts (several Claude or Codex sign ins). The default login of each CLI is not
    /// stored here: `accounts_list` adds it. Paths only, never a secret. Old settings files load with none.
    #[serde(default)]
    #[ts(as = "Option<Vec<AccountEntry>>", optional)]
    pub accounts: Vec<AccountEntry>,
}

/// One stored provider account: a named sign in with its own CLI config folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AccountEntry {
    pub id: String,
    /// `claude` or `codex`.
    pub kind: String,
    /// 1 to 40 characters, unique per kind.
    pub label: String,
    /// The folder the CLI keeps this account's login and sessions in (`CLAUDE_CONFIG_DIR` / `CODEX_HOME`),
    /// always `<app data>/accounts/<id>`. None means the CLI's default login.
    pub config_dir: Option<String>,
}

/// A provider account as the UI sees it (`accounts_list`): stored accounts plus each CLI's default login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderAccount {
    pub id: String,
    /// `claude` or `codex`.
    pub kind: String,
    pub label: String,
    pub config_dir: Option<String>,
    /// Quick check (the credentials file exists); `account_status` asks the CLI itself. None: unknown.
    pub signed_in: Option<bool>,
    /// The signed in email, from the CLI's own status answer (kept in memory for the session, never stored).
    /// None: not asked yet, signed out, or the CLI prints none (Codex).
    pub email: Option<String>,
}

/// `account_status(id)`: asked from the CLI (`claude auth status --json`, `codex login status`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AccountStatus {
    pub signed_in: bool,
    /// Plain words for the UI.
    pub detail: String,
    /// The signed in email from the CLI's status answer. None when it prints none.
    pub email: Option<String>,
}

/// The newest usage limit sample of one account and window (`accounts_usage`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AccountUsage {
    pub account_id: String,
    pub window: String,
    pub status: String,
    pub utilization: Option<f64>,
    pub resets_at: Option<i64>,
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RunSettings {
    pub max_episodes: u32,
    pub max_tokens: u64,
    pub max_wall_minutes: u32,
    pub attempts_per_obligation: u32,
    pub escalations_per_obligation: u32,
    pub reopens_per_obligation: u32,
    pub steer_fuel: u32,
    pub planner_model: String,
    pub builder_model: String,
    pub reviewer_model: String,
    pub judge_models: Vec<String>,
    pub allowed_commands: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TerminalSettings {
    pub shell: String,
    pub font_family: String,
    pub font_size: f64,
    pub scrollback: u32,
    pub cursor_blink: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BrowserSettings {
    pub home_url: String,
    pub search_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EditorSettings {
    pub font_size: f64,
    pub tab_size: u32,
    pub word_wrap: bool,
    pub minimap: bool,
    pub line_numbers: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NotificationSettings {
    pub needs_you: bool,
    pub run_finished: bool,
    pub provider_limit: bool,
    pub sound: bool,
    /// Phone ping: a web address that gets a short message when Longhaul needs you or a run
    /// finishes. Empty means off. http or https, at most 2048 characters. Never holds code or file contents.
    #[serde(default)]
    pub webhook_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Keybinding {
    pub action: String,
    pub keys: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StorageSettings {
    pub data_dir: String,
    pub blob_gc_days: u32,
    pub log_level: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Settings {
    pub general: GeneralSettings,
    pub appearance: AppearanceSettings,
    pub providers: ProviderSettings,
    pub runs: RunSettings,
    pub terminal: TerminalSettings,
    pub browser: BrowserSettings,
    pub editor: EditorSettings,
    pub notifications: NotificationSettings,
    pub keybindings: Vec<Keybinding>,
    pub storage: StorageSettings,
}

// ------------------------------------------------------------------------------------------------
// System
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderInfo {
    pub kind: String,
    pub path: Option<String>,
    pub version: Option<String>,
    pub logged_in: Option<bool>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AppInfo {
    pub version: String,
    pub os: String,
    pub webview_version: Option<String>,
    /// Private working set of the app process tree (the app and its WebView2 children), in MB.
    pub memory_mb: f64,
    pub cpu_percent: f64,
    pub uptime_s: u64,
    pub data_dir: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct KernelInfo {
    pub repo_path: String,
    pub data_dir: String,
    pub runs: u32,
}
