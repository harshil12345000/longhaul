//! A generic agent CLI provider, described by a JSON config, for tools that print plain text.
//!
//! - [`GenericCliCfg`]: display name, provider kind bucket, command, argument template with the
//!   placeholders `{prompt}`, `{prompt_file}` and `{cwd}`, how the prompt is sent ([`PromptVia`]),
//!   model flag and default model, environment variable NAMES to pass, output cap, version arguments.
//!   `from_json`, `to_json`, `load` and `save` validate; dangerous flags are refused.
//! - [`build_invocation`]: the argument vector and stdin for one prompt (pure, tested).
//! - [`GenericCliProvider`]: runs one episode through [`crate::process::run`] (Job Object, lease, tree
//!   kill, output cap). The child gets a minimal OS environment plus `pass_env` and the request env;
//!   the VALUES of those variables are redacted from every output. stdout is the final text; a
//!   `longhaul-result` fence in it is parsed. Exit 0 with output is `Clean`; a non zero exit is
//!   classified from stderr and stdout (auth, network, limit, otherwise `CliCrash`).
//! - [`test_prompt`] / [`test_prompt_within`]: a tiny prompt with a 20 second cap for the
//!   Add provider wizard, returning a [`TestResult`] with a plain words message.
//!
//! The episode runs in the request's `cwd`; `cfg.cwd` is only used by the test prompt and `version`.
//! A generic CLI cannot enforce `allowed_tools` or `read_only`: the kernel's tree hash guard does.
//! Usage is unknown (all zeros) and there are no quota samples.

use std::path::{Path, PathBuf};
use std::time::Duration;

use longhaul_core::{ExitClass, ProviderKind};
use serde::{Deserialize, Serialize};

use crate::classify::{ResultSignal, Signals, classify};
use crate::process::{self, Line, ProcSpec, resolve_program};
use crate::util::{check_safe, flag_value, short};
use crate::{
    BoxFuture, EpisodeOutcome, EpisodeRequest, ProgressEvent, ProgressSink, Provider, null_sink,
    schema,
};

/// Replaces a secret value in any output.
pub const REDACTED: &str = "[redacted]";
/// Default stdout cap (1 MB).
pub const DEFAULT_OUTPUT_CAP: usize = 1024 * 1024;
/// The wizard's test prompt.
pub const TEST_PROMPT: &str = "Reply with the single word pong.";
/// The wizard's time cap.
pub const TEST_TIMEOUT: Duration = Duration::from_secs(20);
/// Shorter values are not redacted (they would erase ordinary text).
const MIN_SECRET_LEN: usize = 4;

/// OS variables a CLI needs to start at all. Everything else must be named in `pass_env`.
#[cfg(windows)]
const BASE_ENV: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "COMMONPROGRAMFILES",
    "USERNAME",
    "OS",
    "PROCESSOR_ARCHITECTURE",
    "NUMBER_OF_PROCESSORS",
];
#[cfg(not(windows))]
const BASE_ENV: &[&str] = &[
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "TMPDIR", "TERM",
];

/// How the prompt reaches the CLI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptVia {
    /// Written to stdin.
    #[default]
    Stdin,
    /// Put in the `{prompt}` placeholder, or appended as the last argument.
    Argument,
    /// Written to a temp file, put in `{prompt_file}` or appended as the last argument.
    File,
}

/// One generic CLI provider, as saved in a JSON file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GenericCliCfg {
    pub display_name: String,
    /// The provider bucket for quota and pausing. `ProviderKind` has no generic variant yet.
    pub kind: ProviderKind,
    /// A program name on `PATH` or a full path.
    pub command: String,
    /// Argument template. Placeholders: `{prompt}`, `{prompt_file}`, `{cwd}`.
    pub args: Vec<String>,
    pub prompt_via: PromptVia,
    /// Folder for the test prompt and `version`. Episodes use the request's folder.
    pub cwd: Option<PathBuf>,
    /// For example `--model`. When set, `[flag, model]` follows the template.
    pub model_flag: Option<String>,
    /// Used when the request names no model.
    pub default_model: Option<String>,
    /// Environment variable NAMES passed to the child. Values are never stored here.
    pub pass_env: Vec<String>,
    /// Bytes of stdout kept.
    pub output_cap: usize,
    pub version_args: Vec<String>,
}

impl Default for GenericCliCfg {
    fn default() -> Self {
        Self {
            display_name: String::new(),
            kind: ProviderKind::Mock,
            command: String::new(),
            args: Vec::new(),
            prompt_via: PromptVia::Stdin,
            cwd: None,
            model_flag: None,
            default_model: None,
            pass_env: Vec::new(),
            output_cap: DEFAULT_OUTPUT_CAP,
            version_args: vec!["--version".into()],
        }
    }
}

