//! Project context: Memory v1 and Style, both stored in the app data folder and never sent anywhere
//! except into this project's own Claude chats (see `chat::context`).
//!
//! Memory: per project facts in SQLite (`<data>/memory/memory.sqlite`, FTS5 search). Each fact has a kind
//! (fact, decision, preference, warning), a source (a file with its content hash, a chat, or you), when it was
//! created and last used, and whether you confirmed it. What you add yourself is confirmed; what a chat or a
//! file proposes waits for your OK and is never confirmed silently. The project's own memory files
//! (`CLAUDE.md`, `AGENTS.md` at the project root, and the headings of `~/.claude/CLAUDE.md`) are listed as read
//! only sources, stale when the file changed since you last confirmed it.
//!
//! When a chat starts, [`MemoryStore::for_prompt`] gives the "Project memory" block: at most
//! [`MAX_PROMPT_FACTS`] confirmed, fresh facts in at most [`MAX_PROMPT_CHARS`] characters.
//!
//! Commands (names match `app/src/lib/ipc/api.ts`): `memory_list(project)`, `memory_search(project, query)`,
//! `memory_add(project, fact)`, `memory_update(project, id, patch)`, `memory_remove(project, id)`,
//! `memory_confirm(project, id)`, and for Style `style_get(project)`, `style_set(project, doc)`,
//! `style_brief(project, include_guesses)`.

pub mod files;
pub mod style;

use longhaul_store::Redactor;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::State;
use ts_rs::TS;

/// At most this many facts go into a chat.
pub const MAX_PROMPT_FACTS: usize = 8;
/// The fact lines of the "Project memory" block fit in this many characters.
pub const MAX_PROMPT_CHARS: usize = 600;
/// The longest fact.
pub const MAX_FACT_CHARS: usize = 2000;

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// The built in secret patterns (shared with the ledger's redaction).
pub(crate) fn redactor() -> &'static Redactor {
    static R: OnceLock<Redactor> = OnceLock::new();
    R.get_or_init(|| Redactor::new(&[]).expect("built in patterns compile"))
}

/// One spelling per project folder: forward slashes, no trailing slash, lower case on Windows.
pub(crate) fn project_key(project: &str) -> Option<String> {
    let t = project.trim().replace('\\', "/");
    let t = t.trim_end_matches('/');
    if t.is_empty() {
        return None;
    }
    Some(if cfg!(windows) { t.to_lowercase() } else { t.to_string() })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MemoryKind {
    #[default]
    Fact,
    Decision,
    Preference,
    Warning,
}

impl MemoryKind {
    fn as_str(self) -> &'static str {
        match self {
            MemoryKind::Fact => "fact",
            MemoryKind::Decision => "decision",
            MemoryKind::Preference => "preference",
            MemoryKind::Warning => "warning",
        }
    }
    fn parse(s: &str) -> MemoryKind {
        match s {
            "decision" => MemoryKind::Decision,
            "preference" => MemoryKind::Preference,
            "warning" => MemoryKind::Warning,
            _ => MemoryKind::Fact,
        }
    }
}

/// Where a fact came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum MemorySource {
    /// A file (relative to the project, or `~/.claude/...`) and the sha256 of its content when read.
    File { path: String, hash: String },
    Chat { chat_id: String },
    You,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemoryFact {
    /// A number for stored facts; `file:<name>` for a read only memory file.
    pub id: String,
    pub text: String,
    pub kind: MemoryKind,
    pub source: MemorySource,
    /// Epoch milliseconds.
    pub created: u64,
    pub confirmed: bool,
    pub last_used: Option<u64>,
    /// How many chats got it.
    pub uses: u32,
    /// Its source file changed since it was read (or since you last confirmed it).
    pub stale: bool,
    /// One of the project's own memory files: edit the file itself, not here.
    pub read_only: bool,
}

