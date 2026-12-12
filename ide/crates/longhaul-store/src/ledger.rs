//! The crash safe, hash chained run ledger (DESIGN 4.4 and 19.1 C-11).
//!
//! - [`Store::open`] / [`Store::open_with_clock`]: one SQLite file `longhaul.db` (WAL, `synchronous=FULL`)
//!   and a `blobs/` folder inside a data directory. Cheap to clone, `Send + Sync`.
//! - [`Store::create_run`], [`Store::append`], [`Store::append_batch`]: each call is one transaction that
//!   assigns `seq`, links `prev`, redacts the event and computes `hash`. A crash mid call leaves nothing.
//! - [`Store::records`], [`Store::last_seq`], [`Store::runs`]: reads. `runs()` comes from a small index
//!   table kept current at append, so listing runs never folds a ledger.
//! - [`Store::verify`] / [`verify_records`]: walk the chain and name the first bad record.
//! - [`record_hash`] and [`Chain`]: build hash chained records in memory (the demo ledger, tests).
//!
//! Hash: `sha256(prev || seq || ts || json)` as lowercase hex, where `seq` and `ts` are decimal strings,
//! `prev` is the previous record's hash (empty for seq 0) and `json` is `serde_json::to_string(&event)`.
//! The stored event text is exactly the hashed text.
//!
//! Redaction: before hashing, the event is turned into JSON, every string in it goes through the run's
//! [`Redactor`] (built in patterns plus `RunConfig.redact`), and the result becomes the stored event. The
//! run's own `config.redact` patterns are kept verbatim so the redactor can be rebuilt on reopen.
//!
//! Blocking: every method does synchronous SQLite work. Async callers use `spawn_blocking`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use longhaul_core::api::RunSummary;
use longhaul_core::ids::RunId;
use longhaul_core::model::{Event, Record, RunConfig};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::blob::Blobs;
use crate::clock::{Clock, SystemClock};
use crate::error::{Error, Result};
use crate::fold;
use crate::redact::Redactor;

const DB_FILE: &str = "longhaul.db";
/// The ledger's file name from before the app was renamed (Ratchet became Longhaul).
const LEGACY_DB_FILE: &str = "ratchet.db";

/// One time rename of a ledger written under the old name: when `longhaul.db` does not exist and
/// `ratchet.db` does, the WAL and shared memory files move first (so a crash halfway never strands committed
/// rows in a WAL the database no longer names), then the database. Never overwrites a file.
fn adopt_legacy_db(dir: &Path) -> std::io::Result<()> {
    let old = dir.join(LEGACY_DB_FILE);
    if dir.join(DB_FILE).exists() || !old.is_file() {
        return Ok(());
    }
    for suffix in ["-wal", "-shm"] {
        let from = dir.join(format!("{LEGACY_DB_FILE}{suffix}"));
        let to = dir.join(format!("{DB_FILE}{suffix}"));
        if from.is_file() && !to.exists() {
            std::fs::rename(&from, &to)?;
        }
    }
    std::fs::rename(&old, dir.join(DB_FILE))?;
    tracing::warn!("renamed the ledger {} to {DB_FILE} (the app was renamed from Ratchet to Longhaul)", old.display());
    Ok(())
}
const BLOB_DIR: &str = "blobs";
const SCHEMA_VERSION: i64 = 1;

