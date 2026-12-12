//! Oracle admission (DESIGN 19.1 C-1 rules 1 to 3).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use longhaul_core::{Admission, ObligationDraft, Oracle, OracleId, OracleKind, PinnedFile};
use serde::{Deserialize, Serialize};

use super::pins::{self, PinError};
use super::{OracleOutcome, Runner};
use crate::paths::{normalize_rel, normalize_rel_or_root};
use crate::vcs::Git;

/// Why an oracle was not admitted. `to_string()` is plain words for the ledger and the plan view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "type", content = "detail", rename_all = "snake_case")]
pub enum Rejection {
    /// Exit code 0 on the base commit: passing already, so it proves nothing.
    #[error("the check already passes on the base commit, so passing it later proves nothing")]
    AlreadyGreen,
    /// Two runs on the same code gave different answers.
    #[error("the check gave two different answers on the same code (exit {first:?}, then {second:?})")]
    Flaky { first: Option<i32>, second: Option<i32> },
    /// A pinned file does not exist (or is not a file).
    #[error("the pinned file {0} does not exist on the base commit: {rule}", rule = pins::PIN_RULE)]
    PinMissing(String),
    /// A pinned path or the working folder leaves the repository.
    #[error("the path {0} is outside the repository")]
    PathEscapesRepo(String),
    /// The draft pins no file, so nothing stops an episode from editing the check itself.
    #[error("the check pins no files, so a change to the check itself could not be caught")]
    NoPins,
    /// Only command oracles are run at admission; panels and people are approved at the plan gate.
    #[error("only a command check can be admitted by running it")]
    NotACommand,
    /// The checkout is not at the base commit, so "red on base" cannot be measured.
    #[error("the checkout is at {head}, not at the base commit {base}")]
    NotOnBase { head: String, base: String },
    /// Running the check changed files in the checkout (tracked, untracked or pinned).
    #[error("running the check changed files in the checkout: {0}")]
    DirtiesTree(String),
    /// Git, the file system or the process runner failed. Not a judgement on the check.
    #[error("could not run the admission: {0}")]
    Infra(String),
    /// The command itself could not run (the program is not installed or not on PATH): it fails for a reason that
    /// has nothing to do with the work, so it is not a real check.
    #[error("the check could not run: {0}")]
    CannotRun(String),
}

/// Admits the draft's command oracle against `repo` at `base_commit`.
///
/// Order: the oracle must be a command, its pins and working folder must be repository relative,
/// the checkout must be at `base_commit`, the pins are hashed, then the check runs twice. The first
/// run must fail (exit code other than 0, or a timeout); the second must give the same answer.
/// Finally the checkout and the pins must be unchanged by the two runs.
pub async fn admit(draft: &ObligationDraft, repo: &Path, base_commit: &str, runner: &Runner) -> Result<Oracle, Rejection> {
    admit_with_evidence(draft, repo, base_commit, runner).await.map(|a| a.oracle)
}

/// An admitted oracle and the evidence for it: the first (failing) run on the base commit, redacted and capped by
/// the runner like every other check run.
#[derive(Clone, Debug)]
pub struct Admitted {
    pub oracle: Oracle,
    pub red: OracleOutcome,
}

