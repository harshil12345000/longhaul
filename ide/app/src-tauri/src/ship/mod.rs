//! End of a job: push a branch, open a pull request with `gh`, delete a finished branch.
//!
//! Public API (Tauri commands):
//! - `git_push_branch(cwd: String, branch: String)`: `git push -u origin <branch>`. Never main or master,
//!   never a force push; the name is checked and pushed as `refs/heads/<b>:refs/heads/<b>`.
//! - `gh_detect() -> GhInfo`: is `gh` installed, its version, signed in (from `gh auth status`'s exit code;
//!   its output, which names the account, is not returned).
//! - `git_pr_create(cwd: String, branch: String, title: String, body: String) -> String` (the PR URL):
//!   `gh pr create --head <branch> --title <title> --body-file -` with the body on stdin.
//! - `git_branch_delete(cwd: String, branch: String)`: only `longhaul/...` branches, never the current one.
//!   Local only; the remote branch is left alone.
//! - `git_pr_status(cwd: String, branch: String) -> Option<PrStatus>`: the live state of the branch's pull
//!   request (None when it has none), read only: `gh pr view <branch> --json <PR_FIELDS>`, 10 s limit, bounded
//!   output. This module never merges and never turns on auto merge: the owner merges on GitHub.
//!
//! State: manage one [`ShipState`] (`ShipState::new(None)` finds `gh` on PATH).

use crate::system::paths::redact_home;
use crate::system::proc::{Launcher, RunError, RunOpts, run};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;
use tauri::State;
use ts_rs::TS;

const PUSH_TIMEOUT: Duration = Duration::from_secs(120);
const GH_TIMEOUT: Duration = Duration::from_secs(60);
const GIT_TIMEOUT: Duration = Duration::from_secs(20);
/// Branches nothing here may push, open a PR from, or delete.
pub const PROTECTED: [&str; 2] = ["main", "master"];
/// The only branches `git_branch_delete` removes.
pub const DELETABLE_PREFIX: &str = "longhaul/";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GhInfo {
    pub installed: bool,
    pub version: Option<String>,
    /// From `gh auth status`; None when gh is missing.
    pub logged_in: Option<bool>,
}

/// How long `git_pr_status` waits for `gh`.
const PR_STATUS_TIMEOUT: Duration = Duration::from_secs(10);
/// The fields asked of `gh pr view --json`. Names from `gh pr view --help` (JSON FIELDS, gh 2.96); the values
/// are GitHub's GraphQL enums (PullRequestState, PullRequestReviewDecision, MergeableState, CheckStatusState,
/// CheckConclusionState, StatusState: docs.github.com/en/graphql/reference/pulls, .../checks, .../commits).
pub const PR_FIELDS: &str = "number,url,state,isDraft,statusCheckRollup,reviewDecision,mergeable,reviewRequests";
/// Bigger `gh` output than this is refused rather than parsed.
const PR_MAX_BYTES: usize = 2 * 1024 * 1024;
/// Check items kept in a [`PrStatus`] (the counts still cover every check).
const PR_MAX_ITEMS: usize = 50;
const PR_MAX_NAME: usize = 120;
const PR_MAX_ERROR: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PrState {
    Open,
    Merged,
    Closed,
}

/// One check, in three states: neutral and skipped count as passing (GitHub does not block on them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PrCheckState {
    Passing,
    Failing,
    Pending,
}

