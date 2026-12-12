//! Running the `git` program: one child process at a time, in a Job Object that dies with it, with no
//! console window, no prompts, a time limit and a cap on how much output is kept.
//!
//! Only a short list of git subcommands can be run at all (see [`ALLOWED`]): this module is the one place
//! where `git` is started, so the rule "no push, no checkout, no reset, no stage all" is enforced here and
//! not only by the callers.

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use process_wrap::tokio::CommandWrap;
use tokio::io::AsyncReadExt;

/// Default time limit for one git call.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
/// How much of stdout is kept. A diff longer than this is cut and the caller says so.
pub const OUTPUT_CAP: usize = 4 * 1024 * 1024;
const STDERR_CAP: usize = 64 * 1024;

/// The only subcommands this module may run. Everything that moves history or the work tree
/// (`push`, `checkout`, `reset`, `merge`, `rebase`, `clean`, `switch`, `stash` ...) is left out on purpose.
/// `restore` appears here but is only ever called with `--staged`, and `rm` only with `--cached`.
pub const ALLOWED: &[&str] = &["status", "diff", "log", "branch", "add", "restore", "rm", "commit", "rev-parse", "ls-files"];

/// Arguments that would widen a command to "everything" or skip a safety check.
const REFUSED_ARGS: &[&str] = &["-A", "--all", "-a", ".", "--force", "-f", "--no-verify"];

/// Why a git call failed. `Display` is the plain sentence shown to the person.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    /// `git` is not installed or not on PATH.
    #[error("Git was not found. Install Git for Windows and restart Longhaul.")]
    NotInstalled,
    /// The folder is not inside a git repository.
    #[error("this folder is not a git repository")]
    NotARepo,
    /// The folder does not exist.
    #[error("the folder {0} does not exist")]
    BadFolder(String),
    /// The call was refused before git ran: a command or argument this module does not allow.
    #[error("{0}")]
    Refused(String),
    /// Something the caller passed is not usable (an empty message, no paths, a bad path).
    #[error("{0}")]
    BadInput(String),
    /// Git did not finish in time and was stopped.
    #[error("git took longer than {0} seconds and was stopped")]
    Timeout(u64),
    /// Git ran and reported an error. The text is what git printed, trimmed.
    #[error("{0}")]
    Failed(String),
    /// Git could not be started.
    #[error("could not run git: {0}")]
    Io(#[from] std::io::Error),
}

/// What a finished git call produced.
#[derive(Debug)]
pub struct GitOutput {
    /// Exit code, `None` when the process was ended by a signal.
    pub code: Option<i32>,
    /// What git printed on stdout (at most [`OUTPUT_CAP`] bytes).
    pub stdout: Vec<u8>,
    /// True when stdout hit [`OUTPUT_CAP`] and the rest was dropped.
    pub truncated: bool,
    /// What git printed on stderr, trimmed (at most 64 KB).
    pub stderr: String,
}

impl GitOutput {
    /// Stdout as text (invalid UTF-8 is replaced).
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// Options for one call.
#[derive(Clone, Copy, Debug)]
pub struct RunOpts {
    /// How long git may run before it is stopped.
    pub timeout: Duration,
    /// Read only commands pass `false`: git then does not take the index lock to refresh stat data, so a
    /// status poll never collides with an agent that is committing at the same moment.
    pub optional_locks: bool,
    /// Exit codes besides 0 that count as success (`git diff --no-index` exits 1 when files differ).
    pub ok_codes: &'static [i32],
}

impl Default for RunOpts {
    fn default() -> Self {
        Self { timeout: DEFAULT_TIMEOUT, optional_locks: true, ok_codes: &[] }
    }
}

impl RunOpts {
    /// For commands that only read.
    pub fn read_only() -> Self {
        Self { optional_locks: false, ..Self::default() }
    }
}

/// Find the first subcommand in `args`, skipping global options such as `-c key=value`.
fn subcommand(args: &[OsString]) -> Option<String> {
    let mut it = args.iter().map(|a| a.to_string_lossy().into_owned());
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-c" | "-C" => {
                it.next();
            }
            a if a.starts_with('-') => {}
            _ => return Some(arg),
        }
    }
    None
}

