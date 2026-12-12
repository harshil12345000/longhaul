//! P7.3: files, search, watch and git. Every test works in its own temp folder, and the git tests use
//! throwaway repositories made with a real `git init` there. Nothing here touches the repository this code
//! lives in (the helper `scratch` refuses a folder inside it), and nothing here pushes.
//!
//! Time bounds: the file watcher tests need real file system events, so they wait up to 20 seconds for one
//! (measured: an event arrives about 0.2 seconds after a change, so this is about 100 times the
//! measurement). Quiet checks (nothing may arrive) wait 600 ms.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use longhaul_app_lib::dto::{FsEvent, GitStatus};
use longhaul_app_lib::files::watch::{translate, WatchState, MAX_WATCHES};
use longhaul_app_lib::files::{ops, paths, search, FsError};
use longhaul_app_lib::git::{self, run, GitError};

// ------------------------------------------------------------------------------------------------
// Helpers
// ------------------------------------------------------------------------------------------------

/// A fresh temp folder, guaranteed to be outside the repository the tests run from.
fn scratch() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut ancestor = Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf();
    while ancestor.pop() {
        assert!(!ancestor.join(".git").exists() || !dir.path().starts_with(&ancestor), "the temp folder {:?} is inside a repository", dir.path());
    }
    dir
}

fn s(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn put(dir: &Path, rel: &str, content: impl AsRef<[u8]>) -> PathBuf {
    let full = dir.join(rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(&full, content).unwrap();
    full
}

/// Run a real git command to set a repository up. Panics with git's message when it fails.
fn raw_git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git must be installed to run these tests");
    assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A new repository on branch `main` with a local identity and no hooks, signing or line ending magic.
fn repo() -> tempfile::TempDir {
    let dir = scratch();
    raw_git(dir.path(), &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("user.name", "Test Person"),
        ("user.email", "test@example.com"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.safecrlf", "false"),
        ("core.fsmonitor", "false"),
    ] {
        raw_git(dir.path(), &["config", key, value]);
    }
    let no_hooks = dir.path().join(".git").join("no-hooks");
    fs::create_dir_all(&no_hooks).unwrap();
    raw_git(dir.path(), &["config", "core.hooksPath", &s(&no_hooks)]);
    dir
}

fn commit_all(dir: &Path, message: &str) {
    raw_git(dir, &["add", "--all"]);
    raw_git(dir, &["commit", "-q", "-m", message]);
}

fn file<'a>(status: &'a GitStatus, path: &str) -> Option<(&'a str, &'a str)> {
    status.files.iter().find(|f| f.path == path).map(|f| (f.index.as_str(), f.worktree.as_str()))
}


// ------------------------------------------------------------------------------------------------
// fs_list
// ------------------------------------------------------------------------------------------------

#[test]
fn list_puts_folders_first_and_sorts_without_regard_to_case() {
    let dir = scratch();
    for name in ["b.txt", "A.txt", "c.txt"] {
        put(dir.path(), name, "12345");
    }
    for name in ["Zeta", "alpha", "Beta"] {
        fs::create_dir(dir.path().join(name)).unwrap();
    }
    let entries = ops::list(&s(dir.path())).unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["alpha", "Beta", "Zeta", "A.txt", "b.txt", "c.txt"]);
    let a = entries.iter().find(|e| e.name == "A.txt").unwrap();
    assert!(!a.is_dir && a.size == 5 && a.modified_ms > 1_600_000_000_000 && !a.ignored);
    assert!(entries[0].is_dir && entries[0].size == 0);
    // Paths are absolute with forward slashes.
    assert!(!a.path.contains('\\') && a.path.ends_with("/A.txt") && Path::new(&a.path).is_absolute(), "{}", a.path);
}

#[test]
fn list_marks_git_ignored_entries_but_still_lists_them_and_hides_dot_git() {
    let dir = repo();
    put(dir.path(), ".gitignore", "target/\n*.log\n!keep.log\n");
    fs::create_dir(dir.path().join("target")).unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    for name in ["build.log", "keep.log", "readme.md", "src/main.rs", "src/debug.log"] {
        put(dir.path(), name, "x");
    }
    let root = ops::list(&s(dir.path())).unwrap();
    let flag = |name: &str| root.iter().find(|e| e.name == name).unwrap_or_else(|| panic!("{name} is not listed")).ignored;
    assert!(flag("target") && flag("build.log"));
    assert!(!flag("keep.log") && !flag("readme.md") && !flag("src") && !flag(".gitignore"));
    assert!(root.iter().all(|e| e.name != ".git"), ".git must not be listed");
    // Rules from the repository root apply in sub folders too.
    let src = ops::list(&s(&dir.path().join("src"))).unwrap();
    assert!(src.iter().find(|e| e.name == "debug.log").unwrap().ignored);
    assert!(!src.iter().find(|e| e.name == "main.rs").unwrap().ignored);
}

#[test]
fn list_outside_a_repository_ignores_nothing() {
    let dir = scratch();
    put(dir.path(), ".gitignore", "*.log\n");
    put(dir.path(), "a.log", "x");
    let entries = ops::list(&s(dir.path())).unwrap();
    assert!(entries.iter().all(|e| !e.ignored));
}

#[test]
fn list_handles_spaces_and_unicode_names() {
    let dir = scratch();
    put(dir.path(), "my file.txt", "x");
    put(dir.path(), "日本語.txt", "x");
    put(dir.path(), "ünï/ça va.md", "x");
    let names: Vec<String> = ops::list(&s(dir.path())).unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["ünï", "my file.txt", "日本語.txt"]);
    let inner = ops::list(&s(&dir.path().join("ünï"))).unwrap();
    assert_eq!(inner[0].name, "ça va.md");
    assert!(inner[0].path.ends_with("ünï/ça va.md"));
}

#[test]
fn list_read_and_write_refuse_bad_paths() {
    let dir = scratch();
    let file_path = put(dir.path(), "f.txt", "x");
    let good = s(dir.path());
    let sneaky = format!("{good}/sub/../f.txt");
    let git_dir = s(&dir.path().join(".git"));
    let git_file = s(&dir.path().join(".git").join("config"));
    for bad in ["", "relative/path", "f.txt", &sneaky, &git_dir, &git_file, "C:/a\0b"] {
        assert!(matches!(paths::check(bad), Err(FsError::BadPath(_))), "{bad:?} should be refused");
    }
    assert!(ops::list(&sneaky).is_err() && ops::read(&sneaky).is_err() && ops::write(&sneaky, "x").is_err());
    assert!(ops::list(&git_dir).is_err() && ops::read(&git_file).is_err() && ops::write(&git_file, "x").is_err());
    assert!(matches!(ops::list(&s(&dir.path().join("missing"))), Err(FsError::NotFound(_))));
    assert!(matches!(ops::list(&s(&file_path)), Err(FsError::NotADirectory(_))));
    assert!(paths::check(&good).is_ok());
    if cfg!(windows) {
        assert!(paths::check(&format!("{good}/f.txt:hidden")).is_err(), "alternate data streams are refused");
        assert!(paths::check(&format!("{good}/.GIT/x")).is_err(), ".GIT is .git on Windows");
    }
    // The nice name check also holds for a repo named like a git folder further down.
    assert!(paths::check(&format!("{good}/.github/workflows")).is_ok());
}