const SCHEMA_V1: &str = "
CREATE TABLE IF NOT EXISTS records (
    run   TEXT    NOT NULL,
    seq   INTEGER NOT NULL,
    ts    INTEGER NOT NULL,
    prev  TEXT    NOT NULL,
    kind  TEXT    NOT NULL DEFAULT '',
    event TEXT    NOT NULL,
    hash  TEXT    NOT NULL,
    PRIMARY KEY (run, seq)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS records_kind ON records (run, kind);
CREATE TABLE IF NOT EXISTS runs (
    run       TEXT    PRIMARY KEY,
    created   INTEGER NOT NULL,
    last_seq  INTEGER NOT NULL,
    last_hash TEXT    NOT NULL,
    last_ts   INTEGER NOT NULL,
    summary   TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS runs_created ON runs (created);
";

/// The result of walking a run's hash chain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VerifyReport {
    /// True when every record links to the one before and hashes to its stored hash.
    pub ok: bool,
    /// Records checked.
    pub records: u64,
    /// The first record that is missing, edited or mislinked.
    pub first_bad: Option<u64>,
    /// What is wrong, in words. Empty when `ok`.
    pub reason: String,
}

impl VerifyReport {
    fn good(records: u64) -> Self {
        Self { ok: true, records, first_bad: None, reason: String::new() }
    }
    fn bad(records: u64, seq: u64, reason: String) -> Self {
        Self { ok: false, records, first_bad: Some(seq), reason }
    }
}

fn hash_parts(prev: &str, seq: u64, ts: i64, json: &str) -> String {
    let mut h = Sha256::new();
    h.update(prev.as_bytes());
    h.update(seq.to_string().as_bytes());
    h.update(ts.to_string().as_bytes());
    h.update(json.as_bytes());
    hex::encode(h.finalize().as_slice())
}

/// The canonical JSON of an event: what the ledger stores and hashes.
pub fn canonical_json(event: &Event) -> Result<String> {
    Ok(serde_json::to_string(event)?)
}

/// `sha256(prev || seq || ts || canonical_json(event))` as lowercase hex.
pub fn record_hash(prev: &str, seq: u64, ts: i64, event: &Event) -> Result<String> {
    Ok(hash_parts(prev, seq, ts, &canonical_json(event)?))
}

/// Check an in-memory run of records: consecutive `seq`, each `prev` naming the previous hash, each hash
/// matching its content. The first record may start anywhere (a page), but seq 0 must have an empty `prev`.
pub fn verify_records(records: &[Record]) -> VerifyReport {
    let Some(first) = records.first() else {
        return VerifyReport::good(0);
    };
    let mut expected = first.seq;
    let mut prev = if first.seq == 0 { String::new() } else { first.prev.clone() };
    for (i, r) in records.iter().enumerate() {
        let checked = i as u64;
        if r.seq != expected {
            return VerifyReport::bad(checked, expected, format!("record {expected} is missing (found {} next)", r.seq));
        }
        if r.prev != prev {
            return VerifyReport::bad(checked, r.seq, format!("record {} does not link to the record before it", r.seq));
        }
        match record_hash(&r.prev, r.seq, r.ts, &r.event) {
            Ok(h) if h == r.hash => {}
            _ => return VerifyReport::bad(checked, r.seq, format!("record {} was changed after it was written", r.seq)),
        }
        prev = r.hash.clone();
        expected += 1;
    }
    VerifyReport::good(records.len() as u64)
}

/// Builds a hash chained list of records in memory, without redaction. For the demo ledger and tests;
/// the kernel always writes through [`Store`].
#[derive(Clone, Debug, Default)]
pub struct Chain {
    records: Vec<Record>,
}

impl Chain {
    /// An empty chain; the first push gets seq 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// Continue after existing `records` (assumed already chained).
    pub fn resume(records: Vec<Record>) -> Self {
        Self { records }
    }

    /// Seal `event` at time `ts` as the next record and return it.
    pub fn push(&mut self, ts: i64, event: Event) -> Result<&Record> {
        let (seq, prev) = match self.records.last() {
            Some(last) => (last.seq + 1, last.hash.clone()),
            None => (0, String::new()),
        };
        let hash = record_hash(&prev, seq, ts, &event)?;
        self.records.push(Record { seq, ts, prev, event, hash });
        // Just pushed, so the list is not empty.
        Ok(&self.records[self.records.len() - 1])
    }

    /// The records so far.
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    /// Take the records.
    pub fn into_records(self) -> Vec<Record> {
        self.records
    }
}

struct Db {
    conn: Connection,
    /// Per run redactors (built in patterns plus `RunConfig.redact`), built on first use.
    redactors: HashMap<String, Arc<Redactor>>,
}

struct Inner {
    db: Mutex<Db>,
    clock: Arc<dyn Clock>,
    path: PathBuf,
}

/// The ledger. Clone it freely: clones share one connection behind a mutex, so appends from many threads
/// are serialized and never leave gaps.
#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
    blobs: Blobs,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("path", &self.inner.path).finish_non_exhaustive()
    }
}