/// Where the review stands: `requested` is a required review not given yet, or a reviewer was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PrReview {
    None,
    Requested,
    Approved,
    Changes,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PrCheck {
    pub name: String,
    pub state: PrCheckState,
    /// https only; None when GitHub gives no link.
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PrChecks {
    pub passing: u32,
    pub failing: u32,
    pub pending: u32,
    pub total: u32,
    /// Failing first, then pending, then passing; at most 50.
    pub items: Vec<PrCheck>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PrStatus {
    pub number: u32,
    pub url: String,
    pub state: PrState,
    pub draft: bool,
    pub checks: PrChecks,
    pub review: PrReview,
    /// Some(false) when the branch conflicts with its base; None while GitHub is still working it out.
    pub mergeable: Option<bool>,
}

fn https(u: Option<&serde_json::Value>) -> Option<String> {
    u.and_then(|v| v.as_str()).map(str::trim).filter(|s| s.starts_with("https://") && s.len() <= 2048).map(String::from)
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { s.chars().take(max - 1).chain(['…']).collect() }
}

fn check_state(item: &serde_json::Value) -> PrCheckState {
    let s = |k: &str| item.get(k).and_then(|v| v.as_str()).unwrap_or("").to_ascii_uppercase();
    if item.get("__typename").and_then(|v| v.as_str()) == Some("StatusContext") || item.get("context").is_some() {
        return match s("state").as_str() {
            "SUCCESS" => PrCheckState::Passing,
            "FAILURE" | "ERROR" => PrCheckState::Failing,
            _ => PrCheckState::Pending,
        };
    }
    if s("status") != "COMPLETED" {
        return PrCheckState::Pending;
    }
    match s("conclusion").as_str() {
        "SUCCESS" | "NEUTRAL" | "SKIPPED" => PrCheckState::Passing,
        "" => PrCheckState::Pending,
        _ => PrCheckState::Failing,
    }
}

/// Reads the JSON of `gh pr view --json PR_FIELDS`.
pub fn parse_pr_status(json: &str) -> Result<PrStatus, String> {
    let bad = || "GitHub sent a pull request Longhaul could not read.".to_string();
    if json.len() > PR_MAX_BYTES {
        return Err(bad());
    }
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| bad())?;
    let number = v.get("number").and_then(|n| n.as_u64()).and_then(|n| u32::try_from(n).ok()).ok_or_else(bad)?;
    let url = https(v.get("url")).ok_or_else(bad)?;
    let state = match v.get("state").and_then(|s| s.as_str()).unwrap_or("") {
        "OPEN" => PrState::Open,
        "MERGED" => PrState::Merged,
        "CLOSED" => PrState::Closed,
        _ => return Err(bad()),
    };
    let asked = v.get("reviewRequests").and_then(|r| r.as_array()).is_some_and(|a| !a.is_empty());
    let review = match v.get("reviewDecision").and_then(|s| s.as_str()).unwrap_or("") {
        "APPROVED" => PrReview::Approved,
        "CHANGES_REQUESTED" => PrReview::Changes,
        "REVIEW_REQUIRED" => PrReview::Requested,
        _ if asked => PrReview::Requested,
        _ => PrReview::None,
    };
    let mergeable = match v.get("mergeable").and_then(|s| s.as_str()).unwrap_or("") {
        "MERGEABLE" => Some(true),
        "CONFLICTING" => Some(false),
        _ => None,
    };
    let rollup = v.get("statusCheckRollup").and_then(|r| r.as_array()).map(Vec::as_slice).unwrap_or(&[]);
    let (mut passing, mut failing, mut pending) = (0u32, 0u32, 0u32);
    let mut items: Vec<PrCheck> = Vec::new();
    for item in rollup {
        let state = check_state(item);
        match state {
            PrCheckState::Passing => passing += 1,
            PrCheckState::Failing => failing += 1,
            PrCheckState::Pending => pending += 1,
        }
        let name = ["name", "context"].iter().find_map(|k| item.get(*k).and_then(|n| n.as_str())).filter(|n| !n.trim().is_empty()).unwrap_or("check");
        let url = https(item.get("detailsUrl").or_else(|| item.get("targetUrl")));
        items.push(PrCheck { name: cut(name.trim(), PR_MAX_NAME), state, url });
    }
    items.sort_by_key(|i| match i.state {
        PrCheckState::Failing => 0,
        PrCheckState::Pending => 1,
        PrCheckState::Passing => 2,
    });
    items.truncate(PR_MAX_ITEMS);
    let total = passing + failing + pending;
    Ok(PrStatus { number, url, state, draft: v.get("isDraft").and_then(|d| d.as_bool()).unwrap_or(false), checks: PrChecks { passing, failing, pending, total, items }, review, mergeable })
}

/// A `gh` error in plain words: short, home folder hidden, anything shaped like a GitHub token removed.
fn gh_error(stderr: &str) -> String {
    let line = stderr.trim().lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("gh could not read the pull request.");
    let scrubbed: Vec<String> = line
        .split_whitespace()
        .map(|w| if ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"].iter().any(|p| w.contains(p)) { "[hidden]".to_string() } else { w.to_string() })
        .collect();
    cut(&redact_home(&scrubbed.join(" ")), PR_MAX_ERROR)
}

pub const GH_SIGN_IN: &str = "Sign in with gh auth login in the terminal.";

/// A plain local branch name that may be pushed: not main or master, no flag, refspec or path trick.
pub fn validate_push_branch(branch: &str) -> Result<(), String> {
    let b = branch.trim();
    let plain = !b.is_empty()
        && b == branch
        && !b.starts_with(['-', '+', '/'])
        && !b.ends_with(['/', '.'])
        && !b.contains("..")
        && !b.contains("//")
        && !b.contains("@{")
        && !b.ends_with(".lock")
        && !b.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, ':' | '~' | '^' | '?' | '*' | '[' | '\\'))
        && b != "HEAD"
        && !b.starts_with("refs/");
    if !plain {
        return Err("That is not a branch name Longhaul will push.".into());
    }
    if PROTECTED.contains(&b) {
        return Err(format!("Longhaul never pushes to {b}. Push a work branch and open a pull request."));
    }
    Ok(())
}