/// A new fact. With `chat_id` it is a chat's proposal; with `file` (relative to the project) it was read from
/// that file. Either way it waits for your OK. Without both, you wrote it: confirmed.
#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemoryNew {
    pub text: String,
    pub kind: MemoryKind,
    #[serde(default)]
    #[ts(optional)]
    pub chat_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub file: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemoryPatch {
    #[serde(default)]
    #[ts(optional)]
    pub text: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub kind: Option<MemoryKind>,
}

/// The "Project memory" block for a chat, and which facts are in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptBlock {
    pub text: String,
    pub used: u32,
    pub ids: Vec<String>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS facts(
  id INTEGER PRIMARY KEY,
  project TEXT NOT NULL,
  text TEXT NOT NULL,
  kind TEXT NOT NULL,
  source_kind TEXT NOT NULL,
  source_ref TEXT,
  source_hash TEXT,
  created INTEGER NOT NULL,
  confirmed INTEGER NOT NULL,
  last_used INTEGER,
  uses INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS facts_project ON facts(project);
CREATE VIRTUAL TABLE IF NOT EXISTS facts_fts USING fts5(text, content='facts', content_rowid='id', tokenize='porter unicode61');
CREATE TRIGGER IF NOT EXISTS facts_ai AFTER INSERT ON facts BEGIN
  INSERT INTO facts_fts(rowid, text) VALUES (new.id, new.text);
END;
CREATE TRIGGER IF NOT EXISTS facts_ad AFTER DELETE ON facts BEGIN
  INSERT INTO facts_fts(facts_fts, rowid, text) VALUES('delete', old.id, old.text);
END;
CREATE TRIGGER IF NOT EXISTS facts_au AFTER UPDATE OF text ON facts BEGIN
  INSERT INTO facts_fts(facts_fts, rowid, text) VALUES('delete', old.id, old.text);
  INSERT INTO facts_fts(rowid, text) VALUES (new.id, new.text);
END;
CREATE TABLE IF NOT EXISTS file_seen(
  project TEXT NOT NULL,
  path TEXT NOT NULL,
  hash TEXT NOT NULL,
  PRIMARY KEY(project, path)
);
";

const COLUMNS: &str = "id, text, kind, source_kind, source_ref, source_hash, created, confirmed, last_used, uses";

/// The memory database. One per app; facts are kept apart by project.
pub struct MemoryStore {
    conn: Mutex<Connection>,
    claude_home: PathBuf,
}

struct Row {
    id: i64,
    text: String,
    kind: String,
    source_kind: String,
    source_ref: Option<String>,
    source_hash: Option<String>,
    created: i64,
    confirmed: bool,
    last_used: Option<i64>,
    uses: i64,
}

fn read_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        text: r.get(1)?,
        kind: r.get(2)?,
        source_kind: r.get(3)?,
        source_ref: r.get(4)?,
        source_hash: r.get(5)?,
        created: r.get(6)?,
        confirmed: r.get::<_, i64>(7)? != 0,
        last_used: r.get(8)?,
        uses: r.get(9)?,
    })
}

fn db_err(e: rusqlite::Error) -> String {
    format!("Memory could not be read or saved: {e}")
}

