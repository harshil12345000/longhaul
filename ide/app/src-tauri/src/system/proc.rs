//! Child process helpers shared by chat and system: every child goes through `process-wrap` with a Job
//! Object (so the whole tree dies), `CREATE_NO_WINDOW` on Windows and kill on drop.
//!
//! - [`Launcher`]: a program plus fixed leading arguments (`node fake.mjs` in tests, `claude.exe` live).
//! - [`wrapped_command`]: the one way to build a child command.
//! - [`output_with_timeout`]: run to completion with a hard timeout (kills the tree on expiry).
//! - [`runtime`]: the tokio runtime to spawn background tasks on (the caller's, else Tauri's).

use process_wrap::tokio::{CommandWrap, KillOnDrop};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;

/// A program and the arguments that always come first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launcher {
    pub program: PathBuf,
    pub prefix_args: Vec<String>,
}

/// Overrides the Claude Code binary (a path to an executable, or to a `.js`/`.mjs` script run by node).
pub const CLAUDE_BIN_ENV: &str = "LONGHAUL_CLAUDE_BIN";

impl Launcher {
    /// A plain executable.
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self { program: program.into(), prefix_args: Vec::new() }
    }

    /// `node <script>`: used by tests and by the e2e scripts through `LONGHAUL_CLAUDE_BIN`.
    pub fn node_script(script: impl AsRef<Path>) -> Self {
        Self {
            program: PathBuf::from("node"),
            prefix_args: vec![script.as_ref().to_string_lossy().into_owned()],
        }
    }

    /// Claude Code: `LONGHAUL_CLAUDE_BIN`, else `claude` on PATH. The npm `claude.cmd` shim is replaced by
    /// the real `claude.exe` it points at, so no `cmd.exe` sits between Longhaul and the CLI.
    pub fn claude() -> Option<Self> {
        if let Some(v) = std::env::var_os(CLAUDE_BIN_ENV).filter(|v| !v.is_empty()) {
            let p = PathBuf::from(v);
            let script = matches!(p.extension().and_then(|e| e.to_str()), Some("js" | "mjs" | "cjs"));
            return Some(if script { Self::node_script(p) } else { Self::new(p) });
        }
        let found = which::which("claude").ok()?;
        Some(Self::new(npm_native_binary(&found, "@anthropic-ai/claude-code", "claude").unwrap_or(found)))
    }

    /// Codex: `codex` on PATH.
    pub fn codex() -> Option<Self> {
        which::which("codex").ok().map(Self::new)
    }
}

/// For an npm shim (`.../npm/claude.cmd`), the native binary the package ships, if present.
fn npm_native_binary(shim: &Path, package: &str, exe: &str) -> Option<PathBuf> {
    let dir = shim.parent()?;
    let file = if cfg!(windows) { format!("{exe}.exe") } else { exe.to_string() };
    let candidate = dir.join("node_modules").join(package).join("bin").join(file);
    candidate.is_file().then_some(candidate)
}

/// `CREATE_NO_WINDOW`: no console flashes for child processes.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Builds a child command in a Job Object (Windows) with kill on drop. Stdio is left to the caller.
pub fn wrapped_command(launcher: &Launcher, args: &[String], cwd: Option<&Path>) -> CommandWrap {
    let mut cmd = CommandWrap::with_new(&launcher.program, |c| {
        c.args(&launcher.prefix_args).args(args);
        if let Some(dir) = cwd {
            c.current_dir(dir);
        }
    });
    #[cfg(windows)]
    {
        cmd.wrap(process_wrap::tokio::JobObject);
        cmd.wrap(process_wrap::tokio::CreationFlags(CREATE_NO_WINDOW));
    }
    cmd.wrap(KillOnDrop);
    cmd
}

/// What a finished child printed.
#[derive(Clone, Debug)]
pub struct Captured {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Why a short lived child produced no output.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("could not start: {0}")]
    Spawn(std::io::Error),
    #[error("did not answer within {0:?}")]
    Timeout(Duration),
    #[error("failed while running: {0}")]
    Io(std::io::Error),
}

