//! Where the app data lives, with the test overrides:
//! `LONGHAUL_CLAUDE_HOME` replaces `~/.claude` (session history, the signed in check) and
//! `LONGHAUL_DATA_DIR` replaces the app data directory. Every `*_from` function takes the override value
//! explicitly so tests never mutate the process environment.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Replaces `~/.claude` for session history and the signed in check.
pub const CLAUDE_HOME_ENV: &str = "LONGHAUL_CLAUDE_HOME";
/// Replaces the app data directory.
pub const DATA_DIR_ENV: &str = "LONGHAUL_DATA_DIR";

/// The Claude Code home folder (`~/.claude`, or `LONGHAUL_CLAUDE_HOME`).
pub fn claude_home() -> PathBuf {
    claude_home_from(std::env::var_os(CLAUDE_HOME_ENV))
}

/// [`claude_home`] with the override passed in.
pub fn claude_home_from(override_value: Option<OsString>) -> PathBuf {
    non_empty(override_value).unwrap_or_else(|| home().join(".claude"))
}

/// The Codex home folder (`CODEX_HOME`, else `~/.codex`).
pub fn codex_home() -> PathBuf {
    non_empty(std::env::var_os("CODEX_HOME")).unwrap_or_else(|| home().join(".codex"))
}

/// The app data directory: `LONGHAUL_DATA_DIR`, else `fallback` (Tauri's app data dir), else a temp folder.
pub fn data_dir(fallback: Option<PathBuf>) -> PathBuf {
    data_dir_from(std::env::var_os(DATA_DIR_ENV), fallback)
}

/// [`data_dir`] with the override passed in.
pub fn data_dir_from(override_value: Option<OsString>, fallback: Option<PathBuf>) -> PathBuf {
    non_empty(override_value)
        .or(fallback)
        .unwrap_or_else(|| std::env::temp_dir().join("longhaul"))
}

/// The app data folder name from before the app was renamed (Ratchet became Longhaul).
pub const LEGACY_APP_DIR: &str = "dev.ratchet.app";
/// The app data folder name now (the Tauri identifier in `tauri.conf.json`).
pub const NEW_APP_DIR: &str = "dev.longhaul.app";

/// One time move of the old app data folder under `root` (the OS app data or local app data folder): when
/// `root/dev.longhaul.app` does not exist and `root/dev.ratchet.app` is a folder, rename it. Never overwrites and
/// touches nothing else. Returns one plain line to log when it moved the folder.
pub fn adopt_legacy_app_dir(root: &Path) -> std::io::Result<Option<String>> {
    let old = root.join(LEGACY_APP_DIR);
    let new = root.join(NEW_APP_DIR);
    if new.exists() || !old.is_dir() {
        return Ok(None);
    }
    std::fs::rename(&old, &new)?;
    Ok(Some(format!(
        "Moved the app data folder {} to {} (the app was renamed from Ratchet to Longhaul).",
        old.display(),
        new.display()
    )))
}

fn non_empty(value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// Replaces the owner's home folder with `~` in text that leaves the backend (error strings).
pub fn redact_home(text: &str) -> String {
    match dirs::home_dir() {
        Some(h) => redact_prefix(text, &h),
        None => text.to_string(),
    }
}

/// Replaces `prefix` (in its backslash and forward slash spellings) with `~`.
pub fn redact_prefix(text: &str, prefix: &Path) -> String {
    let raw = prefix.to_string_lossy();
    if raw.len() < 3 {
        return text.to_string();
    }
    let forward = raw.replace('\\', "/");
    let backward = raw.replace('/', "\\");
    let escaped = backward.replace('\\', "\\\\");
    text.replace(&escaped, "~").replace(&backward, "~").replace(&forward, "~")
}

/// A path as the UI shows it: forward slashes.
pub fn forward_slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_win_and_empty_overrides_are_ignored() {
        assert_eq!(claude_home_from(Some("X:/c".into())), PathBuf::from("X:/c"));
        assert!(claude_home_from(Some("".into())).ends_with(".claude"));
        assert_eq!(data_dir_from(Some("X:/d".into()), Some("Y:/f".into())), PathBuf::from("X:/d"));
        assert_eq!(data_dir_from(None, Some("Y:/f".into())), PathBuf::from("Y:/f"));
    }

    #[test]
    fn redaction_covers_both_slash_styles() {
        let p = Path::new("C:\\Users\\someone");
        assert_eq!(redact_prefix("open C:\\Users\\someone\\x failed", p), "open ~\\x failed");
        assert_eq!(redact_prefix("open C:/Users/someone/x failed", p), "open ~/x failed");
        assert_eq!(redact_prefix("json C:\\\\Users\\\\someone\\\\x", p), "json ~\\\\x");
    }
}