// ------------------------------------------------------------------------------------------------
// fs_read and fs_write
// ------------------------------------------------------------------------------------------------

#[test]
fn read_returns_text_size_and_language() {
    let dir = scratch();
    let f = put(dir.path(), "main.rs", "fn main() {}\n");
    let c = ops::read(&s(&f)).unwrap();
    assert_eq!(c.text.as_deref(), Some("fn main() {}\n"));
    assert!(!c.binary && !c.truncated);
    assert_eq!(c.size, 13);
    assert_eq!(c.language.as_deref(), Some("rust"));
    assert!(c.path.ends_with("/main.rs") && !c.path.contains('\\'));
    let empty = ops::read(&s(&put(dir.path(), "empty.txt", ""))).unwrap();
    assert_eq!(empty.text.as_deref(), Some(""));
    assert!(!empty.binary && empty.size == 0);
}

#[test]
fn read_detects_binary_by_a_nul_in_the_first_8kb_only() {
    let dir = scratch();
    let early = put(dir.path(), "early.bin", [b'a', 0, b'b']);
    let c = ops::read(&s(&early)).unwrap();
    assert!(c.binary && c.text.is_none() && c.size == 3);
    // A NUL after the first 8 KB does not make a valid UTF-8 file binary.
    let mut late = vec![b'a'; 9000];
    late.push(0);
    late.extend_from_slice(b"tail");
    let c = ops::read(&s(&put(dir.path(), "late.txt", &late))).unwrap();
    assert!(!c.binary && c.text.unwrap().len() == 9005);
    // Bytes at the 8 KB boundary: a NUL at index 8191 counts, at 8192 does not.
    let mut edge = vec![b'a'; 8191];
    edge.push(0);
    assert!(ops::read(&s(&put(dir.path(), "edge1.bin", &edge))).unwrap().binary);
    let mut edge = vec![b'a'; 8192];
    edge.push(0);
    assert!(!ops::read(&s(&put(dir.path(), "edge2.txt", &edge))).unwrap().binary);
}

#[test]
fn read_never_returns_a_lossy_copy_of_a_file_that_is_not_utf8() {
    let dir = scratch();
    let latin1 = put(dir.path(), "latin1.txt", b"caf\xe9 au lait");
    let c = ops::read(&s(&latin1)).unwrap();
    assert!(c.binary && c.text.is_none(), "saving a lossy copy would destroy the file");
}

#[test]
fn read_caps_at_2mb_and_cuts_on_a_character_boundary() {
    let dir = scratch();
    let cap = ops::READ_CAP;
    let big = put(dir.path(), "big.txt", vec![b'a'; cap + 1_000_000]);
    let c = ops::read(&s(&big)).unwrap();
    assert!(c.truncated && !c.binary);
    assert_eq!(c.text.unwrap().len(), cap);
    assert_eq!(c.size, (cap + 1_000_000) as u64);
    // Exactly 2 MB is not truncated.
    let exact = put(dir.path(), "exact.txt", vec![b'a'; cap]);
    let c = ops::read(&s(&exact)).unwrap();
    assert!(!c.truncated && c.text.unwrap().len() == cap);
    // A two byte character straddling the cut is dropped whole, not turned into a replacement character.
    let mut straddle = vec![b'a'; cap - 1];
    straddle.extend_from_slice("é".as_bytes());
    straddle.extend_from_slice(b"tail");
    let c = ops::read(&s(&put(dir.path(), "straddle.txt", &straddle))).unwrap();
    let text = c.text.unwrap();
    assert!(c.truncated && text.len() == cap - 1 && !text.contains('\u{FFFD}'));
}

#[test]
fn read_keeps_the_byte_order_mark_so_a_save_does_not_change_the_file() {
    let dir = scratch();
    let f = put(dir.path(), "bom.txt", b"\xef\xbb\xbfhello\r\nworld");
    let c = ops::read(&s(&f)).unwrap();
    let text = c.text.unwrap();
    assert!(text.starts_with('\u{feff}') && text.contains("\r\n"));
    ops::write(&s(&f), &text).unwrap();
    assert_eq!(fs::read(&f).unwrap(), b"\xef\xbb\xbfhello\r\nworld");
}

#[test]
fn read_errors_are_plain() {
    let dir = scratch();
    assert!(matches!(ops::read(&s(&dir.path().join("nope.txt"))), Err(FsError::NotFound(_))));
    assert!(matches!(ops::read(&s(dir.path())), Err(FsError::NotAFile(_))));
    assert!(ops::read(&s(dir.path().join("nope.txt").as_path())).unwrap_err().to_string().contains("does not exist"));
}

#[test]
fn language_comes_from_the_extension() {
    for (name, language) in [
        ("a.rs", Some("rust")),
        ("a.TS", Some("typescript")),
        ("a.tsx", Some("typescript")),
        ("a.svelte", Some("svelte")),
        ("a.json", Some("json")),
        ("README.md", Some("markdown")),
        ("Cargo.toml", Some("toml")),
        ("a.yml", Some("yaml")),
        ("a.ps1", Some("powershell")),
        ("Dockerfile", Some("dockerfile")),
        ("noextension", None),
        ("a.unknownext", None),
        (".gitignore", None),
    ] {
        assert_eq!(ops::language_for(name), language, "{name}");
    }
}

#[test]
fn write_replaces_the_file_exactly_and_leaves_no_temp_files() {
    let dir = scratch();
    let f = dir.path().join("out.txt");
    ops::write(&s(&f), "first\r\nsecond").unwrap();
    assert_eq!(fs::read(&f).unwrap(), b"first\r\nsecond", "no newline is added, CRLF is kept");
    ops::write(&s(&f), "日本語 ünï ✓\n").unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap(), "日本語 ünï ✓\n");
    ops::write(&s(&f), "").unwrap();
    assert_eq!(fs::read(&f).unwrap(), b"");
    let names: Vec<String> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["out.txt"], "no temp file may stay behind");
    // Names with spaces and unicode work too.
    ops::write(&s(&dir.path().join("my ünï file.txt")), "x").unwrap();
    assert!(dir.path().join("my ünï file.txt").exists());
}

