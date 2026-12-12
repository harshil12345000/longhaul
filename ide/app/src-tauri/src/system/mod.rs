//! System: app facts, provider detection, keep awake, notifications, dialogs, links and usage (unit P7.5).
//!
//! Public API (Tauri commands, names and arguments match `app/src/lib/ipc/api.ts`):
//! - `app_info() -> AppInfo` (version, OS, WebView2 version, private memory and CPU of the whole process
//!   tree, uptime, data dir)
//! - `providers_detect() -> Vec<ProviderInfo>` (claude and codex, `--version` with a 3 s timeout, signed in
//!   from the presence of the credentials file only)
//! - `keep_awake_set(on: bool)`
//! - `notify(title: String, body: String, target: Option<NotificationTarget>)` (a click on the toast while it
//!   is on screen shows the window and emits `app://notification-click` with `{ kind: "job" | "chat", id }`,
//!   see `lib.rs`; Windows reports no click once the toast is in the Action Center)
//! - `pick_folder() -> Option<String>`
//! - `open_external(url: String)` (http, https and mailto only)
//! - `reveal_path(path: String)`
//! - `usage_get() -> Vec<QuotaSample>` (newest sample per provider and window, Observed or Estimated)
//! - `provider_test(spec: ProviderTestSpec) -> ProviderTestResult` (see [`provider_test`])
//! - `notify_webhook_test(url: String) -> WebhookTestResult` (the live webhooks are sent by [`webhook::Notifier`])
//!
//! State: manage one [`SystemState`] (`SystemState::new(paths::data_dir(app_data_dir), usage)`), share the
//! same `Arc<UsageStore>` with `ChatManager` and `KernelBridge`. Needs the opener, dialog and notification
//! plugins. Helpers for other modules: [`paths`] (owner data locations and the LONGHAUL_* overrides),
//! [`proc`] (wrapped child processes), [`usage`].

pub mod keep_awake;
pub mod paths;
pub mod proc;
pub mod procinfo;
pub mod provider_test;
pub mod providers;
pub mod usage;
pub mod webhook;

use crate::dto::{AppInfo, ProviderInfo};
use keep_awake::KeepAwake;
use procinfo::ProcessMonitor;
use longhaul_core::QuotaSample;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{AppHandle, State};
use usage::UsageStore;

/// Shared state for the system commands.
pub struct SystemState {
    started: Instant,
    data_dir: PathBuf,
    monitor: Arc<Mutex<ProcessMonitor>>,
    keep_awake: KeepAwake,
    /// The owner's own switch (`keep_awake_set`) and the jobs' hold: the machine stays awake while either is on.
    awake_by: Mutex<(bool, bool)>,
    /// What a click on a shown notification opens.
    pub notify_targets: NotifyTargets,
    usage: Arc<UsageStore>,
}

impl SystemState {
    /// `data_dir` is already resolved (see [`paths::data_dir`]). Created when the app starts, so uptime
    /// counts from there.
    pub fn new(data_dir: PathBuf, usage: Arc<UsageStore>) -> Self {
        Self {
            started: Instant::now(),
            data_dir,
            monitor: Arc::new(Mutex::new(ProcessMonitor::new(std::process::id()))),
            keep_awake: KeepAwake::new(),
            awake_by: Mutex::new((false, false)),
            notify_targets: NotifyTargets::default(),
            usage,
        }
    }

    /// The app data directory every module writes under.
    pub fn data_dir(&self) -> &std::path::Path {
        &self.data_dir
    }

    /// The shared usage store.
    pub fn usage(&self) -> &Arc<UsageStore> {
        &self.usage
    }

    /// App facts. Samples the process tree on a blocking thread.
    pub async fn app_info(&self) -> AppInfo {
        let monitor = self.monitor.clone();
        let sample = tokio::task::spawn_blocking(move || monitor.lock().unwrap_or_else(|p| p.into_inner()).sample()).await.ok();
        let webview_version = tokio::task::spawn_blocking(|| tauri::webview_version().ok()).await.ok().flatten();
        AppInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            os: sysinfo::System::long_os_version().unwrap_or_else(|| std::env::consts::OS.to_string()),
            webview_version,
            memory_mb: sample.as_ref().map_or(0.0, |s| round1(s.memory_mb)),
            cpu_percent: sample.as_ref().map_or(0.0, |s| round1(s.cpu_percent)),
            uptime_s: self.started.elapsed().as_secs(),
            data_dir: paths::forward_slashes(&self.data_dir),
        }
    }

    /// The owner's keep awake switch on or off. A running job's hold ([`SystemState::keep_awake_for_jobs`]) stays.
    pub fn keep_awake(&self, on: bool) -> Result<(), String> {
        let mut by = self.awake_by.lock().unwrap_or_else(|p| p.into_inner());
        by.0 = on;
        self.keep_awake.set(by.0 || by.1)
    }

    /// The jobs' hold: on from a job's start until the last job ends. The owner's switch stays.
    pub fn keep_awake_for_jobs(&self, on: bool) -> Result<(), String> {
        let mut by = self.awake_by.lock().unwrap_or_else(|p| p.into_inner());
        by.1 = on;
        self.keep_awake.set(by.0 || by.1)
    }

    /// True while the machine is held awake.
    pub fn keep_awake_on(&self) -> bool {
        self.keep_awake.is_on()
    }
}

