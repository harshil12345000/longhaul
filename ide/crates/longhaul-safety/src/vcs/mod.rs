//! The git wrapper. Longhaul's only way to read or change a repository.
//!
//! Public API:
//! - [`Git::new`] records a repository root and refuses anything that is not exactly a root.
//! - Reads: [`Git::head`], [`Git::branch`], [`Git::is_clean`], [`Git::untracked`], [`Git::tracked`],
//!   [`Git::changed_since`], [`Git::file_hashes`], [`Git::tree_hash`], [`Git::meta_hash`].
//! - Writes: [`Git::create_branch`], [`Git::checkout`], [`Git::commit_paths`], [`Git::reset_hard`],
//!   [`Git::revert`]. Restore lives in [`crate::guard::restore`].
//!
//! Safety rules (plan review F1, DESIGN 19.1 C-9):
//! - Every write first runs `git rev-parse --show-toplevel` and refuses unless it is the recorded
//!   root (compared after canonicalizing, case insensitively on Windows).
//! - Every git child runs with `GIT_CEILING_DIRECTORIES` set to the parent of the root, with every
//!   inherited `GIT_*` variable removed, with hooks, fsmonitor and automatic gc turned off, with
//!   literal pathspecs, `CREATE_NO_WINDOW` on Windows and a timeout.
//! - Commits stage only the named paths (`git add` of exactly those paths, then `git commit --only`).
//!   There is no `add -A`, no `commit -a`, no `clean`, no push and no forced branch operation.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::paths::{PathError, normalize_rel, path_key, same_path};

/// How long one git command may run before it is killed.
pub const DEFAULT_GIT_TIMEOUT: Duration = Duration::from_secs(120);