#[test]
fn write_refuses_git_folders_missing_folders_and_directories() {
    let dir = repo();
    let before = fs::read_to_string(dir.path().join(".git").join("config")).unwrap();
    assert!(ops::write(&s(&dir.path().join(".git").join("config")), "[core]").is_err());
    assert!(ops::write(&s(&dir.path().join(".git").join("hooks").join("pre-commit")), "#!/bin/sh").is_err());
    assert_eq!(fs::read_to_string(dir.path().join(".git").join("config")).unwrap(), before);
    assert!(matches!(ops::write(&s(&dir.path().join("missing").join("f.txt")), "x"), Err(FsError::NoSuchFolder(_))));
    assert!(!dir.path().join("missing").exists(), "write must not create folders");
    fs::create_dir(dir.path().join("sub")).unwrap();
    assert!(matches!(ops::write(&s(&dir.path().join("sub")), "x"), Err(FsError::NotAFile(_))));
    assert!(ops::write("relative.txt", "x").is_err());
}

#[test]
fn write_is_atomic_a_reader_sees_the_old_text_or_the_new_text_never_a_mix() {
    let dir = scratch();
    let f = dir.path().join("shared.txt");
    let a = "a".repeat(1_000_000);
    let b = "b".repeat(1_000_000);
    ops::write(&s(&f), &a).unwrap();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader = {
        let (f, stop) = (f.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut seen = 0usize;
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                // The file may be briefly locked by the rename on Windows: skip those reads.
                if let Ok(text) = fs::read_to_string(&f) {
                    assert!(text.len() == 1_000_000 && (text.bytes().all(|c| c == b'a') || text.bytes().all(|c| c == b'b')), "a torn read of {} bytes", text.len());
                    seen += 1;
                }
            }
            seen
        })
    };
    for i in 0..60 {
        ops::write(&s(&f), if i % 2 == 0 { &b } else { &a }).unwrap();
    }
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(reader.join().unwrap() > 0, "the reader never got a turn");
}

// ------------------------------------------------------------------------------------------------
// fs_search
// ------------------------------------------------------------------------------------------------

fn hits(root: &Path, query: &str, regex: bool, case: bool) -> Vec<(String, u32, u32)> {
    search::search(&s(root), query, regex, case).unwrap().into_iter().map(|h| (h.path, h.line, h.column)).collect()
}

#[test]
fn search_plain_text_ignores_case_unless_asked() {
    let dir = scratch();
    put(dir.path(), "a.txt", "Hello world\nhello again\nHELLO\nnothing here\n");
    let insensitive = hits(dir.path(), "hello", false, false);
    assert_eq!(insensitive, [("a.txt".into(), 1, 1), ("a.txt".into(), 2, 1), ("a.txt".into(), 3, 1)]);
    let sensitive = hits(dir.path(), "hello", false, true);
    assert_eq!(sensitive, [("a.txt".into(), 2, 1)]);
    assert!(hits(dir.path(), "zzz", false, false).is_empty());
    assert!(hits(dir.path(), "", false, false).is_empty(), "an empty query finds nothing");
}

#[test]
fn search_plain_text_is_literal_and_regex_is_a_pattern() {
    let dir = scratch();
    put(dir.path(), "a.txt", "a.b\naxb\nfn alpha()\nfn beta()\n");
    assert_eq!(hits(dir.path(), "a.b", false, true), [("a.txt".into(), 1, 1)], "the dot is a dot, not any character");
    assert_eq!(hits(dir.path(), "a.b", true, true).len(), 2, "as a regex it matches both");
    let fns = hits(dir.path(), r"fn \w+\(\)", true, true);
    assert_eq!(fns, [("a.txt".into(), 3, 1), ("a.txt".into(), 4, 1)]);
    let err = search::search(&s(dir.path()), "(unclosed", true, false).unwrap_err();
    assert!(matches!(err, FsError::BadQuery(_)), "{err}");
    assert!(err.to_string().starts_with("this search pattern is not valid"));
}

#[test]
fn search_reports_one_based_line_and_character_columns_and_every_match_on_a_line() {
    let dir = scratch();
    put(dir.path(), "u.txt", "héllo wörld needle needle\nplain\n");
    let found = hits(dir.path(), "needle", false, true);
    // "héllo wörld " is 12 characters (14 bytes): the first needle starts at character 13.
    assert_eq!(found, [("u.txt".into(), 1, 13), ("u.txt".into(), 1, 20)]);
    let result = search::search(&s(dir.path()), "plain", false, true).unwrap();
    assert_eq!(result[0].text, "plain");
}

#[test]
fn search_paths_are_relative_with_forward_slashes_and_in_a_stable_order() {
    let dir = scratch();
    for name in ["z.txt", "a/b/deep.txt", "a/first.txt", "m.txt", "my dir/日本語.txt"] {
        put(dir.path(), name, "needle\n");
    }
    let found: Vec<String> = hits(dir.path(), "needle", false, true).into_iter().map(|h| h.0).collect();
    assert_eq!(found, ["a/b/deep.txt", "a/first.txt", "m.txt", "my dir/日本語.txt", "z.txt"]);
    assert_eq!(found, hits(dir.path(), "needle", false, true).into_iter().map(|h| h.0).collect::<Vec<_>>(), "same order every time");
}

#[test]
fn search_follows_gitignore_and_skips_git_and_node_modules() {
    let dir = repo();
    put(dir.path(), ".gitignore", "ignored_dir/\n*.secret\n");
    put(dir.path(), "kept.txt", "needle\n");
    put(dir.path(), ".hidden.txt", "needle\n");
    put(dir.path(), ".github/workflow.yml", "needle\n");
    put(dir.path(), "ignored_dir/x.txt", "needle\n");
    put(dir.path(), "a.secret", "needle\n");
    put(dir.path(), "node_modules/pkg/index.js", "needle\n");
    put(dir.path(), ".git/info/note.txt", "needle\n");
    let found: Vec<String> = hits(dir.path(), "needle", false, true).into_iter().map(|h| h.0).collect();
    assert_eq!(found, [".github/workflow.yml", ".hidden.txt", "kept.txt"]);
}

