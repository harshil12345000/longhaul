//! Memory becomes real (v1): per project facts in SQLite with FTS5 search in the app data folder, the
//! project's own memory files read as read only sources (stale when their hash changes), and the bounded
//! "Project memory" block a chat gets: confirmed facts only, never anything unconfirmed.

use longhaul_app_lib::memory::{MAX_PROMPT_CHARS, MAX_PROMPT_FACTS, MemoryKind, MemoryNew, MemoryPatch, MemorySource, MemoryStore};
use std::path::{Path, PathBuf};

struct Env {
    _dir: tempfile::TempDir,
    store: MemoryStore,
    project: PathBuf,
    home: PathBuf,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    let home = dir.path().join("claude-home");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let store = MemoryStore::open(&dir.path().join("data"), home.clone()).expect("open");
    Env { _dir: dir, store, project, home }
}

fn p(e: &Env) -> String {
    e.project.to_string_lossy().into_owned()
}

fn you(kind: MemoryKind, text: &str) -> MemoryNew {
    MemoryNew { text: text.into(), kind, chat_id: None, file: None }
}

fn from_chat(text: &str) -> MemoryNew {
    MemoryNew { text: text.into(), kind: MemoryKind::Fact, chat_id: Some("chat-1".into()), file: None }
}

#[test]
fn facts_round_trip_with_their_fields_and_survive_a_reopen() {
    let e = env();
    let a = e.store.add(&p(&e), you(MemoryKind::Decision, "We use pnpm for every install.")).unwrap();
    assert_eq!(a.kind, MemoryKind::Decision);
    assert_eq!(a.source, MemorySource::You);
    assert!(a.confirmed, "what you add yourself is confirmed");
    assert!(a.created > 0 && a.last_used.is_none());
    let b = e.store.add(&p(&e), from_chat("The API lives in fuse_backend.")).unwrap();
    assert!(!b.confirmed, "a fact a chat proposes waits for your OK");
    assert_eq!(b.source, MemorySource::Chat { chat_id: "chat-1".into() });

    let list = e.store.list(&p(&e)).unwrap();
    let ids: Vec<&str> = list.iter().filter(|f| !f.read_only).map(|f| f.id.as_str()).collect();
    assert!(ids.contains(&a.id.as_str()) && ids.contains(&b.id.as_str()));

    let upd = e.store.update(&p(&e), &a.id, MemoryPatch { text: Some("We use pnpm. Never npm.".into()), kind: Some(MemoryKind::Warning) }).unwrap();
    assert_eq!(upd.text, "We use pnpm. Never npm.");
    assert_eq!(upd.kind, MemoryKind::Warning);
    let ok = e.store.confirm(&p(&e), &b.id).unwrap();
    assert!(ok.confirmed);
    e.store.remove(&p(&e), &a.id).unwrap();
    assert!(e.store.list(&p(&e)).unwrap().iter().all(|f| f.id != a.id));
    assert!(e.store.remove(&p(&e), &a.id).is_err(), "removing twice says it is gone");

    // Reopen the same data folder.
    let data = e.project.parent().unwrap().join("data");
    let again = MemoryStore::open(&data, e.home.clone()).unwrap();
    let back = again.list(&p(&e)).unwrap();
    assert!(back.iter().any(|f| f.id == b.id && f.confirmed));
}

#[test]
fn projects_do_not_see_each_others_facts() {
    let e = env();
    let other = e.project.parent().unwrap().join("other");
    std::fs::create_dir_all(&other).unwrap();
    e.store.add(&p(&e), you(MemoryKind::Fact, "Only in the first project.")).unwrap();
    let theirs = e.store.list(&other.to_string_lossy()).unwrap();
    assert!(theirs.iter().all(|f| !f.text.contains("first project")));
    assert!(e.store.search(&other.to_string_lossy(), "first").unwrap().is_empty());
}

