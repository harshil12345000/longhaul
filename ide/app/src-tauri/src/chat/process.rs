//! One running `claude -p` stream-json process: a writer task for stdin, a pump task that normalizes
//! stdout and flushes deltas on a 16 ms tick (armed only while deltas are held, so an idle chat has no
//! timer), and a stderr drain that keeps the last lines for crash messages.

use super::ChatError;
use super::normalize::{Coalescer, Normalizer};
use crate::accounts::AccountUsageStore;
use crate::dto::ChatEvent;
use crate::system::paths::redact_home;
use crate::system::proc::{Launcher, runtime, wrapped_command};
use crate::system::usage::{UsageStore, now_ms};
use process_wrap::tokio::ChildWrapper;
use longhaul_core::{ProviderKind, QuotaSample, QuotaSource};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

/// Where normalized events go (a Tauri channel in the app, a test collector in tests).
pub type ChatSink = Arc<dyn Fn(ChatEvent) + Send + Sync>;

/// The flush tick for text, thinking and tool input deltas.
pub const FLUSH_EVERY: Duration = Duration::from_millis(16);
const STDERR_LINES: usize = 20;

/// A tool approval the CLI is waiting for.
#[derive(Clone, Debug)]
pub(crate) struct Pending {
    pub input: Value,
    pub suggestions: Vec<Value>,
}

/// Handle to a running chat process.
pub(crate) struct ChatProcess {
    stdin: mpsc::UnboundedSender<String>,
    kill: Mutex<Option<oneshot::Sender<()>>>,
    pub pending: Arc<Mutex<HashMap<String, Pending>>>,
    alive: Arc<AtomicBool>,
    next_request: AtomicU64,
}

impl ChatProcess {
    /// True until the process has exited.
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Writes one JSON line on stdin.
    pub fn write(&self, value: &Value) -> Result<(), ChatError> {
        if !self.is_alive() {
            return Err(ChatError::Ended);
        }
        self.stdin.send(value.to_string()).map_err(|_| ChatError::Ended)
    }

    /// A fresh request id for control requests Longhaul sends.
    pub fn request_id(&self, prefix: &str) -> String {
        format!("longhaul-{prefix}-{}", self.next_request.fetch_add(1, Ordering::SeqCst))
    }

    /// Kills the whole process tree. Harmless when already dead.
    pub fn kill(&self) {
        if let Some(tx) = lock(&self.kill).take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for ChatProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// The provider account a chat process runs on: variables set and removed for this child only, and where
/// its usage limit events are recorded.
#[derive(Clone, Default)]
pub(crate) struct AccountRun {
    pub id: String,
    pub env: Vec<(String, String)>,
    pub remove: Vec<&'static str>,
    pub usage: Option<Arc<AccountUsageStore>>,
}

/// Starts the CLI and its tasks.
pub(crate) fn spawn(
    launcher: &Launcher,
    args: &[String],
    cwd: &Path,
    sink: ChatSink,
    usage: Option<Arc<UsageStore>>,
    account: AccountRun,
) -> Result<ChatProcess, ChatError> {
    let mut cmd = wrapped_command(launcher, args, Some(cwd));
    cmd.command_mut().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for key in &account.remove {
        cmd.command_mut().env_remove(key);
    }
    for (k, v) in &account.env {
        cmd.command_mut().env(k, v);
    }
    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { ChatError::NotInstalled } else { ChatError::Spawn(e.to_string()) }
    })?;
    let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin().take(), child.stdout().take(), child.stderr().take()) else {
        let _ = child.start_kill();
        return Err(ChatError::Spawn("the process has no pipes".into()));
    };

    let rt = runtime();
    let (stdin_tx, stdin_rx) = mpsc::unbounded_channel::<String>();
    let (kill_tx, kill_rx) = oneshot::channel();
    let alive = Arc::new(AtomicBool::new(true));
    let pending = Arc::new(Mutex::new(HashMap::new()));
    let tail = Arc::new(Mutex::new(VecDeque::new()));

    rt.spawn(write_stdin(stdin, stdin_rx));
    rt.spawn(drain_stderr(stderr, tail.clone()));
    rt.spawn(
        Pump {
            sink,
            usage,
            account: account.usage.map(|u| (account.id, u)),
            pending: pending.clone(),
            alive: alive.clone(),
            replies: stdin_tx.clone(),
            tail,
        }
        .run(stdout, child, kill_rx),
    );

    Ok(ChatProcess { stdin: stdin_tx, kill: Mutex::new(Some(kill_tx)), pending, alive, next_request: AtomicU64::new(1) })
}

async fn write_stdin(mut stdin: tokio::process::ChildStdin, mut rx: mpsc::UnboundedReceiver<String>) {
    while let Some(line) = rx.recv().await {
        let ok = stdin.write_all(line.as_bytes()).await.is_ok() && stdin.write_all(b"\n").await.is_ok() && stdin.flush().await.is_ok();
        if !ok {
            break;
        }
    }
}