#[test]
fn search_skips_binary_non_utf8_and_big_files() {
    let dir = scratch();
    put(dir.path(), "text.txt", "needle\n");
    put(dir.path(), "binary.bin", b"needle\0needle");
    put(dir.path(), "latin1.txt", b"needle caf\xe9");
    let mut big = b"needle\n".to_vec();
    big.resize(ops::READ_CAP + 10, b'x');
    put(dir.path(), "big.txt", &big);
    let found: Vec<String> = hits(dir.path(), "needle", false, true).into_iter().map(|h| h.0).collect();
    assert_eq!(found, ["text.txt"]);
}

#[test]
fn search_stops_at_500_hits_and_cuts_long_lines() {
    let dir = scratch();
    put(dir.path(), "many.txt", "needle\n".repeat(600));
    let result = search::search(&s(dir.path()), "needle", false, true).unwrap();
    assert_eq!(result.len(), 500);
    assert_eq!(result[499].line, 500);
    put(dir.path(), "long.txt", format!("needle{}\n", "x".repeat(5000)));
    let long = search::search(&s(dir.path()), "needle", false, true).unwrap();
    let hit = long.iter().find(|h| h.path == "long.txt").unwrap();
    assert_eq!(hit.text.chars().count(), 300);
}

#[test]
fn search_refuses_bad_roots() {
    let dir = scratch();
    let f = put(dir.path(), "f.txt", "x");
    assert!(search::search("relative", "x", false, false).is_err());
    assert!(matches!(search::search(&s(&f), "x", false, false), Err(FsError::NotADirectory(_))));
    assert!(search::search(&s(&dir.path().join(".git")), "x", false, false).is_err());
    assert!(search::search(&format!("{}/a/../b", s(dir.path())), "x", false, false).is_err());
}

// ------------------------------------------------------------------------------------------------
// fs_watch
// ------------------------------------------------------------------------------------------------

fn watch(state: &WatchState, root: &Path) -> (String, mpsc::Receiver<FsEvent>) {
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let id = state.watch(&s(root), Box::new(move |e| tx.lock().unwrap().send(e).is_ok())).expect("start watching");
    (id, rx)
}

/// `FsEvent` has no `PartialEq` (dto.rs is not ours), so compare what it prints.
fn same(actual: &[FsEvent], expected: &[FsEvent]) {
    assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
}

fn path_of(event: &FsEvent) -> &str {
    match event {
        FsEvent::Created { path } | FsEvent::Modified { path } | FsEvent::Removed { path } => path,
    }
}

/// Collect events until `done` says so, up to 20 seconds.
fn collect(rx: &mpsc::Receiver<FsEvent>, mut done: impl FnMut(&[FsEvent]) -> bool) -> Vec<FsEvent> {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut all = Vec::new();
    while !done(&all) {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "timed out; events so far: {all:?}");
        if let Ok(e) = rx.recv_timeout(left) {
            all.push(e);
        }
    }
    all
}

fn has(events: &[FsEvent], name: &str) -> bool {
    events.iter().any(|e| path_of(e).ends_with(name))
}

#[test]
fn watch_reports_created_changed_and_removed_files() {
    let dir = scratch();
    let state = WatchState::default();
    let (id, rx) = watch(&state, dir.path());
    let f = dir.path().join("note.txt");
    fs::write(&f, "one").unwrap();
    let events = collect(&rx, |e| has(e, "/note.txt"));
    let first = events.iter().find(|e| path_of(e).ends_with("/note.txt")).unwrap();
    assert!(matches!(first, FsEvent::Created { .. } | FsEvent::Modified { .. }), "{first:?}");
    assert!(!path_of(first).contains('\\') && Path::new(path_of(first)).is_absolute());

    // Let the first batch settle, then remove the file.
    std::thread::sleep(Duration::from_millis(400));
    while rx.try_recv().is_ok() {}
    fs::remove_file(&f).unwrap();
    let events = collect(&rx, |e| e.iter().any(|x| matches!(x, FsEvent::Removed { path } if path.ends_with("/note.txt"))));
    assert!(has(&events, "/note.txt"));
    state.unwatch(&id);
    assert_eq!(state.count(), 0);
}

#[test]
fn watch_merges_a_burst_of_writes_into_a_few_events() {
    let dir = scratch();
    let f = put(dir.path(), "burst.txt", "0");
    let state = WatchState::default();
    let (_id, rx) = watch(&state, dir.path());
    std::thread::sleep(Duration::from_millis(300)); // let the watcher settle after setup
    while rx.try_recv().is_ok() {}
    for i in 0..30 {
        fs::write(&f, format!("write {i}")).unwrap();
        std::thread::sleep(Duration::from_millis(15));
    }
    // The whole burst takes ~0.5 s; collect until the events stop coming for 600 ms.
    let mut events = collect(&rx, |e| has(e, "/burst.txt"));
    while let Ok(e) = rx.recv_timeout(Duration::from_millis(600)) {
        events.push(e);
    }
    let count = events.iter().filter(|e| path_of(e).ends_with("/burst.txt")).count();
    assert!((1..=6).contains(&count), "30 writes should become a few events, got {count}: {events:?}");
}

#[test]
fn watch_stays_quiet_about_git_target_and_node_modules() {
    let dir = scratch();
    for d in [".git", "target", "node_modules", "src"] {
        fs::create_dir_all(dir.path().join(d)).unwrap();
    }
    let state = WatchState::default();
    let (_id, rx) = watch(&state, dir.path());
    std::thread::sleep(Duration::from_millis(300));
    while rx.try_recv().is_ok() {}
    for quiet in [".git/HEAD", "target/out.o", "node_modules/pkg.js"] {
        fs::write(dir.path().join(quiet), "x").unwrap();
    }
    fs::write(dir.path().join("src").join("visible.rs"), "x").unwrap();
    let mut events = collect(&rx, |e| has(e, "/src/visible.rs"));
    while let Ok(e) = rx.recv_timeout(Duration::from_millis(600)) {
        events.push(e);
    }
    for quiet in ["/.git/", "/target/", "/node_modules/"] {
        assert!(!events.iter().any(|e| path_of(e).contains(quiet)), "{quiet} leaked: {events:?}");
    }
}

#[test]
fn watch_stops_when_asked_and_refuses_bad_roots() {
    let dir = scratch();
    let state = WatchState::default();
    let (id, rx) = watch(&state, dir.path());
    state.unwatch(&id);
    state.unwatch(&id); // twice is fine
    state.unwatch("watch-unknown");
    fs::write(dir.path().join("after.txt"), "x").unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(700)).is_err(), "no event may arrive after unwatch");
    let sink = || -> longhaul_app_lib::files::watch::EventSink { Box::new(|_| true) };
    assert!(state.watch("relative", sink()).is_err());
    assert!(matches!(state.watch(&s(&dir.path().join("nope")), sink()), Err(FsError::NotFound(_) | FsError::NotADirectory(_))));
    assert!(matches!(state.watch(&s(&put(dir.path(), "f.txt", "x")), sink()), Err(FsError::NotADirectory(_))));
    assert!(state.watch(&s(&dir.path().join(".git")), sink()).is_err());
}

