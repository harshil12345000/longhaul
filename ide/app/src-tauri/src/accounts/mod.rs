//! Provider accounts: several sign ins of the same CLI (Claude "work" and "personal", two Codex accounts) and
//! one account per chat.
//!
//! How it works (checked in the official docs and on the installed CLIs):
//! Claude Code keeps its login, settings and sessions in the folder named by `CLAUDE_CONFIG_DIR` (default
//! `~/.claude`), Codex in `CODEX_HOME` (default `~/.codex`). An account is therefore a label plus a folder:
//! `<app data>/accounts/<id>/`. The CLI's own default login is the synthesized "Default" account
//! ([`CLAUDE_DEFAULT`], [`CODEX_DEFAULT`]) and is never stored.
//!
//! Safety: the app never reads, copies or logs a credential file. "Signed in" comes from asking the CLI
//! (`claude auth status --json`, `codex login status`) with the folder set, else from whether the
//! credentials file EXISTS. The only environment value set or shown is the folder path. A folder is deleted
//! only on an explicit confirm and only when it is exactly `<app data>/accounts/<id>`.
//!
//! Public API (Tauri commands, names and arguments match `app/src/lib/ipc/api.ts`):
//! - `accounts_list() -> Vec<ProviderAccount>` (default logins first, then the stored accounts)
//! - `account_add(kind, label) -> ProviderAccount`, `account_rename(id, label)`, `account_remove(id, confirm)`
//! - `account_status(id) -> AccountStatus`
//! - `account_login(args: { id, cols, rows }, on_data, on_exit) -> TermInfo` (a terminal running the CLI's login)
//! - `accounts_usage() -> Vec<AccountUsage>` (usage limit samples per account, from chat processes)
//!
//! Library API: [`AccountsCore`] (pure of Tauri, used by the tests), [`AccountsState`] (managed state),
//! [`ResolvedAccount`] (what a chat or a provider test needs to start a child), [`copy_transcript`].

use crate::dto::{AccountEntry, AccountStatus, AccountUsage, ChatEvent, ProviderAccount, TermExit, TermInfo, TermOpts};
use crate::settings::{SettingsState, SettingsStore};
use crate::system::paths::{claude_home, codex_home, forward_slashes, redact_home};
use crate::system::proc::{Launcher, RunError, RunOpts, run};
use crate::system::usage::now_ms;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The id of Claude Code's default login.
pub const CLAUDE_DEFAULT: &str = "claude-default";
/// The id of Codex's default login.
pub const CODEX_DEFAULT: &str = "codex-default";
/// The folder under the app data folder that holds every added account.
pub const ACCOUNTS_DIR: &str = "accounts";
/// Longest label, in characters.
pub const LABEL_MAX: usize = 40;
/// How long `account_status` waits for the CLI.
pub const STATUS_TIMEOUT: Duration = Duration::from_secs(8);
/// Variables that win over a stored login (Claude Code docs, "Authentication precedence"). They are
/// removed from the child of a non default Claude account, so the account's own sign in is used.
pub const CLAUDE_OVERRIDES: [&str; 3] = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN"];

/// Which CLI an account belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AccountKind {
    Claude,
    Codex,
}

impl AccountKind {
    /// `claude` or `codex`.
    pub fn parse(kind: &str) -> Option<Self> {
        match kind.trim() {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    /// The product name for messages.
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// The environment variable that names the CLI's config folder.
    pub fn env_var(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_CONFIG_DIR",
            Self::Codex => "CODEX_HOME",
        }
    }

    /// The id of this CLI's default login.
    pub fn default_id(self) -> &'static str {
        match self {
            Self::Claude => CLAUDE_DEFAULT,
            Self::Codex => CODEX_DEFAULT,
        }
    }