/// The index row of one run.
struct RunRow {
    last_seq: u64,
    last_hash: String,
    last_ts: i64,
    summary: RunSummary,
}

fn to_i64(n: u64) -> Result<i64> {
    i64::try_from(n).map_err(|_| Error::Corrupt(format!("sequence number {n} is out of range")))
}

fn to_u64(n: i64) -> Result<u64> {
    u64::try_from(n).map_err(|_| Error::Corrupt(format!("negative sequence number {n}")))
}

fn event_kind(json: &str) -> String {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(str::to_string))
        .unwrap_or_default()
}

fn read_run_row(tx: &Connection, run: &str) -> Result<Option<RunRow>> {
    let row = tx
        .query_row(
            "SELECT last_seq, last_hash, last_ts, summary FROM runs WHERE run = ?1",
            [run],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?)),
        )
        .optional()?;
    match row {
        None => Ok(None),
        Some((seq, last_hash, last_ts, summary)) => Ok(Some(RunRow {
            last_seq: to_u64(seq)?,
            last_hash,
            last_ts,
            summary: serde_json::from_str(&summary)?,
        })),
    }
}

/// Redact every string in `event` and return the redacted event. A `RunCreated` keeps its own
/// `config.redact` patterns verbatim (they are patterns, not secrets, and must survive a reopen).
fn redact_event(event: Event, redactor: &Redactor) -> Result<Event> {
    let mut value = serde_json::to_value(&event)?;
    let patterns = match &event {
        Event::RunCreated { config, .. } => Some(config.redact.clone()),
        _ => None,
    };
    redactor.apply_json(&mut value);
    let mut out: Event = serde_json::from_value(value)?;
    if let (Event::RunCreated { config, .. }, Some(p)) = (&mut out, patterns) {
        config.redact = p;
    }
    Ok(out)
}

impl Db {
    fn redactor_for(&mut self, run: &str) -> Result<Arc<Redactor>> {
        if let Some(r) = self.redactors.get(run) {
            return Ok(r.clone());
        }
        let text: Option<String> = self
            .conn
            .query_row("SELECT event FROM records WHERE run = ?1 AND seq = 0", [run], |r| r.get(0))
            .optional()?;
        let extra = match text.map(|t| serde_json::from_str::<Event>(&t)).transpose()? {
            Some(Event::RunCreated { config, .. }) => config.redact,
            _ => Vec::new(),
        };
        let r = Arc::new(Redactor::new(&extra)?);
        self.redactors.insert(run.to_string(), r.clone());
        Ok(r)
    }
}

impl Store {
    /// Open (or create) the ledger in `dir` with the system clock.
    pub fn open(dir: &Path) -> Result<Store> {
        Self::open_with_clock(dir, Arc::new(SystemClock))
    }