#[test]
fn watch_has_a_limit_and_unwatch_all_clears_it() {
    let dir = scratch();
    let state = WatchState::default();
    for _ in 0..MAX_WATCHES {
        state.watch(&s(dir.path()), Box::new(|_| true)).unwrap();
    }
    assert!(matches!(state.watch(&s(dir.path()), Box::new(|_| true)), Err(FsError::TooManyWatches)));
    state.unwatch_all();
    assert_eq!(state.count(), 0);
    state.watch(&s(dir.path()), Box::new(|_| true)).unwrap();
}

#[test]
fn translate_splits_renames_merges_duplicates_and_drops_quiet_folders() {
    use notify::event::{AccessKind, CreateKind, DataChange, ModifyKind, RemoveKind, RenameMode};
    use notify::EventKind;
    let root = if cfg!(windows) { Path::new("C:/proj") } else { Path::new("/proj") };
    let at = |rel: &str| root.join(rel);
    let path = |rel: &str| s(&at(rel)).replace('\\', "/");

    let rename = translate(root, &[(EventKind::Modify(ModifyKind::Name(RenameMode::Both)), vec![at("old.txt"), at("new.txt")])]);
    same(&rename, &[FsEvent::Removed { path: path("old.txt") }, FsEvent::Created { path: path("new.txt") }]);

    let created_then_written = translate(
        root,
        &[
            (EventKind::Create(CreateKind::File), vec![at("a.txt")]),
            (EventKind::Modify(ModifyKind::Data(DataChange::Any)), vec![at("a.txt")]),
            (EventKind::Modify(ModifyKind::Data(DataChange::Any)), vec![at("a.txt")]),
        ],
    );
    same(&created_then_written, &[FsEvent::Created { path: path("a.txt") }]);

    // Remove then create is an editor saving through a temp file: the file was replaced.
    let replaced = translate(root, &[(EventKind::Remove(RemoveKind::File), vec![at("b.txt")]), (EventKind::Create(CreateKind::File), vec![at("b.txt")])]);
    same(&replaced, &[FsEvent::Modified { path: path("b.txt") }]);

    let quiet = translate(
        root,
        &[
            (EventKind::Create(CreateKind::File), vec![at(".git/index.lock")]),
            (EventKind::Create(CreateKind::File), vec![at("target/debug/x.o")]),
            (EventKind::Create(CreateKind::File), vec![at("web/node_modules/x/index.js")]),
            (EventKind::Access(AccessKind::Any), vec![at("seen.txt")]),
            (EventKind::Modify(ModifyKind::Data(DataChange::Any)), vec![at("src/lib.rs")]),
        ],
    );
    same(&quiet, &[FsEvent::Modified { path: path("src/lib.rs") }]);
    // The folder names only count below the watched root.
    let nested_root = Path::new(if cfg!(windows) { "C:/target/proj" } else { "/target/proj" });
    let kept = translate(nested_root, &[(EventKind::Create(CreateKind::File), vec![nested_root.join("a.txt")])]);
    assert_eq!(kept.len(), 1);
}

// ------------------------------------------------------------------------------------------------
// git: status, diff, log, branches
// ------------------------------------------------------------------------------------------------

#[tokio::test]
async fn status_of_a_folder_that_is_not_a_repository_is_not_an_error() {
    let dir = scratch();
    let st = git::status(&s(dir.path())).await.unwrap();
    assert!(!st.is_repo && st.files.is_empty() && st.branch.is_none());
    assert!(matches!(git::status(&s(&dir.path().join("missing"))).await, Err(GitError::BadFolder(_))));
}

#[tokio::test]
async fn status_of_an_empty_repository_has_a_branch_and_no_head() {
    let dir = repo();
    let st = git::status(&s(dir.path())).await.unwrap();
    assert!(st.is_repo);
    assert_eq!(st.branch.as_deref(), Some("main"));
    assert_eq!(st.head, None);
    assert!(st.files.is_empty() && st.ahead == 0 && st.behind == 0);
}

#[tokio::test]
async fn status_reports_each_kind_of_change_with_git_letters() {
    let dir = repo();
    let p = dir.path();
    for name in ["tracked.txt", "to_delete.txt", "to_rename.txt", "staged_then_edited.txt"] {
        put(p, name, "line one\n");
    }
    commit_all(p, "first");
    put(p, "tracked.txt", "line one\nline two\n");
    fs::remove_file(p.join("to_delete.txt")).unwrap();
    raw_git(p, &["mv", "to_rename.txt", "renamed.txt"]);
    put(p, "new staged.txt", "x");
    raw_git(p, &["add", "new staged.txt"]);
    put(p, "staged_then_edited.txt", "changed\n");
    raw_git(p, &["add", "staged_then_edited.txt"]);
    put(p, "staged_then_edited.txt", "changed again\n");
    put(p, "untracked.txt", "x");
    put(p, "new dir/inner file.txt", "x");
    put(p, "ünï/日本語.txt", "x");

    let st = git::status(&s(p)).await.unwrap();
    assert_eq!(st.branch.as_deref(), Some("main"));
    assert_eq!(st.head.as_deref().map(str::len), Some(40));
    assert_eq!(file(&st, "tracked.txt"), Some((" ", "M")));
    assert_eq!(file(&st, "to_delete.txt"), Some((" ", "D")));
    assert_eq!(file(&st, "renamed.txt"), Some(("R", " ")));
    assert_eq!(file(&st, "to_rename.txt"), None, "the old name of a rename is not a separate entry");
    assert_eq!(file(&st, "new staged.txt"), Some(("A", " ")));
    assert_eq!(file(&st, "staged_then_edited.txt"), Some(("M", "M")));
    assert_eq!(file(&st, "untracked.txt"), Some(("?", "?")));
    assert_eq!(file(&st, "new dir/inner file.txt"), Some(("?", "?")), "untracked folders are expanded to their files");
    assert_eq!(file(&st, "ünï/日本語.txt"), Some(("?", "?")), "no quoting or escaping of unicode names");
}

