//! Claude Code adapter: `claude -p` with the lean episode flags (DESIGN 19.1 C-12).
//!
//! - [`ClaudeCfg`]: which program to run (a fake in tests), partial messages, the stdout line cap.
//! - [`claude_args`]: the exact argument vector for a request. Never contains a dangerous flag.
//! - [`ClaudeStream`]: the stream-json parser. Feed it lines, then [`ClaudeStream::finish`].
//! - [`ClaudeProvider`]: spawns the CLI through [`crate::process::run`] and returns the outcome.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use longhaul_core::{Effort, ExitClass, ProviderKind, QuotaSample, QuotaSource, Usage};
use serde_json::Value;

use crate::classify::{ResultSignal, RetrySignal, Signals, classify, normalize_epoch_secs};
use crate::process::{self, DEFAULT_MAX_LINE_BYTES, Line, ProcExit, ProcSpec, resolve_program};
use crate::util::{check_safe, display_path, flag_value, short};
use crate::{
    ArgError, BoxFuture, EpisodeOutcome, EpisodeRequest, ProgressEvent, ProgressSink, Provider,
    schema,
};

/// Tools that change files. Denied for read only roles.
pub const WRITE_TOOLS: [&str; 4] = ["Edit", "Write", "NotebookEdit", "MultiEdit"];
/// The raw log kept in [`EpisodeOutcome::log_blob`] is capped at this many bytes.
pub const LOG_CAP: usize = 8 * 1024 * 1024;

/// How to run Claude Code.
#[derive(Clone, Debug)]
pub struct ClaudeCfg {
    /// The program. A bare name is looked up on `PATH`.
    pub path: PathBuf,
    /// Arguments placed before the generated ones (for a fake CLI: the script path).
    pub prefix_args: Vec<String>,
    /// Add `--include-partial-messages` (only when the caller wants streaming progress).
    pub partial_messages: bool,
    pub max_line_bytes: usize,
    /// Keep the raw stream in [`EpisodeOutcome::log_blob`].
    pub keep_log: bool,
}

impl Default for ClaudeCfg {
    fn default() -> Self {
        Self {
            path: PathBuf::from("claude"),
            prefix_args: Vec::new(),
            partial_messages: false,
            max_line_bytes: DEFAULT_MAX_LINE_BYTES,
            keep_log: true,
        }
    }
}

/// The lean argument vector for `req`, without `cfg.prefix_args`. The prompt is not in it (stdin).
pub fn claude_args(req: &EpisodeRequest, partial_messages: bool) -> Result<Vec<String>, ArgError> {
    let mut a: Vec<String> = [
        "-p",
        "--input-format",
        "text",
        "--output-format",
        "stream-json",
        "--verbose",
    ]
    .map(String::from)
    .to_vec();
    if partial_messages {
        a.push("--include-partial-messages".into());
    }
    a.extend(
        [
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--setting-sources",
            "project",
            "--permission-mode",
            "dontAsk",
        ]
        .map(String::from),
    );
    match (&req.session, req.resume) {
        (None, _) => a.push("--no-session-persistence".into()),
        (Some(id), resume) => {
            if uuid::Uuid::parse_str(id).is_err() {
                return Err(ArgError::BadSession(id.clone()));
            }
            a.push(if resume { "--resume" } else { "--session-id" }.into());
            a.push(id.clone());
        }
    }
    a.push("--model".into());
    a.push(flag_value("--model", &req.model.model)?);
    if let Some(e) = req.model.effort {
        a.push("--effort".into());
        a.push(effort_str(e).into());
    }

    let (tools, allowed, disallowed) = tool_lists(&req.allowed_tools, req.read_only);
    a.push("--tools".into());
    a.push(tools.join(","));
    if !allowed.is_empty() {
        a.push("--allowedTools".into());
        for t in &allowed {
            a.push(flag_value("--allowedTools", t)?);
        }
    }
    if !disallowed.is_empty() {
        a.push("--disallowedTools".into());
        a.extend(disallowed);
    }
    for d in &req.add_dirs {
        a.push("--add-dir".into());
        a.push(flag_value("--add-dir", &d.to_string_lossy())?);
    }
    if let Some(b) = req.max_budget_usd {
        if !(b.is_finite() && b > 0.0) {
            return Err(ArgError::BadValue {
                flag: "--max-budget-usd".into(),
                value: b.to_string(),
            });
        }
        a.push("--max-budget-usd".into());
        a.push(b.to_string());
    }
    if let Some(s) = req
        .system_append
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        a.push("--append-system-prompt".into());
        a.push(s.to_string());
    }
    check_safe(&a)?;
    Ok(a)
}