impl MemoryStore {
    /// Opens (or creates) `<data_dir>/memory/memory.sqlite`. `claude_home` is where `~/.claude/CLAUDE.md` lives.
    pub fn open(data_dir: &Path, claude_home: PathBuf) -> Result<Self, String> {
        let dir = data_dir.join("memory");
        std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create the memory folder: {e}"))?;
        let conn = Connection::open(dir.join("memory.sqlite")).map_err(db_err)?;
        conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(db_err)?;
        conn.execute_batch("PRAGMA journal_mode=WAL;").map_err(db_err)?;
        conn.execute_batch(SCHEMA).map_err(db_err)?;
        Ok(Self { conn: Mutex::new(conn), claude_home })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn key(project: &str) -> Result<String, String> {
        project_key(project).ok_or_else(|| "Open a project folder first.".to_string())
    }

    fn to_fact(&self, project: &str, r: Row) -> MemoryFact {
        let source = match r.source_kind.as_str() {
            "file" => MemorySource::File { path: r.source_ref.clone().unwrap_or_default(), hash: r.source_hash.clone().unwrap_or_default() },
            "chat" => MemorySource::Chat { chat_id: r.source_ref.clone().unwrap_or_default() },
            _ => MemorySource::You,
        };
        let stale = match &source {
            MemorySource::File { path, hash } => files::hash_of(&Path::new(project.trim()).join(path)).as_deref() != Some(hash.as_str()),
            _ => false,
        };
        MemoryFact {
            id: r.id.to_string(),
            text: r.text,
            kind: MemoryKind::parse(&r.kind),
            source,
            created: r.created.max(0) as u64,
            confirmed: r.confirmed,
            last_used: r.last_used.map(|t| t.max(0) as u64),
            uses: r.uses.max(0) as u32,
            stale,
            read_only: false,
        }
    }

    fn stored(&self, project: &str) -> Result<Vec<MemoryFact>, String> {
        let key = Self::key(project)?;
        let rows: Vec<Row> = {
            let conn = self.conn();
            let mut st = conn.prepare(&format!("SELECT {COLUMNS} FROM facts WHERE project = ?1 ORDER BY created DESC, id DESC")).map_err(db_err)?;
            st.query_map(params![key], read_row).map_err(db_err)?.collect::<Result<_, _>>().map_err(db_err)?
        };
        Ok(rows.into_iter().map(|r| self.to_fact(project, r)).collect())
    }

    fn one(&self, project: &str, id: i64) -> Result<MemoryFact, String> {
        let key = Self::key(project)?;
        let row = self
            .conn()
            .query_row(&format!("SELECT {COLUMNS} FROM facts WHERE project = ?1 AND id = ?2"), params![key, id], read_row)
            .optional()
            .map_err(db_err)?
            .ok_or_else(|| "That memory is gone. It may have been forgotten already.".to_string())?;
        Ok(self.to_fact(project, row))
    }

    /// The project's own memory files as read only entries, with staleness against what you last confirmed.
    fn file_sources(&self, project: &str) -> Result<Vec<MemoryFact>, String> {
        let key = Self::key(project)?;
        let mut out = vec![];
        for src in files::memory_files(Path::new(project.trim()), &self.claude_home) {
            let seen: Option<String> = self
                .conn()
                .query_row("SELECT hash FROM file_seen WHERE project = ?1 AND path = ?2", params![key, src.label], |r| r.get(0))
                .optional()
                .map_err(db_err)?;
            let stale = match seen {
                Some(h) => h != src.hash,
                None => {
                    self.conn()
                        .execute("INSERT OR REPLACE INTO file_seen(project, path, hash) VALUES (?1, ?2, ?3)", params![key, src.label, src.hash])
                        .map_err(db_err)?;
                    false
                }
            };
            out.push(MemoryFact {
                id: format!("file:{}", src.label),
                text: src.summary,
                kind: MemoryKind::Fact,
                source: MemorySource::File { path: src.label, hash: src.hash },
                created: src.modified,
                confirmed: true,
                last_used: None,
                uses: 0,
                stale,
                read_only: true,
            });
        }
        Ok(out)
    }

    /// Every fact of the project (newest first), then its memory files.
    pub fn list(&self, project: &str) -> Result<Vec<MemoryFact>, String> {
        let mut out = self.stored(project)?;
        out.extend(self.file_sources(project)?);
        Ok(out)
    }

    /// Full text search over the project's facts, best match first (FTS5 bm25, words match their stems), then
    /// memory files whose headings contain every word. An empty query lists everything.
    pub fn search(&self, project: &str, query: &str) -> Result<Vec<MemoryFact>, String> {
        let words: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|w| !w.is_empty())
            .map(|w| w.to_lowercase())
            .collect();
        if words.is_empty() {
            return self.list(project);
        }
        let key = Self::key(project)?;
        // Each word as a quoted prefix term: nothing the owner types can be read as FTS syntax.
        let fts = words.iter().map(|w| format!("\"{w}\"*")).collect::<Vec<_>>().join(" ");
        let rows: Vec<Row> = {
            let conn = self.conn();
            let mut st = conn
                .prepare(&format!(
                    "SELECT {} FROM facts_fts JOIN facts f ON f.id = facts_fts.rowid WHERE facts_fts MATCH ?1 AND f.project = ?2 ORDER BY bm25(facts_fts), f.id",
                    COLUMNS.split(", ").map(|c| format!("f.{c}")).collect::<Vec<_>>().join(", ")
                ))
                .map_err(db_err)?;
            st.query_map(params![fts, key], read_row).map_err(db_err)?.collect::<Result<_, _>>().map_err(db_err)?
        };
        let mut out: Vec<MemoryFact> = rows.into_iter().map(|r| self.to_fact(project, r)).collect();
        for f in self.file_sources(project)? {
            let hay = format!("{} {}", f.text, match &f.source { MemorySource::File { path, .. } => path.as_str(), _ => "" }).to_lowercase();
            if words.iter().all(|w| hay.contains(w.as_str())) {
                out.push(f);
            }
        }
        Ok(out)
    }

