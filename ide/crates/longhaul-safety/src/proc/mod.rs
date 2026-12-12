//! Process trees that die as a whole.
//!
//! Public API:
//! - [`run_tree`] runs one command line through the platform shell (`cmd.exe /D /S /C` on Windows,
//!   `/bin/sh -c` elsewhere) with a cleared environment, a timeout and capped output.
//! - [`base_env`] builds the environment a child gets: a small fixed set the shell and toolchains
//!   need, plus the names the caller allows. Nothing else is inherited, so secrets in the parent's
//!   environment stay there.
//! - [`RawOutcome`] is what came back.
//!
//! The child is wrapped with `process-wrap`: a Job Object with kill on close and `CREATE_NO_WINDOW`
//! on Windows, a new process group elsewhere, and kill on drop everywhere. On a timeout the whole
//! tree is killed, and when the future is dropped the job handle closes and Windows kills the tree.
//! A run is only finished when every process in the tree has exited: a background grandchild keeps
//! it open until the timeout.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use process_wrap::tokio::{CommandWrap, KillOnDrop};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Variables every child gets when they are set in the parent.
#[cfg(windows)]
const BASE_ENV: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SystemRoot",
    "SystemDrive",
    "windir",
    "ComSpec",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "USERNAME",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "CommonProgramFiles",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    "OS",
    "CARGO_HOME",
    "RUSTUP_HOME",
];
#[cfg(not(windows))]
const BASE_ENV: &[&str] =
    &["PATH", "HOME", "USER", "LOGNAME", "LANG", "LC_ALL", "TMPDIR", "SHELL", "TERM", "CARGO_HOME", "RUSTUP_HOME"];

/// How long to wait for the tree to go after a kill, and for the output pipes to close.
const AFTER_KILL: Duration = Duration::from_secs(10);

/// Errors from running a process tree.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the folder {0} does not exist")]
    BadCwd(String),
    #[error("could not start the command: {0}")]
    Spawn(std::io::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// What a process tree did. `output` is stdout and stderr interleaved as they arrived, capped,
/// not yet redacted (the oracle runner redacts).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawOutcome {
    /// The root's exit code. `None` after a timeout or when killed by a signal.
    pub exit_code: Option<i32>,
    pub output: String,
    pub duration_ms: u64,
    pub timed_out: bool,
    /// True when bytes were dropped from the middle of the output.
    pub truncated: bool,
    /// Process id of the root (the shell), for logs.
    pub pid: Option<u32>,
}

/// The environment for a child: [`BASE_ENV`] plus every name in `allow`, with the values the
/// parent has. Names compare case insensitively on Windows.
pub fn base_env(allow: &[String]) -> Vec<(String, String)> {
    let wanted = |name: &str| {
        let eq = |a: &str| if cfg!(windows) { a.eq_ignore_ascii_case(name) } else { a == name };
        BASE_ENV.iter().any(|b| eq(b)) || allow.iter().any(|a| eq(a))
    };
    std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .filter(|(k, _)| wanted(k))
        .collect()
}