/// `--effort` value.
pub fn effort_str(e: Effort) -> &'static str {
    match e {
        Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High => "high",
        Effort::Xhigh => "xhigh",
        Effort::Max => "max",
    }
}

/// `(--tools names, --allowedTools entries, --disallowedTools names)`.
fn tool_lists(
    allowed_tools: &[String],
    read_only: bool,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let base = |t: &str| t.split('(').next().unwrap_or(t).trim().to_string();
    let bare_bash = allowed_tools.iter().any(|t| t.trim() == "Bash");
    let keep = |t: &String| {
        let b = base(t);
        !(read_only && (WRITE_TOOLS.contains(&b.as_str()) || (b == "Bash" && bare_bash)))
    };
    let allowed: Vec<String> = allowed_tools
        .iter()
        .filter(|t| !t.trim().is_empty())
        .filter(|t| keep(t))
        .map(|t| t.trim().to_string())
        .collect();
    let mut tools: Vec<String> = Vec::new();
    for t in &allowed {
        let b = base(t);
        if !tools.contains(&b) {
            tools.push(b);
        }
    }
    let mut disallowed = Vec::new();
    if read_only {
        disallowed.extend(["Edit", "Write", "NotebookEdit"].map(String::from));
        if bare_bash {
            disallowed.push("Bash".into());
        }
    }
    (tools, allowed, disallowed)
}

/// The text sent on stdin: the prompt, plus the result instruction when a schema is asked for.
pub fn stdin_text(req: &EpisodeRequest) -> String {
    match &req.result_schema {
        Some(s) => format!("{}\n\n{}", req.prompt, schema::instruction(s)),
        None => req.prompt.clone(),
    }
}

/// Parses a Claude stream-json episode, line by line.
pub struct ClaudeStream {
    cwd: PathBuf,
    sink: ProgressSink,
    signals: Signals,
    session_id: Option<String>,
    quota: Vec<QuotaSample>,
    msg_usage: Vec<(String, Usage)>,
    result_usage: Option<Usage>,
    result_text: Option<String>,
    last_msg_id: Option<String>,
    last_text: String,
    announced_text: bool,
    log: Option<String>,
}

impl ClaudeStream {
    pub fn new(cwd: &Path, sink: ProgressSink, keep_log: bool) -> Self {
        Self {
            cwd: cwd.to_path_buf(),
            sink,
            signals: Signals::default(),
            session_id: None,
            quota: Vec::new(),
            msg_usage: Vec::new(),
            result_usage: None,
            result_text: None,
            last_msg_id: None,
            last_text: String::new(),
            announced_text: false,
            log: keep_log.then(String::new),
        }
    }

    fn emit(&self, label: impl Into<String>, detail: Option<String>) {
        (self.sink)(ProgressEvent {
            label: label.into(),
            detail,
        });
    }

    /// A stdout line longer than the cap was dropped.
    pub fn note_dropped(&mut self, len: usize) {
        tracing::warn!(len, "dropped an oversized stdout line");
        self.emit(
            "Skipped an oversized output line",
            Some(format!("{len} bytes")),
        );
    }

