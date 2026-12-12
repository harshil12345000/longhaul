//! Terminals over a pseudo console (ConPTY on Windows, a pty elsewhere).
//!
//! Public API
//! - [`PtyState`]: the Tauri managed state (`PtyState::default()`), a registry of running terminals.
//!   `open(opts, on_data, on_exit)`, `write`, `resize`, `ack`, `close`, `close_all`, `stats`. It knows nothing
//!   about Tauri types, so tests drive it with plain closures.
//! - Commands (register in `lib.rs`): `term_open`, `term_write`, `term_resize`, `term_ack`, `term_close`.
//! - [`flow`]: the pure batching, flow control and resize debounce rules.
//!
//! Behavior
//! - Default shell: `pwsh.exe`, else `powershell.exe`, else `cmd.exe` (on other systems `$SHELL`, else `sh`).
//!   `TermOpts.shell` overrides it. The environment gets `TERM=xterm-256color`, `COLORTERM=truecolor` and
//!   `TERM_PROGRAM=longhaul`, then `TermOpts.env`.
//! - Output goes to the frontend as raw bytes (`InvokeResponseBody::Raw`, an `ArrayBuffer` in JavaScript), in
//!   batches of at most 32 KB, at most 8 ms after the first byte of a batch.
//! - Backpressure: reading from the pty pauses while more than 512 KB are unacknowledged and resumes on
//!   `term_ack(term_id, bytes)`.
//! - Resizes are debounced by 50 ms. Closing a terminal kills its whole process tree (a Job Object on
//!   Windows). When the shell exits by itself, `on_exit` fires after the last output was sent and the
//!   terminal is forgotten.

pub mod flow;
mod session;
pub mod tree;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, Webview};

use crate::browser::guard::ensure_trusted;
use crate::dto::{TermExit, TermInfo, TermOpts};
pub use session::{DataFn, ExitFn, Session, TermStats};

/// At most this many terminals at once.
pub const MAX_TERMINALS: usize = 32;
const DEFAULT_COLS: u16 = 80;
const DEFAULT_ROWS: u16 = 24;
const MAX_COLS: u16 = 1000;
const MAX_ROWS: u16 = 500;

/// Why a terminal call failed. The commands turn it into a plain string for the UI.
#[derive(Debug, thiserror::Error)]
pub enum PtyError {
    /// The folder to start in does not exist.
    #[error("the folder {0} does not exist")]
    BadFolder(String),
    /// No shell could be found.
    #[error("could not find the shell {0}")]
    ShellNotFound(String),
    /// An environment variable name or value cannot be passed to a process.
    #[error("the environment variable name {0:?} is not valid")]
    BadEnv(String),
    /// The pty or the process could not be started.
    #[error("could not start the terminal: {0}")]
    Spawn(String),
    /// There is no open terminal with that id.
    #[error("that terminal is not open")]
    NoSuchTerminal,
    /// The shell has already ended.
    #[error("the shell has ended")]
    Ended,
    /// Too many terminals are open.
    #[error("too many terminals are open ({MAX_TERMINALS} at most)")]
    TooMany,
    /// Writing to the shell failed.
    #[error("could not write to the terminal: {0}")]
    Io(#[from] std::io::Error),
}

/// What it takes to start a shell, after the options were checked and defaults filled in.
#[derive(Clone, Debug)]
pub struct Spawn {
    /// The shell program, a full path.
    pub shell: PathBuf,
    /// Arguments for the shell.
    pub args: Vec<String>,
    /// The folder the shell starts in (it exists).
    pub cwd: PathBuf,
    /// The variables set on top of the app's own environment.
    pub env: Vec<(String, String)>,
    /// Columns, between 1 and 1000.
    pub cols: u16,
    /// Rows, between 1 and 500.
    pub rows: u16,
}

/// The first of these names that `lookup` finds. Windows only has the three Microsoft shells to pick from.
pub fn pick_default_shell(lookup: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["pwsh.exe", "powershell.exe", "cmd.exe"] } else { &["sh"] };
    if !cfg!(windows)
        && let Some(shell) = std::env::var_os("SHELL").map(PathBuf::from).filter(|p| p.is_file())
    {
        return Some(shell);
    }
    names.iter().find_map(|name| lookup(name))
}

