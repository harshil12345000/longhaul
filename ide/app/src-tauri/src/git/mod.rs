//! Git for the files view and the diff views, by running the `git` program.
//!
//! Public API (all `async`, all take the folder to run in)
//! - [`status`] (porcelain v2: branch, head, ahead and behind, every file), [`diff`] (working tree or staged,
//!   one file or all, untracked files shown as new files), [`log`], [`branches`].
//! - [`stage`], [`unstage`] and [`commit`] work on **named files only**. There is no stage all: an empty file
//!   list, `.`, `..`, a leading `:` pathspec and `-A`/`--all`/`-a` are refused, and git runs with
//!   `--literal-pathspecs` so a name is never read as a pattern.
//! - Nothing here pushes, checks out, resets, merges or cleans: [`run::ALLOWED`] is the complete list of git
//!   subcommands this module can start, and `restore` only runs with `--staged`, `rm` only with `--cached`.
//! - Commands (register in `lib.rs`): `git_status`, `git_diff`, `git_log`, `git_branches`, `git_stage`,
//!   `git_unstage`, `git_commit`.
//!
//! Every call has a 15 second limit (60 for a commit, which may run hooks), runs without a console window, in
//! a Job Object that ends with the call, and without prompts.

mod parse;
pub mod run;

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use tauri::Webview;

use crate::browser::guard::ensure_trusted;
use crate::dto::{GitCommit, GitStatus};
pub use parse::{parse_branches, parse_log, parse_status};
pub use run::{GitError, GitOutput, RunOpts};

/// Most file names one stage, unstage or commit call takes.
pub const MAX_PATHS: usize = 500;
/// Most commits `git_log` returns.
pub const MAX_LOG: u32 = 1000;
const COMMIT_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_MESSAGE: usize = 20_000;

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// Check the file names of a stage, unstage or commit call and put them in the form git gets: forward
/// slashes, no duplicates. Public so the rules are tested directly.
pub fn validate_paths(paths: &[String]) -> Result<Vec<String>, GitError> {
    if paths.is_empty() {
        return Err(GitError::BadInput("Choose at least one file. Longhaul never stages or commits everything at once.".into()));
    }
    if paths.len() > MAX_PATHS {
        return Err(GitError::BadInput(format!("That is too many files at once ({MAX_PATHS} at most).")));
    }
    let mut out: Vec<String> = Vec::with_capacity(paths.len());
    for raw in paths {
        let path = raw.replace('\\', "/");
        let trimmed = path.trim_end_matches('/');
        let bad = |why: &str| GitError::BadInput(format!("{raw:?} is not a file name Longhaul will pass to git: {why}."));
        if trimmed.trim().is_empty() {
            return Err(bad("it is empty"));
        }
        if path.chars().any(char::is_control) {
            return Err(bad("it has control characters"));
        }
        if path.starts_with(':') {
            return Err(bad("it starts with a colon, which git reads as a pattern"));
        }
        if trimmed.split('/').any(|part| part == "." || part == "..") {
            return Err(bad("it names a whole folder or leaves the repository"));
        }
        if path.starts_with('-') {
            return Err(bad("it starts with a dash"));
        }
        if !out.contains(&path) {
            out.push(path);
        }
    }
    Ok(out)
}

fn with_paths(mut args: Vec<OsString>, paths: &[String]) -> Vec<OsString> {
    args.push("--".into());
    args.extend(paths.iter().map(OsString::from));
    args
}

fn folder(cwd: &str) -> Result<&Path, GitError> {
    let path = Path::new(cwd);
    if cwd.trim().is_empty() || !path.is_dir() {
        return Err(GitError::BadFolder(cwd.to_string()));
    }
    Ok(path)
}

/// The state of the work tree. A folder that is not in a repository gives `is_repo: false`, not an error.
pub async fn status(cwd: &str) -> Result<GitStatus, GitError> {
    let cwd = folder(cwd)?;
    let args = os(&["-c", "core.quotepath=off", "-c", "core.fsmonitor=false", "status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"]);
    match run::run_git(cwd, &args, RunOpts::read_only()).await {
        Ok(out) => Ok(parse_status(&out.stdout)),
        Err(GitError::NotARepo) => Ok(GitStatus { is_repo: false, branch: None, head: None, ahead: 0, behind: 0, files: Vec::new() }),
        Err(e) => Err(e),
    }
}