/// Runs `gh` and `git` for the end of a job.
pub struct ShipState {
    gh: Option<Launcher>,
}

impl ShipState {
    /// `gh`: the GitHub CLI to use (None finds `gh` on PATH).
    pub fn new(gh: Option<Launcher>) -> Self {
        Self { gh }
    }

    fn gh(&self) -> Option<Launcher> {
        self.gh.clone().or_else(|| which::which("gh").ok().map(Launcher::new))
    }

    async fn git(&self, cwd: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
        let dir = Path::new(cwd.trim());
        if cwd.trim().is_empty() || !dir.is_dir() {
            return Err("That folder does not exist.".into());
        }
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let env = [("GIT_TERMINAL_PROMPT", "0")];
        match run(&Launcher::new("git"), &args, &RunOpts { cwd: Some(dir), envs: &env, timeout, ..RunOpts::default() }).await {
            Ok(out) if out.code == Some(0) => Ok(out.stdout),
            Ok(out) => Err(redact_home(out.stderr.trim().lines().last().unwrap_or("git failed."))),
            Err(RunError::Timeout(_)) => Err("git did not finish in time.".into()),
            Err(_) => Err("git could not start. Is it installed?".into()),
        }
    }

    async fn branch_exists(&self, cwd: &str, branch: &str) -> Result<bool, String> {
        let r = format!("refs/heads/{branch}");
        Ok(self.git(cwd, &["show-ref", "--verify", "--quiet", &r], GIT_TIMEOUT).await.is_ok())
    }

    /// `git push -u origin <branch>` (no force).
    pub async fn push_branch(&self, cwd: &str, branch: &str) -> Result<(), String> {
        validate_push_branch(branch)?;
        if !self.branch_exists(cwd, branch).await? {
            return Err(format!("There is no local branch called {branch}."));
        }
        // `refs/heads/x:refs/heads/x` pins both sides so nothing can be pushed anywhere else.
        let spec = format!("refs/heads/{branch}:refs/heads/{branch}");
        self.git(cwd, &["push", "--set-upstream", "--porcelain", "origin", &spec], PUSH_TIMEOUT).await?;
        Ok(())
    }

    /// Whether `gh` is there and signed in.
    pub async fn gh_detect(&self) -> GhInfo {
        let Some(gh) = self.gh() else { return GhInfo { installed: false, version: None, logged_in: None } };
        let opts = RunOpts { timeout: Duration::from_secs(5), ..RunOpts::default() };
        let version = match run(&gh, &["--version".into()], &opts).await {
            Ok(out) if out.code == Some(0) => crate::system::providers::parse_version(&out.stdout),
            _ => return GhInfo { installed: false, version: None, logged_in: None },
        };
        let auth = run(&gh, &["auth".into(), "status".into()], &RunOpts { timeout: Duration::from_secs(15), ..RunOpts::default() }).await;
        GhInfo { installed: true, version, logged_in: Some(matches!(auth, Ok(out) if out.code == Some(0))) }
    }

