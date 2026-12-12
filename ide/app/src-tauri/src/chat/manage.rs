//! Chat management: rename, pin, archive, read and unread, delete to a trash folder, restore and purge.
//!
//! Rules:
//! - Claude's own transcript is never edited. A custom title, the pin and the archive flag live in our own json
//!   (`<app data>/chat-marks.json`, keyed by session id, written atomically) and override the list in the view.
//! - Delete MOVES `<account home>/projects/<project>/<id>.jsonl` (and its side folder `<id>/`, if any) into
//!   `<app data>/chat-trash/<trash id>/`; nothing is erased. Restore moves it back, byte identical. Items older
//!   than [`TRASH_DAYS`] days are purged by `chat_trash_purge_old`; only files inside the trash folder are removed.
//! - Only a file whose real path is inside the account's projects folder is moved ([`ensure_inside`]); session ids
//!   are checked before any path is built. A chat this app is running is refused.
//!
//! Commands (wrappers in `app/src/lib/ipc/api.ts`): `chat_marks`, `chat_rename`, `chat_pin`, `chat_archive`,
//! `chat_set_unread`, `chat_read_all`, `chat_delete`, `chat_restore`, `chat_trash_list`, `chat_trash_purge_old`, `chat_transcript_path` (for Reveal).

use super::ChatError;
use super::ChatManager;
use super::process::lock;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use tauri::State;

/// Days a deleted chat stays in "Recently deleted".
pub const TRASH_DAYS: u64 = 7;
/// One day in milliseconds.
pub const DAY_MS: i64 = 86_400_000;
/// Longest custom title.
pub const MAX_TITLE: usize = 200;
const MARKS_FILE: &str = "chat-marks.json";
const TRASH_DIR: &str = "chat-trash";
const TRASH_INDEX: &str = "index.json";

/// The owner's marks on one chat. A chat without marks has no entry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct ChatMark {
    pub session_id: String,
    /// A custom title that replaces the one in the list. None: the chat's own title.
    pub title: Option<String>,
    pub pinned: bool,
    pub archived: bool,
    /// The owner marked it unread, or a turn finished while another chat was showing. Missing in files
    /// written before this flag: false.
    #[serde(default)]
    pub unread: bool,
}

/// One chat in "Recently deleted".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct TrashedChat {
    /// The trash item id (`<session id>-<deleted ms>`), for `chat_restore`.
    pub id: String,
    pub session_id: String,
    pub title: String,
    pub account_id: String,
    /// The project folder name under `projects/` (Claude's encoded working folder).
    pub project: String,
    pub deleted_ms: i64,
    /// When it is purged for good.
    pub purge_ms: i64,
}

/// What the trash index keeps per item: the item plus where it came from (never sent to the view).
#[derive(Clone, Debug, Serialize, Deserialize)]
struct TrashEntry {
    item: TrashedChat,
    original: PathBuf,
    projects: PathBuf,
    side: bool,
}

pub(crate) fn valid_session(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn check_id(id: &str) -> Result<(), ChatError> {
    if valid_session(id) { Ok(()) } else { Err(ChatError::Invalid("That chat id is not valid.".into())) }
}

fn io(what: &str) -> impl Fn(std::io::Error) -> ChatError + '_ {
    move |e| ChatError::Io(format!("{what}: {e}"))
}

/// Writes `bytes` to `path` through a temp file in the same folder and a rename.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no parent folder"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.{}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("file"), uuid::Uuid::new_v4()));
    let done = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// The real path of `path` when it is inside `root` (both resolved, `..` and links included), else a plain refusal.
pub fn ensure_inside(root: &Path, path: &Path) -> Result<PathBuf, ChatError> {
    let refuse = || ChatError::Invalid("That file is outside the account's projects folder, so it was not touched.".into());
    let root = std::fs::canonicalize(root).map_err(|_| refuse())?;
    let real = std::fs::canonicalize(path).map_err(|_| refuse())?;
    if real == root || !real.starts_with(&root) {
        return Err(refuse());
    }
    Ok(real)
}