    /// Feed one stdout line. Lines that are not JSON are ignored.
    pub fn feed_line(&mut self, line: &str) {
        if let Some(log) = &mut self.log
            && log.len() + line.len() < LOG_CAP
        {
            log.push_str(line);
            log.push('\n');
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if let Some(id) = v.get("session_id").and_then(Value::as_str) {
            self.session_id = Some(id.to_string());
        }
        match v.get("type").and_then(Value::as_str).unwrap_or_default() {
            "system" => self.on_system(&v),
            "stream_event" => self.on_stream_event(&v),
            "assistant" => self.on_assistant(&v),
            "rate_limit_event" => self.on_rate_limit(&v),
            "result" => self.on_result(&v),
            _ => {}
        }
    }

    fn on_system(&mut self, v: &Value) {
        match v.get("subtype").and_then(Value::as_str).unwrap_or_default() {
            "init" => {
                let model = v.get("model").and_then(Value::as_str).map(str::to_string);
                self.emit("Session started", model);
            }
            "api_retry" => {
                let r = RetrySignal {
                    attempt: u32_of(v.get("attempt")),
                    max_retries: u32_of(v.get("max_retries")),
                    status: v
                        .get("error_status")
                        .and_then(Value::as_u64)
                        .and_then(|s| u16::try_from(s).ok()),
                    error: v.get("error").and_then(Value::as_str).map(str::to_string),
                };
                let detail = format!(
                    "attempt {} of {}{}",
                    r.attempt,
                    r.max_retries,
                    r.error
                        .as_deref()
                        .map(|e| format!(", {e}"))
                        .unwrap_or_default()
                );
                self.emit("Retrying the request", Some(detail));
                self.signals.last_retry = Some(r);
            }
            _ => {}
        }
    }

    fn on_stream_event(&mut self, v: &Value) {
        let Some(ev) = v.get("event") else { return };
        match ev.get("type").and_then(Value::as_str).unwrap_or_default() {
            "message_start" => self.announced_text = false,
            "content_block_delta" => {
                let is_text =
                    ev.pointer("/delta/type").and_then(Value::as_str) == Some("text_delta");
                if is_text && !self.announced_text {
                    self.announced_text = true;
                    self.emit("Writing a reply", None);
                }
            }
            _ => {}
        }
    }

    fn on_assistant(&mut self, v: &Value) {
        if let Some(err) = v.get("error").and_then(Value::as_str) {
            self.signals.error_texts.push(err.to_string());
        }
        let Some(msg) = v.get("message") else { return };
        let id = msg
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if let Some(u) = msg.get("usage") {
            let usage = usage_of(u, None);
            match self.msg_usage.iter_mut().find(|(k, _)| *k == id) {
                Some(slot) => slot.1 = usage,
                None => self.msg_usage.push((id.clone(), usage)),
            }
        }
        if self.last_msg_id.as_deref() != Some(id.as_str()) {
            self.last_msg_id = Some(id);
            self.last_text.clear();
        }
        let Some(blocks) = msg.get("content").and_then(Value::as_array) else {
            return;
        };
        for b in blocks {
            match b.get("type").and_then(Value::as_str).unwrap_or_default() {
                "text" => {
                    if let Some(t) = b.get("text").and_then(Value::as_str) {
                        self.last_text.push_str(t);
                    }
                }
                "tool_use" => {
                    let name = b.get("name").and_then(Value::as_str).unwrap_or("Tool");
                    let label = tool_label(name, b.get("input").unwrap_or(&Value::Null), &self.cwd);
                    self.emit(label, None);
                }
                _ => {}
            }
        }
    }

    fn on_rate_limit(&mut self, v: &Value) {
        let Some(info) = v.get("rate_limit_info") else {
            return;
        };
        let status = info
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let resets = info
            .get("resetsAt")
            .and_then(Value::as_i64)
            .map(normalize_epoch_secs);
        if status == "rejected" {
            self.signals.limit_rejected = true;
            if resets.is_some() {
                self.signals.limit_resets_at = resets;
            }
        } else if !self.signals.limit_rejected && resets.is_some() {
            self.signals.limit_resets_at = resets;
        }
        self.quota.extend(quota_samples(info, now_ms()));
    }

    fn on_result(&mut self, v: &Value) {
        let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(false);
        let subtype = v
            .get("subtype")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let text = v
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if let Some(errs) = v.get("errors").and_then(Value::as_array) {
            self.signals.error_texts.extend(
                errs.iter()
                    .map(|e| e.as_str().map_or_else(|| e.to_string(), str::to_string)),
            );
        }
        let cost = v.get("total_cost_usd").and_then(Value::as_f64);
        if let Some(u) = v.get("usage") {
            self.result_usage = Some(usage_of(u, cost));
        } else if cost.is_some() {
            self.result_usage = Some(Usage {
                cost_usd: cost,
                ..self.summed_usage()
            });
        }
        self.result_text = Some(text.clone());
        self.signals.result = Some(ResultSignal {
            is_error,
            subtype,
            text,
        });
    }

    fn summed_usage(&self) -> Usage {
        let mut u = Usage::default();
        for (_, m) in &self.msg_usage {
            u.input_tokens += m.input_tokens;
            u.output_tokens += m.output_tokens;
            u.cache_read_tokens += m.cache_read_tokens;
            u.cache_creation_tokens += m.cache_creation_tokens;
        }
        u
    }

    /// Classify and assemble the outcome.
    pub fn finish(mut self, proc: &ProcExit) -> EpisodeOutcome {
        self.signals.exit_code = proc.exit_code;
        self.signals.stderr = proc.stderr.clone();
        self.signals.timed_out = proc.timed_out;
        self.signals.spawn_error = proc.spawn_error.clone();
        let exit = classify(&self.signals);
        let final_text = match self.result_text.take().filter(|t| !t.is_empty()) {
            Some(t) => t,
            None => std::mem::take(&mut self.last_text),
        };
        let result = if exit == ExitClass::Clean {
            schema::parse_last_fence(&final_text)
        } else {
            None
        };
        let usage = self
            .result_usage
            .take()
            .unwrap_or_else(|| self.summed_usage());
        EpisodeOutcome {
            exit,
            result,
            usage,
            session_id: self.session_id,
            final_text,
            quota: self.quota,
            log_blob: self.log,
        }
    }
}

fn u32_of(v: Option<&Value>) -> u32 {
    v.and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0)
}

