//! `fs_watch` and `fs_unwatch`: change notifications for the file tree and the editor.
//!
//! Built on `notify-debouncer-full` (150 ms debounce). The operating system wakes the watcher thread when
//! something changes; nothing here polls. Changes under `.git/`, `target/` and `node_modules/` never reach
//! the UI.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use notify::event::{ModifyKind, RenameMode};
use notify::{EventKind, RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{DebounceEventResult, Debouncer, RecommendedCache, new_debouncer};

use super::paths::{self, display};
use super::FsError;
use crate::dto::FsEvent;

/// Changes are held back this long and merged before they are reported.
pub const DEBOUNCE: Duration = Duration::from_millis(150);
/// At most this many watches at once.
pub const MAX_WATCHES: usize = 16;
/// Folders whose changes are never reported.
const QUIET_FOLDERS: &[&str] = &[".git", "target", "node_modules"];

/// True when `path` is inside one of the quiet folders, looking only at the part below `root`.
pub fn is_quiet(root: &Path, path: &Path) -> bool {
    let below = path.strip_prefix(root).unwrap_or(path);
    below.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        QUIET_FOLDERS.iter().any(|q| if cfg!(windows) { name.eq_ignore_ascii_case(q) } else { name == *q })
    })
}

/// What two reports about the same path add up to within one batch.
fn merge(old: FsEvent, new: FsEvent) -> FsEvent {
    use FsEvent::{Created, Modified, Removed};
    match (old, new) {
        // Created then changed is still a new file.
        (Created { path }, Modified { .. }) => Created { path },
        // Removed then created is how many editors save: the file was replaced.
        (Removed { path }, Created { .. }) => Modified { path },
        (Removed { .. }, Modified { path }) => Modified { path },
        (_, new) => new,
    }
}

/// Turn raw notify events (kind and paths) into the events the UI gets: quiet folders dropped, renames split
/// into a removal and a creation, and one event per path per batch.
pub fn translate(root: &Path, raw: &[(EventKind, Vec<PathBuf>)]) -> Vec<FsEvent> {
    let mut order: Vec<String> = Vec::new();
    let mut latest: HashMap<String, FsEvent> = HashMap::new();
    let mut push = |event: FsEvent, path: &Path| {
        if is_quiet(root, path) {
            return;
        }
        let key = display(path);
        match latest.remove(&key) {
            Some(old) => {
                latest.insert(key, merge(old, event));
            }
            None => {
                order.push(key.clone());
                latest.insert(key, event);
            }
        }
    };
    for (kind, event_paths) in raw {
        let created = |p: &Path| FsEvent::Created { path: display(p) };
        let modified = |p: &Path| FsEvent::Modified { path: display(p) };
        let removed = |p: &Path| FsEvent::Removed { path: display(p) };
        match kind {
            EventKind::Access(_) | EventKind::Other => {}
            EventKind::Create(_) => event_paths.iter().for_each(|p| push(created(p), p)),
            EventKind::Remove(_) => event_paths.iter().for_each(|p| push(removed(p), p)),
            EventKind::Modify(ModifyKind::Name(RenameMode::From)) => event_paths.iter().for_each(|p| push(removed(p), p)),
            EventKind::Modify(ModifyKind::Name(RenameMode::To)) => event_paths.iter().for_each(|p| push(created(p), p)),
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
                if let [from, to] = event_paths.as_slice() {
                    push(removed(from), from);
                    push(created(to), to);
                }
            }
            // A rename without direction: whatever exists now was the target, what is gone was the source.
            EventKind::Modify(ModifyKind::Name(_)) => {
                event_paths.iter().for_each(|p| push(if p.exists() { created(p) } else { removed(p) }, p));
            }
            EventKind::Modify(_) | EventKind::Any => event_paths.iter().for_each(|p| push(modified(p), p)),
        }
    }
    order.into_iter().filter_map(|k| latest.remove(&k)).collect()
}

/// Sends one event to the frontend. Returns false when nobody is listening any more.
pub type EventSink = Box<dyn Fn(FsEvent) -> bool + Send + Sync + 'static>;

struct Watch {
    active: Arc<AtomicBool>,
    debouncer: Debouncer<RecommendedWatcher, RecommendedCache>,
}

/// All running watches. Cheap to clone; clones share the registry. Managed as Tauri state.
#[derive(Clone, Default)]
pub struct WatchState {
    watches: Arc<Mutex<HashMap<String, Watch>>>,
}

fn lock(m: &Mutex<HashMap<String, Watch>>) -> MutexGuard<'_, HashMap<String, Watch>> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl WatchState {
    /// Watch `root` (a folder, recursively) and send debounced events to `sink`. Returns the watch id.
    pub fn watch(&self, root: &str, sink: EventSink) -> Result<String, FsError> {
        let root_path = paths::check(root)?;
        if !root_path.is_dir() {
            return Err(FsError::NotADirectory(display(&root_path)));
        }
        if lock(&self.watches).len() >= MAX_WATCHES {
            return Err(FsError::TooManyWatches);
        }
        let active = Arc::new(AtomicBool::new(true));
        let flag = active.clone();
        let base = root_path.clone();
        let mut debouncer = new_debouncer(DEBOUNCE, None, move |result: DebounceEventResult| {
            if !flag.load(Ordering::SeqCst) {
                return;
            }
            match result {
                Ok(events) => {
                    let raw: Vec<(EventKind, Vec<PathBuf>)> = events.iter().map(|e| (e.kind, e.paths.clone())).collect();
                    for event in translate(&base, &raw) {
                        if !sink(event) {
                            // The frontend is gone: stop reporting. `fs_unwatch` or the app exit cleans up.
                            flag.store(false, Ordering::SeqCst);
                            break;
                        }
                    }
                }
                Err(errors) => errors.iter().for_each(|e| tracing::warn!("fs watch: {e}")),
            }
        })
        .map_err(|e| FsError::Watch(e.to_string()))?;
        debouncer.watch(&root_path, RecursiveMode::Recursive).map_err(|e| FsError::Watch(e.to_string()))?;

        let id = format!("watch-{}", uuid::Uuid::new_v4().simple());
        lock(&self.watches).insert(id.clone(), Watch { active, debouncer });
        Ok(id)
    }

    /// Stop a watch. No event is delivered after this returns. Unknown ids are fine.
    pub fn unwatch(&self, id: &str) {
        let watch = lock(&self.watches).remove(id);
        if let Some(watch) = watch {
            watch.active.store(false, Ordering::SeqCst);
            watch.debouncer.stop_nonblocking();
        }
    }

    /// Stop every watch (the app is quitting).
    pub fn unwatch_all(&self) {
        let all: Vec<Watch> = lock(&self.watches).drain().map(|(_, w)| w).collect();
        for watch in all {
            watch.active.store(false, Ordering::SeqCst);
            watch.debouncer.stop_nonblocking();
        }
    }

    /// How many watches are running.
    pub fn count(&self) -> usize {
        lock(&self.watches).len()
    }
}