/// A unified diff. `path` limits it to one file; `staged` shows what is staged instead of what is not.
/// An untracked file (not staged) is shown as a new file.
pub async fn diff(cwd: &str, path: Option<&str>, staged: bool) -> Result<String, GitError> {
    let cwd = folder(cwd)?;
    let files = match path {
        Some(p) => Some(validate_paths(&[p.to_string()])?),
        None => None,
    };
    let base = ["-c", "core.quotepath=off", "diff", "--no-color", "--no-ext-diff", "--no-textconv"];
    if let (Some(files), false) = (&files, staged) {
        let tracked = os(&["--literal-pathspecs", "ls-files", "--error-unmatch", "--"]);
        let probe = with_paths(tracked, files);
        if matches!(run::run_git(cwd, &probe, RunOpts::read_only()).await, Err(GitError::Failed(_))) {
            // Not tracked: compare against nothing so the whole file shows as added.
            let mut args = os(&["-c", "core.quotepath=off", "diff", "--no-index", "--no-color", "--no-ext-diff", "--no-textconv", "--", "/dev/null"]);
            args.extend(files.iter().map(OsString::from));
            let opts = RunOpts { ok_codes: &[1], ..RunOpts::read_only() };
            let out = run::run_git(cwd, &args, opts).await?;
            return Ok(diff_text(&out));
        }
    }
    let mut args = os(&base);
    args.insert(0, "--literal-pathspecs".into());
    if staged {
        args.push("--cached".into());
    }
    let args = match &files {
        Some(files) => with_paths(args, files),
        None => args,
    };
    let out = run::run_git(cwd, &args, RunOpts::read_only()).await?;
    Ok(diff_text(&out))
}

fn diff_text(out: &GitOutput) -> String {
    let mut text = out.text();
    if out.truncated {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str("[The diff is longer than 4 MB and was cut here.]\n");
    }
    text
}

