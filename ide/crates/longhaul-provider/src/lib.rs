//! longhaul-provider: runs one bounded episode of a coding agent and reports how it ended.
//!
//! Public API:
//! - [`Provider`]: the dyn compatible trait the kernel drives (`run`, `version`, `kind`).
//! - [`EpisodeRequest`] in, [`EpisodeOutcome`] out, coarse [`ProgressEvent`]s through a [`ProgressSink`].
//! - [`claude::ClaudeProvider`]: `claude -p` with the lean flags of DESIGN C-12, stream-json parsing.
//! - [`codex::CodexProvider`]: `codex exec --json`.
//! - [`generic::GenericCliProvider`]: any agent CLI described by a JSON config (plain text output).
//! - [`mock::MockProvider`]: a scripted, deterministic fake for kernel tests and the replay demo.
//! - [`classify`]: turns structured signals (events first, exit code and stderr second) into an
//!   [`ExitClass`]. An infrastructure failure never classifies as `Clean` (DESIGN C-4).
//! - [`schema`]: the short `longhaul-result` instruction and the lenient parser for [`EpisodeResult`].
//! - [`run_cancellable`]: races an episode against a cancel signal; cancelling kills the process tree.
//!
//! Every CLI child runs in its own Job Object (Windows) with kill on drop, so a timeout, a cancel or a
//! dropped future takes the whole process tree with it. Prompts go over stdin, arguments as a vector.

pub mod classify;
pub mod claude;
pub mod codex;
pub mod generic;
pub mod mock;
pub mod process;
pub mod schema;
mod util;

/// A request that cannot be turned into a safe command line.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ArgError {
    /// A flag that would weaken permissions (`--dangerously-*`, `bypassPermissions`, ...).
    #[error("refused an unsafe argument: {0}")]
    Unsafe(String),
    #[error("the session id must be a UUID, got {0:?}")]
    BadSession(String),
    #[error("invalid value for {flag}: {value:?}")]
    BadValue { flag: String, value: String },
}

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

pub use longhaul_core::{
    Eid, EpisodeResult, ExitClass, ModelSpec, Oid, ProviderKind, QuotaSample, Role, Usage,
};

pub use claude::{ClaudeCfg, ClaudeProvider};
pub use codex::{CodexCfg, CodexProvider};
pub use generic::{GenericCliCfg, GenericCliProvider, PromptVia, TestResult};
pub use mock::{MockOutcome, MockProvider, Rule, Script};

/// A boxed, sendable future. Keeps [`Provider`] dyn compatible.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Receives coarse progress (a tool call, a retry). Never called per token.
pub type ProgressSink = Arc<dyn Fn(ProgressEvent) + Send + Sync>;

/// One coarse progress step, shown in the UI and stored as `EpisodeProgress`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgressEvent {
    /// Short, plain label, for example `Read src/a.rs`.
    pub label: String,
    pub detail: Option<String>,
}

impl ProgressEvent {
    /// A label without detail.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: None,
        }
    }
}

/// A sink that drops every event.
pub fn null_sink() -> ProgressSink {
    Arc::new(|_| {})
}

/// Everything a provider needs to run one episode.
#[derive(Clone, Debug)]
pub struct EpisodeRequest {
    pub eid: Eid,
    pub oid: Oid,
    pub role: Role,
    pub model: ModelSpec,
    /// The working folder of the agent.
    pub cwd: PathBuf,
    /// Sent over stdin, never logged.
    pub prompt: String,
    /// Appended to the system prompt (Claude) or to the prompt (Codex).
    pub system_append: Option<String>,
    /// Tool names or permission patterns, for example `Read` or `Bash(cargo test*)`.
    pub allowed_tools: Vec<String>,
    /// Deny every tool that writes.
    pub read_only: bool,
    /// A session id kept across attempts of one obligation (a UUID for Claude).
    pub session: Option<String>,
    /// `true` for the second and later attempts of a session.
    pub resume: bool,
    /// When set, the prompt asks for a `longhaul-result` block matching this schema.
    pub result_schema: Option<serde_json::Value>,
    /// The lease: the process tree is killed when it expires.
    pub lease: Duration,
    /// Extra environment for the child. Never logged.
    pub env: Vec<(String, String)>,
    pub add_dirs: Vec<PathBuf>,
    pub max_budget_usd: Option<f64>,
}

/// How an episode ended and what it produced.
#[derive(Clone, Debug, PartialEq)]
pub struct EpisodeOutcome {
    pub exit: ExitClass,
    /// The parsed `longhaul-result`. Only set when `exit` is `Clean`.
    pub result: Option<EpisodeResult>,
    pub usage: Usage,
    pub session_id: Option<String>,
    /// The last text the agent wrote. Kept even when no result block was found.
    pub final_text: String,
    /// Quota samples read from structured provider events.
    pub quota: Vec<QuotaSample>,
    /// The raw JSONL stream (capped), for the caller to redact and store as a blob.
    pub log_blob: Option<String>,
}

impl EpisodeOutcome {
    /// An outcome with only an exit class, for failures before any output.
    pub fn failed(exit: ExitClass) -> Self {
        Self {
            exit,
            result: None,
            usage: Usage::default(),
            session_id: None,
            final_text: String::new(),
            quota: Vec::new(),
            log_blob: None,
        }
    }
}

/// A coding agent backend. Dyn compatible: the kernel holds `Arc<dyn Provider>`.
pub trait Provider: Send + Sync {
    fn kind(&self) -> ProviderKind;
    /// Run one episode to the end. Dropping the future kills the process tree.
    fn run(&self, req: EpisodeRequest, sink: ProgressSink) -> BoxFuture<'_, EpisodeOutcome>;
    /// The CLI version, or `None` when the CLI is missing.
    fn version(&self) -> BoxFuture<'_, Option<String>>;
}

/// Run an episode until it ends or `cancel` completes. On cancel the episode future is dropped, which
/// kills its whole process tree, and the outcome is `Cancelled`.
pub async fn run_cancellable(
    provider: &dyn Provider,
    req: EpisodeRequest,
    sink: ProgressSink,
    cancel: impl Future<Output = ()>,
) -> EpisodeOutcome {
    tokio::select! {
        out = provider.run(req, sink) => out,
        () = cancel => EpisodeOutcome::failed(ExitClass::Cancelled),
    }
}