    fn check_text(text: &str) -> Result<String, String> {
        let t = text.trim();
        if t.is_empty() {
            return Err("Write what Longhaul should remember first.".into());
        }
        if t.chars().count() > MAX_FACT_CHARS {
            return Err(format!("That is too long to remember. Keep it under {MAX_FACT_CHARS} characters, one idea per item."));
        }
        if redactor().contains_secret(t) {
            return Err("That looks like a password, token or key. Memory never stores secrets.".into());
        }
        Ok(t.to_string())
    }

    /// Adds a fact. Yours is confirmed; a chat's or a file's proposal waits for your OK.
    pub fn add(&self, project: &str, new: MemoryNew) -> Result<MemoryFact, String> {
        let key = Self::key(project)?;
        let text = Self::check_text(&new.text)?;
        let chat = new.chat_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let file = new.file.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let (source_kind, source_ref, source_hash) = match (chat, file) {
            (_, Some(rel)) => {
                let rel = files::inside_project(rel).ok_or_else(|| "That file is outside the project.".to_string())?;
                let hash = files::hash_of(&Path::new(project.trim()).join(&rel)).ok_or_else(|| format!("{rel} could not be read."))?;
                ("file", Some(rel), Some(hash))
            }
            (Some(c), None) => ("chat", Some(c.to_string()), None),
            (None, None) => ("you", None, None),
        };
        let confirmed = source_kind == "you";
        let id = {
            let conn = self.conn();
            conn.execute(
                "INSERT INTO facts(project, text, kind, source_kind, source_ref, source_hash, created, confirmed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![key, text, new.kind.as_str(), source_kind, source_ref, source_hash, now_ms() as i64, confirmed as i64],
            )
            .map_err(db_err)?;
            conn.last_insert_rowid()
        };
        self.one(project, id)
    }

    fn stored_id(id: &str) -> Result<i64, String> {
        if id.starts_with("file:") {
            return Err("This comes from one of the project's own files. Edit the file itself to change it.".into());
        }
        id.trim().parse().map_err(|_| "That memory is gone. It may have been forgotten already.".to_string())
    }