/// Resolve the shell to start: `requested` (a path or a name on PATH) or the default.
pub fn resolve_shell(requested: Option<&str>) -> Result<PathBuf, PtyError> {
    let find = |name: &str| which::which(name).ok();
    match requested.map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => {
            let path = Path::new(name);
            if path.is_absolute() {
                path.is_file().then(|| path.to_path_buf()).ok_or_else(|| PtyError::ShellNotFound(name.to_string()))
            } else {
                find(name).ok_or_else(|| PtyError::ShellNotFound(name.to_string()))
            }
        }
        None => pick_default_shell(find).ok_or_else(|| PtyError::ShellNotFound("pwsh, powershell or cmd".into())),
    }
}

/// Arguments that make a shell start quietly. PowerShell prints a banner unless told not to.
pub fn shell_args(shell: &Path) -> Vec<String> {
    let stem = shell.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match stem.as_str() {
        "pwsh" | "powershell" => vec!["-NoLogo".into()],
        _ => Vec::new(),
    }
}

/// The environment every terminal gets, then the caller's own variables on top.
pub fn terminal_env(extra: &[(String, String)]) -> Result<Vec<(String, String)>, PtyError> {
    let mut env: Vec<(String, String)> = vec![
        ("TERM".into(), "xterm-256color".into()),
        ("COLORTERM".into(), "truecolor".into()),
        ("TERM_PROGRAM".into(), "longhaul".into()),
    ];
    for (key, value) in extra {
        if key.is_empty() || key.contains('=') || key.contains('\0') || value.contains('\0') {
            return Err(PtyError::BadEnv(key.clone()));
        }
        match env.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
            Some(slot) => slot.1 = value.clone(),
            None => env.push((key.clone(), value.clone())),
        }
    }
    Ok(env)
}

/// Turn the options from the UI into a [`Spawn`]: a shell that exists, a folder that exists, a sane size.
pub fn prepare(opts: &TermOpts) -> Result<Spawn, PtyError> {
    let shell = resolve_shell(opts.shell.as_deref())?;
    let cwd = if opts.cwd.trim().is_empty() {
        dirs::home_dir().ok_or_else(|| PtyError::BadFolder("(home)".into()))?
    } else {
        PathBuf::from(opts.cwd.trim())
    };
    if !cwd.is_dir() {
        return Err(PtyError::BadFolder(opts.cwd.clone()));
    }
    let clamp = |value: u16, default: u16, max: u16| if value == 0 { default } else { value.min(max) };
    Ok(Spawn {
        args: shell_args(&shell),
        shell,
        cwd,
        env: terminal_env(&opts.env)?,
        cols: clamp(opts.cols, DEFAULT_COLS, MAX_COLS),
        rows: clamp(opts.rows, DEFAULT_ROWS, MAX_ROWS),
    })
}

type Registry = Arc<Mutex<HashMap<String, Arc<Session>>>>;

fn registry_lock(registry: &Mutex<HashMap<String, Arc<Session>>>) -> MutexGuard<'_, HashMap<String, Arc<Session>>> {
    registry.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// All running terminals. Cheap to clone; clones share the registry.
#[derive(Clone, Default)]
pub struct PtyState {
    terms: Registry,
}

impl PtyState {
    /// Start a shell. `on_data` gets batches of output bytes and returns false when nobody listens any more;
    /// `on_exit` is called once after the shell has ended and its last output was sent.
    pub fn open(&self, opts: TermOpts, on_data: DataFn, on_exit: ExitFn) -> Result<TermInfo, PtyError> {
        let spawn = prepare(&opts)?;
        if registry_lock(&self.terms).len() >= MAX_TERMINALS {
            return Err(PtyError::TooMany);
        }
        let id = format!("term-{}", uuid::Uuid::new_v4().simple());
        let registry = self.terms.clone();
        let forget_id = id.clone();
        let on_finished = Box::new(move || {
            registry_lock(&registry).remove(&forget_id);
        });
        // Hold the registry lock across start so the new terminal is findable before its first output.
        let mut terms = registry_lock(&self.terms);
        let session = Session::start(id.clone(), spawn, on_data, on_exit, on_finished)?;
        let info = session.info().clone();
        terms.insert(id, session);
        Ok(info)
    }

