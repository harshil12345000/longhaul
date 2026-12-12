//! Ledger, blobs and redaction (unit P1.1).

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use longhaul_core::api::RunStatus;
use longhaul_core::ids::*;
use longhaul_core::model::*;
use longhaul_store::{Clock, ManualClock, Redactor, Store, record_hash, verify_records};
use serde_json::json;

const T0: i64 = 1_796_936_400_000;

fn config() -> RunConfig {
    longhaul_store::demo::demo_config()
}

fn open(dir: &Path) -> (Store, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(T0));
    let store = Store::open_with_clock(dir, clock.clone()).expect("open store");
    (store, clock)
}

fn note(text: &str) -> Event {
    Event::Note { text: text.to_string() }
}

fn raw(dir: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(dir.join("longhaul.db")).expect("raw connection")
}

/// Every byte under `dir` (database, WAL, blobs), so a test can prove a secret never reached the disk.
fn all_bytes(dir: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            out.extend(all_bytes(&path));
        } else {
            out.extend(std::fs::read(&path).expect("read file"));
        }
    }
    out
}

fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[test]
fn append_and_read_back_in_order() {
    let tmp = tempfile::tempdir().unwrap();
    let run = RunId::new("R1");
    {
        let (store, clock) = open(tmp.path());
        let first = store.create_run(&run, &config()).unwrap();
        assert_eq!(first.seq, 0);
        assert_eq!(first.prev, "");
        assert_eq!(first.ts, T0);
        assert!(matches!(first.event, Event::RunCreated { .. }));
        for i in 1..=5 {
            clock.advance(1_000);
            let rec = store.append(&run, note(&format!("note {i}"))).unwrap();
            assert_eq!(rec.seq, i);
            assert_eq!(rec.ts, T0 + 1_000 * i as i64);
        }
        let all = store.records(&run, 0, 100).unwrap();
        assert_eq!(all.len(), 6);
        for (i, rec) in all.iter().enumerate() {
            assert_eq!(rec.seq, i as u64);
            if i > 0 {
                assert_eq!(rec.prev, all[i - 1].hash);
            }
            assert_eq!(rec.hash, record_hash(&rec.prev, rec.seq, rec.ts, &rec.event).unwrap());
        }
        let page = store.records(&run, 2, 2).unwrap();
        assert_eq!(page.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(page[0].event, note("note 2"));
        assert!(store.records(&run, 9, 10).unwrap().is_empty());
        assert_eq!(store.last_seq(&run).unwrap(), Some(5));
        assert_eq!(store.last_seq(&RunId::new("nope")).unwrap(), None);
        assert!(verify_records(&all).ok);
    }
}

#[test]
fn reopen_continues_the_chain() {
    let tmp = tempfile::tempdir().unwrap();
    let run = RunId::new("R1");
    let last_hash = {
        let (store, _) = open(tmp.path());
        store.create_run(&run, &config()).unwrap();
        store.append(&run, note("a")).unwrap().hash
    };
    let (store, _) = open(tmp.path());
    let next = store.append(&run, note("b")).unwrap();
    assert_eq!(next.seq, 2);
    assert_eq!(next.prev, last_hash);
    let report = store.verify(&run).unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(report.records, 3);
}

#[test]
fn ts_never_goes_backwards() {
    let tmp = tempfile::tempdir().unwrap();
    let run = RunId::new("R1");
    let (store, clock) = open(tmp.path());
    store.create_run(&run, &config()).unwrap();
    clock.set(T0 - 60_000);
    let rec = store.append(&run, note("clock jumped back")).unwrap();
    assert_eq!(rec.ts, T0);
}

#[test]
fn unknown_run_and_duplicate_run_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let (store, _) = open(tmp.path());
    let run = RunId::new("R1");
    assert!(store.append(&run, note("x")).is_err());
    store.create_run(&run, &config()).unwrap();
    assert!(store.create_run(&run, &config()).is_err());
    assert!(store.verify(&RunId::new("missing")).is_err());
}

fn ledger_of(dir: &Path, n: u64) -> RunId {
    let run = RunId::new("R1");
    let (store, clock) = open(dir);
    store.create_run(&run, &config()).unwrap();
    for i in 1..n {
        clock.advance(500);
        store.append(&run, note(&format!("n{i}"))).unwrap();
    }
    run
}

