//! Checkpoints and rewind v1.
//!
//! - [`snapshot`]: the working tree as a git tree object, written through a PRIVATE index (a copy of the
//!   owner's index, so unchanged files are not rehashed). Tracked and untracked files are captured,
//!   ignored files are not. No ref, stash entry or commit is created, and the owner's index is untouched.
//!   The objects are loose and unreferenced, so `git gc` eventually drops them.
//! - [`plan_rewind`]: the files that differ between the snapshot and the working tree now.
//! - [`apply_rewind`]: restores modified and deleted files by name (`git restore --source=<tree>
//!   --worktree`) and deletes files the turn added. Only paths inside the project are accepted.

use crate::system::proc::{Launcher, wrapped_command};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use ts_rs::TS;

const GIT_TIMEOUT: Duration = Duration::from_secs(60);

/// A working tree snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The tree object id.
    pub tree: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FileChange {
    /// Changed since the checkpoint: rewind puts the old content back.
    Modified,
    /// Removed since the checkpoint: rewind brings it back.
    Deleted,
    /// Created since the checkpoint: rewind deletes it.
    Added,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RewindFile {
    /// Relative to the project folder, forward slashes.
    pub path: String,
    pub change: FileChange,
}

/// Why a checkpoint or rewind failed.
#[derive(Debug, thiserror::Error)]
pub enum CheckpointError {
    #[error("git failed: {0}")]
    Git(String),
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Io(String),
}

struct Repo {
    /// The project folder (the chat's cwd).
    cwd: PathBuf,
    /// The repository root.
    top: PathBuf,
    /// The project folder relative to the root (`""` or `sub/dir/`).
    prefix: String,
}

async fn git(cwd: &Path, args: &[&str], index: Option<&Path>) -> Result<String, CheckpointError> {
    let mut all: Vec<String> = vec!["--literal-pathspecs".into(), "-c".into(), "core.quotepath=off".into()];
    all.extend(args.iter().map(|s| s.to_string()));
    let mut cmd = wrapped_command(&Launcher::new("git"), &all, Some(cwd));
    cmd.command_mut().stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0");
    if let Some(i) = index {
        cmd.command_mut().env("GIT_INDEX_FILE", i);
    }
    let mut child = cmd.spawn().map_err(|e| CheckpointError::Git(e.to_string()))?;
    let (mut out, mut err) = (child.stdout().take(), child.stderr().take());
    let run = async {
        let mut o = Vec::new();
        let mut e = Vec::new();
        if let Some(s) = out.as_mut() {
            s.read_to_end(&mut o).await?;
        }
        if let Some(s) = err.as_mut() {
            s.read_to_end(&mut e).await?;
        }
        let status = child.wait().await?;
        Ok::<_, std::io::Error>((status, o, e))
    };
    let (status, o, e) = match tokio::time::timeout(GIT_TIMEOUT, run).await {
        Ok(r) => r.map_err(|e| CheckpointError::Git(e.to_string()))?,
        Err(_) => {
            let _ = child.start_kill();
            return Err(CheckpointError::Git("git did not finish in time".into()));
        }
    };
    if !status.success() {
        return Err(CheckpointError::Git(String::from_utf8_lossy(&e).trim().to_string()));
    }
    Ok(String::from_utf8_lossy(&o).into_owned())
}

async fn open(cwd: &Path) -> Result<Option<Repo>, CheckpointError> {
    let Ok(top) = git(cwd, &["rev-parse", "--show-toplevel"], None).await else {
        return Ok(None);
    };
    let prefix = git(cwd, &["rev-parse", "--show-prefix"], None).await?.trim().to_string();
    Ok(Some(Repo { cwd: cwd.to_path_buf(), top: PathBuf::from(top.trim()), prefix }))
}

/// A temp index file that is removed when dropped.
struct TempIndex(PathBuf);

impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("idx.lock"));
    }
}

