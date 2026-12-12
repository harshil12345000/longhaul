//! Codex adapter: `codex exec --json`.
//!
//! - [`CodexCfg`]: which program to run (a fake in tests) and the stdout line cap.
//! - [`codex_args`]: the argument vector. Sandbox is `read-only` or `workspace-write`, never more.
//! - [`CodexStream`]: parses `thread.started`, `turn.*`, `item.*` and `error` events.
//! - [`CodexProvider`]: spawns the CLI and returns the outcome.
//!
//! With a `result_schema` the schema goes to `--output-schema <file>` and the last message to
//! `-o <file>`; that file is parsed as the result JSON. Without one, the last agent message is
//! searched for a `longhaul-result` fence. `allowed_tools` and `max_budget_usd` have no Codex flag
//! and are ignored; `system_append` is appended to the prompt.

use std::path::{Path, PathBuf};

use longhaul_core::{Effort, ExitClass, ProviderKind, Usage};
use serde_json::Value;

use crate::classify::{ResultSignal, Signals, classify};
use crate::process::{self, DEFAULT_MAX_LINE_BYTES, Line, ProcExit, ProcSpec, resolve_program};
use crate::util::{check_safe, display_path, flag_value, short};
use crate::{
    ArgError, BoxFuture, EpisodeOutcome, EpisodeRequest, ProgressEvent, ProgressSink, Provider,
    schema,
};

/// How to run Codex.
#[derive(Clone, Debug)]
pub struct CodexCfg {
    pub path: PathBuf,
    pub prefix_args: Vec<String>,
    pub max_line_bytes: usize,
    pub keep_log: bool,
}

impl Default for CodexCfg {
    fn default() -> Self {
        Self {
            path: PathBuf::from("codex"),
            prefix_args: Vec::new(),
            max_line_bytes: DEFAULT_MAX_LINE_BYTES,
            keep_log: true,
        }
    }
}

/// Files used for a structured result.
#[derive(Clone, Copy, Debug)]
pub struct SchemaFiles<'a> {
    pub schema: &'a Path,
    pub last_message: &'a Path,
}

/// `-c model_reasoning_effort=` value. Codex has no `max`; it maps to `xhigh`.
pub fn codex_effort(e: Effort) -> &'static str {
    match e {
        Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High => "high",
        Effort::Xhigh | Effort::Max => "xhigh",
    }
}

/// The argument vector for `req`, without `cfg.prefix_args`. The prompt is read from stdin (`-`).
pub fn codex_args(
    req: &EpisodeRequest,
    files: Option<SchemaFiles<'_>>,
) -> Result<Vec<String>, ArgError> {
    let sandbox = if req.read_only {
        "read-only"
    } else {
        "workspace-write"
    };
    let mut a: Vec<String> = vec!["exec".into(), "--json".into(), "-s".into(), sandbox.into()];
    a.push("-C".into());
    a.push(flag_value("-C", &req.cwd.to_string_lossy())?);
    a.push("--skip-git-repo-check".into());
    if req.session.is_none() {
        a.push("--ephemeral".into());
    }
    a.push("-m".into());
    a.push(flag_value("-m", &req.model.model)?);
    if let Some(e) = req.model.effort {
        a.push("-c".into());
        a.push(format!("model_reasoning_effort={}", codex_effort(e)));
    }
    for d in &req.add_dirs {
        a.push("--add-dir".into());
        a.push(flag_value("--add-dir", &d.to_string_lossy())?);
    }
    if let Some(f) = files {
        a.push("--output-schema".into());
        a.push(flag_value("--output-schema", &f.schema.to_string_lossy())?);
        a.push("-o".into());
        a.push(flag_value("-o", &f.last_message.to_string_lossy())?);
    }
    if let (Some(id), true) = (&req.session, req.resume) {
        a.push("resume".into());
        a.push(flag_value("resume", id)?);
    }
    a.push("-".into());
    check_safe(&a)?;
    Ok(a)
}

/// The text sent on stdin.
pub fn codex_stdin(req: &EpisodeRequest, with_schema_file: bool) -> String {
    let mut s = req.prompt.clone();
    if let Some(extra) = req
        .system_append
        .as_deref()
        .filter(|t| !t.trim().is_empty())
    {
        s.push_str("\n\n");
        s.push_str(extra);
    }
    if !with_schema_file && let Some(schema) = &req.result_schema {
        s.push_str("\n\n");
        s.push_str(&schema::instruction(schema));
    }
    s
}

