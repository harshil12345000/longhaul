//! `provider_test`: the Add provider wizard's "Test" button (V2-settings request 1).
//!
//! Sends one tiny prompt and reports, in plain words, whether a reply came back. Kinds:
//! - `claude`, `codex`: the provider crate's episode path (lean flags, read only, no tools, a $0.05 cap
//!   for Claude), the model from the spec or the cheapest default.
//! - `cli`: `longhaul_provider::GenericCliProvider` (prompt on stdin or as the last argument, environment
//!   cleared, no variables passed).
//! - `api`: an OpenAI compatible `POST <base_url>/chat/completions` (Anthropic's `/v1/messages` when the
//!   base URL is api.anthropic.com) through `curl`. The key is read from the variable named in `key_env`;
//!   it goes to curl on stdin (as a header), is never echoed, and is redacted from any error text.
//!
//! Everything runs under one time limit (20 s) and child processes go through process-wrap Job Objects,
//! so the whole tree dies on timeout.

use super::paths::redact_home;
use crate::accounts::{AccountKind, AccountResolver};
use super::proc::{Launcher, RunOpts, run};
use crate::system::usage::now_ms;
use longhaul_core::{Eid, Effort, ExitClass, ModelSpec, Oid, ProviderKind, Role};
use longhaul_provider::generic::{GenericCliCfg, GenericCliProvider, PromptVia};
use longhaul_provider::{ClaudeCfg, ClaudeProvider, CodexCfg, CodexProvider, EpisodeRequest, Provider, null_sink};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use ts_rs::TS;

/// The test prompt.
pub const TEST_PROMPT: &str = "Reply with the single word ready";
/// The whole test is cut off after this.
pub const TEST_LIMIT: Duration = Duration::from_secs(20);
const REPLY_CHARS: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderTestSpec {
    /// `claude`, `codex`, `cli` or `api`.
    pub kind: String,
    pub name: String,
    /// `cli`: the program and its fixed arguments (quotes group words). `claude`/`codex`: optional path.
    pub command: Option<String>,
    /// `stdin` (default) or `arg`.
    pub prompt_via: Option<String>,
    /// None: the project folder (or a temp folder).
    pub cwd: Option<String>,
    pub model_flag: Option<String>,
    pub model: Option<String>,
    pub base_url: Option<String>,
    /// The NAME of the environment variable that holds the API key.
    pub key_env: Option<String>,
    /// `claude`/`codex`: test one provider account (`accounts_list`). None or absent: the default login.
    #[serde(default)]
    #[ts(optional)]
    pub account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderTestResult {
    pub ok: bool,
    /// The first 200 characters of the reply.
    pub reply: Option<String>,
    pub took_ms: u64,
    /// Plain words, when it did not work.
    pub error: Option<String>,
}

/// Runs provider tests. The launchers override where Claude Code and Codex are (tests use fakes).
#[derive(Clone)]
pub struct ProviderTester {
    pub claude: Option<Launcher>,
    pub codex: Option<Launcher>,
    pub limit: Duration,
    /// Resolves `spec.account_id` (the app passes the accounts state's resolver).
    pub accounts: Option<AccountResolver>,
}

impl Default for ProviderTester {
    fn default() -> Self {
        Self { claude: None, codex: None, limit: TEST_LIMIT, accounts: None }
    }
}

impl std::fmt::Debug for ProviderTester {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderTester").field("claude", &self.claude).field("codex", &self.codex).field("limit", &self.limit).finish()
    }
}

fn short(text: &str) -> String {
    let t = text.trim();
    if t.chars().count() <= REPLY_CHARS { t.to_string() } else { t.chars().take(REPLY_CHARS).collect() }
}