#[test]
fn verify_detects_an_edited_middle_row() {
    let tmp = tempfile::tempdir().unwrap();
    let run = ledger_of(tmp.path(), 8);
    let conn = raw(tmp.path());
    let n = conn
        .execute(
            "UPDATE records SET event = ?1 WHERE run = 'R1' AND seq = 4",
            [serde_json::to_string(&note("forged")).unwrap()],
        )
        .unwrap();
    assert_eq!(n, 1);
    drop(conn);
    let (store, _) = open(tmp.path());
    let report = store.verify(&run).unwrap();
    assert!(!report.ok);
    assert_eq!(report.first_bad, Some(4));
    assert!(report.reason.contains('4'), "{}", report.reason);
}

#[test]
fn verify_detects_a_deleted_row() {
    let tmp = tempfile::tempdir().unwrap();
    let run = ledger_of(tmp.path(), 8);
    let conn = raw(tmp.path());
    conn.execute("DELETE FROM records WHERE run = 'R1' AND seq = 3", []).unwrap();
    drop(conn);
    let (store, _) = open(tmp.path());
    let report = store.verify(&run).unwrap();
    assert!(!report.ok);
    assert_eq!(report.first_bad, Some(3));
}

#[test]
fn verify_detects_a_deleted_tail() {
    let tmp = tempfile::tempdir().unwrap();
    let run = ledger_of(tmp.path(), 8);
    let conn = raw(tmp.path());
    conn.execute("DELETE FROM records WHERE run = 'R1' AND seq = 7", []).unwrap();
    drop(conn);
    let (store, _) = open(tmp.path());
    let report = store.verify(&run).unwrap();
    assert!(!report.ok);
    assert_eq!(report.first_bad, Some(7));
}

#[test]
fn verify_detects_a_bad_prev() {
    let tmp = tempfile::tempdir().unwrap();
    let run = ledger_of(tmp.path(), 8);
    let conn = raw(tmp.path());
    conn.execute("UPDATE records SET prev = 'deadbeef' WHERE run = 'R1' AND seq = 5", []).unwrap();
    drop(conn);
    let (store, _) = open(tmp.path());
    let report = store.verify(&run).unwrap();
    assert!(!report.ok);
    assert_eq!(report.first_bad, Some(5));
}

#[test]
fn verify_records_detects_tampering_in_memory() {
    let tmp = tempfile::tempdir().unwrap();
    let run = ledger_of(tmp.path(), 5);
    let (store, _) = open(tmp.path());
    let mut recs = store.records(&run, 0, 100).unwrap();
    assert!(verify_records(&recs).ok);
    recs[2].ts += 1;
    let report = verify_records(&recs);
    assert!(!report.ok);
    assert_eq!(report.first_bad, Some(2));
}