/// The whole working tree (not ignored files) as a tree object, through a private index.
async fn write_tree(repo: &Repo) -> Result<String, CheckpointError> {
    let tmp = TempIndex(std::env::temp_dir().join(format!("longhaul-checkpoint-{}.idx", uuid::Uuid::new_v4())));
    let real = git(&repo.top, &["rev-parse", "--git-path", "index"], None).await?;
    let real = repo.top.join(real.trim());
    if real.is_file() {
        // Read only copy: keeps git's stat cache so unchanged files are not hashed again.
        std::fs::copy(&real, &tmp.0).map_err(|e| CheckpointError::Io(e.to_string()))?;
    }
    git(&repo.top, &["add", "--all", "--", "."], Some(&tmp.0)).await?;
    Ok(git(&repo.top, &["write-tree"], Some(&tmp.0)).await?.trim().to_string())
}

/// Snapshots the working tree of the git repository that contains `cwd`. `None` outside a repository.
pub async fn snapshot(cwd: &Path) -> Result<Option<Snapshot>, CheckpointError> {
    let Some(repo) = open(cwd).await? else { return Ok(None) };
    Ok(Some(Snapshot { tree: write_tree(&repo).await? }))
}

/// Files under `cwd` that differ between the snapshot and now, sorted by path.
pub async fn plan_rewind(cwd: &Path, snap: &Snapshot) -> Result<Vec<RewindFile>, CheckpointError> {
    let repo = open(cwd).await?.ok_or_else(|| CheckpointError::Refused("This folder is not a git repository anymore.".into()))?;
    let now = write_tree(&repo).await?;
    let out = git(&repo.top, &["diff-tree", "-r", "-z", "--no-renames", "--name-status", &snap.tree, &now], None).await?;
    let mut parts = out.split('\0').filter(|s| !s.is_empty());
    let mut files = Vec::new();
    while let (Some(status), Some(path)) = (parts.next(), parts.next()) {
        let Some(rel) = path.strip_prefix(repo.prefix.as_str()) else { continue };
        let change = match status.chars().next() {
            Some('A') => FileChange::Added,
            Some('D') => FileChange::Deleted,
            _ => FileChange::Modified,
        };
        files.push(RewindFile { path: rel.to_string(), change });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// A relative path that stays inside the project: no `..`, no root, no drive.
fn inside(path: &str) -> bool {
    let p = Path::new(path);
    !path.is_empty() && !path.contains(':') && p.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Restores `files` to the snapshot. Modified and deleted files come back by name; added files are deleted.
pub async fn apply_rewind(cwd: &Path, snap: &Snapshot, files: &[RewindFile]) -> Result<(), CheckpointError> {
    if let Some(bad) = files.iter().find(|f| !inside(&f.path)) {
        return Err(CheckpointError::Refused(format!("{} is outside the project, so it was not touched.", bad.path)));
    }
    let repo = open(cwd).await?.ok_or_else(|| CheckpointError::Refused("This folder is not a git repository anymore.".into()))?;
    let restore: Vec<&str> = files.iter().filter(|f| f.change != FileChange::Added).map(|f| f.path.as_str()).collect();
    for chunk in restore.chunks(200) {
        let source = format!("--source={}", snap.tree);
        let mut args = vec!["restore", source.as_str(), "--worktree", "--"];
        args.extend(chunk.iter().copied());
        git(&repo.cwd, &args, None).await?;
    }
    for f in files.iter().filter(|f| f.change == FileChange::Added) {
        let full = repo.cwd.join(&f.path);
        if full.is_file() || full.is_symlink() {
            std::fs::remove_file(&full).map_err(|e| CheckpointError::Io(format!("Could not delete {}: {e}", f.path)))?;
        }
        // Remove folders the turn created and left empty, up to the project folder.
        let mut dir = full.parent().map(Path::to_path_buf);
        while let Some(d) = dir {
            if d == repo.cwd || !d.starts_with(&repo.cwd) || std::fs::remove_dir(&d).is_err() {
                break;
            }
            dir = d.parent().map(Path::to_path_buf);
        }
    }
    Ok(())
}