/// Splits a command line into words; double or single quotes group words with spaces.
pub fn split_command(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut any = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn result(start: Instant, outcome: Result<String, String>) -> ProviderTestResult {
    let took_ms = start.elapsed().as_millis() as u64;
    match outcome {
        Ok(reply) => ProviderTestResult { ok: true, reply: Some(short(&reply)), took_ms, error: None },
        Err(e) => ProviderTestResult { ok: false, reply: None, took_ms, error: Some(redact_home(&e)) },
    }
}

fn exit_words(name: &str, exit: &ExitClass, secs: u64) -> String {
    match exit {
        ExitClass::Clean => format!("{name} answered."),
        ExitClass::Auth => format!("{name} is not signed in. Sign in to it in a terminal, then test again."),
        ExitClass::Network => format!("{name} could not reach its service. Check your connection, then test again."),
        ExitClass::Limit { .. } => format!("{name} has reached a usage limit. Test again after it resets."),
        ExitClass::Timeout => format!("{name} did not answer within {secs} seconds."),
        ExitClass::CliCrash { detail } if detail.starts_with("could not start") => format!("{name} could not be started. Check that it is installed."),
        ExitClass::CliCrash { .. } => format!("{name} stopped with an error."),
        ExitClass::Violation { .. } | ExitClass::Cancelled => "The test was stopped.".into(),
    }
}

impl ProviderTester {
    /// Runs one test. Never fails as a call: problems come back in `error`.
    pub async fn test(&self, spec: &ProviderTestSpec) -> ProviderTestResult {
        let start = Instant::now();
        let outcome = match tokio::time::timeout(self.limit, self.run(spec)).await {
            Ok(r) => r,
            Err(_) => Err(format!("{} did not answer within {} seconds.", display(spec), self.limit.as_secs().max(1))),
        };
        result(start, outcome)
    }

    fn cwd(spec: &ProviderTestSpec) -> Result<PathBuf, String> {
        match spec.cwd.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            None => Ok(std::env::temp_dir()),
            Some(c) if PathBuf::from(c).is_dir() => Ok(PathBuf::from(c)),
            Some(_) => Err("The working folder does not exist.".into()),
        }
    }

    async fn run(&self, spec: &ProviderTestSpec) -> Result<String, String> {
        match spec.kind.trim() {
            "claude" | "codex" => self.agent(spec).await,
            "cli" => self.cli(spec).await,
            "api" => api(spec).await,
            other => Err(format!("Unknown provider kind \"{other}\". Use claude, codex, cli or api.")),
        }
    }

    async fn agent(&self, spec: &ProviderTestSpec) -> Result<String, String> {
        let claude = spec.kind.trim() == "claude";
        let override_cmd = spec.command.as_deref().map(split_command).filter(|w| !w.is_empty());
        let launcher = match (override_cmd, if claude { &self.claude } else { &self.codex }) {
            (Some(words), _) => Launcher { program: PathBuf::from(&words[0]), prefix_args: words[1..].to_vec() },
            (None, Some(l)) => l.clone(),
            (None, None) => (if claude { Launcher::claude() } else { Launcher::codex() })
                .ok_or_else(|| format!("{} was not found. Install it, or give its path.", display(spec)))?,
        };
        let (provider, kind, default_model): (Box<dyn Provider>, ProviderKind, &str) = if claude {
            let cfg = ClaudeCfg { path: launcher.program, prefix_args: launcher.prefix_args, keep_log: false, ..ClaudeCfg::default() };
            (Box::new(ClaudeProvider::new(cfg)), ProviderKind::Claude, "haiku")
        } else {
            let cfg = CodexCfg { path: launcher.program, prefix_args: launcher.prefix_args, keep_log: false, ..CodexCfg::default() };
            (Box::new(CodexProvider::new(cfg)), ProviderKind::Codex, "")
        };
        let model = spec.model.as_deref().map(str::trim).filter(|m| !m.is_empty()).unwrap_or(default_model).to_string();
        let env = self.account_env(spec, if claude { AccountKind::Claude } else { AccountKind::Codex })?;
        self.episode(provider.as_ref(), spec, kind, model, claude.then_some(0.05), env).await
    }

    /// The config folder variable of `spec.account_id` (nothing for the default login).
    fn account_env(&self, spec: &ProviderTestSpec, kind: AccountKind) -> Result<Vec<(String, String)>, String> {
        let Some(id) = spec.account_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else { return Ok(Vec::new()) };
        if id == kind.default_id() {
            return Ok(Vec::new());
        }
        let resolve = self.accounts.as_ref().ok_or("That account is no longer set up. Pick another one.")?;
        let account = resolve(id)?;
        if account.kind != kind {
            return Err(format!("{} is not a {} account.", account.display(), kind.name()));
        }
        Ok(account.env())
    }

    /// One read only, tool free episode with the test prompt.
    async fn episode(
        &self,
        provider: &dyn Provider,
        spec: &ProviderTestSpec,
        kind: ProviderKind,
        model: String,
        budget: Option<f64>,
        env: Vec<(String, String)>,
    ) -> Result<String, String> {
        let req = EpisodeRequest {
            eid: Eid::new("provider-test"),
            oid: Oid::new("provider-test"),
            role: Role::Researcher,
            model: ModelSpec { provider: kind, model, effort: Some(Effort::Low) },
            cwd: Self::cwd(spec)?,
            prompt: TEST_PROMPT.into(),
            system_append: None,
            allowed_tools: Vec::new(),
            read_only: true,
            session: None,
            resume: false,
            result_schema: None,
            lease: self.limit,
            env,
            add_dirs: Vec::new(),
            max_budget_usd: budget,
        };
        let out = provider.run(req, null_sink()).await;
        if out.exit == ExitClass::Clean && !out.final_text.trim().is_empty() {
            Ok(out.final_text)
        } else if out.exit == ExitClass::Clean {
            Err(format!("{} ran but gave no reply.", display(spec)))
        } else {
            Err(exit_words(&display(spec), &out.exit, self.limit.as_secs()))
        }
    }

    async fn cli(&self, spec: &ProviderTestSpec) -> Result<String, String> {
        let words = spec.command.as_deref().map(split_command).unwrap_or_default();
        let Some((program, fixed)) = words.split_first() else { return Err("Enter the command to run.".into()) };
        let via_arg = matches!(spec.prompt_via.as_deref().map(str::trim), Some("arg" | "argument"));
        let mut args = fixed.to_vec();
        if via_arg {
            args.push("{prompt}".into());
        }
        let cfg = GenericCliCfg {
            display_name: display(spec),
            command: program.clone(),
            args,
            prompt_via: if via_arg { PromptVia::Argument } else { PromptVia::Stdin },
            cwd: Some(Self::cwd(spec)?),
            model_flag: spec.model_flag.clone().filter(|f| !f.trim().is_empty()),
            default_model: spec.model.clone().filter(|m| !m.trim().is_empty()),
            pass_env: Vec::new(),
            ..GenericCliCfg::default()
        };
        cfg.validate().map_err(|e| format!("These settings cannot be used: {e}."))?;
        let model = cfg.default_model.clone().unwrap_or_default();
        self.episode(&GenericCliProvider::new(cfg), spec, ProviderKind::Mock, model, None, Vec::new()).await
    }
}