/// Parses a `codex exec --json` stream.
pub struct CodexStream {
    cwd: PathBuf,
    sink: ProgressSink,
    signals: Signals,
    session_id: Option<String>,
    usage: Usage,
    last_message: String,
    announced: Vec<String>,
    log: Option<String>,
}

impl CodexStream {
    pub fn new(cwd: &Path, sink: ProgressSink, keep_log: bool) -> Self {
        Self {
            cwd: cwd.to_path_buf(),
            sink,
            signals: Signals::default(),
            session_id: None,
            usage: Usage::default(),
            last_message: String::new(),
            announced: Vec::new(),
            log: keep_log.then(String::new),
        }
    }

    fn emit(&self, label: impl Into<String>) {
        (self.sink)(ProgressEvent::new(label));
    }

    pub fn note_dropped(&mut self, len: usize) {
        tracing::warn!(len, "dropped an oversized stdout line");
        (self.sink)(ProgressEvent {
            label: "Skipped an oversized output line".into(),
            detail: Some(format!("{len} bytes")),
        });
    }

    pub fn feed_line(&mut self, line: &str) {
        if let Some(log) = &mut self.log
            && log.len() + line.len() < crate::claude::LOG_CAP
        {
            log.push_str(line);
            log.push('\n');
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return;
        };
        match v.get("type").and_then(Value::as_str).unwrap_or_default() {
            "thread.started" => {
                self.session_id = v
                    .get("thread_id")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                self.emit("Session started");
            }
            "item.started" | "item.updated" => {
                if let Some(item) = v.get("item") {
                    self.on_item(item, false);
                }
            }
            "item.completed" => {
                if let Some(item) = v.get("item") {
                    self.on_item(item, true);
                }
            }
            "turn.completed" => {
                if let Some(u) = v.get("usage") {
                    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                    let cached = n("cached_input_tokens");
                    self.usage.input_tokens += n("input_tokens").saturating_sub(cached);
                    self.usage.cache_read_tokens += cached;
                    self.usage.output_tokens += n("output_tokens");
                }
                let failed = self.signals.result.as_ref().is_some_and(|r| r.is_error);
                if !failed {
                    self.signals.result = Some(ResultSignal {
                        is_error: false,
                        subtype: String::new(),
                        text: self.last_message.clone(),
                    });
                }
            }
            "turn.failed" => {
                let msg = error_message(v.get("error").unwrap_or(&Value::Null));
                self.signals.error_texts.push(msg.clone());
                self.signals.result = Some(ResultSignal {
                    is_error: true,
                    subtype: "turn_failed".into(),
                    text: msg,
                });
            }
            "error" => {
                let msg = error_message(&v);
                self.signals.error_texts.push(msg);
            }
            _ => {}
        }
    }

    fn on_item(&mut self, item: &Value, completed: bool) {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let s = |k: &str| item.get(k).and_then(Value::as_str);
        match s("type").unwrap_or_default() {
            "agent_message" if completed => {
                if let Some(t) = s("text") {
                    self.last_message = t.to_string();
                }
            }
            "command_execution" => {
                if !self.announced.contains(&id) {
                    self.announced.push(id);
                    let cmd = s("command").unwrap_or_default();
                    self.emit(format!(
                        "Run {}",
                        short(cmd.lines().next().unwrap_or(""), 80)
                    ));
                }
            }
            "file_change" if completed => {
                for c in item
                    .get("changes")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let path = c.get("path").and_then(Value::as_str).unwrap_or_default();
                    let verb = match c.get("kind").and_then(Value::as_str) {
                        Some("add") => "Create",
                        Some("delete") => "Delete",
                        _ => "Edit",
                    };
                    self.emit(format!("{verb} {}", display_path(path, &self.cwd)));
                }
            }
            "mcp_tool_call" if !self.announced.contains(&id) => {
                self.announced.push(id);
                let tool = s("tool").unwrap_or("tool");
                self.emit(format!("Tool {}", short(tool, 60)));
            }
            "web_search" if !self.announced.contains(&id) => {
                self.announced.push(id);
                self.emit(format!(
                    "Search {}",
                    short(s("query").unwrap_or_default(), 80)
                ));
            }
            "error" if completed => {
                if let Some(m) = s("message") {
                    self.signals.error_texts.push(m.to_string());
                }
            }
            _ => {}
        }
    }

    /// Classify and assemble the outcome. `last_message_file` is the `-o` file content, if any.
    pub fn finish(mut self, proc: &ProcExit, last_message_file: Option<String>) -> EpisodeOutcome {
        self.signals.exit_code = proc.exit_code;
        self.signals.stderr = proc.stderr.clone();
        self.signals.timed_out = proc.timed_out;
        self.signals.spawn_error = proc.spawn_error.clone();
        let exit = classify(&self.signals);
        let from_file = last_message_file.filter(|t| !t.trim().is_empty());
        let result = if exit != ExitClass::Clean {
            None
        } else if let Some(text) = &from_file {
            serde_json::from_str::<Value>(text.trim())
                .ok()
                .and_then(schema::parse_result_value)
                .or_else(|| schema::parse_last_fence(text))
        } else {
            schema::parse_last_fence(&self.last_message)
        };
        EpisodeOutcome {
            exit,
            result,
            usage: self.usage,
            session_id: self.session_id,
            final_text: from_file.unwrap_or(self.last_message),
            quota: Vec::new(),
            log_blob: self.log,
        }
    }
}

