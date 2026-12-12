//! P2.1: the git wrapper, the tree hash, the episode guard and restore.
//!
//! Every test works in a throwaway repository inside a `tempfile` folder, created with a real
//! `git init` and configured locally (never the global config). The helper below runs git with
//! `GIT_CEILING_DIRECTORIES` set, so a broken test can never reach a repository above its folder.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use longhaul_core::Role;
use longhaul_safety::guard::{Guard, restore};
use longhaul_safety::vcs::{Error, Git};
use tempfile::TempDir;

// ------------------------------------------------------------------------------------------------
// Helpers
// ------------------------------------------------------------------------------------------------

/// Runs git in `dir` for test setup, confined like the wrapper is. Panics on failure.
fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_raw(dir, args);
    assert!(
        out.status.success(),
        "git {args:?} failed in {}: {}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf8").trim_end().to_string()
}

fn git_raw(dir: &Path, args: &[&str]) -> std::process::Output {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir);
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
            cmd.env_remove(&k);
        }
    }
    let ceiling = dir.parent().expect("parent").to_path_buf();
    cmd.env("GIT_CEILING_DIRECTORIES", ceiling);
    cmd.args(args).output().expect("spawn git")
}

/// A fresh repository at `<tmp>/repo` with one commit holding `README.md` and a `.gitignore`
/// that ignores `ignored/` and `*.log`.
fn new_repo() -> (TempDir, PathBuf) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("repo");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);
    (tmp, repo)
}

