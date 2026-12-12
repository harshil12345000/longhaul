//! Settings store and the three settings commands.
//!
//! Public API
//! - [`default_settings`] and [`default_keybindings`]: defaults for every field of [`Settings`].
//! - [`SettingsStore`]: `open(dir)`, `get()`, `set(patch)`, `apply(patch)` (also says whether anything
//!   changed), `reset()`. One `settings.json` in the data folder, written atomically.
//! - [`SettingsState`]: the Tauri managed state (`SettingsState::default()`), a lazily opened store in
//!   [`data_dir`]. Other modules read settings through `state.store().get()`.
//! - [`data_dir`]: `LONGHAUL_DATA_DIR` when set and not empty, else `<OS app data dir>/dev.longhaul.app`.
//! - Commands: `settings_get`, `settings_set(patch)`, `settings_reset`. After every real change they emit the
//!   Tauri event [`CHANGED_EVENT`] (`settings://changed`) with the full [`Settings`].
//!
//! Rules
//! - `set` takes a partial `Settings` as JSON and deep merges it over the current settings. Objects merge key
//!   by key, lists replace, except `keybindings` which merges by `action` (an empty `keys` unbinds).
//! - Numbers are clamped to sane ranges, enums, URLs and model names are validated, and a patch with a
//!   broken field is refused as a whole: nothing is stored and nothing is emitted.
//! - `notifications.webhook_url` (the phone ping address) is empty (off) or an http or https address of at most
//!   2048 characters with no spaces; surrounding spaces are trimmed, anything else is refused. A settings file
//!   written before the key existed loads with it off (`serde(default)` on the field, plus the defaults merge).
//! - `providers.accounts` (added provider accounts, see `crate::accounts`): labels 1 to 40 characters, unique per
//!   kind and never "Default"; `config_dir` null or exactly `<data folder>/accounts/<id>`. A patch breaking this is
//!   refused; a hand edited file keeps only the valid entries. Old files load with an empty list.
//! - A `settings.json` that does not parse (or has the wrong shape) is copied to `settings.json.bak`, replacing
//!   an older backup, and the defaults are written in its place. A valid file with missing fields is filled in
//!   from the defaults; hand edited bad values are repaired to their defaults.

mod defaults;
mod rules;

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use serde_json::Value;
use tauri::{AppHandle, Emitter, State, Webview};

use crate::browser::guard::ensure_trusted;
use crate::dto::{Keybinding, Settings};
use crate::files::atomic::write_atomic;
pub use defaults::{default_keybindings, default_settings};

/// The settings file inside the data folder.
pub const SETTINGS_FILE: &str = "settings.json";
/// The Tauri event emitted with the full [`Settings`] after every change.
pub const CHANGED_EVENT: &str = "settings://changed";
/// The identifier of the app, which names the app data folder (see `tauri.conf.json`).
const APP_IDENTIFIER: &str = crate::system::paths::NEW_APP_DIR;

/// Why a settings call failed. The commands turn it into a plain string for the UI.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// The patch is not a JSON object, has the wrong types, or breaks a rule.
    #[error("{0}")]
    Invalid(String),
    /// The file could not be written.
    #[error("could not save settings: {0}")]
    Io(#[from] std::io::Error),
}

/// Pick the data folder: a non empty override wins over the fallback.
pub fn resolve_data_dir(env_override: Option<&OsStr>, fallback: &Path) -> PathBuf {
    match env_override {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => fallback.to_path_buf(),
    }
}

/// The folder for settings and every other piece of app state: `LONGHAUL_DATA_DIR`, else the app data dir.
pub fn data_dir() -> PathBuf {
    let fallback = dirs::data_dir().unwrap_or_else(std::env::temp_dir).join(APP_IDENTIFIER);
    resolve_data_dir(std::env::var_os("LONGHAUL_DATA_DIR").as_deref(), &fallback)
}

// ------------------------------------------------------------------------------------------------
// Merging
// ------------------------------------------------------------------------------------------------