    pub fn update(&self, project: &str, id: &str, patch: MemoryPatch) -> Result<MemoryFact, String> {
        let n = Self::stored_id(id)?;
        let key = Self::key(project)?;
        self.one(project, n)?;
        if let Some(text) = &patch.text {
            let t = Self::check_text(text)?;
            self.conn().execute("UPDATE facts SET text = ?1 WHERE project = ?2 AND id = ?3", params![t, key, n]).map_err(db_err)?;
        }
        if let Some(kind) = patch.kind {
            self.conn().execute("UPDATE facts SET kind = ?1 WHERE project = ?2 AND id = ?3", params![kind.as_str(), key, n]).map_err(db_err)?;
        }
        self.one(project, n)
    }

    pub fn remove(&self, project: &str, id: &str) -> Result<(), String> {
        let n = Self::stored_id(id)?;
        let key = Self::key(project)?;
        let gone = self.conn().execute("DELETE FROM facts WHERE project = ?1 AND id = ?2", params![key, n]).map_err(db_err)?;
        if gone == 0 {
            return Err("That memory is gone. It may have been forgotten already.".into());
        }
        Ok(())
    }

    /// You said yes: a proposal becomes confirmed, and a file source (or a fact from a file) counts its current
    /// content as seen, so it is no longer stale.
    pub fn confirm(&self, project: &str, id: &str) -> Result<MemoryFact, String> {
        let key = Self::key(project)?;
        if let Some(label) = id.strip_prefix("file:") {
            let src = files::memory_files(Path::new(project.trim()), &self.claude_home)
                .into_iter()
                .find(|s| s.label == label)
                .ok_or_else(|| format!("{label} is no longer there."))?;
            self.conn()
                .execute("INSERT OR REPLACE INTO file_seen(project, path, hash) VALUES (?1, ?2, ?3)", params![key, src.label, src.hash])
                .map_err(db_err)?;
            return self.file_sources(project)?.into_iter().find(|f| f.id == id).ok_or_else(|| format!("{label} is no longer there."));
        }
        let n = Self::stored_id(id)?;
        let fact = self.one(project, n)?;
        if let MemorySource::File { path, .. } = &fact.source
            && let Some(hash) = files::hash_of(&Path::new(project.trim()).join(path))
        {
            self.conn().execute("UPDATE facts SET source_hash = ?1 WHERE project = ?2 AND id = ?3", params![hash, key, n]).map_err(db_err)?;
        }
        self.conn().execute("UPDATE facts SET confirmed = 1 WHERE project = ?1 AND id = ?2", params![key, n]).map_err(db_err)?;
        self.one(project, n)
    }

    /// The "Project memory" block for a new chat: confirmed facts whose source has not changed, warnings first,
    /// then decisions, preferences and facts, most recently used first; at most [`MAX_PROMPT_FACTS`] lines in
    /// [`MAX_PROMPT_CHARS`] characters. The facts used are marked as used. Never includes the project's memory
    /// files (Claude Code reads `CLAUDE.md` itself) and never anything unconfirmed.
    pub fn for_prompt(&self, project: &str) -> Result<PromptBlock, String> {
        let key = Self::key(project)?;
        let rank = |k: MemoryKind| match k {
            MemoryKind::Warning => 0,
            MemoryKind::Decision => 1,
            MemoryKind::Preference => 2,
            MemoryKind::Fact => 3,
        };
        let mut facts: Vec<MemoryFact> = self.stored(project)?.into_iter().filter(|f| f.confirmed && !f.stale && !f.read_only).collect();
        facts.sort_by(|a, b| {
            rank(a.kind).cmp(&rank(b.kind)).then(b.last_used.unwrap_or(0).cmp(&a.last_used.unwrap_or(0))).then(b.created.cmp(&a.created))
        });
        let red = redactor();
        let (mut lines, mut ids, mut chars) = (vec![], vec![], 0usize);
        for f in facts {
            if lines.len() >= MAX_PROMPT_FACTS {
                break;
            }
            let text = f.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if red.contains_secret(&text) {
                continue;
            }
            let line = format!("- [{}] {text}", f.kind.as_str());
            let n = line.chars().count();
            if chars + n > MAX_PROMPT_CHARS {
                continue;
            }
            chars += n;
            lines.push(line);
            ids.push(f.id);
        }
        if lines.is_empty() {
            return Ok(PromptBlock::default());
        }
        let now = now_ms() as i64;
        {
            let conn = self.conn();
            for id in &ids {
                conn.execute("UPDATE facts SET last_used = ?1, uses = uses + 1 WHERE project = ?2 AND id = ?3", params![now, key, id.parse::<i64>().unwrap_or(-1)])
                    .map_err(db_err)?;
            }
        }
        let text = format!("Project memory (facts the owner confirmed for this project):\n{}", lines.join("\n"));
        Ok(PromptBlock { text, used: ids.len() as u32, ids })
    }
}