#[test]
fn search_uses_full_text_ranking() {
    let e = env();
    e.store.add(&p(&e), you(MemoryKind::Fact, "Snake case for database columns.")).unwrap();
    e.store.add(&p(&e), you(MemoryKind::Preference, "Snake case everywhere: files, columns, snake case keys and snake case events.")).unwrap();
    e.store.add(&p(&e), you(MemoryKind::Decision, "Deploys need a second person's yes.")).unwrap();
    let hits = e.store.search(&p(&e), "snake").unwrap();
    assert_eq!(hits.len(), 2, "only matching facts: {hits:?}");
    assert!(hits[0].text.starts_with("Snake case everywhere"), "the denser match ranks first: {hits:?}");
    let stem = e.store.search(&p(&e), "deploy").unwrap();
    assert_eq!(stem.len(), 1, "words match their stems (deploy finds Deploys)");
    assert!(e.store.search(&p(&e), "\"unbalanced").is_ok(), "odd input never breaks the query");
    assert!(e.store.search(&p(&e), "   ").unwrap().len() >= 3, "an empty query lists everything");
}

#[test]
fn bounds_and_secrets_are_refused() {
    let e = env();
    assert!(e.store.add(&p(&e), you(MemoryKind::Fact, "   ")).is_err(), "empty");
    assert!(e.store.add(&p(&e), you(MemoryKind::Fact, &"x".repeat(2001))).is_err(), "too long");
    let err = e.store.add(&p(&e), you(MemoryKind::Fact, "The token is ghp\x5fabcdefghijklmnopqrstuvwxyz0123")).unwrap_err();
    assert!(err.to_lowercase().contains("secret") || err.to_lowercase().contains("key"), "{err}");
    assert!(e.store.add("", you(MemoryKind::Fact, "no project")).is_err());
}

#[test]
fn the_projects_memory_files_are_read_only_sources_marked_stale_when_they_change() {
    let e = env();
    std::fs::write(e.project.join("CLAUDE.md"), "# Rules\nBe kind.\n## Testing\nRun vitest.\n").unwrap();
    std::fs::write(e.project.join("AGENTS.md"), "# Agents\n").unwrap();
    std::fs::write(e.home.join("CLAUDE.md"), "# My global rules\n## Writing\nsome private detail\n").unwrap();

    let list = e.store.list(&p(&e)).unwrap();
    let files: Vec<_> = list.iter().filter(|f| f.read_only).collect();
    assert_eq!(files.len(), 3, "{files:?}");
    let claude = files.iter().find(|f| matches!(&f.source, MemorySource::File { path, .. } if path == "CLAUDE.md")).expect("CLAUDE.md");
    assert!(claude.text.contains("Rules") && claude.text.contains("Testing"), "its headings: {}", claude.text);
    assert!(!claude.stale, "first read: fresh");
    let global = files.iter().find(|f| matches!(&f.source, MemorySource::File { path, .. } if path.starts_with('~'))).expect("global");
    assert!(global.text.contains("My global rules") && !global.text.contains("private detail"), "only headings of the global file: {}", global.text);

    std::fs::write(e.project.join("CLAUDE.md"), "# Rules\nBe kind.\n## Testing\nRun vitest and playwright.\n").unwrap();
    let after = e.store.list(&p(&e)).unwrap();
    let claude2 = after.iter().find(|f| f.id == claude.id).unwrap();
    assert!(claude2.stale, "the file changed since Longhaul read it");
    assert!(e.store.update(&p(&e), &claude.id, MemoryPatch { text: Some("x".into()), kind: None }).is_err(), "read only");
    assert!(e.store.remove(&p(&e), &claude.id).is_err(), "read only");
    let seen = e.store.confirm(&p(&e), &claude.id).unwrap();
    assert!(!seen.stale, "confirming says you have seen the new version");
    assert!(!e.store.list(&p(&e)).unwrap().iter().find(|f| f.id == claude.id).unwrap().stale);
}