fn usage_of(u: &Value, cost: Option<f64>) -> Usage {
    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    Usage {
        input_tokens: n("input_tokens"),
        output_tokens: n("output_tokens"),
        cache_read_tokens: n("cache_read_input_tokens"),
        cache_creation_tokens: n("cache_creation_input_tokens"),
        cost_usd: cost,
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// One sample per window in `unifiedWindows`, plus the event's own window when it is not among them.
pub fn quota_samples(info: &Value, at: i64) -> Vec<QuotaSample> {
    let status = info
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let sample = |window: &str, w: &Value, fallback_status: &str| QuotaSample {
        provider: ProviderKind::Claude,
        window: window.to_string(),
        utilization: w.get("utilization").and_then(Value::as_f64),
        resets_at: w
            .get("resetsAt")
            .and_then(Value::as_i64)
            .map(normalize_epoch_secs),
        status: w
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or(fallback_status)
            .to_string(),
        source: QuotaSource::Observed,
        at,
    };
    let main = info
        .get("rateLimitType")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let mut out = Vec::new();
    if let Some(windows) = info.get("unifiedWindows").and_then(Value::as_object) {
        for (name, w) in windows {
            out.push(sample(name, w, status));
        }
    }
    if !out.iter().any(|s| s.window == main) {
        let mut s = sample(main, info, status);
        s.status = status.to_string();
        out.push(s);
    }
    out
}

/// A short progress label for a tool call, for example `Read src/a.rs` or `Bash cargo test`.
pub fn tool_label(name: &str, input: &Value, cwd: &Path) -> String {
    let s = |k: &str| input.get(k).and_then(Value::as_str);
    let target = match name {
        "Read" | "Write" | "Edit" | "MultiEdit" => s("file_path").map(|p| display_path(p, cwd)),
        "NotebookEdit" => s("notebook_path").map(|p| display_path(p, cwd)),
        "Bash" => s("command").map(|c| short(c.lines().next().unwrap_or(""), 80)),
        "Glob" | "Grep" => s("pattern").map(|p| short(p, 80)),
        "WebFetch" => s("url").map(|u| short(u, 80)),
        "WebSearch" => s("query").map(|q| short(q, 80)),
        _ => None,
    };
    match target {
        Some(t) if !t.is_empty() => format!("{name} {t}"),
        _ => name.to_string(),
    }
}

/// Runs episodes with Claude Code.
#[derive(Clone, Debug, Default)]
pub struct ClaudeProvider {
    pub cfg: ClaudeCfg,
}

impl ClaudeProvider {
    pub fn new(cfg: ClaudeCfg) -> Self {
        Self { cfg }
    }
}

impl Provider for ClaudeProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Claude
    }

    fn run(&self, req: EpisodeRequest, sink: ProgressSink) -> BoxFuture<'_, EpisodeOutcome> {
        Box::pin(async move {
            let args = match claude_args(&req, self.cfg.partial_messages) {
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
            let stdin = stdin_text(&req);
            let mut stream = ClaudeStream::new(&req.cwd, sink, self.cfg.keep_log);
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
            stream.finish(&proc)
        })
    }

    fn version(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(cli_version(&self.cfg.path, &self.cfg.prefix_args))
    }
}