    /// The credentials file whose EXISTENCE means signed in (never opened).
    fn credentials_file(self) -> &'static str {
        match self {
            Self::Claude => ".credentials.json",
            Self::Codex => "auth.json",
        }
    }

    /// The CLI's own status command (verified: `claude auth status --json` 2.1.334, `codex login status` 0.167.0).
    pub fn status_args(self) -> Vec<String> {
        let args: &[&str] = match self {
            Self::Claude => &["auth", "status", "--json"],
            Self::Codex => &["login", "status"],
        };
        args.iter().map(|s| s.to_string()).collect()
    }

    /// The sign in command the user runs (and the login terminal types).
    pub fn login_command(self) -> &'static str {
        match self {
            Self::Claude => "claude auth login",
            Self::Codex => "codex login",
        }
    }
}

/// Everything that can go wrong with an account. The text is shown to the owner.
#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("{0}")]
    Invalid(String),
    #[error("That account is no longer set up. Pick another one.")]
    NotFound,
    #[error("{0}")]
    Io(String),
}

impl AccountError {
    pub fn for_ui(&self) -> String {
        redact_home(&self.to_string())
    }
}

/// What a child process needs to run on an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedAccount {
    pub id: String,
    pub kind: AccountKind,
    pub label: String,
    /// None: the CLI's default login.
    pub config_dir: Option<PathBuf>,
}

impl ResolvedAccount {
    /// The default login of `kind`.
    pub fn default_of(kind: AccountKind) -> Self {
        Self { id: kind.default_id().into(), kind, label: "Default".into(), config_dir: None }
    }

    pub fn is_default(&self) -> bool {
        self.config_dir.is_none()
    }

    /// Variables to set on the child: only the config folder, and only for a non default account.
    pub fn env(&self) -> Vec<(String, String)> {
        match &self.config_dir {
            Some(dir) => vec![(self.kind.env_var().to_string(), dir.to_string_lossy().into_owned())],
            None => Vec::new(),
        }
    }

    /// Variables to remove from the child, so they cannot replace the account's own login.
    pub fn removes(&self) -> Vec<&'static str> {
        match (self.kind, &self.config_dir) {
            (AccountKind::Claude, Some(_)) => CLAUDE_OVERRIDES.to_vec(),
            _ => Vec::new(),
        }
    }

    /// The folder this account's CLI reads (its own, or `default_home` for the default login).
    pub fn home(&self, default_home: &Path) -> PathBuf {
        self.config_dir.clone().unwrap_or_else(|| default_home.to_path_buf())
    }

    /// `Claude · work` for messages and pills.
    pub fn display(&self) -> String {
        let p = match self.kind {
            AccountKind::Claude => "Claude",
            AccountKind::Codex => "Codex",
        };
        format!("{p} · {}", self.label)
    }
}

/// Resolves an account id for a chat or a provider test. Errors are plain words.
pub type AccountResolver = Arc<dyn Fn(&str) -> Result<ResolvedAccount, String> + Send + Sync>;

// ------------------------------------------------------------------------------------------------
// Validation (shared with the settings rules)
// ------------------------------------------------------------------------------------------------

/// A valid account id: 1 to 64 of `a-z 0-9 -`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// A valid label after trimming: 1 to 40 characters, one line, and not "Default" (the CLI's own login).
pub fn label_problem(label: &str) -> Option<&'static str> {
    let l = label.trim();
    let n = l.chars().count();
    if n == 0 {
        Some("Give the account a name.")
    } else if n > LABEL_MAX {
        Some("Use a name of at most 40 characters.")
    } else if l.chars().any(char::is_control) {
        Some("Use a name on one line.")
    } else if l.eq_ignore_ascii_case("default") {
        Some("\"Default\" is the name of the sign in the app already uses. Pick another name.")
    } else {
        None
    }
}

fn same_component(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    if cfg!(windows) { a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) } else { a == b }
}

/// True when `dir` is exactly `<root>/<id>` (compared component by component, no `..` or `.` anywhere).
/// This is the only kind of folder the app ever creates for, points a CLI at, or deletes for an account.
pub fn is_account_dir(root: &Path, id: &str, dir: &Path) -> bool {
    if !valid_id(id) || !dir.is_absolute() {
        return false;
    }
    let plain = |p: &Path| p.components().all(|c| !matches!(c, Component::ParentDir | Component::CurDir));
    if !plain(dir) || !plain(root) {
        return false;
    }
    let d: Vec<_> = dir.components().collect();
    let r: Vec<_> = root.components().collect();
    d.len() == r.len() + 1
        && d.iter().zip(&r).all(|(a, b)| same_component(a.as_os_str(), b.as_os_str()))
        && same_component(d[r.len()].as_os_str(), std::ffi::OsStr::new(id))
}