/// Runs to completion with a hard timeout. On timeout the whole process tree is killed.
/// `cwd` is the working folder (None keeps the app's).
pub async fn output_with_timeout(launcher: &Launcher, args: &[String], timeout: Duration, cwd: Option<&Path>) -> Result<Captured, RunError> {
    run(launcher, args, &RunOpts { cwd, timeout, ..RunOpts::default() }).await
}

/// Options for [`run`].
#[derive(Clone, Debug)]
pub struct RunOpts<'a> {
    pub cwd: Option<&'a Path>,
    /// Written to stdin, which is then closed. None gives the child no stdin.
    pub input: Option<&'a str>,
    pub envs: &'a [(&'a str, &'a str)],
    pub timeout: Duration,
}

impl Default for RunOpts<'_> {
    fn default() -> Self {
        Self { cwd: None, input: None, envs: &[], timeout: Duration::from_secs(30) }
    }
}

/// Runs to completion with optional stdin and extra environment, under a hard timeout (the tree is
/// killed on expiry).
pub async fn run(launcher: &Launcher, args: &[String], opts: &RunOpts<'_>) -> Result<Captured, RunError> {
    use tokio::io::AsyncWriteExt;
    let mut cmd = wrapped_command(launcher, args, opts.cwd);
    let stdin = if opts.input.is_some() { Stdio::piped() } else { Stdio::null() };
    cmd.command_mut().stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in opts.envs {
        cmd.command_mut().env(k, v);
    }
    let mut child = cmd.spawn().map_err(RunError::Spawn)?;
    let input = child.stdin().take();
    let out = child.stdout().take();
    let err = child.stderr().take();
    let text = opts.input.map(str::to_string);
    let finished = tokio::time::timeout(opts.timeout, async {
        let write = async move {
            if let (Some(mut w), Some(t)) = (input, text) {
                let _ = w.write_all(t.as_bytes()).await;
                let _ = w.shutdown().await;
            }
        };
        let (_, stdout, stderr) = tokio::join!(write, read_all(out), read_all(err));
        let status = child.wait().await?;
        Ok::<_, std::io::Error>((status, stdout, stderr))
    })
    .await;
    match finished {
        Ok(Ok((status, stdout, stderr))) => Ok(Captured { code: status.code(), stdout, stderr }),
        Ok(Err(e)) => Err(RunError::Io(e)),
        Err(_) => {
            let _ = child.start_kill();
            Err(RunError::Timeout(opts.timeout))
        }
    }
}

async fn read_all<R: tokio::io::AsyncRead + Unpin>(reader: Option<R>) -> String {
    let mut buf = Vec::new();
    if let Some(mut r) = reader {
        let _ = r.read_to_end(&mut buf).await;
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// The runtime for background tasks: the current tokio runtime when there is one (commands, tests),
/// else Tauri's global runtime (setup hooks on the main thread).
pub fn runtime() -> tokio::runtime::Handle {
    tokio::runtime::Handle::try_current().unwrap_or_else(|_| tauri::async_runtime::handle().inner().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn npm_shim_resolves_to_the_native_binary_only_when_present() {
        let dir = tempfile::tempdir().expect("tempdir");
        let shim = dir.path().join("claude.cmd");
        std::fs::write(&shim, "").expect("shim");
        assert_eq!(npm_native_binary(&shim, "@anthropic-ai/claude-code", "claude"), None);
        let bin = dir.path().join("node_modules/@anthropic-ai/claude-code/bin");
        std::fs::create_dir_all(&bin).expect("bin dir");
        let exe = bin.join(if cfg!(windows) { "claude.exe" } else { "claude" });
        std::fs::write(&exe, "").expect("exe");
        assert_eq!(npm_native_binary(&shim, "@anthropic-ai/claude-code", "claude"), Some(exe));
    }
}