    /// Open (or create) the ledger in `dir`, stamping records with `clock`.
    pub fn open_with_clock(dir: &Path, clock: Arc<dyn Clock>) -> Result<Store> {
        std::fs::create_dir_all(dir)?;
        adopt_legacy_db(dir)?;
        let path = dir.join(DB_FILE);
        let mut conn = Connection::open(&path)?;
        conn.busy_timeout(Duration::from_secs(10))?;
        let mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(Error::Invalid(format!("the database refused WAL mode (got {mode})")));
        }
        conn.pragma_update(None, "synchronous", "FULL")?;
        migrate(&mut conn)?;
        let blobs = Blobs::open(&dir.join(BLOB_DIR), Arc::new(Redactor::new(&[])?))?;
        Ok(Store {
            inner: Arc::new(Inner { db: Mutex::new(Db { conn, redactors: HashMap::new() }), clock, path }),
            blobs,
        })
    }

    /// The SQLite file.
    pub fn db_path(&self) -> &Path {
        &self.inner.path
    }

    fn lock(&self) -> Result<MutexGuard<'_, Db>> {
        self.inner.db.lock().map_err(|_| Error::Poisoned)
    }

    /// Start a run: appends `Event::RunCreated` as seq 0. Fails if the run exists or a `config.redact`
    /// pattern does not compile.
    pub fn create_run(&self, run: &RunId, config: &RunConfig) -> Result<Record> {
        self.append(run, Event::RunCreated { run: run.clone(), config: config.clone() })
    }

    /// Append one event. Atomic: seq, prev, hash and the run index change together or not at all.
    pub fn append(&self, run: &RunId, event: Event) -> Result<Record> {
        let mut out = self.append_batch(run, vec![event])?;
        out.pop().ok_or_else(|| Error::Invalid("nothing was appended".into()))
    }

    /// Append several events in one transaction (one disk sync instead of one per event).
    pub fn append_batch(&self, run: &RunId, events: Vec<Event>) -> Result<Vec<Record>> {
        let mut guard = self.lock()?;
        let db = &mut *guard;
        // The run's redactor comes from its seq 0 record, which never changes, so it is looked up before
        // the write transaction starts.
        let mut redactor = match read_run_row(&db.conn, run.as_str())? {
            Some(_) => Some(db.redactor_for(run.as_str())?),
            None => None,
        };
        let mut new_redactor = None;
        let tx = db.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Read the chain head under the write lock.
        let mut row = read_run_row(&tx, run.as_str())?;
        let mut out = Vec::with_capacity(events.len());
        for event in events {
            if let Event::RunCreated { run: named, config } = &event {
                if row.is_some() {
                    return Err(Error::RunExists(run.to_string()));
                }
                if named != run {
                    return Err(Error::Invalid(format!("RunCreated names run {named} but was appended to {run}")));
                }
                let r = Arc::new(Redactor::new(&config.redact)?);
                redactor = Some(r.clone());
                new_redactor = Some(r);
            } else if row.is_none() {
                return Err(Error::UnknownRun(run.to_string()));
            }
            let Some(red) = redactor.as_ref() else {
                return Err(Error::UnknownRun(run.to_string()));
            };
            let event = redact_event(event, red)?;
            let json = canonical_json(&event)?;
            let now = self.inner.clock.now_ms();
            let (seq, prev, ts, mut summary) = match row.take() {
                Some(r) => (r.last_seq + 1, r.last_hash, now.max(r.last_ts), r.summary),
                None => (0, String::new(), now, fold::empty_summary()),
            };
            let hash = hash_parts(&prev, seq, ts, &json);
            let record = Record { seq, ts, prev, event, hash };
            insert(&tx, run.as_str(), &record, &json)?;
            fold::apply_summary(&mut summary, &record);
            row = Some(RunRow { last_seq: seq, last_hash: record.hash.clone(), last_ts: ts, summary });
            out.push(record);
        }
        if let Some(r) = &row {
            tx.execute(
                "INSERT INTO runs (run, created, last_seq, last_hash, last_ts, summary) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (run) DO UPDATE SET last_seq = ?3, last_hash = ?4, last_ts = ?5, summary = ?6",
                params![run.as_str(), r.summary.created, to_i64(r.last_seq)?, r.last_hash, r.last_ts, serde_json::to_string(&r.summary)?],
            )?;
        }
        tx.commit()?;
        if let Some(r) = new_redactor {
            db.redactors.insert(run.to_string(), r);
        }
        Ok(out)
    }

    /// Up to `limit` records of `run` with `seq >= from_seq`, in order.
    pub fn records(&self, run: &RunId, from_seq: u64, limit: usize) -> Result<Vec<Record>> {
        let db = self.lock()?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = db.conn.prepare_cached(
            "SELECT seq, ts, prev, event, hash FROM records WHERE run = ?1 AND seq >= ?2 ORDER BY seq LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![run.as_str(), to_i64(from_seq)?, limit], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (seq, ts, prev, event, hash) = row?;
            let seq = to_u64(seq)?;
            let event = serde_json::from_str(&event).map_err(|e| Error::Corrupt(format!("record {seq}: {e}")))?;
            out.push(Record { seq, ts, prev, event, hash });
        }
        Ok(out)
    }

    /// The newest seq of `run`, or `None` for a run that does not exist.
    pub fn last_seq(&self, run: &RunId) -> Result<Option<u64>> {
        let db = self.lock()?;
        Ok(read_run_row(&db.conn, run.as_str())?.map(|r| r.last_seq))
    }

    /// Every run, newest first.
    pub fn runs(&self) -> Result<Vec<RunSummary>> {
        let db = self.lock()?;
        let mut stmt = db.conn.prepare_cached("SELECT summary FROM runs ORDER BY created DESC, run DESC")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    /// Walk the whole chain of `run` and report the first record that is missing, edited or mislinked,
    /// including records missing from the end (the run index remembers the last seq and hash).
    pub fn verify(&self, run: &RunId) -> Result<VerifyReport> {
        let db = self.lock()?;
        let index = read_run_row(&db.conn, run.as_str())?;
        let mut stmt = db.conn.prepare("SELECT seq, ts, prev, event, hash FROM records WHERE run = ?1 ORDER BY seq")?;
        let rows = stmt.query_map([run.as_str()], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
        })?;
        let mut expected: u64 = 0;
        let mut prev_hash = String::new();
        for row in rows {
            let (seq, ts, prev, text, hash) = row?;
            let seq = to_u64(seq)?;
            if seq != expected {
                return Ok(VerifyReport::bad(expected, expected, format!("record {expected} is missing (found {seq} next)")));
            }
            if prev != prev_hash {
                return Ok(VerifyReport::bad(seq, seq, format!("record {seq} does not link to the record before it")));
            }
            if serde_json::from_str::<Event>(&text).is_err() {
                return Ok(VerifyReport::bad(seq, seq, format!("record {seq} is not a readable event")));
            }
            if hash_parts(&prev, seq, ts, &text) != hash {
                return Ok(VerifyReport::bad(seq, seq, format!("record {seq} was changed after it was written")));
            }
            prev_hash = hash;
            expected += 1;
        }
        let Some(index) = index else {
            if expected == 0 {
                return Err(Error::UnknownRun(run.to_string()));
            }
            return Ok(VerifyReport::bad(expected, 0, "the run has records but no index entry".into()));
        };
        if expected <= index.last_seq {
            let last = index.last_seq;
            let reason = if expected == last {
                format!("record {expected} is missing from the end")
            } else {
                format!("records {expected} to {last} are missing from the end")
            };
            return Ok(VerifyReport::bad(expected, expected, reason));
        }
        if expected != index.last_seq + 1 || prev_hash != index.last_hash {
            let last = expected - 1;
            return Ok(VerifyReport::bad(expected, last, format!("record {last} does not match the run index")));
        }
        Ok(VerifyReport::good(expected))
    }

    /// The blob store next to the ledger.
    pub fn blobs(&self) -> &Blobs {
        &self.blobs
    }
}

fn insert(tx: &Transaction<'_>, run: &str, r: &Record, json: &str) -> Result<()> {
    let mut stmt = tx.prepare_cached(
        "INSERT INTO records (run, seq, ts, prev, kind, event, hash) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    stmt.execute(params![run, to_i64(r.seq)?, r.ts, r.prev, event_kind(json), json, r.hash])?;
    Ok(())
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version >= SCHEMA_VERSION {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(SCHEMA_V1)?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_matches_the_documented_formula() {
        let ev = Event::RunStarted;
        let json = serde_json::to_string(&ev).unwrap();
        let manual = hex::encode(Sha256::digest(format!("abc7123{json}").as_bytes()).as_slice());
        assert_eq!(record_hash("abc", 7, 123, &ev).unwrap(), manual);
    }

    #[test]
    fn event_kind_reads_the_tag() {
        assert_eq!(event_kind(&serde_json::to_string(&Event::RunStarted).unwrap()), "run_started");
        assert_eq!(event_kind("not json"), "");
    }

    #[test]
    fn empty_record_list_verifies() {
        assert!(verify_records(&[]).ok);
    }
}