    /// Opens a pull request for `branch` (already pushed) and returns its URL.
    pub async fn pr_create(&self, cwd: &str, branch: &str, title: &str, body: &str) -> Result<String, String> {
        validate_push_branch(branch)?;
        let title = title.trim();
        if title.is_empty() {
            return Err("A pull request needs a title.".into());
        }
        let dir = Path::new(cwd.trim());
        if !dir.is_dir() {
            return Err("That folder does not exist.".into());
        }
        let gh = self.gh().ok_or("The GitHub command line (gh) is not installed.")?;
        let args: Vec<String> = ["pr", "create", "--head", branch, "--title", title, "--body-file", "-"].iter().map(|s| s.to_string()).collect();
        let env = [("GH_PROMPT_DISABLED", "1"), ("GIT_TERMINAL_PROMPT", "0")];
        let out = run(&gh, &args, &RunOpts { cwd: Some(dir), input: Some(body), envs: &env, timeout: GH_TIMEOUT }).await.map_err(|e| match e {
            RunError::Timeout(_) => "gh did not finish in time.".to_string(),
            _ => "The GitHub command line (gh) could not start.".to_string(),
        })?;
        if out.code != Some(0) {
            return Err(redact_home(out.stderr.trim().lines().last().unwrap_or("gh could not open the pull request.")));
        }
        out.stdout
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| l.starts_with("https://"))
            .map(String::from)
            .ok_or_else(|| "gh did not print the pull request address.".into())
    }

    /// The live state of `branch`'s pull request, or None when it has none. Read only.
    pub async fn pr_status(&self, cwd: &str, branch: &str) -> Result<Option<PrStatus>, String> {
        validate_push_branch(branch)?;
        let dir = Path::new(cwd.trim());
        if cwd.trim().is_empty() || !dir.is_dir() {
            return Err("That folder does not exist.".into());
        }
        let missing = "The GitHub command line (gh) is not installed.";
        let gh = self.gh().ok_or(missing)?;
        let args: Vec<String> = ["pr", "view", branch, "--json", PR_FIELDS].iter().map(|s| s.to_string()).collect();
        let env = [("GH_PROMPT_DISABLED", "1"), ("GIT_TERMINAL_PROMPT", "0"), ("NO_COLOR", "1"), ("GH_NO_UPDATE_NOTIFIER", "1")];
        let out = run(&gh, &args, &RunOpts { cwd: Some(dir), envs: &env, timeout: PR_STATUS_TIMEOUT, ..RunOpts::default() }).await.map_err(|e| match e {
            RunError::Timeout(_) => "GitHub did not answer in 10 seconds. Try Refresh in a moment.".to_string(),
            RunError::Spawn(_) => missing.to_string(),
            RunError::Io(_) => "The GitHub command line (gh) stopped before it answered.".to_string(),
        })?;
        if out.code == Some(0) {
            return parse_pr_status(&out.stdout).map(Some);
        }
        let err = out.stderr.to_ascii_lowercase();
        if out.code == Some(4) || err.contains("gh auth login") || err.contains("not logged in") || err.contains("bad credentials") || err.contains("http 401") {
            return Err(GH_SIGN_IN.into());
        }
        if err.contains("no pull requests found") {
            return Ok(None);
        }
        Err(gh_error(&out.stderr))
    }

    /// Deletes a local `longhaul/` branch that is not checked out.
    pub async fn branch_delete(&self, cwd: &str, branch: &str) -> Result<(), String> {
        validate_push_branch(branch)?;
        if !branch.starts_with(DELETABLE_PREFIX) || branch.len() == DELETABLE_PREFIX.len() {
            return Err("Longhaul only deletes its own longhaul/ branches.".into());
        }
        let current = self.git(cwd, &["branch", "--show-current"], GIT_TIMEOUT).await?;
        if current.trim() == branch {
            return Err("That branch is checked out. Switch to another branch first.".into());
        }
        if !self.branch_exists(cwd, branch).await? {
            return Err(format!("There is no local branch called {branch}."));
        }
        self.git(cwd, &["branch", "-D", "--", branch], GIT_TIMEOUT).await?;
        Ok(())
    }
}

#[tauri::command]
pub async fn git_push_branch(state: State<'_, ShipState>, cwd: String, branch: String) -> Result<(), String> {
    state.push_branch(&cwd, &branch).await
}

#[tauri::command]
pub async fn gh_detect(state: State<'_, ShipState>) -> Result<GhInfo, String> {
    Ok(state.gh_detect().await)
}

#[tauri::command]
pub async fn git_pr_create(state: State<'_, ShipState>, cwd: String, branch: String, title: String, body: String) -> Result<String, String> {
    state.pr_create(&cwd, &branch, &title, &body).await
}

#[tauri::command]
pub async fn git_pr_status(state: State<'_, ShipState>, cwd: String, branch: String) -> Result<Option<PrStatus>, String> {
    state.pr_status(&cwd, &branch).await
}

#[tauri::command]
pub async fn git_branch_delete(state: State<'_, ShipState>, cwd: String, branch: String) -> Result<(), String> {
    state.branch_delete(&cwd, &branch).await
}
