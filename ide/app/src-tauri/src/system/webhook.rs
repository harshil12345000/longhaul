//! Notification webhook: POST `{"title": ..., "text": ...}` (JSON) to the owner's URL when Longhaul
//! needs them or a run finishes, and on the settings test button. Only plain words go out: never code,
//! tool input, file names or file contents. The request goes through `curl` (shipped with Windows 10 and
//! later, macOS and most Linux) with the body on stdin and a 10 s limit, because the app has no HTTP
//! client dependency.
//!
//! - [`validate_webhook_url`]: https anywhere, http only to this machine.
//! - [`send`]: one POST.
//! - [`Notifier`]: watches chat and kernel events and sends when the owner's settings say so.

use super::paths::redact_home;
use super::proc::{Launcher, RunOpts, run};
use crate::dto::ChatEvent;
use longhaul_core::Event;
use longhaul_core::api::KernelEvent;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

const SEND_TIMEOUT: Duration = Duration::from_secs(15);
const TEXT_CHARS: usize = 300;

/// Where and when to send, read from the settings each time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebhookCfg {
    /// Empty: no webhook.
    pub url: String,
    pub needs_you: bool,
    pub run_finished: bool,
}

/// `https://...` anywhere, `http://` only to localhost or 127.0.0.1.
pub fn validate_webhook_url(url: &str) -> Result<(), String> {
    let refuse = || Err("Use an https address for the webhook (http only for this computer).".to_string());
    let u = url.trim();
    if u != url || u.is_empty() || u.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return refuse();
    }
    let lower = u.to_ascii_lowercase();
    let (secure, rest) = if let Some(r) = lower.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = lower.strip_prefix("http://") {
        (false, r)
    } else {
        return refuse();
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host_port.rsplit('@').next().unwrap_or_default();
    let host_name = host.split(':').next().unwrap_or_default();
    if host_name.is_empty() {
        return refuse();
    }
    if !secure && !matches!(host_name, "localhost" | "127.0.0.1") && !host.starts_with("[::1]") {
        return refuse();
    }
    Ok(())
}

fn cut(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    flat.chars().take(TEXT_CHARS).collect()
}

/// The settings test button's answer.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct WebhookTestResult {
    pub ok: bool,
    /// The HTTP status, when the server answered.
    pub status: Option<u16>,
    /// Plain words, when it did not work.
    pub error: Option<String>,
}

/// POSTs `{title, text}` and returns the HTTP status. `Err` only when no answer came back.
pub async fn post(url: &str, title: &str, text: &str) -> Result<u16, String> {
    validate_webhook_url(url)?;
    let curl = which::which("curl").map(Launcher::new).map_err(|_| "curl was not found, so the webhook cannot be sent.".to_string())?;
    let body = json!({"title": cut(title), "text": cut(text)}).to_string();
    let args: Vec<String> = [
        "--silent",
        "--show-error",
        "--max-time",
        "10",
        "--proto",
        "=http,https",
        "--output",
        if cfg!(windows) { "NUL" } else { "/dev/null" },
        "--write-out",
        "%{http_code}",
        "--request",
        "POST",
        "--header",
        "Content-Type: application/json",
        "--data-binary",
        "@-",
        "--url",
        url,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = run(&curl, &args, &RunOpts { input: Some(&body), timeout: SEND_TIMEOUT, ..RunOpts::default() })
        .await
        .map_err(|_| "The webhook did not answer in time.".to_string())?;
    let status: u16 = out.stdout.trim().parse().unwrap_or(0);
    if out.code == Some(0) && status > 0 {
        Ok(status)
    } else {
        let why = out.stderr.trim().lines().last().unwrap_or("no answer").trim_start_matches("curl: ").to_string();
        Err(redact_home(&format!("The webhook could not be reached: {why}")))
    }
}

/// POSTs `{title, text}` and fails unless the server answers 2xx.
pub async fn send(url: &str, title: &str, text: &str) -> Result<(), String> {
    match post(url, title, text).await? {
        200..=299 => Ok(()),
        s => Err(format!("The webhook answered with status {s}.")),
    }
}

/// The settings test button: one test message, the answer in plain words.
pub async fn test(url: &str) -> WebhookTestResult {
    match post(url, "Longhaul test", "If you can read this, Longhaul notifications reach you.").await {
        Ok(s @ 200..=299) => WebhookTestResult { ok: true, status: Some(s), error: None },
        Ok(s) => WebhookTestResult { ok: false, status: Some(s), error: Some(format!("The webhook answered with status {s}.")) },
        Err(e) => WebhookTestResult { ok: false, status: None, error: Some(e) },
    }
}

/// Reads the current webhook settings.
pub type CfgSource = Arc<dyn Fn() -> WebhookCfg + Send + Sync>;

/// Sends webhooks for chat and kernel events, per the owner's settings.
#[derive(Clone)]
pub struct Notifier {
    cfg: CfgSource,
}

impl Notifier {
    pub fn new(cfg: CfgSource) -> Self {
        Self { cfg }
    }

    fn fire(&self, wanted: impl Fn(&WebhookCfg) -> bool, title: &'static str, text: String) {
        let cfg = (self.cfg)();
        if cfg.url.is_empty() || !wanted(&cfg) {
            return;
        }
        super::proc::runtime().spawn(async move {
            if let Err(e) = send(&cfg.url, title, &text).await {
                tracing::warn!("webhook: {e}");
            }
        });
    }

    /// A chat waits for a tool approval: "needs you" (names the tool, never its input).
    pub fn observe_chat(&self, _chat_id: &str, event: &ChatEvent) {
        if let ChatEvent::PermissionRequest { tool_name, .. } = event {
            self.fire(|c| c.needs_you, "Longhaul needs you", format!("A chat is waiting for you to approve {tool_name}."));
        }
    }

    /// A run finished, or a card waits for review.
    pub fn observe_kernel(&self, event: &KernelEvent) {
        let KernelEvent::Record { record } = event else { return };
        match &record.event {
            Event::RunFinished { .. } => self.fire(|c| c.run_finished, "Longhaul run finished", "A run finished. Open Longhaul to see the result.".into()),
            Event::RunStopped { .. } => self.fire(|c| c.run_finished, "Longhaul run stopped", "A run stopped. Open Longhaul to see why.".into()),
            Event::CardCreated { .. } => self.fire(|c| c.needs_you, "Longhaul needs you", "A run has something for you to review.".into()),
            _ => {}
        }
    }
}
