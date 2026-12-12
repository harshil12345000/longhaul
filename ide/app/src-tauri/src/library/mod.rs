//! Library: what the owner's Claude Code can use, READ ONLY apart from two explicit writes.
//!
//! Public API (Tauri commands):
//! - `library_list(cwd, refresh?) -> Library`: FAST, never starts a process. Skills, commands and agents come from
//!   `<claude home>` (`skills/*/SKILL.md`, `commands/*.md`, `agents/*.md`), from `<project>/.claude/...` and from each
//!   enabled installed plugin; MCP server NAMES from the config files (status "not checked", or the status the last
//!   check found). Cached in memory and on disk (`<data dir>/library-cache.json`) under a fingerprint of every
//!   file's size and modified time, so a change shows at once and an unchanged setup is not read again.
//! - `library_check_connectors(cwd) -> Library`: the slow part, on demand. One `claude mcp list` (which starts every
//!   server to check it) under a total time budget ([`CONNECTOR_CHECK_BUDGET`]); one check at a time. The names and
//!   states are remembered (`<data dir>/library-connectors.json`, names and states only).
//! - `library_check_connector(cwd, name) -> LibraryItem`: one server, `claude mcp get <name>` (only its Status line
//!   is read; the rest, which can hold a token, is dropped).
//! - `library_set_enabled(cwd, kind, id, enabled)`, `library_new_skill(cwd, scope, name, description, body)`.
//!
//! Pure parts, tested on their own: [`scan_local`], [`parse_front_matter`], [`parse_mcp_list`], [`parse_mcp_get`],
//! [`mcp_names_from_config`].
//!
//! State: manage one [`LibraryState`] (`LibraryState::from_env_in(data_dir)` warms the owner's part on a thread).

mod edit;
mod scan;

pub use edit::{apply_toggle, deny_rule, skill_name_error};
pub use scan::{HEAD_BYTES, claude_json_path, mcp_names_from_config, parse_front_matter, scan_local};

use crate::system::paths::{claude_home, forward_slashes};
use crate::system::proc::{Launcher, RunError, output_with_timeout};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::State;
use ts_rs::TS;