/// Loading, saving or validating a config failed.
#[derive(Debug, thiserror::Error)]
pub enum GenericError {
    #[error("could not read or write the provider file: {0}")]
    Io(#[from] std::io::Error),
    #[error("the provider file is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
}

impl GenericCliCfg {
    /// Parse and validate.
    pub fn from_json(text: &str) -> Result<Self, GenericError> {
        let cfg: Self = serde_json::from_str(text)?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Pretty JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn load(path: &Path) -> Result<Self, GenericError> {
        Self::from_json(&std::fs::read_to_string(path)?)
    }

    /// Validate, then write pretty JSON.
    pub fn save(&self, path: &Path) -> Result<(), GenericError> {
        self.validate()?;
        std::fs::write(path, self.to_json())?;
        Ok(())
    }

    /// A command is set, no argument weakens permissions, env names are plain names.
    pub fn validate(&self) -> Result<(), GenericError> {
        if self.command.trim().is_empty() {
            return Err(GenericError::Invalid("the command is empty".into()));
        }
        let invalid = |e: crate::ArgError| GenericError::Invalid(e.to_string());
        check_safe(&self.args).map_err(invalid)?;
        check_safe(&self.version_args).map_err(invalid)?;
        if let Some(f) = &self.model_flag {
            check_safe(std::slice::from_ref(f)).map_err(invalid)?;
        }
        if let Some(m) = &self.default_model {
            flag_value("default_model", m).map_err(invalid)?;
        }
        for name in &self.pass_env {
            if name.is_empty() || name.contains('=') || name.chars().any(char::is_whitespace) {
                return Err(GenericError::Invalid(format!(
                    "not an environment variable name: {name:?}"
                )));
            }
        }
        if self.output_cap == 0 {
            return Err(GenericError::Invalid("the output cap is zero".into()));
        }
        Ok(())
    }

    fn name(&self) -> &str {
        if self.display_name.trim().is_empty() {
            "The tool"
        } else {
            self.display_name.trim()
        }
    }
}

/// The command line for one prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub args: Vec<String>,
    pub stdin: String,
    /// The prompt must be written to the prompt file before spawning.
    pub uses_prompt_file: bool,
}

/// Fill the template. `model` falls back to `default_model`; an empty model counts as none.
pub fn build_invocation(
    cfg: &GenericCliCfg,
    prompt: &str,
    cwd: &Path,
    model: Option<&str>,
    prompt_file: &Path,
) -> Result<Invocation, GenericError> {
    cfg.validate()?;
    let cwd_s = cwd.to_string_lossy();
    let pf_s = prompt_file.to_string_lossy();
    let has = |p: &str| cfg.args.iter().any(|a| a.contains(p));
    let has_prompt = has("{prompt}");
    let has_file = has("{prompt_file}");
    let mut args: Vec<String> = cfg
        .args
        .iter()
        .map(|a| fill(a, prompt, &pf_s, &cwd_s))
        .collect();
    let model = model
        .filter(|m| !m.trim().is_empty())
        .or(cfg.default_model.as_deref());
    if let (Some(flag), Some(m)) = (&cfg.model_flag, model) {
        args.push(flag.clone());
        args.push(flag_value(flag, m).map_err(|e| GenericError::Invalid(e.to_string()))?);
    }
    let mut stdin = String::new();
    match cfg.prompt_via {
        PromptVia::Stdin => stdin = prompt.to_string(),
        PromptVia::Argument if !has_prompt => args.push(prompt.to_string()),
        PromptVia::File if !has_file => args.push(pf_s.to_string()),
        PromptVia::Argument | PromptVia::File => {}
    }
    Ok(Invocation {
        args,
        stdin,
        uses_prompt_file: has_file || cfg.prompt_via == PromptVia::File,
    })
}

/// One pass over `template`, so a prompt that contains `{cwd}` is not filled again.
fn fill(template: &str, prompt: &str, prompt_file: &str, cwd: &str) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let hit = [
            ("{prompt_file}", prompt_file),
            ("{prompt}", prompt),
            ("{cwd}", cwd),
        ]
        .into_iter()
        .find(|(k, _)| tail.starts_with(k));
        match hit {
            Some((k, v)) => {
                out.push_str(v);
                rest = &tail[k.len()..];
            }
            None => {
                out.push('{');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Replace every secret value (at least 4 characters) with [`REDACTED`]. Longest first.
pub fn redact(text: &str, secrets: &[String]) -> String {
    let mut s: Vec<&String> = secrets
        .iter()
        .filter(|v| v.len() >= MIN_SECRET_LEN)
        .collect();
    s.sort_by_key(|v| std::cmp::Reverse(v.len()));
    let mut out = text.to_string();
    for v in s {
        out = out.replace(v.as_str(), REDACTED);
    }
    out
}

/// The child environment and the values to redact.
fn child_env(
    cfg: &GenericCliCfg,
    extra: &[(String, String)],
) -> (Vec<(String, String)>, Vec<String>) {
    let mut env = Vec::new();
    let mut secrets = Vec::new();
    for name in BASE_ENV {
        if let Ok(v) = std::env::var(name) {
            env.push((name.to_string(), v));
        }
    }
    for name in &cfg.pass_env {
        if let Ok(v) = std::env::var(name) {
            secrets.push(v.clone());
            env.push((name.clone(), v));
        }
    }
    for (k, v) in extra {
        secrets.push(v.clone());
        env.push((k.clone(), v.clone()));
    }
    (env, secrets)
}

/// Removes the prompt file when the episode ends or is dropped.
struct TempFile(Option<PathBuf>);

impl Drop for TempFile {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Run one prompt to the end.
async fn run_once(
    cfg: &GenericCliCfg,
    prompt: &str,
    cwd: &Path,
    model: Option<&str>,
    lease: Duration,
    extra_env: &[(String, String)],
    sink: ProgressSink,
) -> EpisodeOutcome {
    let prompt_file = std::env::temp_dir().join(format!(
        "longhaul-generic-{}-prompt.txt",
        uuid::Uuid::new_v4()
    ));
    let inv = match build_invocation(cfg, prompt, cwd, model, &prompt_file) {
        Ok(i) => i,
        Err(e) => {
            return EpisodeOutcome::failed(ExitClass::CliCrash {
                detail: format!("invalid provider settings: {e}"),
            });
        }
    };
    let _cleanup = TempFile(inv.uses_prompt_file.then(|| prompt_file.clone()));
    if inv.uses_prompt_file
        && let Err(e) = tokio::fs::write(&prompt_file, prompt).await
    {
        return EpisodeOutcome::failed(ExitClass::CliCrash {
            detail: format!("could not write the prompt file: {e}"),
        });
    }
    let program = resolve_program(Path::new(cfg.command.trim()));
    let (env, secrets) = child_env(cfg, extra_env);
    let cap = cfg.output_cap.max(1);
    sink(ProgressEvent::new(format!("Running {}", cfg.name())));

    let mut out = String::new();
    // `full`: the cap is reached, later lines are ignored. `truncated`: something was left out.
    let mut full = false;
    let mut truncated = false;
    let spec = ProcSpec {
        program: &program,
        args: &inv.args,
        cwd,
        env: &env,
        stdin: &inv.stdin,
        lease,
        max_line_bytes: cap,
        clear_env: true,
    };
    let proc = process::run(spec, &mut |line| {
        if full {
            return;
        }
        match line {
            Line::Text(t) => {
                let room = cap.saturating_sub(out.len());
                if t.len() < room {
                    out.push_str(t);
                    out.push('\n');
                } else {
                    let mut end = room;
                    while !t.is_char_boundary(end) {
                        end -= 1;
                    }
                    out.push_str(&t[..end]);
                    full = true;
                    truncated = true;
                }
            }
            Line::Dropped { .. } => truncated = true,
        }
    })
    .await;
    if truncated {
        tracing::warn!(cap, "generic CLI output was cut at the cap");
        sink(ProgressEvent {
            label: "Output was cut".into(),
            detail: Some(format!("kept {cap} bytes")),
        });
    }

    let text = redact(out.trim_end(), &secrets);
    let mut signals = Signals {
        exit_code: proc.exit_code,
        stderr: redact(&proc.stderr, &secrets),
        timed_out: proc.timed_out,
        spawn_error: proc.spawn_error.as_deref().map(|e| redact(e, &secrets)),
        ..Signals::default()
    };
    match proc.exit_code {
        Some(0) if !text.trim().is_empty() => {
            signals.result = Some(ResultSignal {
                is_error: false,
                subtype: String::new(),
                text: text.clone(),
            });
        }
        Some(c) if c != 0 => {
            let tail: String = text
                .chars()
                .rev()
                .take(2000)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            signals.error_texts.push(tail);
        }
        _ => {}
    }
    let exit = classify(&signals);
    let result = if exit == ExitClass::Clean {
        schema::parse_last_fence(&text)
    } else {
        None
    };
    EpisodeOutcome {
        exit,
        result,
        usage: Default::default(),
        session_id: None,
        final_text: text.clone(),
        quota: Vec::new(),
        log_blob: Some(text),
    }
}

/// What the Add provider wizard shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TestResult {
    pub ok: bool,
    pub exit: ExitClass,
    /// The trimmed reply, at most 500 characters.
    pub reply: String,
    /// One or two plain sentences for the person setting it up.
    pub message: String,
}

/// Send [`TEST_PROMPT`] with a [`TEST_TIMEOUT`] cap.
pub async fn test_prompt(cfg: &GenericCliCfg) -> TestResult {
    test_prompt_within(cfg, TEST_TIMEOUT).await
}

/// [`test_prompt`] with a chosen time cap.
pub async fn test_prompt_within(cfg: &GenericCliCfg, limit: Duration) -> TestResult {
    let name = cfg.name().to_string();
    if let Err(e) = cfg.validate() {
        return TestResult {
            ok: false,
            exit: ExitClass::CliCrash {
                detail: e.to_string(),
            },
            reply: String::new(),
            message: format!("These settings cannot be used: {e}."),
        };
    }
    let cwd = cfg.cwd.clone().unwrap_or_else(std::env::temp_dir);
    let out = run_once(cfg, TEST_PROMPT, &cwd, None, limit, &[], null_sink()).await;
    let reply = short(&out.final_text, 500);
    let secs = limit.as_secs().max(1);
    let message = match &out.exit {
        ExitClass::Clean => format!("It works. {name} replied \"{}\".", short(&reply, 80)),
        ExitClass::Auth => {
            format!("{name} is not signed in. Sign in to it in a terminal, then test again.")
        }
        ExitClass::Network => {
            format!("{name} could not reach its service. Check your connection, then test again.")
        }
        ExitClass::Limit { .. } => {
            format!("{name} has reached a usage limit. Test again after it resets.")
        }
        ExitClass::Timeout => format!(
            "{name} did not answer within {secs} second{}.",
            if secs == 1 { "" } else { "s" }
        ),
        ExitClass::CliCrash { detail } if detail.starts_with("could not start") => format!(
            "The command could not be started. Check that {} is installed and the path is right.",
            cfg.command.trim()
        ),
        ExitClass::CliCrash { detail } if detail.contains("exit code 0") => {
            format!("{name} ran but printed no reply.")
        }
        ExitClass::CliCrash { detail } => format!(
            "{name} stopped with an error. Details: {}",
            short(detail, 200)
        ),
        ExitClass::Violation { .. } | ExitClass::Cancelled => "The test was stopped.".to_string(),
    };
    TestResult {
        ok: out.exit == ExitClass::Clean,
        exit: out.exit,
        reply,
        message,
    }
}

/// Runs episodes with a configured generic CLI.
#[derive(Clone, Debug)]
pub struct GenericCliProvider {
    pub cfg: GenericCliCfg,
}

impl GenericCliProvider {
    pub fn new(cfg: GenericCliCfg) -> Self {
        Self { cfg }
    }
}

impl Provider for GenericCliProvider {
    fn kind(&self) -> ProviderKind {
        self.cfg.kind
    }

    fn run(&self, req: EpisodeRequest, sink: ProgressSink) -> BoxFuture<'_, EpisodeOutcome> {
        Box::pin(async move {
            let mut prompt = req.prompt.clone();
            if let Some(extra) = req
                .system_append
                .as_deref()
                .filter(|t| !t.trim().is_empty())
            {
                prompt.push_str("\n\n");
                prompt.push_str(extra);
            }
            if let Some(s) = &req.result_schema {
                prompt.push_str("\n\n");
                prompt.push_str(&schema::instruction(s));
            }
            run_once(
                &self.cfg,
                &prompt,
                &req.cwd,
                Some(&req.model.model),
                req.lease,
                &req.env,
                sink,
            )
            .await
        })
    }

    fn version(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async move {
            self.cfg.validate().ok()?;
            let program = resolve_program(Path::new(self.cfg.command.trim()));
            let cwd = self.cfg.cwd.clone().unwrap_or_else(std::env::temp_dir);
            let (env, _) = child_env(&self.cfg, &[]);
            let mut first: Option<String> = None;
            let spec = ProcSpec {
                program: &program,
                args: &self.cfg.version_args,
                cwd: &cwd,
                env: &env,
                stdin: "",
                lease: Duration::from_secs(20),
                max_line_bytes: 64 * 1024,
                clear_env: true,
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
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_is_single_pass() {
        assert_eq!(
            fill("a{prompt}b{cwd}{x}", "{cwd}", "f", "C:/w"),
            "a{cwd}bC:/w{x}"
        );
        assert_eq!(fill("{prompt_file}", "p", "f.txt", "c"), "f.txt");
    }

    #[test]
    fn redact_longest_first() {
        let s = vec!["abcd".to_string(), "abcdef".to_string()];
        assert_eq!(redact("abcdef abcd", &s), format!("{REDACTED} {REDACTED}"));
    }
}
