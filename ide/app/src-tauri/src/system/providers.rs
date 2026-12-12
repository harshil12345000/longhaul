//! Finds the agent CLIs: runs `<cli> --version` with a 3 second timeout (killing the tree if it hangs) and
//! checks, best effort, whether the owner is signed in by looking for the credentials FILE only. The file
//! is never opened, so no secret is read, printed or returned.

use super::paths::{claude_home, codex_home, forward_slashes};
use super::proc::{Launcher, RunError, output_with_timeout};
use crate::dto::ProviderInfo;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long `--version` may take.
pub const VERSION_TIMEOUT: Duration = Duration::from_secs(3);

/// Which CLI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cli {
    Claude,
    Codex,
}

impl Cli {
    /// The `kind` string the UI uses.
    pub fn kind(self) -> &'static str {
        match self {
            Cli::Claude => "claude",
            Cli::Codex => "codex",
        }
    }

    /// The credentials file whose presence means "signed in" (inside the CLI's home folder).
    fn credentials_file(self) -> &'static str {
        match self {
            Cli::Claude => ".credentials.json",
            Cli::Codex => "auth.json",
        }
    }

    fn sign_in_hint(self) -> &'static str {
        match self {
            Cli::Claude => "Not signed in. Run claude in a terminal and sign in.",
            Cli::Codex => "Not signed in. Run codex login in a terminal.",
        }
    }
}

/// Detects both CLIs at once with their default locations.
pub async fn detect_all() -> Vec<ProviderInfo> {
    let (claude_bin, codex_bin) = tokio::task::spawn_blocking(|| (Launcher::claude(), Launcher::codex())).await.unwrap_or((None, None));
    let (claude_dir, codex_dir) = (claude_home(), codex_home());
    let (claude, codex) = tokio::join!(
        detect(Cli::Claude, claude_bin, &claude_dir, VERSION_TIMEOUT),
        detect(Cli::Codex, codex_bin, &codex_dir, VERSION_TIMEOUT),
    );
    vec![claude, codex]
}

/// Detects one CLI given where it is (`None` when it is not on PATH) and its home folder.
pub async fn detect(cli: Cli, launcher: Option<Launcher>, home: &Path, timeout: Duration) -> ProviderInfo {
    let mut info = ProviderInfo { kind: cli.kind().into(), path: None, version: None, logged_in: None, detail: None };
    let Some(launcher) = launcher else {
        info.detail = Some("Not installed.".into());
        return info;
    };
    info.path = Some(forward_slashes(&display_path(&launcher)));
    match output_with_timeout(&launcher, &["--version".to_string()], timeout, None).await {
        Ok(out) if out.code == Some(0) => info.version = parse_version(&out.stdout),
        Ok(_) => info.detail = Some("Found, but it did not report a version.".into()),
        Err(RunError::Timeout(_)) => {
            let secs = timeout.as_secs();
            let unit = if secs == 1 { "second" } else { "seconds" };
            info.detail = Some(format!("Found, but it did not answer within {secs} {unit}."));
        }
        Err(RunError::Spawn(_)) => {
            info.detail = Some("Found, but it could not start.".into());
            return info;
        }
        Err(RunError::Io(_)) => info.detail = Some("Found, but it stopped while answering.".into()),
    }
    info.logged_in = logged_in(cli, home);
    if info.detail.is_none() {
        info.detail = Some(match info.logged_in {
            Some(true) => "Ready.".into(),
            Some(false) => cli.sign_in_hint().into(),
            None => "Installed. Sign in state is kept by the system keychain.".into(),
        });
    }
    info
}

fn display_path(launcher: &Launcher) -> PathBuf {
    launcher.prefix_args.last().map(PathBuf::from).unwrap_or_else(|| launcher.program.clone())
}

/// Best effort: `Some(true)` when the credentials file exists. On Windows and Linux the CLIs keep
/// credentials in that file, so a missing file means signed out; on macOS they may live in the keychain,
/// so a missing file means "unknown".
pub fn logged_in(cli: Cli, home: &Path) -> Option<bool> {
    if home.join(cli.credentials_file()).is_file() {
        Some(true)
    } else if cfg!(target_os = "macos") {
        None
    } else {
        Some(false)
    }
}

/// The first `x.y` or `x.y.z` version in the output (`2.1.334 (Claude Code)`, `codex-cli 0.167.0`).
pub fn parse_version(stdout: &str) -> Option<String> {
    stdout.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ',').find_map(|token| {
        let t = token.trim_start_matches('v');
        let parts: Vec<&str> = t.split('.').collect();
        (parts.len() >= 2 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))).then(|| t.to_string())
    })
}