/// A hooks path that can never hold a hook, so repository hooks never run under Longhaul.
#[cfg(windows)]
const NO_HOOKS: &str = "core.hooksPath=NUL";
#[cfg(not(windows))]
const NO_HOOKS: &str = "core.hooksPath=/dev/null";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Errors from the git wrapper.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The path is not exactly the root of a git work tree.
    #[error("{0} is not the root of a git repository")]
    NotRepoRoot(String),
    /// A safety rule refused the operation.
    #[error("refused: {0}")]
    Refused(String),
    /// Git ran and failed.
    #[error("git {args} failed ({code:?}): {stderr}")]
    Git { args: String, code: Option<i32>, stderr: String },
    /// Git did not finish in time and was killed.
    #[error("git {args} took longer than {ms} ms and was stopped")]
    Timeout { args: String, ms: u128 },
    /// Nothing among the named paths differs from HEAD.
    #[error("nothing to commit in the named paths")]
    NothingToCommit,
    /// HEAD is not on a branch.
    #[error("HEAD is detached")]
    DetachedHead,
    /// A path was refused.
    #[error(transparent)]
    Path(#[from] PathError),
    /// Git printed something that is not UTF-8 where text was expected.
    #[error("git printed output that is not UTF-8")]
    NotUtf8,
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// Result type of this module.
pub type Result<T> = std::result::Result<T, Error>;

struct Out {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// A handle on one repository root. Cheap to clone.
#[derive(Clone, Debug)]
pub struct Git {
    root: PathBuf,
    key: String,
    ceiling: OsString,
    timeout: Duration,
}

impl Git {
    /// Opens `repo`, which must be exactly the root of a git work tree (not a subfolder, not a
    /// plain folder inside another repository, not a bare repository).
    pub fn new(repo: &Path) -> Result<Git> {
        Self::with_timeout(repo, DEFAULT_GIT_TIMEOUT)
    }

    /// Like [`Git::new`] with a custom per command timeout.
    pub fn with_timeout(repo: &Path, timeout: Duration) -> Result<Git> {
        let not_root = || Error::NotRepoRoot(repo.display().to_string());
        let canon = fs::canonicalize(repo).map_err(|_| not_root())?;
        if !canon.is_dir() {
            return Err(not_root());
        }
        let root = strip_verbatim(&canon);
        let ceiling = root.parent().map(|p| p.as_os_str().to_owned()).unwrap_or_default();
        let git = Git { key: root_key(&root), root, ceiling, timeout };
        git.ensure_root()?;
        Ok(git)
    }

    /// The canonical repository root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Refuses unless git, started in the root, reports exactly the root as its top level.
    /// Every write calls this first.
    pub fn ensure_root(&self) -> Result<()> {
        let not_root = || Error::NotRepoRoot(self.root.display().to_string());
        let out = self.raw(&["rev-parse", "--show-toplevel"], None)?;
        if out.code != Some(0) {
            return Err(not_root());
        }
        let top = String::from_utf8(out.stdout).map_err(|_| Error::NotUtf8)?;
        let top = top.trim_end_matches(['\r', '\n']);
        let canon = fs::canonicalize(top).map_err(|_| not_root())?;
        if root_key(&strip_verbatim(&canon)) != self.key {
            return Err(not_root());
        }
        Ok(())
    }

    // --------------------------------------------------------------------------------------------
    // Reads
    // --------------------------------------------------------------------------------------------

    /// The full sha of HEAD.
    pub fn head(&self) -> Result<String> {
        self.text(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
    }

    /// The short name of the current branch, or [`Error::DetachedHead`].
    pub fn branch(&self) -> Result<String> {
        let args = ["symbolic-ref", "--quiet", "--short", "HEAD"];
        let out = self.raw(&args, None)?;
        match out.code {
            Some(0) => Ok(utf8(out.stdout)?.trim_end().to_string()),
            Some(1) => Err(Error::DetachedHead),
            code => Err(git_error(&args, code, &out.stderr)),
        }
    }

    /// True when there is nothing modified, staged or untracked (ignored files do not count).
    pub fn is_clean(&self) -> Result<bool> {
        let out = self.ok(&["status", "--porcelain=v1", "-z", "--untracked-files=all"], None)?;
        Ok(out.is_empty())
    }

    /// Untracked files that are not ignored, repository relative with forward slashes.
    pub fn untracked(&self) -> Result<BTreeSet<String>> {
        Ok(nul_split(self.ok(&["ls-files", "-z", "--others", "--exclude-standard"], None)?)?.into_iter().collect())
    }

    /// Files in the index.
    pub fn tracked(&self) -> Result<BTreeSet<String>> {
        Ok(nul_split(self.ok(&["ls-files", "-z", "--cached"], None)?)?.into_iter().collect())
    }

    /// Files whose working tree content differs from commit `sha`, plus untracked files. Sorted.
    pub fn changed_since(&self, sha: &str) -> Result<Vec<String>> {
        let full = self.resolve_commit(sha)?;
        let args = ["diff", "--name-only", "-z", "--no-renames", "--no-ext-diff", "--no-textconv", full.as_str(), "--"];
        let mut set: BTreeSet<String> = nul_split(self.ok(&args, None)?)?.into_iter().collect();
        set.extend(self.untracked()?);
        Ok(set.into_iter().collect())
    }

    /// Content hash of every tracked and every untracked, non ignored file that exists on disk,
    /// keyed by repository relative path. Bytes are hashed as they are on disk (no line ending
    /// conversion). A symlink hashes its target, a submodule folder hashes as `dir`.
    pub fn file_hashes(&self) -> Result<BTreeMap<String, String>> {
        let listed = self.ok(&["ls-files", "-z", "--cached", "--others", "--exclude-standard"], None)?;
        let paths: BTreeSet<String> = nul_split(listed)?.into_iter().collect();
        let mut map = BTreeMap::new();
        for p in paths {
            if let Some(h) = hash_entry(&self.root.join(&p))? {
                map.insert(p, h);
            }
        }
        Ok(map)
    }

    /// sha256 over the sorted (relative path, content hash) pairs of [`Git::file_hashes`].
    /// Ignored files and `.git` are excluded.
    pub fn tree_hash(&self) -> Result<String> {
        let mut h = Sha256::new();
        for (path, digest) in self.file_hashes()? {
            h.update(path.as_bytes());
            h.update([0u8]);
            h.update(digest.as_bytes());
            h.update([b'\n']);
        }
        Ok(hex::encode(h.finalize()))
    }

    /// sha256 over the git files that change what git does or sees: `config`, `info/exclude`
    /// and `info/attributes`. An episode that edits them could hide files or run commands.
    pub fn meta_hash(&self) -> Result<String> {
        let dir = self.text(&["rev-parse", "--git-common-dir"])?;
        let dir = {
            let p = PathBuf::from(&dir);
            if p.is_absolute() { p } else { self.root.join(p) }
        };
        let mut h = Sha256::new();
        for name in ["config", "info/exclude", "info/attributes"] {
            h.update(name.as_bytes());
            h.update([0u8]);
            match fs::read(dir.join(name)) {
                Ok(bytes) => h.update(Sha256::digest(&bytes)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => h.update(b"missing"),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(hex::encode(h.finalize()))
    }

    // --------------------------------------------------------------------------------------------
    // Writes. Each one calls `ensure_root` first.
    // --------------------------------------------------------------------------------------------

    /// Creates branch `name` at revision `from`. Never overwrites an existing branch and never
    /// switches to it (see [`Git::checkout`]).
    pub fn create_branch(&self, name: &str, from: &str) -> Result<()> {
        self.ensure_root()?;
        self.check_branch_name(name)?;
        if self.local_branch_exists(name)? {
            return Err(Error::Refused(format!("the branch {name} already exists")));
        }
        let sha = self.resolve_commit(from)?;
        self.ok(&["branch", "--no-track", name, &sha], None)?;
        Ok(())
    }

    /// Switches to the existing local branch `name`. Uncommitted changes are carried over by git
    /// or the switch fails; nothing is forced.
    pub fn checkout(&self, name: &str) -> Result<()> {
        self.ensure_root()?;
        self.check_branch_name(name)?;
        if !self.local_branch_exists(name)? {
            return Err(Error::Refused(format!("there is no local branch {name}")));
        }
        self.ok(&["checkout", "-q", "--no-guess", name, "--"], None)?;
        Ok(())
    }

    /// Stages exactly `paths` (new, modified or deleted) and commits only them, even if other
    /// changes are staged. Returns the new HEAD sha. [`Error::NothingToCommit`] when none of the
    /// paths differs from HEAD.
    pub fn commit_paths(&self, message: &str, paths: &[String]) -> Result<String> {
        let norm = paths.iter().map(|p| normalize_rel(p)).collect::<std::result::Result<Vec<_>, _>>()?;
        self.ensure_root()?;
        if norm.is_empty() {
            return Err(Error::NothingToCommit);
        }
        if message.trim().is_empty() {
            return Err(Error::Refused("a commit needs a message".into()));
        }
        let spec = nul_join(&norm);
        let from_stdin = ["--pathspec-from-file=-", "--pathspec-file-nul"];
        // A path that is neither on disk nor in the index was already staged as deleted (`git rm`, `git mv`):
        // `git add` would refuse it, and the commit below takes its deletion from the index.
        let index: std::collections::HashSet<String> = self.tracked()?.iter().map(|p| path_key(p)).collect();
        let to_add: Vec<String> = norm.iter().filter(|p| self.root.join(p.as_str()).exists() || index.contains(&path_key(p))).cloned().collect();
        if !to_add.is_empty() {
            let mut add = vec!["add"];
            add.extend(from_stdin);
            self.ok(&add, Some(nul_join(&to_add)))?;
        }

        let staged = nul_split(self.ok(&["diff", "--cached", "--name-only", "-z", "--no-renames"], None)?)?;
        let touches = |p: &str| {
            let dir = format!("{}/", path_key(p));
            staged.iter().any(|s| same_path(s, p) || path_key(s).starts_with(&dir))
        };
        if !norm.iter().any(|p| touches(p)) {
            return Err(Error::NothingToCommit);
        }
        let mut commit = vec!["commit", "-q", "--no-verify", "--only", "-m", message];
        commit.extend(from_stdin);
        self.ok(&commit, Some(spec))?;
        self.head()
    }

    /// `git reset --hard` to commit `sha`. Untracked files are left alone.
    pub fn reset_hard(&self, sha: &str) -> Result<()> {
        self.ensure_root()?;
        let full = self.resolve_commit(sha)?;
        self.ok(&["reset", "-q", "--hard", &full], None)?;
        Ok(())
    }

    /// `git revert` of commit `sha`; returns the new HEAD. On a conflict the revert is aborted.
    pub fn revert(&self, sha: &str) -> Result<String> {
        self.ensure_root()?;
        let full = self.resolve_commit(sha)?;
        let args = ["revert", "--no-edit", full.as_str()];
        let out = self.raw(&args, None)?;
        if out.code != Some(0) {
            let _ = self.raw(&["revert", "--abort"], None);
            return Err(git_error(&args, out.code, &out.stderr));
        }
        self.head()
    }

    // --------------------------------------------------------------------------------------------
    // Internals
    // --------------------------------------------------------------------------------------------

    /// The full sha of `rev`, which must name a commit. Options are never accepted as revisions.
    pub fn resolve_commit(&self, rev: &str) -> Result<String> {
        if rev.is_empty() || rev.starts_with('-') || rev.contains(['\0', '\n']) {
            return Err(Error::Refused(format!("{rev:?} is not a revision")));
        }
        let spec = format!("{rev}^{{commit}}");
        let out = self.raw(&["rev-parse", "--verify", "--quiet", &spec], None)?;
        if out.code != Some(0) {
            return Err(Error::Refused(format!("{rev} is not a commit in this repository")));
        }
        Ok(utf8(out.stdout)?.trim_end().to_string())
    }

    fn check_branch_name(&self, name: &str) -> Result<()> {
        let bad = || Error::Refused(format!("{name:?} is not a valid branch name"));
        if name.is_empty() || name.starts_with('-') || name == "HEAD" {
            return Err(bad());
        }
        let out = self.raw(&["check-ref-format", &format!("refs/heads/{name}")], None)?;
        if out.code != Some(0) {
            return Err(bad());
        }
        Ok(())
    }

    fn local_branch_exists(&self, name: &str) -> Result<bool> {
        let out = self.raw(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}")], None)?;
        Ok(out.code == Some(0))
    }

    fn text(&self, args: &[&str]) -> Result<String> {
        Ok(utf8(self.ok(args, None)?)?.trim_end().to_string())
    }

    fn ok(&self, args: &[&str], stdin: Option<Vec<u8>>) -> Result<Vec<u8>> {
        let out = self.raw(args, stdin)?;
        if out.code != Some(0) {
            return Err(git_error(args, out.code, &out.stderr));
        }
        Ok(out.stdout)
    }

    /// Runs git in the root, confined, with a timeout. Does not check the exit code.
    fn raw(&self, args: &[&str], stdin: Option<Vec<u8>>) -> Result<Out> {
        let mut cmd = Command::new("git");
        cmd.current_dir(&self.root);
        for (k, _) in std::env::vars_os() {
            if k.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
                cmd.env_remove(&k);
            }
        }
        cmd.env("GIT_CEILING_DIRECTORIES", &self.ceiling)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_LITERAL_PATHSPECS", "1")
            .env("GIT_OPTIONAL_LOCKS", "0");
        cmd.args(["-c", NO_HOOKS, "-c", "core.fsmonitor=false", "-c", "gc.auto=0", "-c", "maintenance.auto=false"]);
        cmd.args(["-c", "core.quotePath=false", "-c", "advice.detachedHead=false"]);
        cmd.args(args);
        cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn()?;
        if let (Some(data), Some(mut pipe)) = (stdin, child.stdin.take()) {
            std::thread::spawn(move || {
                // A write error means git exited early; its exit code reports why.
                let _ = pipe.write_all(&data);
            });
        }
        let (tx, rx) = mpsc::channel::<(bool, Vec<u8>)>();
        let readers = [(true, child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>)), (
            false,
            child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
        )];
        for (is_out, pipe) in readers {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                if let Some(mut p) = pipe {
                    let _ = p.read_to_end(&mut buf);
                }
                let _ = tx.send((is_out, buf));
            });
        }
        drop(tx);

        let deadline = Instant::now() + self.timeout;
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        for _ in 0..2 {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok((true, b)) => stdout = b,
                Ok((false, b)) => stderr = b,
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Error::Timeout { args: args.join(" "), ms: self.timeout.as_millis() });
                }
            }
        }
        let status = child.wait()?;
        Ok(Out { code: status.code(), stdout, stderr })
    }
}