#[tokio::test]
async fn status_counts_ahead_and_behind_against_the_upstream() {
    let upstream = repo();
    put(upstream.path(), "a.txt", "1\n");
    commit_all(upstream.path(), "one");
    let parent = scratch();
    let clone = parent.path().join("clone");
    raw_git(parent.path(), &["clone", "-q", &s(upstream.path()), "clone"]);
    for (key, value) in [("user.name", "T"), ("user.email", "t@example.com"), ("commit.gpgsign", "false")] {
        raw_git(&clone, &["config", key, value]);
    }
    put(&clone, "b.txt", "2\n");
    commit_all(&clone, "local one");
    put(&clone, "c.txt", "3\n");
    commit_all(&clone, "local two");
    put(upstream.path(), "d.txt", "4\n");
    commit_all(upstream.path(), "upstream two");
    raw_git(&clone, &["fetch", "-q"]);
    let st = git::status(&s(&clone)).await.unwrap();
    assert_eq!((st.ahead, st.behind), (2, 1));
    assert_eq!(st.branch.as_deref(), Some("main"));
}

#[tokio::test]
async fn diff_shows_unstaged_staged_and_single_files() {
    let dir = repo();
    let p = dir.path();
    put(p, "a.txt", "old a\n");
    put(p, "b.txt", "old b\n");
    commit_all(p, "base");
    put(p, "a.txt", "new a\n");
    put(p, "b.txt", "new b\n");
    let all = git::diff(&s(p), None, false).await.unwrap();
    assert!(all.contains("-old a") && all.contains("+new a") && all.contains("-old b") && all.contains("+new b"));
    let only_a = git::diff(&s(p), Some("a.txt"), false).await.unwrap();
    assert!(only_a.contains("+new a") && !only_a.contains("new b"));
    assert_eq!(git::diff(&s(p), None, true).await.unwrap(), "", "nothing is staged yet");
    raw_git(p, &["add", "a.txt"]);
    let staged = git::diff(&s(p), None, true).await.unwrap();
    assert!(staged.contains("+new a") && !staged.contains("new b"));
    let unstaged_after = git::diff(&s(p), None, false).await.unwrap();
    assert!(!unstaged_after.contains("new a") && unstaged_after.contains("+new b"));
}

#[tokio::test]
async fn diff_shows_an_untracked_file_as_a_new_file_and_handles_odd_names() {
    let dir = repo();
    let p = dir.path();
    put(p, "base.txt", "x\n");
    commit_all(p, "base");
    put(p, "new file ünï.txt", "brand new\nsecond line\n");
    let d = git::diff(&s(p), Some("new file ünï.txt"), false).await.unwrap();
    assert!(d.contains("new file mode") && d.contains("+brand new") && d.contains("+second line"), "{d}");
    // The same file, once staged, shows with --cached.
    raw_git(p, &["add", "new file ünï.txt"]);
    let staged = git::diff(&s(p), Some("new file ünï.txt"), true).await.unwrap();
    assert!(staged.contains("+brand new"));
    // A binary file is reported as binary.
    put(p, "image.bin", b"\x00\x01\x02binary");
    let bin = git::diff(&s(p), Some("image.bin"), false).await.unwrap();
    assert!(bin.contains("Binary files") || bin.contains("GIT binary patch"), "{bin}");
    // A clean repository has no diff, and a bad path is refused before git runs.
    assert!(matches!(git::diff(&s(p), Some("../x"), false).await, Err(GitError::BadInput(_))));
}

#[tokio::test]
async fn a_huge_diff_is_cut_at_4mb_with_a_note() {
    let dir = repo();
    let p = dir.path();
    put(p, "big.txt", "a\n".repeat(10));
    commit_all(p, "base");
    let lines: String = (0..400_000).map(|i| format!("line number {i} of a very large generated file\n")).collect();
    put(p, "big.txt", lines);
    let d = git::diff(&s(p), Some("big.txt"), false).await.unwrap();
    assert!(d.len() > run::OUTPUT_CAP && d.len() < run::OUTPUT_CAP + 200, "{} bytes", d.len());
    assert!(d.trim_end().ends_with("was cut here.]"));
}

#[tokio::test]
async fn log_lists_commits_newest_first_with_a_limit() {
    let dir = repo();
    let p = dir.path();
    assert!(git::log(&s(p), 10).await.unwrap().is_empty(), "no commits yet is an empty list");
    for (i, subject) in ["first change", "second change", "third: with colon and ünï"].iter().enumerate() {
        put(p, &format!("f{i}.txt"), "x");
        commit_all(p, subject);
    }
    let log = git::log(&s(p), 50).await.unwrap();
    assert_eq!(log.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["third: with colon and ünï", "second change", "first change"]);
    let c = &log[0];
    assert_eq!(c.hash.len(), 40);
    assert!(c.hash.starts_with(&c.short) && c.short.len() >= 7);
    assert_eq!(c.author, "Test Person");
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    assert!((now_ms - c.time_ms).abs() < 3_600_000, "commit time {} vs now {now_ms}", c.time_ms);
    assert_eq!(git::log(&s(p), 2).await.unwrap().len(), 2);
    assert_eq!(git::log(&s(p), 0).await.unwrap().len(), 1, "a limit of 0 is raised to 1");
}

#[tokio::test]
async fn branches_lists_local_branches() {
    let dir = repo();
    let p = dir.path();
    assert!(git::branches(&s(p)).await.unwrap().is_empty());
    put(p, "a.txt", "x");
    commit_all(p, "base");
    raw_git(p, &["branch", "feature/one"]);
    let mut branches = git::branches(&s(p)).await.unwrap();
    branches.sort();
    assert_eq!(branches, ["feature/one", "main"]);
}

// ------------------------------------------------------------------------------------------------
// git: stage, unstage, commit (by name only)
// ------------------------------------------------------------------------------------------------

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[tokio::test]
async fn stage_and_unstage_touch_only_the_named_files() {
    let dir = repo();
    let p = dir.path();
    put(p, "base.txt", "x");
    commit_all(p, "base");
    put(p, "one.txt", "1");
    put(p, "two.txt", "2");
    put(p, "base.txt", "changed");
    git::stage(&s(p), &names(&["one.txt"])).await.unwrap();
    let st = git::status(&s(p)).await.unwrap();
    assert_eq!(file(&st, "one.txt"), Some(("A", " ")));
    assert_eq!(file(&st, "two.txt"), Some(("?", "?")), "other files stay as they were");
    assert_eq!(file(&st, "base.txt"), Some((" ", "M")));
    git::stage(&s(p), &names(&["base.txt"])).await.unwrap();
    git::unstage(&s(p), &names(&["one.txt"])).await.unwrap();
    let st = git::status(&s(p)).await.unwrap();
    assert_eq!(file(&st, "one.txt"), Some(("?", "?")));
    assert_eq!(file(&st, "base.txt"), Some(("M", " ")));
    assert_eq!(fs::read_to_string(p.join("one.txt")).unwrap(), "1", "unstaging never touches the file");
    // A deletion can be staged by name.
    fs::remove_file(p.join("base.txt")).unwrap();
    git::stage(&s(p), &names(&["base.txt"])).await.unwrap();
    assert_eq!(file(&git::status(&s(p)).await.unwrap(), "base.txt"), Some(("D", " ")));
}