#[test]
fn a_fact_from_a_file_goes_stale_when_that_file_changes() {
    let e = env();
    std::fs::create_dir_all(e.project.join("src")).unwrap();
    std::fs::write(e.project.join("src/cart.ts"), "export const tax = 0.13;\n").unwrap();
    let f = e.store.add(&p(&e), MemoryNew { text: "Tax is 13 percent.".into(), kind: MemoryKind::Fact, chat_id: None, file: Some("src/cart.ts".into()) }).unwrap();
    let MemorySource::File { path, hash } = &f.source else { panic!("file source: {:?}", f.source) };
    assert_eq!(path, "src/cart.ts");
    assert_eq!(hash.len(), 64, "sha256 of the content");
    assert!(!f.confirmed, "a fact read from a file still waits for your OK");
    assert!(!f.stale);
    std::fs::write(e.project.join("src/cart.ts"), "export const tax = 0.15;\n").unwrap();
    assert!(e.store.list(&p(&e)).unwrap().iter().find(|x| x.id == f.id).unwrap().stale);
    assert!(e.store.add(&p(&e), MemoryNew { text: "x".into(), kind: MemoryKind::Fact, chat_id: None, file: Some("../outside.txt".into()) }).is_err(), "no files outside the project");
}

#[test]
fn the_prompt_block_has_only_confirmed_fresh_facts_and_is_bounded() {
    let e = env();
    assert_eq!(e.store.for_prompt(&p(&e)).unwrap().text, "", "nothing confirmed, nothing sent");
    e.store.add(&p(&e), from_chat("UNCONFIRMED proposal from a chat.")).unwrap();
    std::fs::write(e.project.join("CLAUDE.md"), "# Rules\n").unwrap();
    let stale_src = e.project.join("notes.txt");
    std::fs::write(&stale_src, "v1").unwrap();
    let stale = e.store.add(&p(&e), MemoryNew { text: "STALE fact from notes.".into(), kind: MemoryKind::Fact, chat_id: None, file: Some("notes.txt".into()) }).unwrap();
    e.store.confirm(&p(&e), &stale.id).unwrap();
    std::fs::write(&stale_src, "v2").unwrap();
    for i in 0..20 {
        e.store.add(&p(&e), you(MemoryKind::Fact, &format!("Confirmed fact number {i} with a little detail."))).unwrap();
    }
    e.store.add(&p(&e), you(MemoryKind::Warning, "Never run the booking tests.")).unwrap();

    let block = e.store.for_prompt(&p(&e)).unwrap();
    assert!(block.text.starts_with("Project memory"), "{}", block.text);
    assert!(!block.text.contains("UNCONFIRMED"), "nothing unconfirmed is ever injected");
    assert!(!block.text.contains("STALE"), "a fact whose file changed is not injected");
    assert!(!block.text.contains("# Rules"), "Claude Code reads CLAUDE.md itself; it is not repeated");
    assert!(block.text.contains("Never run the booking tests."), "warnings come first");
    assert!(block.used <= MAX_PROMPT_FACTS as u32 && block.used > 0);
    assert_eq!(block.ids.len() as u32, block.used);
    let body: usize = block.text.lines().skip(1).map(|l| l.chars().count()).sum();
    assert!(body <= MAX_PROMPT_CHARS, "facts fit in {MAX_PROMPT_CHARS} chars, got {body}");

    let after = e.store.list(&p(&e)).unwrap();
    for id in &block.ids {
        let f = after.iter().find(|f| &f.id == id).unwrap();
        assert!(f.last_used.is_some() && f.uses == 1, "use is recorded: {f:?}");
    }
}

#[test]
fn the_memory_module_never_talks_to_the_network_or_runs_programs() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/memory");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let src = std::fs::read_to_string(&path).unwrap();
        for banned in ["reqwest", "TcpStream", "UdpSocket", "std::net", "process::Command", "tokio::process", "Launcher", "http://", "https://"] {
            assert!(!src.contains(banned), "{} mentions `{banned}`: memory stays on this computer", path.display());
        }
    }
}