/// Problems with a list of stored accounts (empty when fine). `root` is `<app data>/accounts`.
pub fn entries_problems(entries: &[AccountEntry], root: Option<&Path>) -> Vec<String> {
    let mut out = Vec::new();
    let mut ids = std::collections::HashSet::new();
    let mut labels = std::collections::HashSet::new();
    for e in entries {
        if !valid_id(&e.id) || e.id == CLAUDE_DEFAULT || e.id == CODEX_DEFAULT {
            out.push(format!("account id \"{}\" is not valid", e.id));
        } else if !ids.insert(e.id.clone()) {
            out.push(format!("account id \"{}\" is used twice", e.id));
        }
        let Some(kind) = AccountKind::parse(&e.kind) else {
            out.push(format!("account \"{}\" must be claude or codex", e.id));
            continue;
        };
        if let Some(why) = label_problem(&e.label) {
            out.push(format!("account \"{}\": {why}", e.id));
        } else if !labels.insert((kind, e.label.trim().to_lowercase())) {
            out.push(format!("two {} accounts are called \"{}\"; names must be different", kind.name(), e.label.trim()));
        }
        if let (Some(dir), Some(root)) = (&e.config_dir, root)
            && !is_account_dir(root, &e.id, Path::new(dir))
        {
            out.push(format!("account \"{}\" must keep its folder inside the app's accounts folder", e.id));
        }
    }
    out
}

/// The entries that pass on their own (used to repair a hand edited settings file): invalid ones and
/// later duplicates are dropped.
pub fn keep_valid(entries: &[AccountEntry], root: Option<&Path>) -> Vec<AccountEntry> {
    let mut kept: Vec<AccountEntry> = Vec::new();
    for e in entries {
        let mut trial = kept.clone();
        trial.push(e.clone());
        if entries_problems(&trial, root).is_empty() {
            kept = trial;
        }
    }
    kept
}

// ------------------------------------------------------------------------------------------------
// Transcript copy (Continue on another account)
// ------------------------------------------------------------------------------------------------

fn valid_session(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Finds `<home>/projects/<project>/<session>.jsonl`.
pub fn find_transcript(home: &Path, session_id: &str) -> Option<PathBuf> {
    if !valid_session(session_id) {
        return None;
    }
    let name = format!("{session_id}.jsonl");
    std::fs::read_dir(home.join("projects")).ok()?.filter_map(Result::ok).map(|e| e.path().join(&name)).find(|p| p.is_file())
}

fn copy_tree(from: &Path, to: &Path, budget: &mut usize) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target, budget)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// COPIES one session's transcript from one account's folder to another's, under the same project folder
/// name, so `--resume <session>` on the other account finds it. The source is only read. The session's
/// side folder (subagent transcripts, large tool results), when present, is copied too (at most 2000
/// entries). Returns the new transcript path.
pub fn copy_transcript(from_home: &Path, to_home: &Path, session_id: &str) -> Result<PathBuf, AccountError> {
    if !valid_session(session_id) {
        return Err(AccountError::Invalid("That session id is not valid.".into()));
    }
    let source = find_transcript(from_home, session_id)
        .ok_or_else(|| AccountError::Invalid("This conversation was not found on this computer, so it cannot move.".into()))?;
    let project = source.parent().and_then(Path::file_name).ok_or_else(|| AccountError::Io("The conversation has no project folder.".into()))?;
    let dest_dir = to_home.join("projects").join(project);
    let io = |e: std::io::Error| AccountError::Io(format!("Could not copy the conversation: {e}"));
    std::fs::create_dir_all(&dest_dir).map_err(io)?;
    let dest = dest_dir.join(format!("{session_id}.jsonl"));
    let tmp = dest_dir.join(format!("{session_id}.jsonl.longhaul-copy"));
    std::fs::copy(&source, &tmp).map_err(io)?;
    if dest.exists() {
        std::fs::remove_file(&dest).map_err(io)?;
    }
    std::fs::rename(&tmp, &dest).map_err(io)?;
    let side = source.with_extension("");
    if side.is_dir() {
        let mut budget = 2000;
        copy_tree(&side, &dest_dir.join(session_id), &mut budget).map_err(io)?;
    }
    Ok(dest)
}