#[tokio::test]
async fn unstage_works_in_a_repository_without_commits() {
    let dir = repo();
    let p = dir.path();
    put(p, "first.txt", "1");
    put(p, "second.txt", "2");
    git::stage(&s(p), &names(&["first.txt", "second.txt"])).await.unwrap();
    git::unstage(&s(p), &names(&["first.txt"])).await.unwrap();
    let st = git::status(&s(p)).await.unwrap();
    assert_eq!(file(&st, "first.txt"), Some(("?", "?")));
    assert_eq!(file(&st, "second.txt"), Some(("A", " ")));
}

#[tokio::test]
async fn paths_with_spaces_and_unicode_stage_and_commit() {
    let dir = repo();
    let p = dir.path();
    put(p, "my file.txt", "1");
    put(p, "ünï/日本語 file.md", "2");
    put(p, "other.txt", "3");
    let sha = git::commit(&s(p), "add odd names", &names(&["my file.txt", "ünï/日本語 file.md"])).await.unwrap();
    assert_eq!(sha.len(), 40);
    assert_eq!(raw_git(p, &["rev-parse", "HEAD"]), sha);
    let tracked = raw_git(p, &["-c", "core.quotepath=off", "ls-files"]);
    assert_eq!(tracked.lines().collect::<Vec<_>>(), ["my file.txt", "ünï/日本語 file.md"]);
}

#[tokio::test]
async fn commit_takes_only_the_named_files_and_keeps_other_staged_work() {
    let dir = repo();
    let p = dir.path();
    put(p, "a.txt", "a1");
    put(p, "b.txt", "b1");
    commit_all(p, "base");
    put(p, "a.txt", "a2");
    put(p, "b.txt", "b2");
    put(p, "c.txt", "c1");
    put(p, "d.txt", "d1");
    raw_git(p, &["add", "d.txt"]); // staged by someone else: must not be swept in
    let sha = git::commit(&s(p), "only a and c", &names(&["a.txt", "c.txt"])).await.unwrap();
    let in_commit = raw_git(p, &["show", "--name-only", "--format=", &sha]);
    assert_eq!(in_commit.lines().collect::<Vec<_>>(), ["a.txt", "c.txt"]);
    let st = git::status(&s(p)).await.unwrap();
    assert_eq!(file(&st, "b.txt"), Some((" ", "M")), "an unnamed modified file stays modified");
    assert_eq!(file(&st, "d.txt"), Some(("A", " ")), "an unnamed staged file stays staged");
    assert_eq!(file(&st, "a.txt"), None);
    assert_eq!(raw_git(p, &["log", "-1", "--format=%s"]), "only a and c");
    // A deleted file can be committed by name.
    fs::remove_file(p.join("a.txt")).unwrap();
    git::commit(&s(p), "remove a", &names(&["a.txt"])).await.unwrap();
    assert!(raw_git(p, &["ls-files"]).lines().all(|f| f != "a.txt"));
}

#[tokio::test]
async fn there_is_no_stage_all_commit_all_or_pathspec_magic() {
    let dir = repo();
    let p = dir.path();
    put(p, "a.txt", "1");
    put(p, "b.txt", "2");
    for bad in [vec![], names(&[""]), names(&["."]), names(&["./"]), names(&[".."]), names(&["../x"]), names(&["a/../../x"]), names(&[":/"]), names(&[":(glob)*"]), names(&["-A"]), names(&["a.txt", "."]), names(&["\0"])] {
        assert!(git::stage(&s(p), &bad).await.is_err(), "stage {bad:?} must be refused");
        assert!(git::unstage(&s(p), &bad).await.is_err(), "unstage {bad:?} must be refused");
        assert!(git::commit(&s(p), "msg", &bad).await.is_err(), "commit {bad:?} must be refused");
    }
    // A wildcard is not expanded: it names a file called "*", which does not exist.
    assert!(git::stage(&s(p), &names(&["*"])).await.is_err());
    assert!(git::stage(&s(p), &names(&["*.txt"])).await.is_err());
    assert!(git::commit(&s(p), "msg", &names(&["a.*"])).await.is_err());
    let st = git::status(&s(p)).await.unwrap();
    assert_eq!(file(&st, "a.txt"), Some(("?", "?")));
    assert_eq!(file(&st, "b.txt"), Some(("?", "?")));
    assert!(git::log(&s(p), 5).await.unwrap().is_empty(), "nothing was committed");
}

#[tokio::test]
async fn commit_needs_a_message_and_something_to_commit() {
    let dir = repo();
    let p = dir.path();
    put(p, "a.txt", "1");
    commit_all(p, "base");
    assert!(matches!(git::commit(&s(p), "   ", &names(&["a.txt"])).await, Err(GitError::BadInput(_))));
    let err = git::commit(&s(p), "no change", &names(&["a.txt"])).await.unwrap_err();
    assert!(err.to_string().contains("Nothing to commit"), "{err}");
    assert_eq!(git::log(&s(p), 10).await.unwrap().len(), 1);
    assert!(git::commit(&s(p), "msg", &names(&["missing.txt"])).await.is_err());
}