/// The newest `limit` commits (1 to 1000), newest first. A repository without commits gives an empty list.
pub async fn log(cwd: &str, limit: u32) -> Result<Vec<GitCommit>, GitError> {
    let cwd = folder(cwd)?;
    let n = limit.clamp(1, MAX_LOG).to_string();
    let args = os(&["log", "--no-color", "-n", &n, parse::LOG_FORMAT]);
    match run::run_git(cwd, &args, RunOpts::read_only()).await {
        Ok(out) => Ok(parse_log(&out.text())),
        Err(GitError::Failed(msg)) if msg.contains("does not have any commits yet") => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// The names of the local branches.
pub async fn branches(cwd: &str) -> Result<Vec<String>, GitError> {
    let cwd = folder(cwd)?;
    let out = run::run_git(cwd, &os(&["branch", "--no-color", "--format=%(refname:short)"]), RunOpts::read_only()).await?;
    Ok(parse_branches(&out.text()))
}

/// Add the named files to the index (new, changed or deleted files alike).
pub async fn stage(cwd: &str, paths: &[String]) -> Result<(), GitError> {
    let cwd = folder(cwd)?;
    let paths = validate_paths(paths)?;
    let args = with_paths(os(&["--literal-pathspecs", "add"]), &paths);
    run::run_git(cwd, &args, RunOpts::default()).await?;
    Ok(())
}

/// Take the named files out of the index. The files themselves are not touched.
pub async fn unstage(cwd: &str, paths: &[String]) -> Result<(), GitError> {
    let cwd = folder(cwd)?;
    let paths = validate_paths(paths)?;
    let has_head = run::run_git(cwd, &os(&["rev-parse", "--verify", "--quiet", "HEAD"]), RunOpts::read_only()).await.is_ok();
    let args = if has_head {
        with_paths(os(&["--literal-pathspecs", "restore", "--staged"]), &paths)
    } else {
        // A repository without commits has no HEAD to restore from: forget the files in the index only.
        with_paths(os(&["--literal-pathspecs", "rm", "--cached", "-r", "-q", "--ignore-unmatch"]), &paths)
    };
    run::run_git(cwd, &args, RunOpts::default()).await?;
    Ok(())
}

/// Commit exactly the named files with `message` and return the new commit's full hash. The files are added
/// first (so new and deleted files work); other staged files stay staged and are not part of the commit.
/// If git refuses the commit (a hook, a missing identity) the named files stay staged and the error says why.
pub async fn commit(cwd: &str, message: &str, paths: &[String]) -> Result<String, GitError> {
    let cwd = folder(cwd)?;
    let message = message.trim();
    if message.is_empty() {
        return Err(GitError::BadInput("Write a commit message first.".into()));
    }
    if message.chars().count() > MAX_MESSAGE || message.contains('\0') {
        return Err(GitError::BadInput("That commit message is not usable.".into()));
    }
    let paths = validate_paths(paths)?;

    run::run_git(cwd, &with_paths(os(&["--literal-pathspecs", "add"]), &paths), RunOpts::default()).await?;

    let mut args = os(&["--literal-pathspecs", "commit", "--only", "-m"]);
    args.push(message.into());
    let opts = RunOpts { timeout: COMMIT_TIMEOUT, ..RunOpts::default() };
    match run::run_git(cwd, &with_paths(args, &paths), opts).await {
        Ok(_) => {}
        Err(GitError::Failed(msg)) if msg.contains("nothing to commit") || msg.contains("no changes added") => {
            return Err(GitError::Failed("Nothing to commit: those files have no changes.".into()));
        }
        Err(e) => return Err(e),
    }
    let head = run::run_git(cwd, &os(&["rev-parse", "HEAD"]), RunOpts::read_only()).await?;
    Ok(head.text().trim().to_string())
}

// ------------------------------------------------------------------------------------------------
// Commands
// ------------------------------------------------------------------------------------------------

fn plain<T>(result: Result<T, GitError>) -> Result<T, String> {
    result.map_err(|e| e.to_string())
}

/// `git_status(cwd) -> GitStatus`
#[tauri::command]
pub async fn git_status(webview: Webview, cwd: String) -> Result<GitStatus, String> {
    ensure_trusted(&webview)?;
    plain(status(&cwd).await)
}

/// `git_diff(cwd, path?, staged) -> String`
#[tauri::command]
pub async fn git_diff(webview: Webview, cwd: String, path: Option<String>, staged: bool) -> Result<String, String> {
    ensure_trusted(&webview)?;
    plain(diff(&cwd, path.as_deref(), staged).await)
}

/// `git_log(cwd, limit) -> Vec<GitCommit>`
#[tauri::command]
pub async fn git_log(webview: Webview, cwd: String, limit: u32) -> Result<Vec<GitCommit>, String> {
    ensure_trusted(&webview)?;
    plain(log(&cwd, limit).await)
}

/// `git_branches(cwd) -> Vec<String>`
#[tauri::command]
pub async fn git_branches(webview: Webview, cwd: String) -> Result<Vec<String>, String> {
    ensure_trusted(&webview)?;
    plain(branches(&cwd).await)
}

/// `git_stage(cwd, paths)`: always by file name.
#[tauri::command]
pub async fn git_stage(webview: Webview, cwd: String, paths: Vec<String>) -> Result<(), String> {
    ensure_trusted(&webview)?;
    plain(stage(&cwd, &paths).await)
}

/// `git_unstage(cwd, paths)`: always by file name.
#[tauri::command]
pub async fn git_unstage(webview: Webview, cwd: String, paths: Vec<String>) -> Result<(), String> {
    ensure_trusted(&webview)?;
    plain(unstage(&cwd, &paths).await)
}

/// `git_commit(cwd, message, paths) -> String`: commit the named files, return the commit hash.
#[tauri::command]
pub async fn git_commit(webview: Webview, cwd: String, message: String, paths: Vec<String>) -> Result<String, String> {
    ensure_trusted(&webview)?;
    plain(commit(&cwd, &message, &paths).await)
}