// ------------------------------------------------------------------------------------------------
// Usage per account
// ------------------------------------------------------------------------------------------------

/// Newest usage limit sample per (account, window), fed by chat `RateLimit` events.
#[derive(Debug, Default)]
pub struct AccountUsageStore {
    latest: Mutex<HashMap<(String, String), AccountUsage>>,
}

impl AccountUsageStore {
    /// Records `event` when it is a `RateLimit`.
    pub fn observe(&self, account_id: &str, event: &ChatEvent) {
        if let ChatEvent::RateLimit { status, window, utilization, resets_at } = event {
            let window = window.clone().unwrap_or_else(|| "unknown".into());
            let sample = AccountUsage { account_id: account_id.into(), window: window.clone(), status: status.clone(), utilization: *utilization, resets_at: *resets_at, at: now_ms() };
            self.latest.lock().unwrap_or_else(|p| p.into_inner()).insert((account_id.into(), window), sample);
        }
    }

    /// Every sample, sorted by account then window.
    pub fn snapshot(&self) -> Vec<AccountUsage> {
        let mut out: Vec<AccountUsage> = self.latest.lock().unwrap_or_else(|p| p.into_inner()).values().cloned().collect();
        out.sort_by(|a, b| a.account_id.cmp(&b.account_id).then_with(|| a.window.cmp(&b.window)));
        out
    }
}

// ------------------------------------------------------------------------------------------------
// The core
// ------------------------------------------------------------------------------------------------

/// Account operations over a settings store. No Tauri types, so tests drive it directly.
#[derive(Clone, Debug)]
pub struct AccountsCore {
    /// The app data folder; accounts live in `<data_dir>/accounts/<id>`.
    pub data_dir: PathBuf,
    /// Overrides for where the CLIs are (tests use fakes). None: find them on PATH.
    pub claude: Option<Launcher>,
    pub codex: Option<Launcher>,
    /// The default logins' folders (for the quick signed in check and transcript copies).
    pub claude_home: PathBuf,
    pub codex_home: PathBuf,
    pub status_timeout: Duration,
    /// The signed in email per account id, as the CLI last said it. In memory only: never stored, logged or sent.
    pub emails: EmailCache,
}

/// Account id to the email its CLI reported (see [`AccountsCore::emails`]).
pub type EmailCache = Arc<Mutex<HashMap<String, String>>>;

/// The email in `claude auth status --json` output: only the `email` field of the JSON object, and only when
/// it looks like one address. Anything else (text, garbage, a wrong type) is None. Nothing else is read.
pub fn parse_claude_email(stdout: &str) -> Option<String> {
    let v: Value = serde_json::from_str(stdout.trim()).ok()?;
    let email = v.get("email")?.as_str()?.trim();
    let (name, host) = email.split_once('@')?;
    let ok = !name.is_empty() && host.contains('.') && !host.contains('@') && email.len() <= 254 && !email.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then(|| email.to_string())
}