/// First line of `<program> --version`, or `None` when it cannot run.
pub(crate) async fn cli_version(path: &Path, prefix: &[String]) -> Option<String> {
    let program = resolve_program(path);
    let mut args = prefix.to_vec();
    args.push("--version".into());
    let cwd = std::env::temp_dir();
    let mut first: Option<String> = None;
    let spec = ProcSpec {
        program: &program,
        args: &args,
        cwd: &cwd,
        env: &[],
        stdin: "",
        lease: Duration::from_secs(20),
        max_line_bytes: 64 * 1024,
        clear_env: false,
    };
    let proc = process::run(spec, &mut |line| {
        if let Line::Text(t) = line
            && first.is_none()
            && !t.trim().is_empty()
        {
            first = Some(t.trim().to_string());
        }
    })
    .await;
    if proc.exit_code == Some(0) {
        first
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tool_lists_read_only_with_bare_bash() {
        let tools: Vec<String> = ["Read", "Edit", "Bash", "Grep"].map(String::from).to_vec();
        let (t, a, d) = tool_lists(&tools, true);
        assert_eq!(t, ["Read", "Grep"]);
        assert_eq!(a, ["Read", "Grep"]);
        assert_eq!(d, ["Edit", "Write", "NotebookEdit", "Bash"]);
    }

    #[test]
    fn tool_lists_read_only_keeps_bash_patterns() {
        let tools: Vec<String> = ["Read", "Bash(git status*)", "Bash(git diff*)"]
            .map(String::from)
            .to_vec();
        let (t, a, d) = tool_lists(&tools, true);
        assert_eq!(t, ["Read", "Bash"]);
        assert_eq!(a, tools);
        assert_eq!(d, ["Edit", "Write", "NotebookEdit"]);
    }

    #[test]
    fn labels() {
        let cwd = Path::new("C:/work");
        assert_eq!(
            tool_label("Read", &json!({"file_path": "C:\\work\\src\\a.rs"}), cwd),
            "Read src/a.rs"
        );
        assert_eq!(
            tool_label("Bash", &json!({"command": "cargo test\nmore"}), cwd),
            "Bash cargo test"
        );
        assert_eq!(tool_label("Mystery", &json!({}), cwd), "Mystery");
    }

    #[test]
    fn quota_from_unified_windows_and_main() {
        let info = json!({"status":"allowed_warning","resetsAt":1797354000,"rateLimitType":"five_hour","utilization":0.9,
            "unifiedWindows":{"seven_day":{"utilization":0.5,"resetsAt":1797354000,"status":"allowed"}}});
        let q = quota_samples(&info, 7);
        assert_eq!(q.len(), 2);
        assert_eq!(q[0].window, "seven_day");
        assert_eq!(q[0].status, "allowed");
        assert_eq!(q[1].window, "five_hour");
        assert_eq!(q[1].status, "allowed_warning");
        assert_eq!(q[1].utilization, Some(0.9));
    }
}