async fn drain_stderr(stderr: tokio::process::ChildStderr, tail: Arc<Mutex<VecDeque<String>>>) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let mut t = lock(&tail);
        if t.len() == STDERR_LINES {
            t.pop_front();
        }
        t.push_back(line.chars().take(500).collect());
    }
}

struct Pump {
    sink: ChatSink,
    usage: Option<Arc<UsageStore>>,
    /// The account id and the per account usage store.
    account: Option<(String, Arc<AccountUsageStore>)>,
    pending: Arc<Mutex<HashMap<String, Pending>>>,
    alive: Arc<AtomicBool>,
    replies: mpsc::UnboundedSender<String>,
    tail: Arc<Mutex<VecDeque<String>>>,
}

impl Pump {
    async fn run(self, stdout: tokio::process::ChildStdout, mut child: Box<dyn ChildWrapper>, mut kill_rx: oneshot::Receiver<()>) {
        let mut lines = BufReader::new(stdout).lines();
        let mut normalizer = Normalizer::default();
        let mut coalescer = Coalescer::default();
        let mut deadline: Option<Instant> = None;
        let mut killed = false;
        loop {
            tokio::select! {
                line = lines.next_line() => match line {
                    Ok(Some(line)) => {
                        for e in self.handle_line(&line, &mut normalizer) {
                            self.emit_all(coalescer.push(e));
                        }
                        if !coalescer.is_empty() && deadline.is_none() {
                            deadline = Some(Instant::now() + FLUSH_EVERY);
                        }
                    }
                    Ok(None) | Err(_) => break,
                },
                _ = sleep_until_opt(deadline), if deadline.is_some() => {
                    self.emit_all(coalescer.flush());
                    deadline = None;
                }
                _ = &mut kill_rx, if !killed => {
                    killed = true;
                    let _ = child.start_kill();
                }
            }
        }
        self.emit_all(coalescer.flush());
        self.alive.store(false, Ordering::SeqCst);
        lock(&self.pending).clear();
        let code = match tokio::time::timeout(Duration::from_secs(10), child.wait()).await {
            Ok(Ok(status)) => status.code(),
            _ => {
                let _ = child.start_kill();
                None
            }
        };
        if !killed && code != Some(0) {
            let detail = lock(&self.tail).iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join("\n");
            let reason = match code {
                Some(c) => format!("Claude Code stopped unexpectedly (exit code {c})."),
                None => "Claude Code stopped unexpectedly.".to_string(),
            };
            let message = if detail.is_empty() { reason } else { format!("{reason}\n{detail}") };
            (self.sink)(ChatEvent::Error { message: redact_home(&message) });
        }
        (self.sink)(ChatEvent::Exited { code });
    }

    fn emit_all(&self, events: Vec<ChatEvent>) {
        for e in events {
            (self.sink)(e);
        }
    }

    /// Parses one stdout line, keeps the permission bookkeeping and answers control requests Longhaul does
    /// not support (so the CLI never waits on us), then normalizes.
    fn handle_line(&self, line: &str, normalizer: &mut Normalizer) -> Vec<ChatEvent> {
        let trimmed = line.trim();
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            return normalizer.feed_line(trimmed);
        };
        match v.get("type").and_then(Value::as_str) {
            Some("control_request") => {
                let id = v.get("request_id").and_then(Value::as_str).unwrap_or_default().to_string();
                let request = v.get("request").cloned().unwrap_or(Value::Null);
                let subtype = request.get("subtype").and_then(Value::as_str).unwrap_or_default();
                if subtype == "can_use_tool" {
                    let mut pending = lock(&self.pending);
                    if pending.contains_key(&id) {
                        // The CLI replays open requests after a re-initialize: show each once.
                        return Vec::new();
                    }
                    pending.insert(
                        id,
                        Pending {
                            input: request.get("input").cloned().unwrap_or(json!({})),
                            suggestions: request.get("permission_suggestions").and_then(Value::as_array).cloned().unwrap_or_default(),
                        },
                    );
                } else {
                    let reply = json!({"type":"control_response","response":{"subtype":"error","request_id":id,"error":format!("Longhaul does not handle {subtype}")}});
                    let _ = self.replies.send(reply.to_string());
                }
            }
            Some("control_cancel_request") => {
                if let Some(id) = v.get("request_id").and_then(Value::as_str) {
                    lock(&self.pending).remove(id);
                }
            }
            _ => {}
        }
        let events = normalizer.feed(&v, trimmed);
        if let Some((id, store)) = &self.account {
            for e in &events {
                store.observe(id, e);
            }
        }
        if let Some(usage) = &self.usage {
            for e in &events {
                if let ChatEvent::RateLimit { status, window, utilization, resets_at } = e {
                    usage.record(QuotaSample {
                        provider: ProviderKind::Claude,
                        window: window.clone().unwrap_or_else(|| "unknown".into()),
                        utilization: *utilization,
                        resets_at: *resets_at,
                        status: status.clone(),
                        source: QuotaSource::Observed,
                        at: now_ms(),
                    });
                }
            }
        }
        events
    }
}

async fn sleep_until_opt(deadline: Option<Instant>) {
    match deadline {
        Some(d) => tokio::time::sleep_until(d).await,
        None => std::future::pending().await,
    }
}