impl AccountsCore {
    /// The live configuration for `data_dir`.
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir, claude: None, codex: None, claude_home: claude_home(), codex_home: codex_home(), status_timeout: STATUS_TIMEOUT, emails: EmailCache::default() }
    }

    fn email_of(&self, id: &str) -> Option<String> {
        self.emails.lock().unwrap_or_else(|p| p.into_inner()).get(id).cloned()
    }

    fn remember_email(&self, id: &str, email: Option<&String>) {
        let mut cache = self.emails.lock().unwrap_or_else(|p| p.into_inner());
        match email {
            Some(e) => cache.insert(id.to_string(), e.clone()),
            None => cache.remove(id),
        };
    }

    /// `<data_dir>/accounts`.
    pub fn root(&self) -> PathBuf {
        self.data_dir.join(ACCOUNTS_DIR)
    }

    fn default_home(&self, kind: AccountKind) -> &Path {
        match kind {
            AccountKind::Claude => &self.claude_home,
            AccountKind::Codex => &self.codex_home,
        }
    }

    /// The CLI for `kind`, if it is installed.
    pub fn launcher(&self, kind: AccountKind) -> Option<Launcher> {
        match kind {
            AccountKind::Claude => self.claude.clone().or_else(Launcher::claude),
            AccountKind::Codex => self.codex.clone().or_else(Launcher::codex),
        }
    }

    fn quick_signed_in(&self, kind: AccountKind, home: &Path) -> Option<bool> {
        if home.join(kind.credentials_file()).is_file() {
            Some(true)
        } else if cfg!(target_os = "macos") {
            None
        } else {
            Some(false)
        }
    }

    fn view(&self, a: &ResolvedAccount) -> ProviderAccount {
        let home = a.home(self.default_home(a.kind));
        ProviderAccount {
            id: a.id.clone(),
            kind: a.kind.as_str().into(),
            label: a.label.clone(),
            config_dir: a.config_dir.as_deref().map(forward_slashes),
            signed_in: self.quick_signed_in(a.kind, &home),
            email: self.email_of(&a.id),
        }
    }

    fn entry_account(&self, e: &AccountEntry) -> Option<ResolvedAccount> {
        let kind = AccountKind::parse(&e.kind)?;
        let config_dir = match &e.config_dir {
            None => None,
            Some(d) if is_account_dir(&self.root(), &e.id, Path::new(d)) => Some(PathBuf::from(d)),
            Some(_) => return None,
        };
        Some(ResolvedAccount { id: e.id.clone(), kind, label: e.label.trim().to_string(), config_dir })
    }

    /// Default logins first (each CLI that is installed, or that has accounts), then the stored accounts.
    pub fn list(&self, store: &SettingsStore) -> Vec<ProviderAccount> {
        let entries = store.get().providers.accounts;
        let mut out = Vec::new();
        for kind in [AccountKind::Claude, AccountKind::Codex] {
            let has_entries = entries.iter().any(|e| AccountKind::parse(&e.kind) == Some(kind));
            if has_entries || self.launcher(kind).is_some() || self.default_home(kind).is_dir() {
                out.push(self.view(&ResolvedAccount::default_of(kind)));
            }
        }
        out.extend(entries.iter().filter_map(|e| self.entry_account(e)).map(|a| self.view(&a)));
        out
    }

    /// The account with `id` (a default id always resolves).
    pub fn resolve(&self, store: &SettingsStore, id: &str) -> Result<ResolvedAccount, AccountError> {
        match id.trim() {
            CLAUDE_DEFAULT => return Ok(ResolvedAccount::default_of(AccountKind::Claude)),
            CODEX_DEFAULT => return Ok(ResolvedAccount::default_of(AccountKind::Codex)),
            _ => {}
        }
        store.get().providers.accounts.iter().find(|e| e.id == id.trim()).and_then(|e| self.entry_account(e)).ok_or(AccountError::NotFound)
    }

    fn save(&self, store: &SettingsStore, entries: Vec<AccountEntry>) -> Result<(), AccountError> {
        store
            .apply(json!({ "providers": { "accounts": entries } }))
            .map(|_| ())
            .map_err(|e| AccountError::Invalid(account_message(&e.to_string())))
    }

    /// Adds an account: creates `<app data>/accounts/<id>/` and stores the entry. Not signed in yet.
    pub fn add(&self, store: &SettingsStore, kind: &str, label: &str) -> Result<ProviderAccount, AccountError> {
        let kind = AccountKind::parse(kind).ok_or_else(|| AccountError::Invalid("Pick Claude or Codex.".into()))?;
        if let Some(why) = label_problem(label) {
            return Err(AccountError::Invalid(why.into()));
        }
        let label = label.trim().to_string();
        let mut entries = store.get().providers.accounts;
        if entries.iter().any(|e| e.kind == kind.as_str() && e.label.trim().eq_ignore_ascii_case(&label)) {
            return Err(AccountError::Invalid(format!("You already have a {} account called \"{label}\".", kind.name())));
        }
        let id = format!("{}-{}", kind.as_str(), &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let dir = self.root().join(&id);
        std::fs::create_dir_all(&dir).map_err(|e| AccountError::Io(format!("Could not make the account folder: {e}")))?;
        entries.push(AccountEntry { id: id.clone(), kind: kind.as_str().into(), label: label.clone(), config_dir: Some(dir.to_string_lossy().into_owned()) });
        if let Err(e) = self.save(store, entries) {
            // Only the folder made a moment ago, and only while it is still empty.
            let _ = std::fs::remove_dir(&dir);
            return Err(e);
        }
        Ok(self.view(&ResolvedAccount { id, kind, label, config_dir: Some(dir) }))
    }

    /// Renames a stored account. The default logins keep their name.
    pub fn rename(&self, store: &SettingsStore, id: &str, label: &str) -> Result<ProviderAccount, AccountError> {
        if id == CLAUDE_DEFAULT || id == CODEX_DEFAULT {
            return Err(AccountError::Invalid("The default sign in keeps its name.".into()));
        }
        if let Some(why) = label_problem(label) {
            return Err(AccountError::Invalid(why.into()));
        }
        let mut entries = store.get().providers.accounts;
        let i = entries.iter().position(|e| e.id == id).ok_or(AccountError::NotFound)?;
        let kind = entries[i].kind.clone();
        if entries.iter().any(|e| e.id != id && e.kind == kind && e.label.trim().eq_ignore_ascii_case(label.trim())) {
            return Err(AccountError::Invalid(format!("You already have an account called \"{}\".", label.trim())));
        }
        entries[i].label = label.trim().to_string();
        let entry = entries[i].clone();
        self.save(store, entries)?;
        self.entry_account(&entry).map(|a| self.view(&a)).ok_or(AccountError::NotFound)
    }

    /// Removes a stored account. With `confirm`, also deletes its folder, but only when the folder is
    /// exactly `<app data>/accounts/<id>`. The default logins and every other folder are never touched.
    pub fn remove(&self, store: &SettingsStore, id: &str, confirm: bool) -> Result<(), AccountError> {
        if id == CLAUDE_DEFAULT || id == CODEX_DEFAULT {
            return Err(AccountError::Invalid("The default sign in belongs to the CLI and cannot be removed here.".into()));
        }
        let entries = store.get().providers.accounts;
        let entry = entries.iter().find(|e| e.id == id).cloned().ok_or(AccountError::NotFound)?;
        self.save(store, entries.into_iter().filter(|e| e.id != id).collect())?;
        if confirm
            && let Some(dir) = entry.config_dir.as_deref().map(PathBuf::from)
            && is_account_dir(&self.root(), &entry.id, &dir)
            && dir.is_dir()
        {
            std::fs::remove_dir_all(&dir).map_err(|e| AccountError::Io(format!("The account was removed, but its folder could not be deleted: {e}")))?;
        }
        Ok(())
    }

    /// Asks the CLI whether the account is signed in. Falls back to the credentials file check.
    pub async fn status(&self, store: &SettingsStore, id: &str) -> Result<AccountStatus, AccountError> {
        let account = self.resolve(store, id)?;
        let home = account.home(self.default_home(account.kind));
        let fallback = |why: &str| {
            let signed_in = self.quick_signed_in(account.kind, &home).unwrap_or(false);
            self.remember_email(&account.id, None);
            AccountStatus { signed_in, detail: format!("{why} {}", if signed_in { "A sign in is saved." } else { "Not signed in." }), email: None }
        };
        let Some(launcher) = self.launcher(account.kind) else {
            return Ok(fallback(&format!("{} is not installed.", account.kind.name())));
        };
        let env = account.env();
        let envs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let out = run(&launcher, &account.kind.status_args(), &RunOpts { envs: &envs, timeout: self.status_timeout, ..RunOpts::default() }).await;
        Ok(match out {
            Ok(out) => {
                // Only the one yes or no field is read; nothing else from the output is kept or shown.
                let json_flag = serde_json::from_str::<Value>(out.stdout.trim()).ok().and_then(|v| v.get("loggedIn").and_then(Value::as_bool));
                let signed_in = json_flag.unwrap_or(out.code == Some(0));
                let detail = if signed_in { "Signed in." } else { "Not signed in. Use Sign in." };
                // The email is the one more field read, from the same answer, only for Claude (`codex login status`
                // prints none) and only while signed in. It is kept in memory, never stored or logged.
                let email = if signed_in && account.kind == AccountKind::Claude { parse_claude_email(&out.stdout) } else { None };
                self.remember_email(&account.id, email.as_ref());
                AccountStatus { signed_in, detail: detail.into(), email }
            }
            Err(RunError::Timeout(_)) => fallback(&format!("{} did not answer in time.", account.kind.name())),
            Err(_) => fallback(&format!("{} could not be asked.", account.kind.name())),
        })
    }

    /// The terminal options and the command line for signing in to `id`: the default shell in the home
    /// folder with only the account folder set, then the CLI's login command typed into it.
    pub fn login_plan(&self, store: &SettingsStore, id: &str, cols: u16, rows: u16) -> Result<(TermOpts, String), AccountError> {
        let account = self.resolve(store, id)?;
        if self.launcher(account.kind).is_none() {
            return Err(AccountError::Invalid(format!(
                "{} is not installed here. Install it, then run `{}` in a terminal.",
                account.kind.name(),
                account.kind.login_command()
            )));
        }
        if let Some(dir) = &account.config_dir {
            std::fs::create_dir_all(dir).map_err(|e| AccountError::Io(format!("Could not make the account folder: {e}")))?;
        }
        let cwd = dirs::home_dir().map(|h| h.to_string_lossy().into_owned()).unwrap_or_default();
        Ok((TermOpts { cwd, shell: None, cols, rows, env: account.env() }, account.kind.login_command().to_string()))
    }

    /// A resolver over `store` for chats and provider tests.
    pub fn resolver(&self, settings: SettingsState) -> AccountResolver {
        let core = self.clone();
        Arc::new(move |id: &str| core.resolve(settings.store(), id).map_err(|e| e.for_ui()))
    }

    /// Asks only the CLI whether `account` is signed in (its own status command, with the account's folder set;
    /// the credentials file is never looked at). None when the CLI is missing, fails to run or times out.
    pub async fn cli_signed_in(&self, account: &ResolvedAccount) -> Option<bool> {
        let launcher = self.launcher(account.kind)?;
        let env = account.env();
        let envs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let out = run(&launcher, &account.kind.status_args(), &RunOpts { envs: &envs, timeout: self.status_timeout, ..RunOpts::default() }).await.ok()?;
        let json_flag = serde_json::from_str::<Value>(out.stdout.trim()).ok().and_then(|v| v.get("loggedIn").and_then(Value::as_bool));
        Some(json_flag.unwrap_or(out.code == Some(0)))
    }

    /// The check a chat runs before it starts on an added account: see [`SignInCheck`].
    pub fn sign_in_check(&self) -> SignInCheck {
        let core = self.clone();
        Arc::new(move |account: ResolvedAccount| {
            let core = core.clone();
            Box::pin(async move { core.cli_signed_in(&account).await })
        })
    }
}