fn display(spec: &ProviderTestSpec) -> String {
    let n = spec.name.trim();
    if !n.is_empty() {
        return n.to_string();
    }
    match spec.kind.trim() {
        "claude" => "Claude Code".into(),
        "codex" => "Codex".into(),
        _ => "The provider".into(),
    }
}

fn valid_env_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.starts_with(|c: char| c.is_ascii_digit())
}

async fn api(spec: &ProviderTestSpec) -> Result<String, String> {
    let name = spec.key_env.as_deref().map(str::trim).unwrap_or_default();
    if !valid_env_name(name) {
        return Err("Enter the name of the environment variable that holds the key (letters, digits and _).".into());
    }
    let Some(key) = std::env::var_os(name).map(|v| v.to_string_lossy().into_owned()).filter(|v| !v.is_empty()) else {
        return Err(format!("The environment variable {name} is not set."));
    };
    let base = spec.base_url.as_deref().map(str::trim).unwrap_or_default().trim_end_matches('/');
    super::webhook::validate_webhook_url(base).map_err(|_| "Use an https base address (http only for this computer).".to_string())?;
    let model = spec.model.as_deref().map(str::trim).filter(|m| !m.is_empty()).ok_or("Enter the model name.")?;
    let anthropic = base.to_ascii_lowercase().contains("api.anthropic.com");
    let (url, header, body) = if anthropic {
        (
            format!("{base}/v1/messages"),
            format!("x-api-key: {key}\nanthropic-version: 2023-06-01\n"),
            json!({"model": model, "max_tokens": 16, "messages": [{"role": "user", "content": TEST_PROMPT}]}),
        )
    } else {
        (
            format!("{base}/chat/completions"),
            format!("Authorization: Bearer {key}\n"),
            json!({"model": model, "max_tokens": 16, "messages": [{"role": "user", "content": TEST_PROMPT}]}),
        )
    };
    // The body goes in a temp file; the key goes on stdin as a header file, so it is never in argv.
    let body_file = std::env::temp_dir().join(format!("longhaul-api-test-{}-{}.json", now_ms(), uuid::Uuid::new_v4()));
    std::fs::write(&body_file, body.to_string()).map_err(|_| "Could not prepare the test request.".to_string())?;
    let curl = which::which("curl").map(Launcher::new).map_err(|_| "curl was not found, so the API cannot be tested.".to_string());
    let outcome = async {
        let curl = curl?;
        let data = format!("@{}", body_file.to_string_lossy());
        let args: Vec<String> = [
            "--silent", "--show-error", "--max-time", "18", "--proto", "=http,https", "--request", "POST",
            "--header", "Content-Type: application/json", "--header", "@-", "--data-binary", &data, "--write-out", "\n%{http_code}", "--url", &url,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let out = run(&curl, &args, &RunOpts { input: Some(&header), timeout: Duration::from_secs(19), ..RunOpts::default() })
            .await
            .map_err(|_| "The API did not answer in time.".to_string())?;
        let (text, status) = out.stdout.rsplit_once('\n').unwrap_or((out.stdout.as_str(), ""));
        let status: u16 = status.trim().parse().unwrap_or(0);
        if out.code != Some(0) || status == 0 {
            return Err("The API could not be reached. Check the address.".to_string());
        }
        match status {
            200..=299 => {}
            401 | 403 => return Err(format!("The API refused the key in {name} (status {status}).")),
            404 => return Err("The API address or model was not found (status 404).".into()),
            429 => return Err("The API has reached a rate or usage limit (status 429).".into()),
            s => return Err(format!("The API answered with status {s}.")),
        }
        let v: Value = serde_json::from_str(text).map_err(|_| "The API answered, but not with JSON.".to_string())?;
        let reply = v
            .pointer("/choices/0/message/content")
            .or_else(|| v.pointer("/content/0/text"))
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| "The API answered, but without a reply.".to_string())?;
        Ok(reply)
    }
    .await;
    let _ = std::fs::remove_file(&body_file);
    outcome.map_err(|e| e.replace(&key, "[redacted]"))
}

/// `provider_test(spec)`. Registered in `lib.rs`.
#[tauri::command]
pub async fn provider_test(accounts: tauri::State<'_, crate::accounts::AccountsState>, spec: ProviderTestSpec) -> Result<ProviderTestResult, String> {
    let tester = ProviderTester { accounts: Some(accounts.resolver()), ..ProviderTester::default() };
    Ok(tester.test(&spec).await)
}