/// Runs `cmd` in `cwd` through the platform shell. See the module docs.
///
/// `env` is the complete environment of the child (use [`base_env`]). `cap` bounds the output:
/// when exceeded, the first half and the last half are kept, cut at line ends where possible,
/// with a marker saying how many bytes were left out.
pub async fn run_tree(cmd: &str, cwd: &Path, timeout: Duration, cap: usize, env: &[(String, String)]) -> Result<RawOutcome, Error> {
    if !cwd.is_dir() {
        return Err(Error::BadCwd(cwd.display().to_string()));
    }
    let start = Instant::now();
    let mut command = shell(cmd);
    command
        .current_dir(cwd)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut wrap = CommandWrap::from(command);
    #[cfg(windows)]
    {
        use process_wrap::tokio::{CreationFlags, JobObject};
        wrap.wrap(CreationFlags(CREATE_NO_WINDOW));
        wrap.wrap(JobObject);
    }
    #[cfg(unix)]
    {
        wrap.wrap(process_wrap::tokio::ProcessGroup::leader());
    }
    wrap.wrap(KillOnDrop);
    let mut child = wrap.spawn().map_err(Error::Spawn)?;
    let pid = child.id();

    let capture = Arc::new(Mutex::new(Capture::new(cap)));
    let mut readers = Vec::new();
    if let Some(out) = child.stdout().take() {
        readers.push(tokio::spawn(pump(out, capture.clone())));
    }
    if let Some(err) = child.stderr().take() {
        readers.push(tokio::spawn(pump(err, capture.clone())));
    }

    let finished = tokio::time::timeout(timeout, async {
        for r in readers.iter_mut() {
            let _ = r.await;
        }
        child.wait().await
    })
    .await;
    let (status, timed_out) = match finished {
        Ok(Ok(status)) => (Some(status), false),
        Ok(Err(e)) => return Err(Error::Io(e)),
        Err(_) => (None, true),
    };
    // Kill whatever is left of the tree. After a clean exit the tree is already empty and this
    // does nothing; it is what makes "no process outlives its run" hold on every platform.
    let _ = child.start_kill();
    if timed_out {
        let _ = tokio::time::timeout(AFTER_KILL, child.wait()).await;
    }
    for mut r in readers {
        // A finished handle must not be polled again; its bytes are already in the capture.
        if r.is_finished() {
            continue;
        }
        if tokio::time::timeout(AFTER_KILL, &mut r).await.is_err() {
            r.abort();
        }
    }
    let (output, truncated) = lock(&capture).render();
    Ok(RawOutcome {
        exit_code: if timed_out { None } else { status.and_then(|s| s.code()) },
        output,
        duration_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
        timed_out,
        truncated,
        pid,
    })
}

#[cfg(windows)]
fn shell(cmd: &str) -> tokio::process::Command {
    let cmd_exe = std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("System32").join("cmd.exe"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("cmd.exe"));
    let mut c = tokio::process::Command::new(cmd_exe);
    // /D skips AutoRun, /S makes cmd strip exactly the outer quotes and run the rest as typed.
    c.raw_arg(format!("/D /S /C \"{cmd}\""));
    c
}

#[cfg(not(windows))]
fn shell(cmd: &str) -> tokio::process::Command {
    let mut c = tokio::process::Command::new(PathBuf::from("/bin/sh"));
    c.arg("-c").arg(cmd);
    c
}

async fn pump(mut pipe: impl AsyncRead + Unpin, capture: Arc<Mutex<Capture>>) {
    let mut buf = vec![0u8; 8192];
    loop {
        match pipe.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => lock(&capture).push(&buf[..n]),
        }
    }
}

fn lock(c: &Mutex<Capture>) -> std::sync::MutexGuard<'_, Capture> {
    // A reader that panicked mid push leaves bytes that are still valid to show.
    c.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Keeps the first `cap / 2` bytes and the last `cap - cap / 2` bytes of a stream.
#[derive(Debug)]
pub(crate) struct Capture {
    head_cap: usize,
    tail_cap: usize,
    head: Vec<u8>,
    tail: Vec<u8>,
    total: u64,
}

impl Capture {
    pub(crate) fn new(cap: usize) -> Self {
        let head_cap = cap / 2;
        Capture { head_cap, tail_cap: cap - head_cap, head: Vec::new(), tail: Vec::new(), total: 0 }
    }

    pub(crate) fn push(&mut self, mut data: &[u8]) {
        self.total += data.len() as u64;
        if self.head.len() < self.head_cap {
            let n = (self.head_cap - self.head.len()).min(data.len());
            self.head.extend_from_slice(&data[..n]);
            data = &data[n..];
        }
        if data.is_empty() {
            return;
        }
        self.tail.extend_from_slice(data);
        if self.tail.len() > self.tail_cap.saturating_mul(2).max(64 * 1024) {
            let excess = self.tail.len() - self.tail_cap;
            self.tail.drain(..excess);
        }
    }