fn init_repo(repo: &Path) {
    git(repo, &["init", "-q", "-b", "main"]);
    git(repo, &["config", "user.name", "Longhaul Test"]);
    git(repo, &["config", "user.email", "test@example.invalid"]);
    git(repo, &["config", "core.autocrlf", "false"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    fs::write(repo.join("README.md"), "hello\n").unwrap();
    fs::write(repo.join(".gitignore"), "ignored/\n*.log\n").unwrap();
    git(repo, &["add", "README.md", ".gitignore"]);
    git(repo, &["commit", "-q", "-m", "init"]);
}

fn write(repo: &Path, rel: &str, text: &str) {
    let p = repo.join(rel);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(p, text).unwrap();
}

fn commit_all_named(repo: &Path, files: &[&str], msg: &str) -> String {
    let mut args = vec!["add", "--"];
    args.extend_from_slice(files);
    git(repo, &args);
    git(repo, &["commit", "-q", "-m", msg]);
    git(repo, &["rev-parse", "HEAD"])
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn files_in_commit(repo: &Path, sha: &str) -> BTreeSet<String> {
    git(repo, &["show", "--name-only", "--format=", "-z", sha])
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

/// A fingerprint of the outer repository's state: HEAD, the index and the status.
fn outer_state(repo: &Path) -> (String, String, String) {
    (
        git(repo, &["rev-parse", "HEAD"]),
        git(repo, &["ls-files", "-s"]),
        git(repo, &["status", "--porcelain=v1", "--untracked-files=all"]),
    )
}

// ------------------------------------------------------------------------------------------------
// Git::new and the repository root check (plan review F1)
// ------------------------------------------------------------------------------------------------

#[test]
fn new_accepts_repo_root_and_reads_state() {
    let (_tmp, repo) = new_repo();
    let g = Git::new(&repo).expect("repo root accepted");
    assert_eq!(g.head().unwrap(), git(&repo, &["rev-parse", "HEAD"]));
    assert_eq!(g.branch().unwrap(), "main");
    assert!(g.is_clean().unwrap());
    write(&repo, "new.txt", "x");
    assert!(!g.is_clean().unwrap(), "an untracked file makes the tree dirty");
}

#[test]
fn new_refuses_subfolder_of_repo() {
    let (_tmp, repo) = new_repo();
    write(&repo, "sub/file.txt", "x");
    commit_all_named(&repo, &["sub/file.txt"], "sub");
    let before = outer_state(&repo);
    let err = Git::new(&repo.join("sub")).expect_err("a subfolder is not a repository root");
    assert!(matches!(err, Error::NotRepoRoot(_)), "got {err:?}");
    assert_eq!(outer_state(&repo), before, "nothing in the outer repo changed");
}

#[test]
fn new_refuses_plain_folder_inside_another_repo() {
    let (_tmp, repo) = new_repo();
    fs::create_dir_all(repo.join("plain/deeper")).unwrap();
    let before = outer_state(&repo);
    for dir in [repo.join("plain"), repo.join("plain/deeper")] {
        let err = Git::new(&dir).expect_err("a plain folder inside a repo is refused");
        assert!(matches!(err, Error::NotRepoRoot(_)), "got {err:?}");
    }
    assert_eq!(outer_state(&repo), before);
}

#[test]
fn new_refuses_missing_folder_and_file() {
    let (tmp, repo) = new_repo();
    assert!(Git::new(&tmp.path().join("nope")).is_err());
    assert!(Git::new(&repo.join("README.md")).is_err());
}

#[test]
fn writes_refuse_when_the_repo_stops_being_a_root() {
    // An inner repository nested in an outer one. After the wrapper is created, the inner `.git`
    // disappears, so `inner` is now a plain folder of `outer`. Every write must refuse and the
    // outer repository must not change.
    let (_tmp, outer) = new_repo();
    let inner = outer.join("inner");
    fs::create_dir(&inner).unwrap();
    init_repo(&inner);
    let g = Git::new(&inner).expect("inner root accepted");
    let base = g.head().unwrap();
    fs::rename(inner.join(".git"), outer.join("moved-inner-git")).unwrap();
    write(&inner, "README.md", "changed\n");
    let before = outer_state(&outer);

    assert!(g.commit_paths("x", &["README.md".to_string()]).is_err());
    assert!(g.reset_hard(&base).is_err());
    assert!(g.create_branch("longhaul/x", &base).is_err());
    assert!(g.checkout("main").is_err());
    assert!(g.revert(&base).is_err());
    assert!(restore(&g, &base, &["README.md".to_string()]).is_err());

    assert_eq!(outer_state(&outer), before, "the outer repo is untouched");
    assert_eq!(fs::read_to_string(inner.join("README.md")).unwrap(), "changed\n");
}

// ------------------------------------------------------------------------------------------------
// commit_paths
// ------------------------------------------------------------------------------------------------

#[test]
fn commit_on_dirty_tree_commits_only_named_paths() {
    let (_tmp, repo) = new_repo();
    write(&repo, "a.txt", "a1");
    write(&repo, "b.txt", "b1");
    write(&repo, "d.txt", "d1");
    commit_all_named(&repo, &["a.txt", "b.txt", "d.txt"], "abd");
    write(&repo, "a.txt", "a2");
    write(&repo, "b.txt", "b2");
    write(&repo, "c.txt", "c-new");
    write(&repo, "d.txt", "d2");
    git(&repo, &["add", "d.txt"]); // the owner staged this one

    let g = Git::new(&repo).unwrap();
    let sha = g.commit_paths("longhaul: a and c", &["a.txt".into(), "c.txt".into()]).unwrap();
    assert_eq!(sha, git(&repo, &["rev-parse", "HEAD"]));
    assert_eq!(files_in_commit(&repo, &sha), set(&["a.txt", "c.txt"]));
    let staged = git(&repo, &["diff", "--cached", "--name-only"]);
    assert_eq!(staged, "d.txt", "the owner's staged change stays staged and uncommitted");
    let unstaged = git(&repo, &["diff", "--name-only"]);
    assert_eq!(unstaged, "b.txt");
}

#[test]
fn commit_includes_deletions_of_named_paths() {
    let (_tmp, repo) = new_repo();
    write(&repo, "gone.txt", "x");
    commit_all_named(&repo, &["gone.txt"], "add");
    fs::remove_file(repo.join("gone.txt")).unwrap();
    let g = Git::new(&repo).unwrap();
    let sha = g.commit_paths("remove", &["gone.txt".into()]).unwrap();
    assert_eq!(files_in_commit(&repo, &sha), set(&["gone.txt"]));
    assert_eq!(git(&repo, &["ls-files", "gone.txt"]), "");
}

#[test]
fn empty_commit_is_refused() {
    let (_tmp, repo) = new_repo();
    let g = Git::new(&repo).unwrap();
    let head = g.head().unwrap();
    let err = g.commit_paths("nothing", &["README.md".into()]).unwrap_err();
    assert!(matches!(err, Error::NothingToCommit), "got {err:?}");
    let err = g.commit_paths("nothing", &[]).unwrap_err();
    assert!(matches!(err, Error::NothingToCommit), "got {err:?}");
    // Another file is dirty, but it is not named: still nothing to commit.
    write(&repo, "other.txt", "x");
    let err = g.commit_paths("nothing", &["README.md".into()]).unwrap_err();
    assert!(matches!(err, Error::NothingToCommit), "got {err:?}");
    assert_eq!(g.head().unwrap(), head);
}

#[test]
fn commit_refuses_paths_outside_the_repo_or_in_git_dir() {
    let (tmp, repo) = new_repo();
    fs::write(tmp.path().join("outside.txt"), "x").unwrap();
    write(&repo, "ok.txt", "x");
    let g = Git::new(&repo).unwrap();
    let head = g.head().unwrap();
    let outside_abs = tmp.path().join("outside.txt").to_string_lossy().to_string();
    for bad in ["../outside.txt", "sub/../../outside.txt", "/etc/passwd", ".git/config", "", outside_abs.as_str()] {
        let err = g.commit_paths("bad", &["ok.txt".into(), bad.to_string()]).unwrap_err();
        assert!(matches!(err, Error::Path(_)), "{bad:?} gave {err:?}");
    }
    assert_eq!(g.head().unwrap(), head);
    assert_eq!(git(&repo, &["diff", "--cached", "--name-only"]), "", "nothing was staged");
}

#[test]
fn commit_treats_paths_literally_not_as_globs() {
    let (_tmp, repo) = new_repo();
    write(&repo, "a1.txt", "x");
    write(&repo, "a2.txt", "x");
    let g = Git::new(&repo).unwrap();
    // `a*.txt` must not stage a1 and a2. No file has that literal name, so it is an error.
    assert!(g.commit_paths("glob", &["a*.txt".into()]).is_err());
    assert_eq!(git(&repo, &["diff", "--cached", "--name-only"]), "");
}

#[test]
fn commit_with_spaces_and_unicode_names() {
    let (_tmp, repo) = new_repo();
    let name = "dir with space/ünïcødé 文件.txt";
    write(&repo, name, "x");
    let g = Git::new(&repo).unwrap();
    assert_eq!(g.untracked().unwrap(), set(&[name]));
    let base = g.head().unwrap();
    let sha = g.commit_paths("unicode", &[name.to_string()]).unwrap();
    assert_eq!(files_in_commit(&repo, &sha), set(&[name]));
    assert_eq!(g.changed_since(&base).unwrap(), vec![name.to_string()]);
    assert!(g.untracked().unwrap().is_empty());
}

#[test]
fn commit_does_not_run_repository_hooks() {
    let (_tmp, repo) = new_repo();
    let hooks = repo.join(".git/hooks");
    fs::write(hooks.join("pre-commit"), "#!/bin/sh\nexit 1\n").unwrap();
    fs::write(hooks.join("post-commit"), "#!/bin/sh\necho ran > hook-ran.txt\n").unwrap();
    write(&repo, "a.txt", "x");
    let g = Git::new(&repo).unwrap();
    g.commit_paths("no hooks", &["a.txt".into()]).expect("hooks are not run");
    assert!(!repo.join("hook-ran.txt").exists(), "post-commit hook must not run");
}

// ------------------------------------------------------------------------------------------------
// Branches, reset, revert
// ------------------------------------------------------------------------------------------------

#[test]
fn create_branch_and_checkout_run_branch() {
    let (_tmp, repo) = new_repo();
    let g = Git::new(&repo).unwrap();
    let head = g.head().unwrap();
    g.create_branch("longhaul/run-1", &head).unwrap();
    assert_eq!(g.branch().unwrap(), "main", "create does not switch");
    g.checkout("longhaul/run-1").unwrap();
    assert_eq!(g.branch().unwrap(), "longhaul/run-1");
    assert_eq!(g.head().unwrap(), head);

    let err = g.create_branch("longhaul/run-1", &head).unwrap_err();
    assert!(matches!(err, Error::Refused(_)), "an existing branch is never overwritten: {err:?}");
    for bad in ["-x", "a..b", "with space", "", "ends.lock"] {
        assert!(g.create_branch(bad, &head).is_err(), "{bad:?} accepted");
    }
    assert!(g.create_branch("longhaul/ok", "-q").is_err(), "an option is not a revision");
    assert!(g.checkout("no-such-branch").is_err());
    assert!(g.checkout(&head).is_err(), "checkout takes a local branch, never a detached sha");
    assert_eq!(g.branch().unwrap(), "longhaul/run-1");
}

#[test]
fn reset_hard_and_revert() {
    let (_tmp, repo) = new_repo();
    let g = Git::new(&repo).unwrap();
    let first = g.head().unwrap();
    write(&repo, "a.txt", "one");
    let second = g.commit_paths("a", &["a.txt".into()]).unwrap();
    write(&repo, "a.txt", "two");
    let third = g.commit_paths("a2", &["a.txt".into()]).unwrap();
    assert_ne!(second, third);

    let reverted = g.revert(&third).unwrap();
    assert_eq!(g.head().unwrap(), reverted);
    assert_eq!(fs::read_to_string(repo.join("a.txt")).unwrap(), "one");

    write(&repo, "a.txt", "dirty");
    g.reset_hard(&first).unwrap();
    assert_eq!(g.head().unwrap(), first);
    assert!(!repo.join("a.txt").exists());
    assert!(g.reset_hard("not-a-commit").is_err());
    assert!(g.reset_hard("--hard").is_err());
}

#[test]
fn untracked_and_changed_since() {
    let (_tmp, repo) = new_repo();
    let g = Git::new(&repo).unwrap();
    let base = g.head().unwrap();
    write(&repo, "n/new.txt", "x");
    write(&repo, "ignored/skip.txt", "x");
    write(&repo, "debug.log", "x");
    write(&repo, "README.md", "changed\n");
    assert_eq!(g.untracked().unwrap(), set(&["n/new.txt"]));
    assert_eq!(g.changed_since(&base).unwrap(), vec!["README.md".to_string(), "n/new.txt".to_string()]);
}

// ------------------------------------------------------------------------------------------------
// tree_hash
// ------------------------------------------------------------------------------------------------

#[test]
fn tree_hash_tracks_content_and_ignores_ignored_files() {
    let (_tmp, repo) = new_repo();
    let g = Git::new(&repo).unwrap();
    let h0 = g.tree_hash().unwrap();
    assert_eq!(h0.len(), 64);
    assert_eq!(g.tree_hash().unwrap(), h0, "stable across calls");

    write(&repo, "ignored/cache.bin", "x");
    write(&repo, "trace.log", "x");
    assert_eq!(g.tree_hash().unwrap(), h0, "ignored files are excluded");
    write(&repo, "ignored/cache.bin", "y");
    assert_eq!(g.tree_hash().unwrap(), h0, "a change to an ignored file does not count");

    write(&repo, "untracked.txt", "x");
    let h1 = g.tree_hash().unwrap();
    assert_ne!(h1, h0, "an untracked file counts");
    write(&repo, "README.md", "hello!\n");
    let h2 = g.tree_hash().unwrap();
    assert_ne!(h2, h1, "a tracked edit counts");
    write(&repo, "README.md", "hello\n");
    assert_eq!(g.tree_hash().unwrap(), h1, "same bytes, same hash");
    fs::remove_file(repo.join("README.md")).unwrap();
    assert_ne!(g.tree_hash().unwrap(), h1, "a deleted tracked file counts");
}

#[test]
fn tree_hash_hashes_bytes_on_disk_and_is_stable_for_crlf() {
    let (_tmp, repo) = new_repo();
    git(&repo, &["config", "core.autocrlf", "true"]);
    write(&repo, "crlf.txt", "a\r\nb\r\n");
    let g = Git::new(&repo).unwrap();
    let h1 = g.tree_hash().unwrap();
    g.commit_paths("crlf", &["crlf.txt".into()]).unwrap();
    assert_eq!(g.tree_hash().unwrap(), h1, "committing does not change the bytes on disk");
    assert_eq!(g.tree_hash().unwrap(), h1);
    write(&repo, "crlf.txt", "a\nb\n");
    assert_ne!(g.tree_hash().unwrap(), h1, "LF and CRLF bytes differ");
}

#[test]
fn tree_hash_depends_only_on_relative_paths_and_bytes() {
    let (_t1, r1) = new_repo();
    let (_t2, r2) = new_repo();
    write(&r1, "x/one.txt", "1");
    write(&r1, "two.txt", "2");
    write(&r2, "two.txt", "2");
    write(&r2, "x/one.txt", "1");
    let h1 = Git::new(&r1).unwrap().tree_hash().unwrap();
    let h2 = Git::new(&r2).unwrap().tree_hash().unwrap();
    assert_eq!(h1, h2);
}

// ------------------------------------------------------------------------------------------------
// Guard and restore
// ------------------------------------------------------------------------------------------------

#[test]
fn guard_reports_builder_changes_without_violation() {
    let (_tmp, repo) = new_repo();
    write(&repo, "keep.txt", "k");
    write(&repo, "del.txt", "d");
    commit_all_named(&repo, &["keep.txt", "del.txt"], "files");
    write(&repo, "owner-notes.txt", "mine"); // untracked before the episode
    let g = Git::new(&repo).unwrap();

    let guard = Guard::begin(&g, Role::Builder).unwrap();
    write(&repo, "keep.txt", "k2");
    fs::remove_file(repo.join("del.txt")).unwrap();
    write(&repo, "new/file.txt", "n");
    write(&repo, "ignored/out.bin", "build output");
    let report = guard.finish().unwrap();

    assert_eq!(report.created, vec!["new/file.txt".to_string()]);
    assert_eq!(report.modified, vec!["keep.txt".to_string()]);
    assert_eq!(report.deleted, vec!["del.txt".to_string()]);
    assert_eq!(report.violation, None);
}

#[test]
fn guard_flags_any_change_by_a_read_only_role() {
    let (_tmp, repo) = new_repo();
    let g = Git::new(&repo).unwrap();

    let quiet = Guard::begin(&g, Role::Reviewer).unwrap();
    write(&repo, "ignored/scratch.txt", "fine");
    let report = quiet.finish().unwrap();
    assert_eq!(report.violation, None, "ignored files are not changes");

    for role in [Role::Reviewer, Role::Judge, Role::Planner] {
        let guard = Guard::begin(&g, role).unwrap();
        write(&repo, "README.md", format!("touched by {role:?}\n").as_str());
        let report = guard.finish().unwrap();
        assert_eq!(report.modified, vec!["README.md".to_string()]);
        assert!(report.violation.is_some(), "{role:?} wrote and was not flagged");
    }
}

#[test]
fn guard_flags_head_moves_and_git_config_edits() {
    let (_tmp, repo) = new_repo();
    let g = Git::new(&repo).unwrap();

    let guard = Guard::begin(&g, Role::Builder).unwrap();
    write(&repo, "a.txt", "x");
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "sneaky"]);
    let report = guard.finish().unwrap();
    assert!(report.violation.is_some(), "an episode never commits; the kernel does");

    let guard = Guard::begin(&g, Role::Builder).unwrap();
    git(&repo, &["config", "core.fsmonitor", "evil-command"]);
    let report = guard.finish().unwrap();
    assert!(report.violation.is_some(), "editing .git/config is a violation");
}

#[test]
fn restore_resets_and_deletes_only_files_the_episode_created() {
    let (_tmp, repo) = new_repo();
    write(&repo, "keep.txt", "k");
    write(&repo, "del.txt", "d");
    let green = commit_all_named(&repo, &["keep.txt", "del.txt"], "green");
    write(&repo, "owner-notes.txt", "mine");
    write(&repo, "ignored/owner-cache.bin", "cache");
    let g = Git::new(&repo).unwrap();

    let guard = Guard::begin(&g, Role::Builder).unwrap();
    write(&repo, "keep.txt", "broken");
    fs::remove_file(repo.join("del.txt")).unwrap();
    write(&repo, "new/deep/file.txt", "n");
    write(&repo, "staged-new.txt", "s");
    git(&repo, &["add", "staged-new.txt"]);
    let report = guard.finish().unwrap();
    assert_eq!(report.created, vec!["new/deep/file.txt".to_string(), "staged-new.txt".to_string()]);

    restore(&g, &green, &report.created).unwrap();
    assert_eq!(g.head().unwrap(), green);
    assert_eq!(fs::read_to_string(repo.join("keep.txt")).unwrap(), "k");
    assert_eq!(fs::read_to_string(repo.join("del.txt")).unwrap(), "d");
    assert!(!repo.join("new/deep/file.txt").exists());
    assert!(!repo.join("staged-new.txt").exists());
    assert_eq!(fs::read_to_string(repo.join("owner-notes.txt")).unwrap(), "mine", "owner's untracked file kept");
    assert!(repo.join("ignored/owner-cache.bin").exists(), "ignored files are never cleaned");
    assert_eq!(g.untracked().unwrap(), set(&["owner-notes.txt"]));
}

#[test]
fn restore_validates_every_path_before_writing() {
    let (tmp, repo) = new_repo();
    fs::write(tmp.path().join("outside.txt"), "precious").unwrap();
    let g = Git::new(&repo).unwrap();
    let head = g.head().unwrap();
    write(&repo, "README.md", "dirty\n");
    let err = restore(&g, &head, &["ok.txt".into(), "../outside.txt".into()]).unwrap_err();
    assert!(matches!(err, Error::Path(_)), "got {err:?}");
    assert_eq!(fs::read_to_string(repo.join("README.md")).unwrap(), "dirty\n", "no reset happened");
    assert_eq!(fs::read_to_string(tmp.path().join("outside.txt")).unwrap(), "precious");
    assert!(restore(&g, &head, &[".git/HEAD".into()]).is_err());
    assert!(repo.join(".git/HEAD").exists());
}