/// Deep merge: objects merge key by key, everything else (numbers, strings, lists) is replaced.
fn deep_merge(base: &mut Value, patch: Value) {
    match (base, patch) {
        (Value::Object(base), Value::Object(patch)) => {
            for (key, value) in patch {
                match base.get_mut(&key) {
                    Some(slot) => deep_merge(slot, value),
                    None => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (slot, value) => *slot = value,
    }
}

/// Merge keybinding rows by action: a row in `patch` replaces the row of the same action, new actions are
/// appended. Rows must be `{ action, keys }` with a non empty action and short keys.
fn merge_keybindings(base: &mut Vec<Keybinding>, patch: Value) -> Result<(), SettingsError> {
    let rows: Vec<Keybinding> = serde_json::from_value(patch)
        .map_err(|e| SettingsError::Invalid(format!("keybindings must be a list of {{ action, keys }}: {e}")))?;
    for row in rows {
        let action = row.action.trim().to_string();
        let keys = row.keys.trim().to_string();
        if action.is_empty() || action.chars().count() > 80 || action.chars().any(char::is_control) {
            return Err(SettingsError::Invalid("keybindings: every row needs a short action name".into()));
        }
        if keys.chars().count() > 64 || keys.chars().any(char::is_control) {
            return Err(SettingsError::Invalid(format!("keybindings: the keys for {action} are not valid")));
        }
        match base.iter_mut().find(|k| k.action == action) {
            Some(existing) => existing.keys = keys,
            None => base.push(Keybinding { action, keys }),
        }
    }
    Ok(())
}

/// Turn a JSON document (a complete or partial settings file) into typed, tidied settings on top of
/// `base`. `strict` refuses broken fields; otherwise they are repaired to their defaults.
fn build(base: &Settings, mut patch: Value, strict: bool, accounts_root: Option<&Path>) -> Result<Settings, SettingsError> {
    let Some(patch_obj) = patch.as_object_mut() else {
        return Err(SettingsError::Invalid("settings must be a JSON object".into()));
    };
    // Keybindings merge by action, not by position, so they take their own path.
    let keybinding_patch = patch_obj.remove("keybindings");

    let mut doc = serde_json::to_value(base).map_err(|e| SettingsError::Invalid(e.to_string()))?;
    doc["keybindings"] = Value::Array(Vec::new());
    deep_merge(&mut doc, patch);
    rules::clamp_numbers(&mut doc);
    let mut settings: Settings = serde_json::from_value(doc)
        .map_err(|e| SettingsError::Invalid(format!("these settings are not valid: {e}")))?;

    settings.keybindings = base.keybindings.clone();
    if let Some(rows) = keybinding_patch {
        match merge_keybindings(&mut settings.keybindings, rows) {
            Ok(()) => {}
            Err(e) if strict => return Err(e),
            // A hand edited file with one bad row keeps the rest of its settings.
            Err(e) => tracing::warn!("settings: ignoring bad keybindings: {e}"),
        }
    }

    rules::normalize(&mut settings);
    if strict {
        let mut problems = rules::problems(&settings);
        problems.extend(rules::account_problems(&settings, accounts_root));
        if !problems.is_empty() {
            return Err(SettingsError::Invalid(rules::describe(&problems)));
        }
    } else {
        rules::repair(&mut settings);
        rules::repair_accounts(&mut settings, accounts_root);
    }
    Ok(settings)
}

// ------------------------------------------------------------------------------------------------
// The store
// ------------------------------------------------------------------------------------------------

/// The settings of the app, backed by one JSON file. Cheap to share behind an `Arc`; every method takes
/// `&self`. All changes serialize on one lock, so concurrent patches never lose each other's keys.
pub struct SettingsStore {
    path: PathBuf,
    current: Mutex<Settings>,
}

impl SettingsStore {
    /// Open the store in `dir` (the data folder). Reading never creates a file: the file appears with the
    /// first change, or at once when an unreadable file had to be replaced.
    pub fn open(dir: impl Into<PathBuf>) -> Self {
        let path = dir.into().join(SETTINGS_FILE);
        let current = Self::load(&path);
        Self { path, current: Mutex::new(current) }
    }

    fn load(path: &Path) -> Settings {
        let defaults = default_settings();
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return defaults,
            Err(e) => {
                tracing::warn!("settings: cannot read {}: {e}", path.display());
                return defaults;
            }
        };
        let parsed = serde_json::from_str::<Value>(&text)
            .map_err(|e| SettingsError::Invalid(e.to_string()))
            .and_then(|doc| build(&defaults, doc, false, Some(&accounts_root(path))));
        match parsed {
            Ok(settings) => settings,
            Err(e) => {
                tracing::warn!("settings: {} is unreadable ({e}); keeping a backup and using defaults", path.display());
                let bak = path.with_file_name(format!("{SETTINGS_FILE}.bak"));
                // One backup only: a newer broken file replaces an older one.
                let _ = write_atomic(&bak, text.as_bytes());
                if let Err(e) = Self::write(path, &defaults) {
                    tracing::warn!("settings: cannot write defaults: {e}");
                }
                defaults
            }
        }
    }

    fn write(path: &Path, settings: &Settings) -> Result<(), SettingsError> {
        let mut text = serde_json::to_string_pretty(settings).map_err(|e| SettingsError::Invalid(e.to_string()))?;
        text.push('\n');
        write_atomic(path, text.as_bytes())?;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Settings> {
        // A panic while holding the lock cannot leave the settings half written (they are replaced in
        // one assignment), so a poisoned lock is safe to keep using.
        self.current.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The full file path, for the About panel.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The current settings.
    pub fn get(&self) -> Settings {
        self.lock().clone()
    }

    /// Merge `patch` into the settings and save. Returns the full new settings, or an error with nothing changed.
    pub fn set(&self, patch: Value) -> Result<Settings, SettingsError> {
        self.apply(patch).map(|(settings, _)| settings)
    }

    /// Like [`set`](Self::set), and also says whether anything actually changed. A patch that changes
    /// nothing writes nothing, so the caller emits no event for it.
    pub fn apply(&self, patch: Value) -> Result<(Settings, bool), SettingsError> {
        let mut current = self.lock();
        let next = build(&current, patch, true, Some(&accounts_root(&self.path)))?;
        if same(&current, &next) {
            return Ok((current.clone(), false));
        }
        Self::write(&self.path, &next)?;
        *current = next.clone();
        Ok((next, true))
    }

    /// Back to the defaults, saved.
    pub fn reset(&self) -> Result<Settings, SettingsError> {
        let mut current = self.lock();
        let defaults = default_settings();
        Self::write(&self.path, &defaults)?;
        *current = defaults.clone();
        Ok(defaults)
    }
}

/// `<data folder>/accounts`: the only place an added provider account may keep its CLI folder.
fn accounts_root(settings_file: &Path) -> PathBuf {
    settings_file.parent().unwrap_or(Path::new(".")).join(crate::accounts::ACCOUNTS_DIR)
}

fn same(a: &Settings, b: &Settings) -> bool {
    match (serde_json::to_value(a), serde_json::to_value(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Managed Tauri state. `SettingsState::default()` opens the store in [`data_dir`] on first use.
#[derive(Clone, Default)]
pub struct SettingsState {
    dir: Option<PathBuf>,
    store: Arc<OnceLock<SettingsStore>>,
}

impl SettingsState {
    /// State that keeps its file in `dir` (tests, or a caller that already knows the data folder).
    pub fn with_dir(dir: impl Into<PathBuf>) -> Self {
        Self { dir: Some(dir.into()), store: Arc::default() }
    }

    /// The store, opened on first use.
    pub fn store(&self) -> &SettingsStore {
        self.store.get_or_init(|| SettingsStore::open(self.dir.clone().unwrap_or_else(data_dir)))
    }
}

// ------------------------------------------------------------------------------------------------
// Commands
// ------------------------------------------------------------------------------------------------

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(|e| format!("settings task failed: {e}"))
}

/// `settings_get() -> Settings`
#[tauri::command]
pub async fn settings_get(webview: Webview, state: State<'_, SettingsState>) -> Result<Settings, String> {
    ensure_trusted(&webview)?;
    let state = state.inner().clone();
    blocking(move || state.store().get()).await
}

/// `settings_set(patch) -> Settings`: merge a partial `Settings`, save, emit `settings://changed`.
#[tauri::command]
pub async fn settings_set(
    webview: Webview,
    app: AppHandle,
    state: State<'_, SettingsState>,
    patch: Value,
) -> Result<Settings, String> {
    ensure_trusted(&webview)?;
    let state = state.inner().clone();
    let (settings, changed) = blocking(move || state.store().apply(patch)).await?.map_err(|e| e.to_string())?;
    if changed {
        emit_changed(&app, &settings);
    }
    Ok(settings)
}

/// `settings_reset() -> Settings`: back to the defaults, saved, emitted.
#[tauri::command]
pub async fn settings_reset(webview: Webview, app: AppHandle, state: State<'_, SettingsState>) -> Result<Settings, String> {
    ensure_trusted(&webview)?;
    let state = state.inner().clone();
    let settings = blocking(move || state.store().reset()).await?.map_err(|e| e.to_string())?;
    emit_changed(&app, &settings);
    Ok(settings)
}

fn emit_changed(app: &AppHandle, settings: &Settings) {
    if let Err(e) = app.emit(CHANGED_EVENT, settings) {
        tracing::warn!("settings: could not emit {CHANGED_EVENT}: {e}");
    }
}