    /// The text and whether anything was dropped.
    pub(crate) fn render(&self) -> (String, bool) {
        let kept = (self.head.len() + self.tail.len()) as u64;
        if self.total == kept && self.tail.len() <= self.tail_cap {
            let mut all = self.head.clone();
            all.extend_from_slice(&self.tail);
            let text = String::from_utf8_lossy(&all).into_owned();
            return (keep_head(text, self.head_cap + self.tail_cap), false);
        }
        let mut head: &[u8] = &self.head;
        let mut tail: &[u8] = &self.tail[self.tail.len().saturating_sub(self.tail_cap)..];
        // Cut at line ends when one is close, so a secret is not split across the marker.
        if let Some(i) = head.iter().rposition(|&b| b == b'\n')
            && i >= head.len() / 2
        {
            head = &head[..=i];
        }
        if let Some(i) = tail.iter().position(|&b| b == b'\n')
            && i < tail.len() / 2
        {
            tail = &tail[i + 1..];
        }
        // Never split a UTF-8 character at either cut.
        if let Err(e) = std::str::from_utf8(head)
            && e.error_len().is_none()
        {
            head = &head[..e.valid_up_to()];
        }
        let skip = tail.iter().take(3).take_while(|&&b| b & 0b1100_0000 == 0b1000_0000).count();
        tail = &tail[skip..];
        let omitted = self.total - (head.len() + tail.len()) as u64;
        let head_s = keep_head(String::from_utf8_lossy(head).into_owned(), self.head_cap);
        let tail_s = keep_tail(String::from_utf8_lossy(tail).into_owned(), self.tail_cap);
        let sep = if head_s.ends_with('\n') || head_s.is_empty() { "" } else { "\n" };
        (format!("{head_s}{sep}[... {omitted} bytes omitted ...]\n{tail_s}"), true)
    }
}

/// The first `max` bytes of `s`, cut at a character boundary.
pub(crate) fn keep_head(mut s: String, max: usize) -> String {
    if s.len() > max {
        let mut cut = max;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
    }
    s
}

/// The last `max` bytes of `s`, cut at a character boundary.
fn keep_tail(s: String, max: usize) -> String {
    if s.len() <= max {
        return s;
    }
    let mut start = s.len() - max;
    while !s.is_char_boundary(start) {
        start += 1;
    }
    s[start..].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_keeps_everything_under_the_cap() {
        let mut c = Capture::new(100);
        c.push(b"hello ");
        c.push(b"world");
        assert_eq!(c.render(), ("hello world".to_string(), false));
    }

    #[test]
    fn capture_keeps_head_and_tail_over_the_cap() {
        let mut c = Capture::new(20);
        c.push(b"0123456789");
        for _ in 0..1000 {
            c.push(b"abcdefghij");
        }
        c.push(b"ZYXWVUTSRQ");
        let (text, truncated) = c.render();
        assert!(truncated);
        assert!(text.starts_with("0123456789"));
        assert!(text.ends_with("ZYXWVUTSRQ"));
        assert!(text.contains("10000 bytes omitted"), "{text}");
    }

    #[test]
    fn capture_never_splits_a_character() {
        let mut c = Capture::new(7);
        c.push("ééééééééé".as_bytes());
        let (text, _) = c.render();
        assert!(!text.contains('\u{FFFD}'), "{text}");
    }

    #[test]
    fn base_env_is_an_allowlist() {
        let env = base_env(&[]);
        assert!(env.iter().any(|(k, _)| k.eq_ignore_ascii_case("PATH")));
        assert!(!env.iter().any(|(k, _)| k == "CARGO_PKG_NAME"));
        let env = base_env(&["CARGO_PKG_NAME".to_string()]);
        assert!(env.iter().any(|(k, _)| k == "CARGO_PKG_NAME"));
    }
}