#[tokio::test]
async fn a_failing_hook_stops_the_commit_and_its_words_reach_the_caller() {
    let dir = repo();
    let p = dir.path();
    put(p, "a.txt", "1");
    commit_all(p, "base");
    let hooks = p.join(".git").join("no-hooks");
    fs::write(hooks.join("pre-commit"), "#!/bin/sh\necho 'hook says no' >&2\nexit 1\n").unwrap();
    put(p, "a.txt", "2");
    let err = git::commit(&s(p), "blocked", &names(&["a.txt"])).await.unwrap_err();
    assert!(err.to_string().contains("hook says no"), "{err}");
    assert_eq!(git::log(&s(p), 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn commands_outside_a_repository_say_so_in_plain_words() {
    let dir = scratch();
    put(dir.path(), "a.txt", "x");
    let err = git::stage(&s(dir.path()), &names(&["a.txt"])).await.unwrap_err();
    assert!(matches!(err, GitError::NotARepo) && err.to_string() == "this folder is not a git repository");
    assert!(git::log(&s(dir.path()), 5).await.is_err());
    assert!(matches!(git::branches(&s(&dir.path().join("missing"))).await, Err(GitError::BadFolder(_))));
}

// ------------------------------------------------------------------------------------------------
// git: the guard rails of the runner
// ------------------------------------------------------------------------------------------------

fn args(v: &[&str]) -> Vec<OsString> {
    v.iter().map(OsString::from).collect()
}

#[test]
fn the_runner_refuses_every_command_that_moves_history_or_stages_everything() {
    for bad in [
        &["push"][..],
        &["push", "--force", "origin", "main"],
        &["checkout", "main"],
        &["checkout", "--", "."],
        &["reset", "--hard"],
        &["merge", "feature"],
        &["rebase", "main"],
        &["clean", "-fd"],
        &["switch", "x"],
        &["stash"],
        &["pull"],
        &["fetch"],
        &["remote", "add", "x", "y"],
        &["config", "user.name", "x"],
        &["add", "-A"],
        &["add", "--all"],
        &["add", "."],
        &["-c", "core.quotepath=off", "add", "."],
        &["commit", "-a", "-m", "x"],
        &["commit", "--all", "-m", "x"],
        &["commit", "--no-verify", "-m", "x"],
        &["rm", "-f", "x"],
        &[],
    ] {
        assert!(matches!(run::check_allowed(&args(bad)), Err(GitError::Refused(_))), "{bad:?} must be refused");
    }
    for good in [
        &["status", "--porcelain=v2"][..],
        &["--literal-pathspecs", "add", "--", "a.txt"],
        &["add", "--", "."], // after `--` a dot is a file name, and validate_paths already refuses it
        &["--literal-pathspecs", "commit", "--only", "-m", "-a", "--", "a.txt"], // "-a" is the message here
        &["-c", "core.quotepath=off", "diff", "--no-color", "--cached"],
        &["restore", "--staged", "--", "a.txt"],
        &["rm", "--cached", "-r", "-q", "--ignore-unmatch", "--", "a.txt"],
        &["log", "-n", "5"],
    ] {
        assert!(run::check_allowed(&args(good)).is_ok(), "{good:?} should be allowed");
    }
}

#[tokio::test]
async fn the_runner_checks_the_allow_list_before_it_looks_at_the_folder() {
    let err = run::run_git(Path::new("Z:/does/not/exist"), &args(&["push"]), run::RunOpts::default()).await.unwrap_err();
    assert!(matches!(err, GitError::Refused(_)), "{err}");
}

#[tokio::test]
async fn a_git_call_that_takes_too_long_is_stopped() {
    let dir = repo();
    let p = dir.path();
    put(p, "a.txt", "x");
    commit_all(p, "base");
    // A status that waits for a slow file system monitor hook.
    let slow = args(&["-c", "core.fsmonitor=sleep 30", "status"]);
    let opts = run::RunOpts { timeout: Duration::from_secs(1), ..run::RunOpts::read_only() };
    let started = Instant::now();
    let err = run::run_git(p, &slow, opts).await.unwrap_err();
    assert!(matches!(err, GitError::Timeout(1)), "{err}");
    assert!(started.elapsed() < Duration::from_secs(10), "took {:?}", started.elapsed());
    assert_eq!(err.to_string(), "git took longer than 1 seconds and was stopped");
    // And git still works afterwards.
    assert!(git::status(&s(p)).await.unwrap().is_repo);
}

#[test]
fn file_names_are_validated_before_they_reach_git() {
    assert_eq!(git::validate_paths(&names(&["a.txt", "dir\\b.txt", "a.txt", "sub/"])).unwrap(), ["a.txt", "dir/b.txt", "sub/"]);
    assert!(git::validate_paths(&names(&["ok.txt", "file\nname"])).is_err());
    let too_many: Vec<String> = (0..=git::MAX_PATHS).map(|i| format!("f{i}")).collect();
    assert!(git::validate_paths(&too_many).is_err());
    assert!(git::validate_paths(&too_many[..git::MAX_PATHS]).is_ok());
    let msg = git::validate_paths(&[]).unwrap_err().to_string();
    assert!(msg.contains("at least one file"), "{msg}");
}

#[test]
fn status_parser_reads_every_record_type() {
    let raw = b"# branch.oid 0123456789abcdef0123456789abcdef01234567\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +3 -4\0\
1 .M N... 100644 100644 100644 aaaa bbbb a file.txt\0\
1 A. N... 000000 100644 100644 0000 cccc new.txt\0\
2 R. N... 100644 100644 100644 dddd eeee R100 renamed to.txt\0renamed from.txt\0\
u UU N... 100644 100644 100644 100644 1111 2222 3333 conflict.txt\0\
? untracked one.txt\0\
! ignored.txt\0";
    let st = git::parse_status(raw);
    assert_eq!((st.branch.as_deref(), st.ahead, st.behind), (Some("main"), 3, 4));
    assert_eq!(st.head.as_deref(), Some("0123456789abcdef0123456789abcdef01234567"));
    assert_eq!(file(&st, "a file.txt"), Some((" ", "M")));
    assert_eq!(file(&st, "new.txt"), Some(("A", " ")));
    assert_eq!(file(&st, "renamed to.txt"), Some(("R", " ")));
    assert_eq!(file(&st, "conflict.txt"), Some(("U", "U")));
    assert_eq!(file(&st, "untracked one.txt"), Some(("?", "?")));
    assert_eq!(st.files.len(), 5, "ignored files and the old name of a rename are not listed");
    let detached = git::parse_status(b"# branch.oid (initial)\0# branch.head (detached)\0");
    assert!(detached.branch.is_none() && detached.head.is_none() && detached.files.is_empty());
}

// ------------------------------------------------------------------------------------------------
// Tauri registration (compile check)
// ------------------------------------------------------------------------------------------------

#[test]
fn the_commands_fit_the_tauri_handler() {
    fn accepts_handler(_: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static) {}
    accepts_handler(tauri::generate_handler![
        longhaul_app_lib::files::fs_list,
        longhaul_app_lib::files::fs_read,
        longhaul_app_lib::files::fs_write,
        longhaul_app_lib::files::fs_search,
        longhaul_app_lib::files::fs_watch,
        longhaul_app_lib::files::fs_unwatch,
        longhaul_app_lib::git::git_status,
        longhaul_app_lib::git::git_diff,
        longhaul_app_lib::git::git_log,
        longhaul_app_lib::git::git_branches,
        longhaul_app_lib::git::git_stage,
        longhaul_app_lib::git::git_unstage,
        longhaul_app_lib::git::git_commit,
    ]);
}
