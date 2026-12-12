//! Files for the explorer, the editor and the search box: list, read, write, search and watch.
//!
//! Public API
//! - [`ops::list`], [`ops::read`], [`ops::write`], [`search::search`]: plain blocking functions, one per
//!   command, tested against temp folders.
//! - [`WatchState`] (Tauri managed state, `WatchState::default()`): `watch(root, sink)`, `unwatch(id)`,
//!   `unwatch_all()`. [`watch::translate`] turns raw notify events into [`FsEvent`]s.
//! - Commands (register in `lib.rs`): `fs_list`, `fs_read`, `fs_write`, `fs_search`, `fs_watch`,
//!   `fs_unwatch`.
//! - [`atomic::write_atomic`]: replace a file in one step (also used by the settings store).
//!
//! Rules
//! - Paths from the UI are absolute. Anything relative, with `..`, with a colon in a name (Windows) or inside
//!   a `.git` folder is refused ([`paths::check`]).
//! - `fs_list` lists one level, folders first, sorted without regard to letter case; entries that git ignores
//!   are listed and marked `ignored`; `.git` is never listed.
//! - `fs_read` returns the first 2 MB. Files with a NUL in the first 8 KB, or that are not valid UTF-8, come
//!   back `binary` with no text. A `truncated` file must not be saved back by the editor.
//! - `fs_write` writes atomically (temp file in the same folder, then rename).
//! - `fs_search` paths are relative to the searched root, with forward slashes. Everything else is absolute
//!   with forward slashes.

pub mod atomic;
pub mod ops;
pub mod paths;
pub mod search;
pub mod watch;

use std::path::Path;

use tauri::ipc::Channel;
use tauri::{State, Webview};

use crate::browser::guard::ensure_trusted;
use crate::dto::{FileContent, FsEntry, FsEvent, SearchHit};
pub use watch::WatchState;

/// Why a file call failed. `Display` is the plain sentence shown to the person.
#[derive(Debug, thiserror::Error)]
pub enum FsError {
    /// The path is not acceptable (relative, `..`, `.git` ...).
    #[error("{0}")]
    BadPath(String),
    /// The path does not exist.
    #[error("{0} does not exist")]
    NotFound(String),
    /// A folder was needed.
    #[error("{0} is not a folder")]
    NotADirectory(String),
    /// A file was needed.
    #[error("{0} is a folder, not a file")]
    NotAFile(String),
    /// The folder to write in does not exist.
    #[error("the folder {0} does not exist")]
    NoSuchFolder(String),
    /// The text to write is too large.
    #[error("that file is too large to save from the editor")]
    TooBig,
    /// The search text is not a valid pattern.
    #[error("this search pattern is not valid: {0}")]
    BadQuery(String),
    /// No more watches can be started.
    #[error("too many folders are being watched (16 at most)")]
    TooManyWatches,
    /// The watcher could not start.
    #[error("could not watch that folder: {0}")]
    Watch(String),
    /// The operating system said no.
    #[error("{0}")]
    Io(String),
}

impl FsError {
    /// Wrap an I/O error with the path it happened on, in plain words.
    pub fn io(path: &Path, e: std::io::Error) -> Self {
        let shown = paths::display(path);
        match e.kind() {
            std::io::ErrorKind::NotFound => FsError::NotFound(shown),
            std::io::ErrorKind::PermissionDenied => FsError::Io(format!("Longhaul is not allowed to use {shown}")),
            _ => FsError::Io(format!("{shown}: {e}")),
        }
    }
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, FsError> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(|e| format!("file task failed: {e}"))?.map_err(|e| e.to_string())
}

/// `fs_list(path) -> Vec<FsEntry>`
#[tauri::command]
pub async fn fs_list(webview: Webview, path: String) -> Result<Vec<FsEntry>, String> {
    ensure_trusted(&webview)?;
    blocking(move || ops::list(&path)).await
}

/// `fs_read(path) -> FileContent`
#[tauri::command]
pub async fn fs_read(webview: Webview, path: String) -> Result<FileContent, String> {
    ensure_trusted(&webview)?;
    blocking(move || ops::read(&path)).await
}

/// `fs_write(path, text)`
#[tauri::command]
pub async fn fs_write(webview: Webview, path: String, text: String) -> Result<(), String> {
    ensure_trusted(&webview)?;
    blocking(move || ops::write(&path, &text)).await
}

/// `fs_search(root, query, regex, case_sensitive) -> Vec<SearchHit>`
#[tauri::command]
pub async fn fs_search(webview: Webview, root: String, query: String, regex: bool, case_sensitive: bool) -> Result<Vec<SearchHit>, String> {
    ensure_trusted(&webview)?;
    blocking(move || search::search(&root, &query, regex, case_sensitive)).await
}

/// `fs_watch(root, on_event) -> watch_id`
#[tauri::command]
pub async fn fs_watch(webview: Webview, state: State<'_, WatchState>, root: String, on_event: Channel<FsEvent>) -> Result<String, String> {
    ensure_trusted(&webview)?;
    let state = state.inner().clone();
    blocking(move || state.watch(&root, Box::new(move |event| on_event.send(event).is_ok()))).await
}

/// `fs_unwatch(watch_id)`
#[tauri::command]
pub async fn fs_unwatch(webview: Webview, state: State<'_, WatchState>, watch_id: String) -> Result<(), String> {
    ensure_trusted(&webview)?;
    state.unwatch(&watch_id);
    Ok(())
}