/// Whether an account is signed in, asked from its CLI: Some(false) refuses a chat on it, None (could not ask)
/// lets the chat start (the CLI then says what is wrong).
pub type SignInCheck = Arc<dyn Fn(ResolvedAccount) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<bool>> + Send>> + Send + Sync>;

/// Settings errors name fields; say it in account words.
fn account_message(raw: &str) -> String {
    if raw.contains("providers.accounts") {
        let detail = raw.split("providers.accounts").nth(1).unwrap_or_default().trim().trim_start_matches(':').trim();
        if detail.is_empty() { "The account could not be saved.".into() } else { format!("The account could not be saved: {detail}.") }
    } else {
        format!("The account could not be saved: {raw}")
    }
}

// ------------------------------------------------------------------------------------------------
// Tauri state and commands
// ------------------------------------------------------------------------------------------------

/// Managed state: the core, the settings it stores accounts in, and usage per account.
#[derive(Clone)]
pub struct AccountsState {
    pub core: Arc<AccountsCore>,
    pub settings: SettingsState,
    pub usage: Arc<AccountUsageStore>,
}

impl AccountsState {
    pub fn new(core: AccountsCore, settings: SettingsState, usage: Arc<AccountUsageStore>) -> Self {
        Self { core: Arc::new(core), settings, usage }
    }