    fn get(&self, id: &str) -> Result<Arc<Session>, PtyError> {
        registry_lock(&self.terms).get(id).cloned().ok_or(PtyError::NoSuchTerminal)
    }

    /// Type into a terminal.
    pub fn write(&self, id: &str, data: &[u8]) -> Result<(), PtyError> {
        self.get(id)?.write(data)
    }

    /// Ask for a new size. Sizes of zero are refused; huge ones are clamped.
    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), PtyError> {
        let session = self.get(id)?;
        if cols == 0 || rows == 0 {
            return Err(PtyError::Spawn("a terminal needs at least one column and one row".into()));
        }
        session.resize(cols.min(MAX_COLS), rows.min(MAX_ROWS));
        Ok(())
    }

    /// The frontend consumed `bytes` of output. Unknown ids are ignored: an ack can arrive after the exit.
    pub fn ack(&self, id: &str, bytes: u64) {
        if let Ok(session) = self.get(id) {
            session.ack(bytes);
        }
    }

    /// Close a terminal and kill its process tree. Closing an unknown or already closed terminal is fine.
    pub fn close(&self, id: &str) {
        let session = registry_lock(&self.terms).remove(id);
        if let Some(session) = session {
            session.close();
        }
    }

    /// Close every terminal (the app is quitting).
    pub fn close_all(&self) {
        let all: Vec<Arc<Session>> = registry_lock(&self.terms).drain().map(|(_, s)| s).collect();
        for session in all {
            session.close();
        }
    }

    /// Flow control numbers of one terminal.
    pub fn stats(&self, id: &str) -> Option<TermStats> {
        self.get(id).ok().map(|s| s.stats())
    }

    /// How many terminals are open.
    pub fn count(&self) -> usize {
        registry_lock(&self.terms).len()
    }
}

// ------------------------------------------------------------------------------------------------
// Commands
// ------------------------------------------------------------------------------------------------

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, PtyError> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| format!("terminal task failed: {e}"))?
        .map_err(|e| e.to_string())
}

/// `term_open(opts, on_data, on_exit) -> TermInfo`. Output arrives on `on_data` as raw bytes (an
/// `ArrayBuffer` in JavaScript), the exit code on `on_exit`.
#[tauri::command]
pub async fn term_open(
    webview: Webview,
    state: State<'_, PtyState>,
    opts: TermOpts,
    on_data: Channel<InvokeResponseBody>,
    on_exit: Channel<TermExit>,
) -> Result<TermInfo, String> {
    ensure_trusted(&webview)?;
    let state = state.inner().clone();
    blocking(move || {
        state.open(
            opts,
            Box::new(move |bytes| on_data.send(InvokeResponseBody::Raw(bytes)).is_ok()),
            Box::new(move |exit| {
                let _ = on_exit.send(exit);
            }),
        )
    })
    .await
}

/// `term_write(term_id, data)`: keystrokes or pasted text, UTF-8.
#[tauri::command]
pub async fn term_write(webview: Webview, state: State<'_, PtyState>, term_id: String, data: String) -> Result<(), String> {
    ensure_trusted(&webview)?;
    let state = state.inner().clone();
    blocking(move || state.write(&term_id, data.as_bytes())).await
}

/// `term_resize(term_id, cols, rows)`: debounced by 50 ms.
#[tauri::command]
pub async fn term_resize(webview: Webview, state: State<'_, PtyState>, term_id: String, cols: u16, rows: u16) -> Result<(), String> {
    ensure_trusted(&webview)?;
    state.resize(&term_id, cols, rows).map_err(|e| e.to_string())
}

/// `term_ack(term_id, bytes)`: the frontend consumed `bytes` of output (flow control).
#[tauri::command]
pub async fn term_ack(webview: Webview, state: State<'_, PtyState>, term_id: String, bytes: u64) -> Result<(), String> {
    ensure_trusted(&webview)?;
    state.ack(&term_id, bytes);
    Ok(())
}

/// `term_close(term_id)`: kill the shell and everything it started.
#[tauri::command]
pub async fn term_close(webview: Webview, state: State<'_, PtyState>, term_id: String) -> Result<(), String> {
    ensure_trusted(&webview)?;
    let state = state.inner().clone();
    blocking(move || {
        state.close(&term_id);
        Ok(())
    })
    .await
}