fn error_message(v: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    for k in ["message", "codexErrorInfo", "code"] {
        match v.get(k) {
            Some(Value::String(s)) => parts.push(s.clone()),
            Some(other @ Value::Object(_)) => parts.push(other.to_string()),
            _ => {}
        }
    }
    if parts.is_empty() {
        v.to_string()
    } else {
        parts.join(" ")
    }
}

/// Runs episodes with Codex.
#[derive(Clone, Debug, Default)]
pub struct CodexProvider {
    pub cfg: CodexCfg,
}

impl CodexProvider {
    pub fn new(cfg: CodexCfg) -> Self {
        Self { cfg }
    }
}

/// Removes the schema and last message files when the episode ends or is dropped.
struct TempFiles(Vec<PathBuf>);

impl Drop for TempFiles {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

impl Provider for CodexProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Codex
    }

    fn run(&self, req: EpisodeRequest, sink: ProgressSink) -> BoxFuture<'_, EpisodeOutcome> {
        Box::pin(async move {
            let tag = uuid::Uuid::new_v4();
            let dir = std::env::temp_dir();
            let schema_path = dir.join(format!("longhaul-codex-{tag}-schema.json"));
            let out_path = dir.join(format!("longhaul-codex-{tag}-last.txt"));
            let _cleanup = TempFiles(vec![schema_path.clone(), out_path.clone()]);
            let files = match &req.result_schema {
                Some(s) => {
                    let body = serde_json::to_vec(s).unwrap_or_default();
                    if let Err(e) = tokio::fs::write(&schema_path, body).await {
                        return EpisodeOutcome::failed(ExitClass::CliCrash {
                            detail: format!("could not write the schema file: {e}"),
                        });
                    }
                    Some(SchemaFiles {
                        schema: &schema_path,
                        last_message: &out_path,
                    })
                }
                None => None,
            };
            let args = match codex_args(&req, files) {
                Ok(a) => a,
                Err(e) => {
                    return EpisodeOutcome::failed(ExitClass::CliCrash {
                        detail: e.to_string(),
                    });
                }
            };
            let mut full = self.cfg.prefix_args.clone();
            full.extend(args);
            let program = resolve_program(&self.cfg.path);
            let stdin = codex_stdin(&req, files.is_some());
            let mut stream = CodexStream::new(&req.cwd, sink, self.cfg.keep_log);
            let spec = ProcSpec {
                program: &program,
                args: &full,
                cwd: &req.cwd,
                env: &req.env,
                stdin: &stdin,
                lease: req.lease,
                max_line_bytes: self.cfg.max_line_bytes,
                clear_env: false,
            };
            let proc = process::run(spec, &mut |line| match line {
                Line::Text(t) => stream.feed_line(t),
                Line::Dropped { len } => stream.note_dropped(len),
            })
            .await;
            let last = if files.is_some() {
                tokio::fs::read_to_string(&out_path).await.ok()
            } else {
                None
            };
            stream.finish(&proc, last)
        })
    }

    fn version(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(crate::claude::cli_version(
            &self.cfg.path,
            &self.cfg.prefix_args,
        ))
    }
}