#[test]
fn concurrent_appends_from_8_threads_serialize_with_no_gaps() {
    let tmp = tempfile::tempdir().unwrap();
    let run = RunId::new("R1");
    {
        let (store, _) = open(tmp.path());
        store.create_run(&run, &config()).unwrap();
        let handles: Vec<_> = (0..8)
            .map(|t| {
                let store = store.clone();
                let run = run.clone();
                std::thread::spawn(move || {
                    for i in 0..25 {
                        store.append(&run, note(&format!("t{t} i{i}"))).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let all = store.records(&run, 0, 10_000).unwrap();
        assert_eq!(all.len(), 201);
        assert!(all.iter().enumerate().all(|(i, r)| r.seq == i as u64));
        let distinct: HashSet<_> = all.iter().map(|r| r.hash.clone()).collect();
        assert_eq!(distinct.len(), 201);
        assert!(store.verify(&run).unwrap().ok);
    }
}

#[test]
fn power_loss_leaves_nothing_partial() {
    let tmp = tempfile::tempdir().unwrap();
    let run = ledger_of(tmp.path(), 4);
    {
        // A writer that dies mid transaction: the row and the run index update are never committed.
        let mut conn = raw(tmp.path());
        let tx = conn.transaction().unwrap();
        tx.execute(
            "INSERT INTO records (run, seq, ts, prev, event, hash) VALUES ('R1', 4, 0, 'x', '{}', 'y')",
            [],
        )
        .unwrap();
        tx.execute("UPDATE runs SET last_seq = 4 WHERE run = 'R1'", []).unwrap();
        drop(tx);
        drop(conn);
    }
    let (store, _) = open(tmp.path());
    assert_eq!(store.last_seq(&run).unwrap(), Some(3));
    let report = store.verify(&run).unwrap();
    assert!(report.ok, "{report:?}");
    let next = store.append(&run, note("after the crash")).unwrap();
    assert_eq!(next.seq, 4);
    assert!(store.verify(&run).unwrap().ok);
}

/// Rename pass: a ledger written while the app was called Ratchet (`ratchet.db`, with its WAL) is renamed to
/// `longhaul.db` once when the store opens, and no committed row is lost.
#[test]
fn a_legacy_ratchet_db_and_its_wal_are_adopted_once() {
    let written = tempfile::tempdir().unwrap();
    let legacy = tempfile::tempdir().unwrap();
    let run = ledger_of(written.path(), 3);
    {
        // Two more rows that are still only in the WAL, copied out while the writer is open (no checkpoint yet).
        let (store, _) = open(written.path());
        store.append(&run, note("in the wal 1")).unwrap();
        store.append(&run, note("in the wal 2")).unwrap();
        let wal = written.path().join("longhaul.db-wal");
        assert!(std::fs::metadata(&wal).unwrap().len() > 0, "the last rows sit in the WAL");
        std::fs::copy(written.path().join("longhaul.db"), legacy.path().join("ratchet.db")).unwrap();
        std::fs::copy(&wal, legacy.path().join("ratchet.db-wal")).unwrap();
    }

    let (store, _) = open(legacy.path());
    assert_eq!(store.db_path(), legacy.path().join("longhaul.db"));
    let report = store.verify(&run).unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(report.records, 5, "the rows from the WAL survived the rename");
    assert!(!legacy.path().join("ratchet.db").exists());
    assert!(!legacy.path().join("ratchet.db-wal").exists());
    drop(store);

    // Opening again changes nothing.
    let (store, _) = open(legacy.path());
    assert_eq!(store.verify(&run).unwrap().records, 5);
}

#[test]
fn a_legacy_ratchet_db_never_overwrites_a_longhaul_db() {
    let tmp = tempfile::tempdir().unwrap();
    let run = ledger_of(tmp.path(), 2);
    std::fs::write(tmp.path().join("ratchet.db"), b"an older ledger").unwrap();

    let (store, _) = open(tmp.path());
    assert_eq!(store.verify(&run).unwrap().records, 2, "the current ledger is the one that opens");
    assert_eq!(std::fs::read(tmp.path().join("ratchet.db")).unwrap(), b"an older ledger", "the old file is left alone");
}

#[test]
fn runs_summary_follows_the_events() {
    let tmp = tempfile::tempdir().unwrap();
    let (store, clock) = open(tmp.path());
    let run = RunId::new("R1");
    store.create_run(&run, &config()).unwrap();
    let s = &store.runs().unwrap()[0];
    assert_eq!(s.status, RunStatus::Draft);
    assert_eq!(s.goal, config().goal);
    assert_eq!(s.head_commit, config().base_commit);
    assert_eq!(s.created, T0);
    assert_eq!(s.started, None);

    clock.advance(1_000);
    store.append(&run, Event::PlanApproved { by: Actor::Owner }).unwrap();
    assert_eq!(store.runs().unwrap()[0].status, RunStatus::Ready);
    clock.advance(1_000);
    store.append(&run, Event::RunStarted).unwrap();
    clock.advance(1_000);
    store
        .append(
            &run,
            Event::RetireCommit {
                oid: Oid::new("O1"),
                eid: Eid::new("E1"),
                commit: "c0ffee".into(),
                files: vec!["src/a.ts".into()],
            },
        )
        .unwrap();
    let s = store.runs().unwrap()[0].clone();
    assert_eq!(s.status, RunStatus::Running);
    assert_eq!(s.started, Some(T0 + 2_000));
    assert_eq!(s.head_commit, "c0ffee");
    assert_eq!(s.updated, T0 + 3_000);
    store.append(&run, Event::RunPaused { reason: "night".into() }).unwrap();
    assert_eq!(store.runs().unwrap()[0].status, RunStatus::Paused);
    store.append(&run, Event::RunFinished { summary: "done".into() }).unwrap();
    assert_eq!(store.runs().unwrap()[0].status, RunStatus::Finished);

    clock.advance(1_000);
    store.create_run(&RunId::new("R2"), &config()).unwrap();
    let ids: Vec<_> = store.runs().unwrap().into_iter().map(|s| s.run.0).collect();
    assert_eq!(ids, vec!["R2".to_string(), "R1".to_string()], "newest first");
}

#[test]
fn blobs_dedupe_get_and_gc() {
    let tmp = tempfile::tempdir().unwrap();
    let (store, _) = open(tmp.path());
    let blobs = store.blobs();
    let a = blobs.put(b"hello").unwrap();
    assert_eq!(a, "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824");
    assert_eq!(blobs.put(b"hello").unwrap(), a, "dedupe");
    let b = blobs.put(b"world").unwrap();
    assert!(blobs.exists(&a) && blobs.exists(&b));
    assert_eq!(blobs.get(&a).unwrap(), b"hello");
    assert!(blobs.get(&"0".repeat(64)).is_err());
    assert!(blobs.get("../../etc/passwd").is_err(), "a path is not a hash");
    assert!(!blobs.exists("../x"));

    let keep: HashSet<String> = [a.clone()].into_iter().collect();
    let report = blobs.gc(&keep).unwrap();
    assert_eq!(report.kept, 1);
    assert_eq!(report.removed, 1);
    assert_eq!(report.bytes_freed, 5);
    assert!(blobs.exists(&a));
    assert!(!blobs.exists(&b));
}

#[test]
fn blob_text_is_redacted() {
    let tmp = tempfile::tempdir().unwrap();
    let secret = "sk-ant\x2dapi03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
    {
        let (store, _) = open(tmp.path());
        let h = store.blobs().put_text_redacted(&format!("output: key {secret} done")).unwrap();
        let text = String::from_utf8(store.blobs().get(&h).unwrap()).unwrap();
        assert!(!text.contains(secret));
        assert!(text.starts_with("output: key "));
    }
    assert!(!contains(&all_bytes(tmp.path()), secret));
}

#[test]
fn redactor_catches_each_pattern() {
    let r = Redactor::new(&[]).unwrap();
    let cases = [
        ("openai sk-proj-abcdefghijklmnopqrstuvwx123", "sk-proj-abcdefghijklmnopqrstuvwx123"),
        ("anthropic sk-ant\x2dapi03-AAAAAAAAAAAAAAAAAAAAAAAA", "sk-ant\x2dapi03-AAAAAAAAAAAAAAAAAAAAAAAA"),
        ("ghp\x5f0123456789abcdefghijABCDEFGHIJ012345 pushed", "ghp\x5f0123456789abcdefghijABCDEFGHIJ012345"),
        ("github_pat_11ABCDEFG0123456789_abcdefghijklmnopqrstuvwxyz", "github_pat_11ABCDEFG0123456789_abcdefghijklmnopqrstuvwxyz"),
        ("aws \x41KIAIOSFODNN7EXAMPLE here", "\x41KIAIOSFODNN7EXAMPLE"),
        ("curl -H 'X: Bearer eyJhbGciOiJIUzI1NiJ9.e30.abc123'", "eyJhbGciOiJIUzI1NiJ9.e30.abc123"),
        ("Authorization: Basic dXNlcjpodW50ZXIy\nnext line", "dXNlcjpodW50ZXIy"),
        ("https://x.test/?user=a&password=hunter2&x=1", "hunter2"),
        ("login token=tok_9f8e7d6c5b4a", "tok_9f8e7d6c5b4a"),
        ("secret=s3cr3tvalue", "s3cr3tvalue"),
        ("api_key=\"quoted value 42\"", "quoted value 42"),
        ("\x2d----\x42EGIN RSA PRIVATE KEY-----\nMIIEow\nIBAAK\n-----END RSA PRIVATE KEY-----", "MIIEow"),
        ("\x2d----\x42EGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk\n-----END OPENSSH PRIVATE KEY-----", "b3BlbnNzaC1rZXk"),
        ("export STRIPE_SECRET_KEY=rk_live_abc123\nOK=1", "rk_live_abc123"),
        ("DATABASE_PASSWORD = p@ss w0rd", "p@ss w0rd"),
        ("SECRET_KEY_BASE=a1b2c3d4", "a1b2c3d4"),
    ];
    for (input, secret) in cases {
        let out = r.apply(input);
        assert!(!out.contains(secret), "{input:?} -> {out:?}");
        assert!(out.contains("[redacted]"), "{input:?} -> {out:?}");
        assert!(r.contains_secret(input), "{input:?}");
        assert_eq!(r.apply(&out), out, "redaction is idempotent for {input:?}");
    }
    // Ordinary text survives untouched.
    for plain in [
        "max_tokens=500 tokens_left=12",
        "the bearer of good news",
        "task-abcdefghijklmnopqrstuvwxyz finished",
        "commit 3f9c2a1e7b4d5c6e8f9a0b1c2d3e4f5a6b7c8d9e",
        "Ran pnpm test cart-total: 12 passed",
        "OK=1\nPATH=/usr/bin",
    ] {
        assert_eq!(r.apply(plain), plain);
        assert!(!r.contains_secret(plain), "{plain:?}");
    }
    // The first line survives when a later line has an Authorization header.
    assert!(r.apply("Authorization: x\nnext line").ends_with("\nnext line"));
}

#[test]
fn redactor_extra_patterns_and_bad_patterns() {
    let r = Redactor::new(&["acme-[0-9]{4}".to_string()]).unwrap();
    assert_eq!(r.apply("id acme-1234 ok"), "id [redacted] ok");
    assert!(Redactor::new(&["(unclosed".to_string()]).is_err());
}

#[test]
fn append_redacts_nested_json_and_the_secret_never_reaches_the_database() {
    let tmp = tempfile::tempdir().unwrap();
    let key = "sk-ant\x2dapi03-PLANTEDplantedPLANTED0123456789xyz";
    let gh = "ghp\x5fPLANTEDplantedPLANTED0123456789abcd";
    let custom = "acme-9876";
    let run = RunId::new("R1");
    {
        let (store, _) = open(tmp.path());
        let mut cfg = config();
        cfg.redact = vec!["acme-[0-9]{4}".to_string()];
        store.create_run(&run, &cfg).unwrap();
        let rec = store
            .append(
                &run,
                Event::Ext {
                    kind: "test.nested".into(),
                    data: json!({
                        "a": { "b": [ "fine", { "c": format!("env ANTHROPIC_KEY={key}") } ] },
                        "password": "hunter2-plain",
                        "list": [ format!("token {gh}") ],
                        "customer": custom,
                    }),
                },
            )
            .unwrap();
        let text = serde_json::to_string(&rec.event).unwrap();
        assert!(!text.contains(key) && !text.contains(gh) && !text.contains(custom), "{text}");
        assert!(!text.contains("hunter2-plain"), "a value under a secret-looking key is redacted: {text}");
        assert!(text.contains("fine"));
        // The stored record is exactly what was hashed.
        let back = store.records(&run, 1, 1).unwrap();
        assert_eq!(back[0], rec);
        store
            .append(&run, Event::OracleRun {
                oid: Oid::new("O1"),
                oracle: OracleId::new("K1"),
                phase: OraclePhase::Candidate,
                exit_code: Some(1),
                output: format!("Error: Authorization: Bearer {key}\n1 failed"),
                duration_ms: 10,
            })
            .unwrap();
        assert!(store.verify(&run).unwrap().ok);
    }
    let bytes = all_bytes(tmp.path());
    for planted in [key, gh, custom, "hunter2-plain"] {
        assert!(!contains(&bytes, planted), "{planted} reached the disk");
    }
}

#[test]
fn custom_patterns_survive_a_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let run = RunId::new("R1");
    {
        let (store, _) = open(tmp.path());
        let mut cfg = config();
        cfg.redact = vec!["acme-[0-9]{4}".to_string()];
        store.create_run(&run, &cfg).unwrap();
    }
    let (store, _) = open(tmp.path());
    let rec = store.append(&run, note("customer acme-5555")).unwrap();
    assert_eq!(rec.event, note("customer [redacted]"));
}

#[test]
fn a_bad_custom_pattern_refuses_the_run() {
    let tmp = tempfile::tempdir().unwrap();
    let (store, _) = open(tmp.path());
    let mut cfg = config();
    cfg.redact = vec!["(unclosed".to_string()];
    assert!(store.create_run(&RunId::new("R1"), &cfg).is_err());
    assert!(store.runs().unwrap().is_empty());
}

#[test]
fn system_clock_is_epoch_ms() {
    let now = longhaul_store::SystemClock.now_ms();
    assert!(now > T0 - 365 * 24 * 3_600_000, "{now}");
}

#[test]
fn store_is_send_sync_and_clone() {
    fn assert_traits<T: Send + Sync + Clone>() {}
    assert_traits::<Store>();
}

#[test]
fn scale_100k_records() {
    let tmp = tempfile::tempdir().unwrap();
    let run = RunId::new("R1");
    let (store, _) = open(tmp.path());
    store.create_run(&run, &config()).unwrap();
    let start = Instant::now();
    for chunk in 0..100 {
        let events: Vec<Event> = (0..1_000).map(|i| note(&format!("c{chunk} i{i}"))).collect();
        store.append_batch(&run, events).unwrap();
    }
    let write = start.elapsed();
    let start = Instant::now();
    let report = store.verify(&run).unwrap();
    let check = start.elapsed();
    assert!(report.ok);
    assert_eq!(report.records, 100_001);
    let tail = store.records(&run, 99_990, 100).unwrap();
    assert_eq!(tail.len(), 11);
    eprintln!("scale: write {write:?}, verify {check:?}");
    // Quiet measurement on the dev laptop (debug build, 2026-12-11): write 8.5 to 9.8 s, verify 1.8 s. Bounds are 5x.
    assert!(write.as_secs() < 50, "write took {write:?}");
    assert!(check.as_secs() < 10, "verify took {check:?}");
}