// ------------------------------------------------------------------------------------------------
// Tauri state and commands
// ------------------------------------------------------------------------------------------------

/// Managed state: the memory database (when it opened) and the style files.
pub struct ProjectContext {
    memory: Result<Arc<MemoryStore>, String>,
    style: style::StyleStore,
}

impl ProjectContext {
    pub fn new(data_dir: PathBuf, claude_home: PathBuf) -> Self {
        let memory = MemoryStore::open(&data_dir, claude_home).map(Arc::new);
        if let Err(e) = &memory {
            tracing::warn!("memory is off: {e}");
        }
        Self { memory, style: style::StyleStore::new(data_dir) }
    }

    /// The memory database, for the chat manager.
    pub fn memory(&self) -> Option<Arc<MemoryStore>> {
        self.memory.as_ref().ok().cloned()
    }

    fn mem(&self) -> Result<Arc<MemoryStore>, String> {
        self.memory.clone()
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn memory_list(state: State<'_, ProjectContext>, project: String) -> Result<Vec<MemoryFact>, String> {
    let m = state.mem()?;
    blocking(move || m.list(&project)).await
}

#[tauri::command]
pub async fn memory_search(state: State<'_, ProjectContext>, project: String, query: String) -> Result<Vec<MemoryFact>, String> {
    let m = state.mem()?;
    blocking(move || m.search(&project, &query)).await
}

#[tauri::command]
pub async fn memory_add(state: State<'_, ProjectContext>, project: String, fact: MemoryNew) -> Result<MemoryFact, String> {
    let m = state.mem()?;
    blocking(move || m.add(&project, fact)).await
}

#[tauri::command]
pub async fn memory_update(state: State<'_, ProjectContext>, project: String, id: String, patch: MemoryPatch) -> Result<MemoryFact, String> {
    let m = state.mem()?;
    blocking(move || m.update(&project, &id, patch)).await
}

#[tauri::command]
pub async fn memory_remove(state: State<'_, ProjectContext>, project: String, id: String) -> Result<(), String> {
    let m = state.mem()?;
    blocking(move || m.remove(&project, &id)).await
}

#[tauri::command]
pub async fn memory_confirm(state: State<'_, ProjectContext>, project: String, id: String) -> Result<MemoryFact, String> {
    let m = state.mem()?;
    blocking(move || m.confirm(&project, &id)).await
}

#[tauri::command]
pub async fn style_get(state: State<'_, ProjectContext>, project: String) -> Result<style::StyleState, String> {
    let s = state.style.clone();
    blocking(move || s.get(&project)).await
}

#[tauri::command]
pub async fn style_set(state: State<'_, ProjectContext>, project: String, doc: style::StyleState) -> Result<(), String> {
    let s = state.style.clone();
    blocking(move || s.set(&project, &doc)).await
}

#[tauri::command]
pub async fn style_brief(state: State<'_, ProjectContext>, project: String, include_guesses: Option<bool>) -> Result<style::StyleBrief, String> {
    let s = state.style.clone();
    blocking(move || s.brief(&project, include_guesses.unwrap_or(false))).await
}