/// Moves a file or folder. Rename first; across drives, copy then remove (a file is copied whole and synced).
fn move_path(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_all(from, to)?;
    if from.is_dir() { std::fs::remove_dir_all(from) } else { std::fs::remove_file(from) }
}

fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to)?;
        std::fs::File::open(to)?.sync_all()
    }
}

// ------------------------------------------------------------------------------------------------
// Marks
// ------------------------------------------------------------------------------------------------

/// Titles, pins and archive flags, in `<data>/chat-marks.json`.
pub struct MarkStore {
    path: PathBuf,
    marks: Mutex<BTreeMap<String, ChatMark>>,
}

impl MarkStore {
    /// Loads the marks; a missing or damaged file starts empty (the damaged one is replaced on the next change).
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(MARKS_FILE);
        let marks: BTreeMap<String, ChatMark> = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<ChatMark>>(&b).ok())
            .map(|v| v.into_iter().filter(|m| valid_session(&m.session_id)).map(|m| (m.session_id.clone(), m)).collect())
            .unwrap_or_default();
        Self { path, marks: Mutex::new(marks) }
    }

    pub fn list(&self) -> Vec<ChatMark> {
        lock(&self.marks).values().cloned().collect()
    }

    fn change(&self, session_id: &str, f: impl FnOnce(&mut ChatMark)) -> Result<ChatMark, ChatError> {
        check_id(session_id)?;
        let mut marks = lock(&self.marks);
        let mut m = marks.get(session_id).cloned().unwrap_or_else(|| ChatMark { session_id: session_id.into(), ..Default::default() });
        f(&mut m);
        let mut next = marks.clone();
        if empty(&m) {
            next.remove(session_id);
        } else {
            next.insert(session_id.into(), m.clone());
        }
        let body = serde_json::to_vec_pretty(&next.values().collect::<Vec<_>>()).map_err(|e| ChatError::Io(e.to_string()))?;
        write_atomic(&self.path, &body).map_err(io("Could not save the change"))?;
        *marks = next;
        Ok(m)
    }

    /// A custom title (trimmed, one line, at most [`MAX_TITLE`] characters); empty or None clears it.
    pub fn rename(&self, session_id: &str, title: Option<&str>) -> Result<ChatMark, ChatError> {
        let t = title.map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty());
        if t.as_ref().is_some_and(|t| t.chars().count() > MAX_TITLE) {
            return Err(ChatError::Invalid(format!("Keep the name under {MAX_TITLE} characters.")));
        }
        self.change(session_id, |m| m.title = t)
    }

    pub fn pin(&self, session_id: &str, pinned: bool) -> Result<ChatMark, ChatError> {
        self.change(session_id, |m| m.pinned = pinned)
    }

    pub fn archive(&self, session_id: &str, archived: bool) -> Result<ChatMark, ChatError> {
        self.change(session_id, |m| m.archived = archived)
    }

    pub fn unread(&self, session_id: &str, unread: bool) -> Result<ChatMark, ChatError> {
        self.change(session_id, |m| m.unread = unread)
    }

    /// Marks every given chat read in one write ("Mark all as read"). Bad ids and chats already read are skipped.
    /// Returns the marks that changed.
    pub fn read_all(&self, session_ids: &[String]) -> Result<Vec<ChatMark>, ChatError> {
        let mut marks = lock(&self.marks);
        let mut next = marks.clone();
        let mut changed = Vec::new();
        for id in session_ids.iter().filter(|id| valid_session(id)) {
            let Some(m) = next.get(id.as_str()).cloned() else { continue };
            if !m.unread {
                continue;
            }
            let m = ChatMark { unread: false, ..m };
            if empty(&m) { next.remove(id.as_str()); } else { next.insert(id.clone(), m.clone()); }
            changed.push(m);
        }
        if changed.is_empty() {
            return Ok(changed);
        }
        let body = serde_json::to_vec_pretty(&next.values().collect::<Vec<_>>()).map_err(|e| ChatError::Io(e.to_string()))?;
        write_atomic(&self.path, &body).map_err(io("Could not save the change"))?;
        *marks = next;
        Ok(changed)
    }

    /// Drops every mark of a chat (after it is purged for good).
    pub fn forget(&self, session_id: &str) -> Result<(), ChatError> {
        self.change(session_id, |m| *m = ChatMark { session_id: m.session_id.clone(), ..Default::default() }).map(|_| ())
    }
}

