//! Child process plumbing shared by the CLI adapters.
//!
//! - [`resolve_program`]: finds a CLI on `PATH` (on Windows also `.exe`, `.cmd`, `.bat`; an npm `.cmd`
//!   shim is resolved to the `.exe` it launches, so arguments never pass through `cmd.exe`).
//! - [`run`]: spawns one process tree in its own Job Object (Windows, `CREATE_NO_WINDOW`, kill on
//!   drop), writes stdin, reads stdout line by line with a byte cap per line, keeps the tail of stderr,
//!   and kills the whole tree when the lease expires.
//!
//! On other platforms only the direct child is killed on drop (process groups are not enabled in this
//! crate's `process-wrap` features).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// Default cap for one stdout line (16 MB). A longer line is dropped, not buffered.
pub const DEFAULT_MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
/// How much of stderr is kept (the tail).
pub const STDERR_CAP: usize = 64 * 1024;
/// How long to wait for a killed tree to be reaped.
const REAP_WAIT: Duration = Duration::from_secs(10);

/// What to run. Not `Debug`: `env` can hold secrets.
#[derive(Clone, Copy)]
pub struct ProcSpec<'a> {
    pub program: &'a Path,
    pub args: &'a [String],
    pub cwd: &'a Path,
    pub env: &'a [(String, String)],
    pub stdin: &'a str,
    pub lease: Duration,
    pub max_line_bytes: usize,
    /// Start the child with only `env` instead of inheriting this process's environment.
    pub clear_env: bool,
}

/// How the process ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcExit {
    /// `None` when killed or never started.
    pub exit_code: Option<i32>,
    /// The last [`STDERR_CAP`] bytes of stderr, lossy UTF-8.
    pub stderr: String,
    /// The lease expired and the tree was killed.
    pub timed_out: bool,
    /// The process could not be started.
    pub spawn_error: Option<String>,
    /// stdout lines longer than the cap, dropped.
    pub dropped_lines: u32,
}

/// One stdout line, or a note that a line was too long.
#[derive(Debug)]
pub enum Line<'a> {
    Text(&'a str),
    Dropped { len: usize },
}

/// Find `name` on `PATH`. A name with a folder in it is returned as is. Returns `name` unchanged when
/// nothing is found, so the spawn error names it.
pub fn resolve_program(name: &Path) -> PathBuf {
    if name.is_absolute() || name.components().count() > 1 {
        return name.to_path_buf();
    }
    let Some(paths) = std::env::var_os("PATH") else {
        return name.to_path_buf();
    };
    for dir in std::env::split_paths(&paths) {
        if let Some(found) = find_in_dir(&dir, name) {
            return found;
        }
    }
    name.to_path_buf()
}