/// Check a call against the allow list. Public so callers and tests can ask without starting git.
pub fn check_allowed(args: &[OsString]) -> Result<(), GitError> {
    let Some(sub) = subcommand(args) else {
        return Err(GitError::Refused("no git command given".into()));
    };
    if !ALLOWED.contains(&sub.as_str()) {
        return Err(GitError::Refused(format!("git {sub} is not something Longhaul does from the files view")));
    }
    // Arguments before `--` are options; after it they are file names and are checked by the callers. The
    // value after `-m`, `-c` or `-n` is data (a message, a setting, a count), not an option.
    let mut options = args.iter().map(|a| a.to_string_lossy()).take_while(|a| a != "--");
    while let Some(arg) = options.next() {
        if matches!(arg.as_ref(), "-m" | "-c" | "-n") {
            options.next();
            continue;
        }
        if REFUSED_ARGS.contains(&arg.as_ref()) {
            return Err(GitError::Refused(format!("git {sub} {arg} is not allowed: name the files instead")));
        }
    }
    Ok(())
}

/// Run `git <args>` in `cwd`.
pub async fn run_git(cwd: &Path, args: &[OsString], opts: RunOpts) -> Result<GitOutput, GitError> {
    check_allowed(args)?;
    if !cwd.is_dir() {
        return Err(GitError::BadFolder(cwd.to_string_lossy().into_owned()));
    }
    let git = which::which("git").map_err(|_| GitError::NotInstalled)?;

    let mut command = CommandWrap::with_new(git, |c| {
        c.args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_PAGER", "cat")
            .env("LC_ALL", "C");
        if !opts.optional_locks {
            c.env("GIT_OPTIONAL_LOCKS", "0");
        }
    });
    #[cfg(windows)]
    {
        use process_wrap::tokio::{CreationFlags, JobObject};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.wrap(CreationFlags(CREATE_NO_WINDOW)).wrap(JobObject);
    }
    command.wrap(process_wrap::tokio::KillOnDrop);

    let mut child = command.spawn()?;
    let mut stdout = child.stdout().take();
    let mut stderr = child.stderr().take();

    let work = async {
        // Read both pipes at once so neither can fill up and block git. When stdout reaches the cap git is
        // stopped on the spot: otherwise it would wait forever for a reader and stderr would never end.
        let read_stdout = async {
            let mut buf = Vec::new();
            if let Some(out) = stdout.as_mut() {
                out.take(OUTPUT_CAP as u64 + 1).read_to_end(&mut buf).await?;
            }
            let truncated = buf.len() > OUTPUT_CAP;
            if truncated {
                buf.truncate(OUTPUT_CAP);
                let _ = child.start_kill();
            }
            std::io::Result::Ok((buf, truncated))
        };
        let read_stderr = async {
            match stderr.as_mut() {
                Some(err) => drain_keeping(err, STDERR_CAP).await,
                None => std::io::Result::Ok(Vec::new()),
            }
        };
        let (out, err) = tokio::join!(read_stdout, read_stderr);
        let ((out, truncated), err) = (out?, err?);
        let status = child.wait().await?;
        std::io::Result::Ok((status.code(), out, truncated, err))
    };

    match tokio::time::timeout(opts.timeout, work).await {
        Err(_) => {
            let _ = child.start_kill();
            Err(GitError::Timeout(opts.timeout.as_secs().max(1)))
        }
        Ok(Err(e)) => Err(e.into()),
        Ok(Ok((code, stdout, truncated, stderr))) => {
            let stderr = String::from_utf8_lossy(&stderr).trim().to_string();
            let success = code == Some(0) || code.is_some_and(|c| opts.ok_codes.contains(&c)) || truncated;
            if success {
                Ok(GitOutput { code, stdout, truncated, stderr })
            } else if stderr.to_ascii_lowercase().contains("not a git repository") {
                Err(GitError::NotARepo)
            } else {
                // Some failures (`nothing to commit`) are explained on stdout, not stderr.
                let detail = if stderr.is_empty() { String::from_utf8_lossy(&stdout).trim().to_string() } else { stderr };
                Err(GitError::Failed(plain_error(&detail, code)))
            }
        }
    }
}

/// Read `reader` to its end, keeping only the first `cap` bytes (so a chatty process never blocks on a full pipe).
async fn drain_keeping<R: tokio::io::AsyncRead + Unpin>(reader: &mut R, cap: usize) -> std::io::Result<Vec<u8>> {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = reader.read(&mut chunk).await?;
        if n == 0 {
            return Ok(kept);
        }
        let room = cap.saturating_sub(kept.len());
        kept.extend_from_slice(&chunk[..n.min(room)]);
    }
}

/// Git's own words, without the `fatal:` and `error:` prefixes and without a stack of hints.
fn plain_error(stderr: &str, code: Option<i32>) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("hint:"))
        .map(|l| l.strip_prefix("fatal: ").or_else(|| l.strip_prefix("error: ")).unwrap_or(l))
        .collect();
    if lines.is_empty() {
        format!("git stopped with exit code {}", code.map_or("unknown".to_string(), |c| c.to_string()))
    } else {
        lines.join("\n")
    }
}