    /// For `ChatManager::with_accounts` and the provider test.
    pub fn resolver(&self) -> AccountResolver {
        self.core.resolver(self.settings.clone())
    }
}

fn emit_settings(app: &tauri::AppHandle, state: &AccountsState) {
    use tauri::Emitter;
    let _ = app.emit(crate::settings::CHANGED_EVENT, state.settings.store().get());
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, AccountError> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.map_err(|e| e.to_string())?.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn accounts_list(state: tauri::State<'_, AccountsState>) -> Result<Vec<ProviderAccount>, String> {
    let s = state.inner().clone();
    blocking(move || Ok(s.core.list(s.settings.store()))).await
}

#[tauri::command]
pub async fn account_add(app: tauri::AppHandle, state: tauri::State<'_, AccountsState>, kind: String, label: String) -> Result<ProviderAccount, String> {
    let s = state.inner().clone();
    let out = blocking(move || s.core.add(s.settings.store(), &kind, &label)).await?;
    emit_settings(&app, &state);
    Ok(out)
}

#[tauri::command]
pub async fn account_rename(app: tauri::AppHandle, state: tauri::State<'_, AccountsState>, id: String, label: String) -> Result<ProviderAccount, String> {
    let s = state.inner().clone();
    let out = blocking(move || s.core.rename(s.settings.store(), &id, &label)).await?;
    emit_settings(&app, &state);
    Ok(out)
}

#[tauri::command]
pub async fn account_remove(app: tauri::AppHandle, state: tauri::State<'_, AccountsState>, id: String, confirm: bool) -> Result<(), String> {
    let s = state.inner().clone();
    blocking(move || s.core.remove(s.settings.store(), &id, confirm)).await?;
    emit_settings(&app, &state);
    Ok(())
}

#[tauri::command]
pub async fn account_status(state: tauri::State<'_, AccountsState>, id: String) -> Result<AccountStatus, String> {
    state.core.status(state.settings.store(), &id).await.map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn accounts_usage(state: tauri::State<'_, AccountsState>) -> Result<Vec<AccountUsage>, String> {
    Ok(state.usage.snapshot())
}

/// Opens a terminal with the account folder set and types the CLI's login command. The person finishes
/// the sign in in their browser; `account_status` then reports it.
/// What `account_login` signs in to, and the size of its terminal.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct AccountLoginArgs {
    pub id: String,
    pub cols: u16,
    pub rows: u16,
}

#[tauri::command]
pub async fn account_login(
    webview: tauri::Webview,
    state: tauri::State<'_, AccountsState>,
    pty: tauri::State<'_, crate::pty::PtyState>,
    args: AccountLoginArgs,
    on_data: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>,
    on_exit: tauri::ipc::Channel<TermExit>,
) -> Result<TermInfo, String> {
    crate::browser::guard::ensure_trusted(&webview)?;
    let (opts, command) = state.core.login_plan(state.settings.store(), &args.id, args.cols, args.rows).map_err(|e| e.for_ui())?;
    let pty = pty.inner().clone();
    tokio::task::spawn_blocking(move || {
        let info = pty
            .open(
                opts,
                Box::new(move |bytes| on_data.send(tauri::ipc::InvokeResponseBody::Raw(bytes)).is_ok()),
                Box::new(move |exit| {
                    let _ = on_exit.send(exit);
                }),
            )
            .map_err(|e| e.to_string())?;
        pty.write(&info.term_id, format!("{command}\r").as_bytes()).map_err(|e| e.to_string())?;
        Ok::<_, String>(info)
    })
    .await
    .map_err(|e| e.to_string())?
}