fn git_error(args: &[&str], code: Option<i32>, stderr: &[u8]) -> Error {
    Error::Git { args: args.join(" "), code, stderr: String::from_utf8_lossy(stderr).trim().to_string() }
}

fn utf8(bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|_| Error::NotUtf8)
}

fn nul_split(bytes: Vec<u8>) -> Result<Vec<String>> {
    utf8(bytes).map(|s| s.split('\0').filter(|p| !p.is_empty()).map(str::to_string).collect())
}

fn nul_join(paths: &[String]) -> Vec<u8> {
    let mut v = Vec::new();
    for p in paths {
        v.extend_from_slice(p.as_bytes());
        v.push(0);
    }
    v
}

/// Content hash of one entry, or `None` when it does not exist.
fn hash_entry(path: &Path) -> Result<Option<String>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if meta.file_type().is_symlink() {
        let target = fs::read_link(path)?;
        let digest = Sha256::digest(target.to_string_lossy().as_bytes());
        return Ok(Some(format!("link:{}", hex::encode(digest))));
    }
    if meta.is_dir() {
        return Ok(Some("dir".to_string()));
    }
    Ok(Some(hash_file(path)?))
}

/// sha256 of a file's bytes, streamed. Lowercase hex.
pub fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Drops the `\\?\` prefix Windows canonical paths carry, so git and people can read them.
pub(crate) fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

fn root_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/').to_string();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_verbatim_prefixes() {
        assert_eq!(strip_verbatim(Path::new(r"\\?\C:\a\b")), PathBuf::from(r"C:\a\b"));
        assert_eq!(strip_verbatim(Path::new(r"\\?\UNC\srv\share")), PathBuf::from(r"\\srv\share"));
        assert_eq!(strip_verbatim(Path::new("/tmp/x")), PathBuf::from("/tmp/x"));
    }

    #[test]
    fn root_keys_ignore_separators_and_trailing_slash() {
        assert_eq!(root_key(Path::new("/a/b/")), root_key(Path::new("/a/b")));
    }

    #[test]
    fn nul_helpers_round_trip() {
        let v = vec!["a b".to_string(), "ü/x".to_string()];
        assert_eq!(nul_split(nul_join(&v)).unwrap(), v);
    }
}