/// [`admit`], also returning the failing run on base (O3: so the owner can see why the check is red today).
pub async fn admit_with_evidence(draft: &ObligationDraft, repo: &Path, base_commit: &str, runner: &Runner) -> Result<Admitted, Rejection> {
    let OracleKind::Command { cmd, cwd, timeout_s } = &draft.oracle else {
        return Err(Rejection::NotACommand);
    };
    if draft.pinned_paths.is_empty() {
        return Err(Rejection::NoPins);
    }
    let mut pin_paths = Vec::new();
    for p in &draft.pinned_paths {
        pin_paths.push(normalize_rel(p).map_err(|_| Rejection::PathEscapesRepo(p.clone()))?);
    }
    let rel_cwd = match cwd {
        Some(c) => normalize_rel_or_root(c).map_err(|_| Rejection::PathEscapesRepo(c.clone()))?,
        None => String::new(),
    };

    let (git, pinned, tree_before, base_full) = {
        let repo = repo.to_path_buf();
        let base = base_commit.to_string();
        blocking(move || before_runs(&repo, &base, &pin_paths)).await??
    };
    let run_dir: PathBuf = if rel_cwd.is_empty() { git.root().to_path_buf() } else { git.root().join(&rel_cwd) };
    if !run_dir.is_dir() {
        return Err(Rejection::PathEscapesRepo(rel_cwd));
    }

    let timeout = Duration::from_secs(u64::from(*timeout_s));
    let first = run(runner, cmd, &run_dir, timeout).await?;
    if first.passed() {
        return Err(Rejection::AlreadyGreen);
    }
    if let Some(why) = cannot_run(&first) {
        return Err(Rejection::CannotRun(why));
    }
    let second = run(runner, cmd, &run_dir, timeout).await?;
    if second.exit_code != first.exit_code || second.timed_out != first.timed_out {
        return Err(Rejection::Flaky { first: first.exit_code, second: second.exit_code });
    }

    {
        let git = git.clone();
        let pinned = pinned.clone();
        blocking(move || after_runs(&git, &pinned, &tree_before)).await??;
    }

    let oracle = Oracle {
        id: OracleId::new(draft.key.clone()),
        tier: draft.tier,
        kind: draft.oracle.clone(),
        pinned,
        admission: Some(Admission {
            red_on_base: true,
            stable: true,
            author: None,
            base_commit: base_full,
            at: now_ms(),
        }),
        held_out: draft.held_out,
    };
    Ok(Admitted { oracle, red: first })
}

/// The shell's own "no such program" answer: exit 127 from `sh`, 9009 from `cmd.exe`, or their messages. Such a
/// check is red for a reason that has nothing to do with the work.
fn cannot_run(o: &OracleOutcome) -> Option<String> {
    if o.timed_out {
        return None;
    }
    let lower = o.output.to_lowercase();
    let said = lower.contains("is not recognized as an internal or external command") || lower.contains("command not found");
    if matches!(o.exit_code, Some(127 | 9009)) || said {
        let line = o.output.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("the program was not found");
        let line: String = line.chars().take(200).collect();
        return Some(format!("{line} (exit {})", o.exit_code.map_or_else(|| "none".to_string(), |c| c.to_string())));
    }
    None
}

fn before_runs(repo: &Path, base: &str, pin_paths: &[String]) -> Result<(Git, Vec<PinnedFile>, String, String), Rejection> {
    let infra = |e: crate::vcs::Error| Rejection::Infra(e.to_string());
    let git = Git::new(repo).map_err(infra)?;
    let head = git.head().map_err(infra)?;
    let base_full = git.resolve_commit(base).map_err(|_| Rejection::NotOnBase { head: head.clone(), base: base.to_string() })?;
    if head != base_full {
        return Err(Rejection::NotOnBase { head, base: base_full });
    }
    let pinned = pins::hash_pins(git.root(), pin_paths).map_err(|e| match e {
        PinError::Missing(p) | PinError::NotAFile(p) => Rejection::PinMissing(p),
        PinError::Escapes(p) => Rejection::PathEscapesRepo(p),
        PinError::Path(p) => Rejection::PathEscapesRepo(p.to_string()),
        other => Rejection::Infra(other.to_string()),
    })?;
    let tree = git.tree_hash().map_err(infra)?;
    Ok((git, pinned, tree, base_full))
}

fn after_runs(git: &Git, pinned: &[PinnedFile], tree_before: &str) -> Result<(), Rejection> {
    let changed = pins::changed_pins(git.root(), pinned).map_err(|e| Rejection::Infra(e.to_string()))?;
    if !changed.is_empty() {
        return Err(Rejection::DirtiesTree(format!("pinned files changed: {}", changed.join(", "))));
    }
    if git.tree_hash().map_err(|e| Rejection::Infra(e.to_string()))? != tree_before {
        return Err(Rejection::DirtiesTree("tracked or untracked files were created or edited".into()));
    }
    Ok(())
}

async fn run(runner: &Runner, cmd: &str, dir: &Path, timeout: Duration) -> Result<OracleOutcome, Rejection> {
    runner.run(cmd, dir, timeout).await.map_err(|e| Rejection::Infra(e.to_string()))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Rejection> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Rejection::Infra(e.to_string()))
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX)).unwrap_or(0)
}
