//! The episode guard and restore (DESIGN 19.1 C-3 and C-9).
//!
//! Public API:
//! - [`Guard::begin`] snapshots the checkout before an episode: HEAD, branch, the content hash of
//!   every tracked and untracked non ignored file, and the git meta files.
//! - [`Guard::finish`] compares and returns a [`GuardReport`] with created, modified and deleted
//!   files. `violation` is set when a read only role changed anything, or when any role moved HEAD,
//!   switched branch or edited `.git/config`, `.git/info/exclude` or `.git/info/attributes`.
//! - [`restore`] resets to a commit and deletes only the files the episode created. It never runs
//!   `git clean`, never deletes a folder, and never touches a file that was untracked before.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Duration;

use longhaul_core::Role;
use serde::{Deserialize, Serialize};

use crate::paths::{normalize_rel, path_key};
use crate::vcs::{Error, Git, Result, strip_verbatim};

/// What an episode changed in the checkout. Paths are repository relative, sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardReport {
    /// Files that did not exist (tracked or untracked) before the episode.
    pub created: Vec<String>,
    /// Files whose bytes changed.
    pub modified: Vec<String>,
    /// Files that existed before and are gone.
    pub deleted: Vec<String>,
    /// Set when the episode broke a rule. Plain words, for the ledger and the screen.
    pub violation: Option<String>,
}

/// A snapshot taken before an episode. Consumed by [`Guard::finish`].
#[derive(Debug)]
pub struct Guard {
    git: Git,
    role: Role,
    head: String,
    branch: Option<String>,
    files: BTreeMap<String, String>,
    meta: String,
}

impl Guard {
    /// Snapshots the checkout before an episode of `role` starts.
    pub fn begin(git: &Git, role: Role) -> Result<Guard> {
        Ok(Guard {
            git: git.clone(),
            role,
            head: git.head()?,
            branch: current_branch(git)?,
            files: git.file_hashes()?,
            meta: git.meta_hash()?,
        })
    }

    /// Compares the checkout with the snapshot.
    pub fn finish(self) -> Result<GuardReport> {
        let after = self.git.file_hashes()?;
        let mut report = GuardReport::default();
        for (path, hash) in &after {
            match self.files.get(path) {
                None => report.created.push(path.clone()),
                Some(old) if old != hash => report.modified.push(path.clone()),
                Some(_) => {}
            }
        }
        report.deleted = self.files.keys().filter(|p| !after.contains_key(*p)).cloned().collect();

        let mut problems = Vec::new();
        let changes = report.created.len() + report.modified.len() + report.deleted.len();
        if self.role.read_only() && changes > 0 {
            let sample: Vec<&str> =
                report.created.iter().chain(&report.modified).chain(&report.deleted).take(3).map(String::as_str).collect();
            problems.push(format!(
                "the {} role is read only but changed {changes} file(s), for example {}",
                role_name(self.role),
                sample.join(", ")
            ));
        }
        let head = self.git.head()?;
        if head != self.head {
            problems.push(format!("the episode moved HEAD from {} to {}; only the kernel commits", short(&self.head), short(&head)));
        }
        let branch = current_branch(&self.git)?;
        if branch != self.branch {
            problems.push(format!(
                "the episode switched branch from {} to {}",
                self.branch.as_deref().unwrap_or("a detached HEAD"),
                branch.as_deref().unwrap_or("a detached HEAD")
            ));
        }
        if self.git.meta_hash()? != self.meta {
            problems.push("the episode edited git's own settings (.git/config or .git/info)".to_string());
        }
        if !problems.is_empty() {
            report.violation = Some(problems.join("; "));
        }
        Ok(report)
    }
}

/// Resets the checkout to `to_commit` and deletes the files in `created` that are untracked after
/// the reset. Every path is validated before anything is written. Folders are never deleted, and a
/// path that resolves outside the repository is refused.
pub fn restore(git: &Git, to_commit: &str, created: &[String]) -> Result<()> {
    let norm = created.iter().map(|p| normalize_rel(p)).collect::<std::result::Result<Vec<_>, _>>()?;
    git.reset_hard(to_commit)?;
    let tracked: HashSet<String> = git.tracked()?.iter().map(|p| path_key(p)).collect();
    let root = git.root().to_path_buf();
    for rel in norm {
        if tracked.contains(&path_key(&rel)) {
            continue;
        }
        let full = root.join(&rel);
        let Some(parent) = full.parent() else { continue };
        match fs::canonicalize(parent) {
            Ok(real) if strip_verbatim(&real).starts_with(&root) => {}
            Ok(_) => return Err(Error::Refused(format!("{rel} resolves outside the repository"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        }
        match fs::symlink_metadata(&full) {
            Ok(m) if m.is_dir() => continue,
            Ok(_) => remove_with_retry(&full)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Deletes one file. Antivirus and indexers hold files briefly on Windows, so a denied delete is
/// retried a few times. Cleanup path only.
fn remove_with_retry(path: &Path) -> Result<()> {
    let mut last = None;
    for attempt in 0..5u64 {
        match fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(50 * (attempt + 1)));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Err(last.map(Error::from).unwrap_or_else(|| Error::Refused("delete failed".into())))
}

fn current_branch(git: &Git) -> Result<Option<String>> {
    match git.branch() {
        Ok(b) => Ok(Some(b)),
        Err(Error::DetachedHead) => Ok(None),
        Err(e) => Err(e),
    }
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(10)]
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Planner => "planner",
        Role::Builder => "builder",
        Role::Reviewer => "reviewer",
        Role::Judge => "judge",
        Role::Navigator => "navigator",
        Role::Critic => "critic",
        Role::Researcher => "researcher",
    }
}