#[cfg(windows)]
fn find_in_dir(dir: &Path, name: &Path) -> Option<PathBuf> {
    if name.extension().is_some() {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    for ext in ["exe", "cmd", "bat", "com"] {
        let mut file = name.as_os_str().to_owned();
        file.push(".");
        file.push(ext);
        let p = dir.join(file);
        if p.is_file() {
            if (ext == "cmd" || ext == "bat")
                && let Some(target) = npm_shim_target(&p)
            {
                return Some(target);
            }
            return Some(p);
        }
    }
    None
}

#[cfg(not(windows))]
fn find_in_dir(dir: &Path, name: &Path) -> Option<PathBuf> {
    let p = dir.join(name);
    p.is_file().then_some(p)
}

/// npm writes `"%dp0%\node_modules\...\bin\claude.exe" %*` into its `.cmd` shims. Running the `.exe`
/// directly avoids `cmd.exe` argument rules (which refuse newlines in arguments).
#[cfg(windows)]
fn npm_shim_target(cmd: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(cmd).ok()?;
    let re = regex::Regex::new(r#""%dp0%\\([^"%]+\.exe)""#).ok()?;
    let rel = re.captures(&text)?.get(1)?.as_str();
    let target = cmd.parent()?.join(rel);
    target.is_file().then_some(target)
}

/// Spawn, feed stdin, stream stdout lines to `on_line`, and wait for the whole tree. Never panics and
/// never hangs past the lease (plus a short reap wait).
pub async fn run(spec: ProcSpec<'_>, on_line: &mut (dyn FnMut(Line<'_>) + Send)) -> ProcExit {
    let mut cmd = tokio::process::Command::new(spec.program);
    cmd.args(spec.args)
        .current_dir(spec.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if spec.clear_env {
        cmd.env_clear();
    }
    for (k, v) in spec.env {
        cmd.env(k, v);
    }
    let mut wrap = CommandWrap::from(cmd);
    wrap.wrap(KillOnDrop);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        wrap.wrap(process_wrap::tokio::CreationFlags(CREATE_NO_WINDOW));
        wrap.wrap(process_wrap::tokio::JobObject);
    }
    let mut child: Box<dyn ChildWrapper> = match wrap.spawn() {
        Ok(c) => c,
        Err(e) => {
            return ProcExit {
                spawn_error: Some(format!("could not start {}: {e}", spec.program.display())),
                ..ProcExit::default()
            };
        }
    };

    let stdin_task = child.stdin().take().map(|mut stdin| {
        let bytes = spec.stdin.as_bytes().to_vec();
        tokio::spawn(async move {
            // A child that exits without reading stdin closes the pipe; that is not our error.
            let _ = stdin.write_all(&bytes).await;
            let _ = stdin.shutdown().await;
        })
    });
    let stderr_task = child.stderr().take().map(|mut stderr| {
        tokio::spawn(async move {
            let mut tail: Vec<u8> = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                match stderr.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        tail.extend_from_slice(&buf[..n]);
                        if tail.len() > 2 * STDERR_CAP {
                            tail.drain(..tail.len() - STDERR_CAP);
                        }
                    }
                }
            }
            if tail.len() > STDERR_CAP {
                tail.drain(..tail.len() - STDERR_CAP);
            }
            String::from_utf8_lossy(&tail).into_owned()
        })
    });
    let stdout = child.stdout().take();

    let mut dropped_lines = 0u32;
    let work = async {
        if let Some(stdout) = stdout {
            let mut reader = BufReader::with_capacity(64 * 1024, stdout);
            let mut buf = Vec::new();
            loop {
                match read_capped_line(&mut reader, &mut buf, spec.max_line_bytes).await {
                    Ok(LineRead::Eof) | Err(_) => break,
                    Ok(LineRead::Line) => {
                        let text = String::from_utf8_lossy(&buf);
                        on_line(Line::Text(text.trim_end_matches('\r')));
                    }
                    Ok(LineRead::TooLong(len)) => {
                        dropped_lines += 1;
                        on_line(Line::Dropped { len });
                    }
                }
            }
        }
        child.wait().await
    };
    let waited = tokio::time::timeout(spec.lease, work).await;
    let (exit_code, timed_out) = match waited {
        Ok(Ok(status)) => (status.code(), false),
        Ok(Err(_)) => (None, false),
        Err(_) => {
            // Kills every process in the Job Object, not only the direct child.
            let _ = child.start_kill();
            let _ = tokio::time::timeout(REAP_WAIT, child.wait()).await;
            (None, true)
        }
    };
    drop(child);

    if let Some(t) = stdin_task {
        t.abort();
    }
    let stderr = match stderr_task {
        Some(t) => tokio::time::timeout(Duration::from_secs(2), t)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default(),
        None => String::new(),
    };
    ProcExit {
        exit_code,
        stderr,
        timed_out,
        spawn_error: None,
        dropped_lines,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum LineRead {
    Line,
    TooLong(usize),
    Eof,
}

/// Read one `\n` terminated line into `buf` without ever holding more than `cap` bytes of it.
async fn read_capped_line<R: AsyncBufRead + Unpin>(
    r: &mut R,
    buf: &mut Vec<u8>,
    cap: usize,
) -> std::io::Result<LineRead> {
    buf.clear();
    let mut total = 0usize;
    let mut overflow = false;
    loop {
        let avail = r.fill_buf().await?;
        if avail.is_empty() {
            return Ok(if total == 0 {
                LineRead::Eof
            } else if overflow {
                LineRead::TooLong(total)
            } else {
                LineRead::Line
            });
        }
        let (chunk_len, found) = match avail.iter().position(|&b| b == b'\n') {
            Some(i) => (i, true),
            None => (avail.len(), false),
        };
        if !overflow {
            if buf.len() + chunk_len <= cap {
                buf.extend_from_slice(&avail[..chunk_len]);
            } else {
                overflow = true;
                buf.clear();
                buf.shrink_to(64 * 1024);
            }
        }
        total += chunk_len;
        r.consume(if found { chunk_len + 1 } else { chunk_len });
        if found {
            return Ok(if overflow {
                LineRead::TooLong(total)
            } else {
                LineRead::Line
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn lines(input: &[u8], cap: usize) -> Vec<Result<String, usize>> {
        let mut r = BufReader::with_capacity(7, input);
        let mut buf = Vec::new();
        let mut out = Vec::new();
        loop {
            match read_capped_line(&mut r, &mut buf, cap).await.unwrap() {
                LineRead::Eof => break,
                LineRead::Line => out.push(Ok(String::from_utf8(buf.clone()).unwrap())),
                LineRead::TooLong(n) => out.push(Err(n)),
            }
        }
        out
    }

    #[tokio::test]
    async fn capped_reader_drops_only_the_long_line() {
        let got = lines(b"ab\nxxxxxxxxxxxxxxxxxxxx\ncd\nlast", 10).await;
        assert_eq!(
            got,
            vec![Ok("ab".into()), Err(20), Ok("cd".into()), Ok("last".into())]
        );
    }

    #[tokio::test]
    async fn capped_reader_keeps_a_line_exactly_at_the_cap() {
        let got = lines(b"0123456789\n", 10).await;
        assert_eq!(got, vec![Ok("0123456789".into())]);
    }

    #[test]
    fn resolve_keeps_paths_with_folders() {
        let p = Path::new("some/dir/tool");
        assert_eq!(resolve_program(p), p);
    }

    #[test]
    fn resolve_returns_name_when_missing() {
        let p = Path::new("longhaul-surely-missing-binary-xyz");
        assert_eq!(resolve_program(p), p);
    }
}