/// The Tauri event sent when the owner clicks a notification that has a target. Payload: [`NotificationTarget`].
pub const NOTIFICATION_CLICK_EVENT: &str = "app://notification-click";

/// What a notification is about, so a click can open it: `{ kind: "job" | "chat", id }`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct NotificationTarget {
    /// `job` or `chat`.
    pub kind: String,
    pub id: String,
}

impl NotificationTarget {
    /// Trimmed, with the id cut to 200 characters; `None` for another kind or an empty id.
    pub fn cleaned(&self) -> Option<NotificationTarget> {
        let kind = self.kind.trim();
        let id: String = self.id.trim().chars().take(200).collect();
        (matches!(kind, "job" | "chat") && !id.is_empty()).then(|| NotificationTarget { kind: kind.into(), id })
    }
}

/// Notification id to the chat or job it is about, so a click can open it. Bounded.
#[derive(Default)]
pub struct NotifyTargets {
    next: std::sync::atomic::AtomicI32,
    map: Mutex<std::collections::VecDeque<(i32, NotificationTarget)>>,
}

impl NotifyTargets {
    const KEEP: usize = 100;

    /// Stores `target` and returns the notification id to show it with.
    pub fn remember(&self, target: NotificationTarget) -> i32 {
        let id = self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst).wrapping_add(1).max(1);
        let mut map = self.map.lock().unwrap_or_else(|p| p.into_inner());
        if map.len() == Self::KEEP {
            map.pop_front();
        }
        map.push_back((id, target));
        id
    }

    /// The target of notification `id`, if it is still known.
    pub fn target(&self, id: i32) -> Option<NotificationTarget> {
        self.map.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|(i, _)| *i == id).map(|(_, t)| t.clone())
    }
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Accepts only `http://host...`, `https://host...` and `mailto:...`. Returns the trimmed URL.
pub fn validate_external_url(url: &str) -> Result<String, String> {
    let u = url.trim();
    let refuse = || Err("Only web links (http, https) and email links can be opened.".to_string());
    if u.is_empty() || u.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return refuse();
    }
    let Some((scheme, rest)) = u.split_once(':') else { return refuse() };
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => {
            let Some(after) = rest.strip_prefix("//") else { return refuse() };
            let host = after.split(['/', '?', '#']).next().unwrap_or_default();
            let host = host.rsplit('@').next().unwrap_or_default();
            if host.is_empty() || host.starts_with(':') {
                return refuse();
            }
            Ok(u.to_string())
        }
        "mailto" if !rest.is_empty() => Ok(u.to_string()),
        _ => refuse(),
    }
}

// ------------------------------------------------------------------------------------------------
// Tauri commands
// ------------------------------------------------------------------------------------------------

#[tauri::command]
pub async fn app_info(state: State<'_, SystemState>) -> Result<AppInfo, String> {
    Ok(state.app_info().await)
}

#[tauri::command]
pub async fn providers_detect() -> Result<Vec<ProviderInfo>, String> {
    Ok(providers::detect_all().await)
}

#[tauri::command]
pub async fn keep_awake_set(state: State<'_, SystemState>, on: bool) -> Result<(), String> {
    state.keep_awake(on)
}

#[tauri::command]
pub async fn notify(app: AppHandle, state: State<'_, SystemState>, title: String, body: String, target: Option<NotificationTarget>) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    let title: String = title.trim().chars().take(120).collect();
    if title.is_empty() {
        return Err("A notification needs a title.".into());
    }
    let body: String = body.trim().chars().take(400).collect();
    let mut builder = app.notification().builder().title(title).body(body);
    if let Some(t) = target.as_ref().and_then(NotificationTarget::cleaned) {
        builder = builder.id(state.notify_targets.remember(t));
    }
    builder.show().map_err(|e| paths::redact_home(&format!("Could not show the notification: {e}")))
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |picked| {
        let _ = tx.send(picked);
    });
    let picked = rx.await.map_err(|_| "The folder picker closed unexpectedly.".to_string())?;
    match picked {
        None => Ok(None),
        Some(p) => p.into_path().map(|p| Some(p.to_string_lossy().into_owned())).map_err(|_| "That location is not a folder on this computer.".into()),
    }
}

#[tauri::command]
pub async fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let url = validate_external_url(&url)?;
    app.opener().open_url(url, None::<&str>).map_err(|_| "Could not open that link.".into())
}

#[tauri::command]
pub async fn reveal_path(app: AppHandle, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let p = PathBuf::from(path.trim());
    if path.trim().is_empty() || !p.exists() {
        return Err("That file or folder does not exist anymore.".into());
    }
    app.opener().reveal_item_in_dir(&p).map_err(|_| "Could not show that location.".into())
}

#[tauri::command]
pub async fn usage_get(state: State<'_, SystemState>) -> Result<Vec<QuotaSample>, String> {
    Ok(state.usage.snapshot())
}

/// Sends a test message to `url` (the settings test button). The URL is not stored here.
#[tauri::command]
pub async fn notify_webhook_test(url: String) -> Result<webhook::WebhookTestResult, String> {
    Ok(webhook::test(&url).await)
}