/// The whole background status check (`claude mcp list` starts every server) gets at most this long.
pub const CONNECTOR_CHECK_BUDGET: Duration = Duration::from_secs(30);
/// One server (`claude mcp get`).
pub const ONE_CONNECTOR_TIMEOUT: Duration = Duration::from_secs(15);
/// Kept for callers of the old name.
pub const MCP_LIST_TIMEOUT: Duration = CONNECTOR_CHECK_BUDGET;
/// A status check younger than this is reused instead of starting every server again.
const REUSE_CHECK_MS: i64 = 60_000;
const CACHE_FILE: &str = "library-cache.json";
const CONNECTORS_FILE: &str = "library-connectors.json";
const CACHE_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LibraryKind {
    Skill,
    Command,
    Plugin,
    Agent,
    Connector,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ConnectorStatus {
    Connected,
    NeedsLogin,
    Failed,
    NotConfigured,
    /// Not checked yet: the name comes from a config file.
    Unknown,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LibraryItem {
    pub kind: LibraryKind,
    /// Unique per kind: the name, or `name@marketplace` for a plugin (its key in `enabledPlugins`).
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// `user`, `project`, `plugin` (or `claude` for connectors that only the CLI knows).
    pub scope: String,
    /// The defining file, forward slashes. None for connectors.
    pub path: Option<String>,
    /// Connectors only.
    pub status: Option<ConnectorStatus>,
    /// The plugin that ships the item, if any.
    pub source: Option<String>,
    /// On for this project (not turned off in `.claude/settings.local.json`).
    #[serde(default = "yes")]
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Library {
    pub items: Vec<LibraryItem>,
    /// True when the connector states come from a check in this run of the app.
    pub connectors_checked: bool,
    /// True when the connector list holds every server the CLI knows (a check ran, now or before), so servers that
    /// are not chosen can be held back by name.
    pub connectors_known: bool,
    /// When the shown connector states were checked, epoch milliseconds.
    #[ts(type = "number | null")]
    pub connectors_checked_ms: Option<i64>,
    /// Plain words for the UI about anything that could not be read.
    pub notes: Vec<String>,
    /// When this was scanned, epoch milliseconds.
    #[ts(type = "number")]
    pub scanned_ms: i64,
    /// How long building this answer took, milliseconds.
    pub took_ms: u32,
    /// `memory`, `disk` or `scan`: where the file part came from.
    pub cache: String,
    /// The project folder, forward slashes (None without a project).
    pub root: Option<String>,
    /// The owner's home folder, forward slashes (to show paths as `~/...`).
    pub home: String,
    /// The only file a toggle writes: the project's `.claude/settings.local.json`.
    pub settings_path: Option<String>,
}

// ------------------------------------------------------------------------------------------------ CLI output

fn classify(state: &str) -> ConnectorStatus {
    let lower = state.to_lowercase();
    if lower.contains("connected") && !lower.contains("failed") && !lower.contains("not connected") {
        ConnectorStatus::Connected
    } else if lower.contains("needs authentication") || lower.contains("needs login") || lower.contains("needs auth") {
        ConnectorStatus::NeedsLogin
    } else if lower.contains("failed") || lower.contains("not connected") {
        ConnectorStatus::Failed
    } else if lower.contains("not configured") {
        ConnectorStatus::NotConfigured
    } else {
        ConnectorStatus::Unknown
    }
}

/// Parses `claude mcp list`: `<name>: <target> - <status>`. The target is dropped.
pub fn parse_mcp_list(output: &str) -> Vec<LibraryItem> {
    let mut out = Vec::new();
    for line in output.lines().map(str::trim) {
        let Some((head, status)) = line.rsplit_once(" - ").or_else(|| line.split_once(" - ")) else { continue };
        let Some((name, _target)) = head.split_once(": ") else { continue };
        // A failure carries its reason after an em dash; keep only the reason.
        let (state, detail) = match status.split_once(" — ") {
            Some((s, d)) => (s, Some(d.trim().to_string())),
            None => (status, None),
        };
        out.push(scan::connector(name.trim(), "claude", classify(state), detail.map(|d| scan::short(&d))));
    }
    out
}

/// The state in `claude mcp get <name>` output (its `Status:` line). Nothing else of that output is kept: it can
/// hold commands, URLs, headers and environment values.
pub fn parse_mcp_get(output: &str) -> Option<ConnectorStatus> {
    output.lines().map(str::trim).find_map(|l| l.strip_prefix("Status:")).map(classify)
}

// ------------------------------------------------------------------------------------------------ caches

#[derive(Clone, Serialize, Deserialize)]
struct Part {
    fp: String,
    items: Vec<LibraryItem>,
}

#[derive(Default, Serialize, Deserialize)]
struct DiskCache {
    version: u32,
    parts: HashMap<String, Part>,
}

/// What the last check found for one project: names and states only.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Seen {
    checked_ms: i64,
    servers: Vec<(String, ConnectorStatus)>,
    /// Checked in this run of the app (not saved).
    #[serde(skip)]
    fresh: bool,
}

struct Inner {
    claude_home: PathBuf,
    launcher: Option<Launcher>,
    cache_dir: Option<PathBuf>,
    /// Scanned parts by key (`home`, `project:<path>`), with their fingerprint.
    parts: Mutex<HashMap<String, Part>>,
    disk_loaded: Mutex<bool>,
    /// MCP names from config, by key, with the stamp of the files they came from.
    mcp: Mutex<HashMap<String, (String, ServerNames)>>,
    /// `.claude.json`'s names with the stamp of the file.
    claude_json: Mutex<Option<(String, scan::ConfigNames)>>,
    seen: Mutex<HashMap<String, Seen>>,
    seen_loaded: Mutex<bool>,
    /// One CLI check at a time.
    checking: tokio::sync::Mutex<()>,
}

/// MCP server names with their scope (`user`, `project`, `plugin`).
type ServerNames = Vec<(String, &'static str)>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn now_ms() -> i64 {
    crate::system::usage::now_ms()
}

impl Inner {
    fn load_disk(&self) {
        let mut loaded = lock(&self.disk_loaded);
        if *loaded {
            return;
        }
        *loaded = true;
        let Some(dir) = &self.cache_dir else { return };
        let Ok(bytes) = std::fs::read(dir.join(CACHE_FILE)) else { return };
        let Ok(disk) = serde_json::from_slice::<DiskCache>(&bytes) else { return };
        if disk.version != CACHE_VERSION {
            return;
        }
        let mut parts = lock(&self.parts);
        for (k, v) in disk.parts {
            parts.entry(k).or_insert(v);
        }
    }

    fn save_disk(&self) {
        let Some(dir) = &self.cache_dir else { return };
        let disk = DiskCache { version: CACHE_VERSION, parts: lock(&self.parts).clone() };
        write_atomic(&dir.join(CACHE_FILE), &disk);
    }

    /// One part (home or a project): from memory or disk when the fingerprint matches, else read. Returns the items
    /// and where they came from.
    fn part(&self, key: &str, units: Vec<scan::Unit>, refresh: bool) -> (Vec<LibraryItem>, &'static str) {
        let fp = scan::stamp(&units);
        if !refresh {
            let in_memory = lock(&self.parts).get(key).filter(|p| p.fp == fp).map(|p| p.items.clone());
            if let Some(items) = in_memory {
                return (items, "memory");
            }
            let was_loaded = *lock(&self.disk_loaded);
            if !was_loaded {
                self.load_disk();
                if let Some(items) = lock(&self.parts).get(key).filter(|p| p.fp == fp).map(|p| p.items.clone()) {
                    return (items, "disk");
                }
            }
        }
        let items = scan::read_units(&units);
        lock(&self.parts).insert(key.to_string(), Part { fp, items: items.clone() });
        self.save_disk();
        (items, "scan")
    }

    fn home_part(&self, refresh: bool) -> (Vec<LibraryItem>, &'static str) {
        self.part("home", scan::plan_home(&self.claude_home), refresh)
    }

    /// `.claude.json`'s server names, parsed again only when the file changed.
    fn claude_json(&self) -> scan::ConfigNames {
        let stamp = scan::file_stamp(&claude_json_path(&self.claude_home));
        if let Some((s, names)) = lock(&self.claude_json).as_ref()
            && *s == stamp
        {
            return names.clone();
        }
        let names = scan::read_claude_json(&self.claude_home);
        *lock(&self.claude_json) = Some((stamp, names.clone()));
        names
    }

    fn mcp_names(&self, project: Option<&Path>, home_items: &[LibraryItem]) -> Vec<(String, &'static str)> {
        let plugins: Vec<(String, String, PathBuf)> = home_items
            .iter()
            .filter(|i| i.kind == LibraryKind::Plugin)
            .filter_map(|i| i.path.as_ref().map(|p| (i.id.clone(), i.name.clone(), PathBuf::from(p))))
            .collect();
        let mut stamp = scan::file_stamp(&claude_json_path(&self.claude_home));
        if let Some(p) = project {
            stamp.push('|');
            stamp.push_str(&scan::file_stamp(&p.join(".mcp.json")));
        }
        for (_, _, dir) in &plugins {
            stamp.push('|');
            stamp.push_str(&scan::file_stamp(&dir.join(".mcp.json")));
        }
        let key = project.map(forward_slashes).unwrap_or_default();
        if let Some((s, names)) = lock(&self.mcp).get(&key)
            && *s == stamp
        {
            return names.clone();
        }
        let names = scan::names_for(&self.claude_json(), project, &plugins);
        lock(&self.mcp).insert(key, (stamp, names.clone()));
        names
    }

    fn load_seen(&self) {
        let mut loaded = lock(&self.seen_loaded);
        if *loaded {
            return;
        }
        *loaded = true;
        let Some(dir) = &self.cache_dir else { return };
        let Ok(bytes) = std::fs::read(dir.join(CONNECTORS_FILE)) else { return };
        if let Ok(map) = serde_json::from_slice::<HashMap<String, Seen>>(&bytes) {
            let mut seen = lock(&self.seen);
            for (k, v) in map {
                seen.entry(k).or_insert(v);
            }
        }
    }

    fn save_seen(&self) {
        let Some(dir) = &self.cache_dir else { return };
        let map = lock(&self.seen).clone();
        write_atomic(&dir.join(CONNECTORS_FILE), &map);
    }

    /// The whole answer for a project (blocking; run off the async threads).
    fn build(&self, project: Option<&Path>, refresh: bool) -> Library {
        let started = Instant::now();
        let (home, from_home) = self.home_part(refresh);
        let (proj, from_proj) = match project {
            Some(p) => self.part(&format!("project:{}", forward_slashes(p)), scan::plan_project(p), refresh),
            None => (Vec::new(), "memory"),
        };
        let cache = if from_home == "scan" || from_proj == "scan" {
            "scan"
        } else if from_home == "disk" || from_proj == "disk" {
            "disk"
        } else {
            "memory"
        };
        let names = self.mcp_names(project, &home);
        let mut items = scan::order(home, proj);

        self.load_seen();
        let key = project.map(forward_slashes).unwrap_or_default();
        let seen = lock(&self.seen).get(&key).cloned();
        let mut connectors: Vec<LibraryItem> = Vec::new();
        let status_of = |name: &str| seen.as_ref().and_then(|s| s.servers.iter().find(|(n, _)| n == name).map(|(_, st)| *st));
        for (name, scope) in &names {
            connectors.push(scan::connector(name, scope, status_of(name).unwrap_or(ConnectorStatus::Unknown), None));
        }
        if let Some(s) = &seen {
            for (name, st) in &s.servers {
                if !connectors.iter().any(|c| c.name == *name) {
                    connectors.push(scan::connector(name, "claude", *st, None));
                }
            }
        }
        items.extend(connectors);

        let switches = edit::ProjectSwitches::read(project);
        for it in &mut items {
            if it.id.is_empty() {
                it.id = it.name.clone();
            }
            it.enabled = switches.enabled(it);
        }
        let home_dir = self.claude_home.parent().filter(|_| self.claude_home.file_name().and_then(|n| n.to_str()) == Some(".claude")).unwrap_or(&self.claude_home);
        Library {
            items,
            connectors_checked: seen.as_ref().is_some_and(|s| s.fresh),
            connectors_known: seen.is_some(),
            connectors_checked_ms: seen.as_ref().map(|s| s.checked_ms),
            notes: Vec::new(),
            scanned_ms: now_ms(),
            took_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
            cache: cache.into(),
            root: project.map(forward_slashes),
            home: forward_slashes(home_dir),
            settings_path: project.map(|p| forward_slashes(&edit::settings_local(p))),
        }
    }
}

fn write_atomic<T: Serialize>(path: &Path, value: &T) {
    let Ok(bytes) = serde_json::to_vec(value) else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// The library state: caches and the CLI used for status checks.
#[derive(Clone)]
pub struct LibraryState {
    inner: Arc<Inner>,
}

fn project_dir(cwd: Option<String>) -> Result<Option<PathBuf>, String> {
    let project = cwd.map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
    match project {
        None => Ok(None),
        Some(p) => {
            let dir = PathBuf::from(&p);
            if dir.is_dir() { Ok(Some(dir)) } else { Err("That folder does not exist.".into()) }
        }
    }
}

impl LibraryState {
    /// `launcher`: the CLI for status checks (None finds Claude Code). No disk cache.
    pub fn new(claude_home: PathBuf, launcher: Option<Launcher>) -> Self {
        Self {
            inner: Arc::new(Inner {
                claude_home,
                launcher,
                cache_dir: None,
                parts: Mutex::default(),
                disk_loaded: Mutex::new(false),
                mcp: Mutex::default(),
                claude_json: Mutex::new(None),
                seen: Mutex::default(),
                seen_loaded: Mutex::new(false),
                checking: tokio::sync::Mutex::new(()),
            }),
        }
    }

    /// Keeps the scan and the last connector check in `dir` (the app data folder), so the next start is instant.
    pub fn with_cache_dir(self, dir: PathBuf) -> Self {
        let inner = Arc::try_unwrap(self.inner).unwrap_or_else(|a| Inner {
            claude_home: a.claude_home.clone(),
            launcher: a.launcher.clone(),
            cache_dir: None,
            parts: Mutex::default(),
            disk_loaded: Mutex::new(false),
            mcp: Mutex::default(),
            claude_json: Mutex::new(None),
            seen: Mutex::default(),
            seen_loaded: Mutex::new(false),
            checking: tokio::sync::Mutex::new(()),
        });
        Self { inner: Arc::new(Inner { cache_dir: Some(dir), ..inner }) }
    }

    /// The live state without a disk cache: the real (or `LONGHAUL_CLAUDE_HOME`) home, Claude Code from PATH.
    pub fn from_env() -> Self {
        Self::new(claude_home(), None)
    }

    /// The live state with its disk cache in `data_dir`, warmed on a background thread (the owner's skills, agents
    /// and plugins are ready before the Library or the `/` menu asks).
    pub fn from_env_in(data_dir: PathBuf) -> Self {
        let state = Self::new(claude_home(), None).with_cache_dir(data_dir);
        state.warm_in_background();
        state
    }

    /// Scans (or loads from disk) the owner's part on a thread.
    pub fn warm_in_background(&self) {
        let inner = self.inner.clone();
        let _ = std::thread::Builder::new().name("library-warm".into()).spawn(move || {
            let _ = inner.home_part(false);
            let _ = inner.claude_json();
        });
    }

    /// The library for `cwd` (or user level only). Never starts a process. `refresh` reads every file again.
    pub async fn list(&self, cwd: Option<String>, refresh: bool) -> Result<Library, String> {
        let project = project_dir(cwd)?;
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || inner.build(project.as_deref(), refresh)).await.map_err(|e| format!("The library scan stopped: {e}"))
    }

    /// Checks every server's state with one `claude mcp list` under [`CONNECTOR_CHECK_BUDGET`], remembers names and
    /// states, and returns the library. One check at a time: a second caller waits and reuses a fresh result.
    pub async fn check_connectors(&self, cwd: Option<String>) -> Result<Library, String> {
        self.check_connectors_within(cwd, CONNECTOR_CHECK_BUDGET).await
    }

    /// [`Self::check_connectors`] with another budget (tests).
    pub async fn check_connectors_within(&self, cwd: Option<String>, budget: Duration) -> Result<Library, String> {
        let project = project_dir(cwd.clone())?;
        let key = project.as_deref().map(forward_slashes).unwrap_or_default();
        let asked = now_ms();
        let _one = self.inner.checking.lock().await;
        self.inner.load_seen();
        // A check that finished while this one waited, or less than a minute ago, is reused: `claude mcp list` starts
        // every server, so the Library page and the Tools popover must not each start them.
        let fresh = lock(&self.inner.seen).get(&key).is_some_and(|s| s.fresh && (s.checked_ms >= asked || asked - s.checked_ms < REUSE_CHECK_MS));
        let mut note = None;
        if !fresh {
            let launcher = match self.inner.launcher.clone() {
                Some(l) => Some(l),
                None => tokio::task::spawn_blocking(Launcher::claude).await.ok().flatten(),
            };
            match launcher {
                None => note = Some("Claude Code was not found, so the connectors were not checked.".to_string()),
                Some(l) => match output_with_timeout(&l, &["mcp".into(), "list".into()], budget, project.as_deref()).await {
                    Ok(out) if out.code == Some(0) => {
                        let servers = parse_mcp_list(&out.stdout).into_iter().filter_map(|i| i.status.map(|s| (i.name, s))).collect();
                        lock(&self.inner.seen).insert(key.clone(), Seen { checked_ms: now_ms(), servers, fresh: true });
                        self.inner.save_seen();
                    }
                    Ok(_) => note = Some("Claude Code could not list the connectors.".into()),
                    Err(RunError::Timeout(_)) => {
                        note = Some(format!("Checking the connectors took longer than {} seconds, so it was stopped. The names are shown; check one at a time.", budget.as_secs()))
                    }
                    Err(_) => note = Some("Claude Code could not start, so the connectors were not checked.".into()),
                },
            }
        }
        let mut lib = self.list(cwd, false).await?;
        lib.notes.extend(note);
        Ok(lib)
    }

    /// Checks one server with `claude mcp get <name>` and remembers its state.
    pub async fn check_connector(&self, cwd: Option<String>, name: String) -> Result<LibraryItem, String> {
        let project = project_dir(cwd.clone())?;
        let name = name.trim().to_string();
        if name.is_empty() || name.starts_with('-') || name.chars().any(char::is_control) || name.len() > 200 {
            return Err("That server name is not valid.".into());
        }
        let launcher = match self.inner.launcher.clone() {
            Some(l) => l,
            None => tokio::task::spawn_blocking(Launcher::claude).await.ok().flatten().ok_or("Claude Code was not found.")?,
        };
        let status = match output_with_timeout(&launcher, &["mcp".into(), "get".into(), name.clone()], ONE_CONNECTOR_TIMEOUT, project.as_deref()).await {
            Ok(out) => parse_mcp_get(&out.stdout).unwrap_or(if out.code == Some(0) { ConnectorStatus::Unknown } else { ConnectorStatus::Failed }),
            Err(RunError::Timeout(_)) => ConnectorStatus::Failed,
            Err(_) => return Err("Claude Code could not start, so the server was not checked.".into()),
        };
        let key = project.as_deref().map(forward_slashes).unwrap_or_default();
        {
            self.inner.load_seen();
            let mut seen = lock(&self.inner.seen);
            let s = seen.entry(key).or_default();
            match s.servers.iter_mut().find(|(n, _)| *n == name) {
                Some(e) => e.1 = status,
                None => s.servers.push((name.clone(), status)),
            }
            if s.checked_ms == 0 {
                s.checked_ms = now_ms();
            }
        }
        self.inner.save_seen();
        let lib = self.list(cwd, false).await?;
        lib.items
            .into_iter()
            .find(|i| i.kind == LibraryKind::Connector && i.name == name)
            .ok_or_else(|| "That server is not configured here.".to_string())
    }

    /// Turns an item off or on for one project (one line in its `.claude/settings.local.json`).
    pub async fn set_enabled(&self, cwd: Option<String>, kind: LibraryKind, id: String, enabled: bool) -> Result<LibraryItem, String> {
        let project = project_dir(cwd.clone())?.ok_or("Open a project first: the switch is saved in the project.")?;
        let lib = self.list(cwd.clone(), false).await?;
        if !lib.items.iter().any(|i| i.kind == kind && i.id == id) {
            return Err("That item is no longer installed.".into());
        }
        let (p, k, i) = (project.clone(), kind, id.clone());
        tokio::task::spawn_blocking(move || edit::write_toggle(&p, k, &i, enabled)).await.map_err(|e| e.to_string())??;
        self.list(cwd, false).await?.items.into_iter().find(|it| it.kind == kind && it.id == id).ok_or_else(|| "That item is no longer installed.".into())
    }

    /// Writes a new SKILL.md for the project (`scope` "project") or for every project (`scope` "user").
    pub async fn new_skill(&self, cwd: Option<String>, scope: String, name: String, description: String, body: String) -> Result<LibraryItem, String> {
        let project = project_dir(cwd.clone())?;
        let base = match scope.as_str() {
            "user" => self.inner.claude_home.clone(),
            "project" => project.ok_or("Open a project first.")?.join(".claude"),
            _ => return Err("A skill is for this project or for all your projects.".into()),
        };
        let n = name.clone();
        let file = tokio::task::spawn_blocking(move || edit::write_skill(&base, &n, &description, &body)).await.map_err(|e| e.to_string())??;
        let path = forward_slashes(&file);
        self.list(cwd, false).await?.items.into_iter().find(|i| i.kind == LibraryKind::Skill && i.path.as_deref() == Some(path.as_str())).ok_or_else(|| format!("The skill {name} was written but could not be read back."))
    }
}

#[tauri::command]
pub async fn library_list(state: State<'_, LibraryState>, cwd: Option<String>, refresh: Option<bool>) -> Result<Library, String> {
    state.list(cwd, refresh.unwrap_or(false)).await
}

#[tauri::command]
pub async fn library_check_connectors(state: State<'_, LibraryState>, cwd: Option<String>) -> Result<Library, String> {
    state.check_connectors(cwd).await
}

#[tauri::command]
pub async fn library_check_connector(state: State<'_, LibraryState>, cwd: Option<String>, name: String) -> Result<LibraryItem, String> {
    state.check_connector(cwd, name).await
}

#[tauri::command]
pub async fn library_set_enabled(state: State<'_, LibraryState>, cwd: Option<String>, kind: LibraryKind, id: String, enabled: bool) -> Result<LibraryItem, String> {
    state.set_enabled(cwd, kind, id, enabled).await
}

#[tauri::command]
pub async fn library_new_skill(
    state: State<'_, LibraryState>,
    cwd: Option<String>,
    scope: String,
    name: String,
    description: String,
    body: String,
) -> Result<LibraryItem, String> {
    state.new_skill(cwd, scope, name, description, body).await
}