/// A mark with nothing set is not kept.
fn empty(m: &ChatMark) -> bool {
    m.title.is_none() && !m.pinned && !m.archived && !m.unread
}

// ------------------------------------------------------------------------------------------------
// Trash
// ------------------------------------------------------------------------------------------------

/// Deleted chats, in `<data>/chat-trash/` with an index.
pub struct Trash {
    dir: PathBuf,
    entries: Mutex<Vec<TrashEntry>>,
}

impl Trash {
    pub fn open(data_dir: &Path) -> Self {
        let dir = data_dir.join(TRASH_DIR);
        let entries = std::fs::read(dir.join(TRASH_INDEX)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { dir, entries: Mutex::new(entries) }
    }

    fn save(&self, entries: &[TrashEntry]) -> Result<(), ChatError> {
        let body = serde_json::to_vec_pretty(entries).map_err(|e| ChatError::Io(e.to_string()))?;
        write_atomic(&self.dir.join(TRASH_INDEX), &body).map_err(io("Could not save the trash list"))
    }

    /// Newest first.
    pub fn list(&self) -> Vec<TrashedChat> {
        let mut v: Vec<TrashedChat> = lock(&self.entries).iter().map(|e| e.item.clone()).collect();
        v.sort_by(|a, b| b.deleted_ms.cmp(&a.deleted_ms));
        v
    }

    /// Moves the transcript of `session_id` under `home/projects` into the trash. `running`: the chat is live.
    pub fn delete(&self, home: &Path, account_id: &str, session_id: &str, title: &str, running: bool, now_ms: i64) -> Result<TrashedChat, ChatError> {
        check_id(session_id)?;
        if running {
            return Err(ChatError::Invalid("This chat is running. Stop it or close it first, then delete it.".into()));
        }
        let projects = home.join("projects");
        let source = crate::accounts::find_transcript(home, session_id)
            .ok_or_else(|| ChatError::NotFound("This chat is not saved on this computer, so there is nothing to delete.".into()))?;
        let real = ensure_inside(&projects, &source)?;
        let projects_real = std::fs::canonicalize(&projects).map_err(io("Could not read the projects folder"))?;
        let folder = real.parent().ok_or_else(|| ChatError::Io("The chat has no project folder.".into()))?.to_path_buf();
        if folder.parent() != Some(projects_real.as_path()) {
            return Err(ChatError::Invalid("That file is outside the account's projects folder, so it was not touched.".into()));
        }
        let side_src = folder.join(session_id);
        let side = side_src.is_dir() && ensure_inside(&projects_real, &side_src).is_ok();
        let id = format!("{session_id}-{now_ms}");
        let dest = self.dir.join(&id);
        if dest.exists() {
            return Err(ChatError::Io("That chat is already in the trash. Try again in a moment.".into()));
        }
        move_path(&real, &dest.join(format!("{session_id}.jsonl"))).map_err(io("Could not move the chat to the trash"))?;
        if side && let Err(e) = move_path(&side_src, &dest.join("side")) {
            // Put the transcript back so nothing is half deleted.
            let _ = move_path(&dest.join(format!("{session_id}.jsonl")), &real);
            let _ = std::fs::remove_dir_all(&dest);
            return Err(ChatError::Io(format!("Could not move the chat to the trash: {e}")));
        }
        let item = TrashedChat {
            id,
            session_id: session_id.into(),
            title: { let t: String = title.trim().chars().take(MAX_TITLE).collect(); if t.is_empty() { "Chat".into() } else { t } },
            account_id: account_id.into(),
            project: folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            deleted_ms: now_ms,
            purge_ms: now_ms + TRASH_DAYS as i64 * DAY_MS,
        };
        let mut entries = lock(&self.entries);
        let mut next = entries.clone();
        next.push(TrashEntry { item: item.clone(), original: real, projects: projects_real, side });
        self.save(&next)?;
        *entries = next;
        Ok(item)
    }

    /// Puts a trashed chat back where it was. Refused when a file is already there.
    pub fn restore(&self, trash_id: &str) -> Result<TrashedChat, ChatError> {
        let mut entries = lock(&self.entries);
        let at = entries
            .iter()
            .position(|e| e.item.id == trash_id)
            .ok_or_else(|| ChatError::NotFound("That chat is no longer in Recently deleted.".into()))?;
        let e = entries[at].clone();
        let sid = &e.item.session_id;
        // Our own index, but still: the way back must stay a plain child of the projects folder.
        let plain = e.original.components().all(|c| !matches!(c, Component::ParentDir))
            && e.original.parent().and_then(Path::parent) == Some(e.projects.as_path())
            && e.original.file_name().is_some_and(|n| n.to_string_lossy() == format!("{sid}.jsonl"));
        if !plain || !valid_session(sid) {
            return Err(ChatError::Invalid("That chat cannot be put back safely, so it stays in Recently deleted.".into()));
        }
        let folder = e.original.parent().expect("checked above").to_path_buf();
        let side_dst = folder.join(sid);
        if e.original.exists() || (e.side && side_dst.exists()) {
            return Err(ChatError::Invalid("A chat with this id is already back in its project, so this copy stays in Recently deleted.".into()));
        }
        let src = self.dir.join(&e.item.id);
        std::fs::create_dir_all(&folder).map_err(io("Could not recreate the project folder"))?;
        move_path(&src.join(format!("{sid}.jsonl")), &e.original).map_err(io("Could not put the chat back"))?;
        if e.side && src.join("side").is_dir() {
            move_path(&src.join("side"), &side_dst).map_err(io("The chat is back, but its side folder could not be moved"))?;
        }
        let _ = std::fs::remove_dir_all(&src);
        let mut next = entries.clone();
        next.remove(at);
        self.save(&next)?;
        *entries = next;
        Ok(e.item)
    }

    /// Removes trashed items deleted more than [`TRASH_DAYS`] days before `now_ms`. Returns their session ids.
    pub fn purge_old(&self, now_ms: i64) -> Result<Vec<String>, ChatError> {
        let mut entries = lock(&self.entries);
        let (old, keep): (Vec<TrashEntry>, Vec<TrashEntry>) = entries.iter().cloned().partition(|e| now_ms - e.item.deleted_ms > TRASH_DAYS as i64 * DAY_MS);
        if old.is_empty() {
            return Ok(Vec::new());
        }
        for e in &old {
            let dir = self.dir.join(&e.item.id);
            // Only a plain child folder of the trash folder is removed.
            if valid_trash_id(&e.item.id) && dir.parent() == Some(self.dir.as_path()) && dir.is_dir() {
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
        self.save(&keep)?;
        *entries = keep;
        Ok(old.into_iter().map(|e| e.item.session_id).collect())
    }

    /// [`Trash::purge_old`], counted.
    pub fn purge_older(&self, now_ms: i64) -> Result<u32, ChatError> {
        self.purge_old(now_ms).map(|v| v.len() as u32)
    }
}

fn valid_trash_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 96 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

// ------------------------------------------------------------------------------------------------
// State and the ChatManager glue
// ------------------------------------------------------------------------------------------------

/// Managed state: the marks and the trash, both in the app data folder.
pub struct ChatManage {
    pub marks: MarkStore,
    pub trash: Trash,
}

impl ChatManage {
    pub fn open(data_dir: &Path) -> Self {
        Self { marks: MarkStore::open(data_dir), trash: Trash::open(data_dir) }
    }

    /// Deletes a saved chat of `account_id` (None: the default login) unless `mgr` is running it.
    pub async fn delete(&self, mgr: &ChatManager, session_id: &str, account_id: Option<&str>, title: &str, now_ms: i64) -> Result<TrashedChat, ChatError> {
        check_id(session_id)?;
        let account = mgr.account(account_id)?;
        let home = account.home(mgr.claude_home());
        self.trash.delete(&home, &account.id, session_id, title, mgr.is_running(session_id), now_ms)
    }

    /// Where a saved chat's transcript is (for "Reveal transcript"), checked to be inside the account's projects folder.
    pub fn transcript_path(&self, mgr: &ChatManager, session_id: &str, account_id: Option<&str>) -> Result<PathBuf, ChatError> {
        check_id(session_id)?;
        let home = mgr.account(account_id)?.home(mgr.claude_home());
        let path = crate::accounts::find_transcript(&home, session_id)
            .ok_or_else(|| ChatError::NotFound("This chat is not saved on this computer yet.".into()))?;
        ensure_inside(&home.join("projects"), &path)?;
        Ok(path)
    }

    /// Purges old trash and forgets the marks of what was purged.
    pub fn purge_old(&self, now_ms: i64) -> Result<u32, ChatError> {
        let gone = self.trash.purge_old(now_ms)?;
        for sid in &gone {
            let _ = self.marks.forget(sid);
        }
        Ok(gone.len() as u32)
    }
}

impl ChatManager {
    /// True when a chat process of this app is alive on `session_id`.
    pub fn is_running(&self, session_id: &str) -> bool {
        let ids: Vec<String> = lock(&self.meta).iter().filter(|(_, m)| m.session_id == session_id).map(|(id, _)| id.clone()).collect();
        let chats = lock(&self.chats);
        ids.iter().any(|id| chats.get(id).is_some_and(|p| p.is_alive()))
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

// ------------------------------------------------------------------------------------------------
// Tauri commands
// ------------------------------------------------------------------------------------------------

#[tauri::command]
pub async fn chat_marks(manage: State<'_, ChatManage>) -> Result<Vec<ChatMark>, String> {
    Ok(manage.marks.list())
}

#[tauri::command]
pub async fn chat_rename(manage: State<'_, ChatManage>, session_id: String, title: Option<String>) -> Result<ChatMark, String> {
    manage.marks.rename(&session_id, title.as_deref()).map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_pin(manage: State<'_, ChatManage>, session_id: String, pinned: bool) -> Result<ChatMark, String> {
    manage.marks.pin(&session_id, pinned).map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_archive(manage: State<'_, ChatManage>, session_id: String, archived: bool) -> Result<ChatMark, String> {
    manage.marks.archive(&session_id, archived).map_err(|e| e.for_ui())
}

/// Marks a chat unread or read.
#[tauri::command]
pub async fn chat_set_unread(manage: State<'_, ChatManage>, session_id: String, unread: bool) -> Result<ChatMark, String> {
    manage.marks.unread(&session_id, unread).map_err(|e| e.for_ui())
}

/// "Mark all as read" for a project's chats: one write; returns the marks that changed.
#[tauri::command]
pub async fn chat_read_all(manage: State<'_, ChatManage>, session_ids: Vec<String>) -> Result<Vec<ChatMark>, String> {
    manage.marks.read_all(&session_ids).map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_delete(
    state: State<'_, ChatManager>,
    manage: State<'_, ChatManage>,
    session_id: String,
    account_id: Option<String>,
    title: String,
) -> Result<TrashedChat, String> {
    manage.delete(&state, &session_id, account_id.as_deref(), &title, now_ms()).await.map_err(|e| e.for_ui())
}

/// The transcript file of a saved chat, for `reveal_path`.
#[tauri::command]
pub async fn chat_transcript_path(
    state: State<'_, ChatManager>,
    manage: State<'_, ChatManage>,
    session_id: String,
    account_id: Option<String>,
) -> Result<String, String> {
    manage.transcript_path(&state, &session_id, account_id.as_deref()).map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_restore(manage: State<'_, ChatManage>, trash_id: String) -> Result<TrashedChat, String> {
    manage.trash.restore(&trash_id).map_err(|e| e.for_ui())
}

#[tauri::command]
pub async fn chat_trash_list(manage: State<'_, ChatManage>) -> Result<Vec<TrashedChat>, String> {
    Ok(manage.trash.list())
}

#[tauri::command]
pub async fn chat_trash_purge_old(manage: State<'_, ChatManage>) -> Result<u32, String> {
    manage.purge_old(now_ms()).map_err(|e| e.for_ui())
}
