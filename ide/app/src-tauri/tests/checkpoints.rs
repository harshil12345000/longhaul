//! Checkpoints and rewind v1: a snapshot of the working tree at the start of each chat turn (a tree
//! object written through a private index: no refs, the owner's index untouched), the list of files that
//! differ since, and a restore by file name that deletes what the turn added.

use longhaul_app_lib::chat::checkpoint::{FileChange, apply_rewind, plan_rewind, snapshot};
use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(dir).output().expect("git");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let d = dir.path();
    git(d, &["init", "-q", "-b", "main"]);
    // Pin line endings: Git for Windows turns on core.autocrlf system wide, which would rewrite LF as CRLF on restore.
    git(d, &["config", "core.autocrlf", "false"]);
    git(d, &["config", "user.email", "t@example.com"]);
    git(d, &["config", "user.name", "Test"]);
    git(d, &["config", "commit.gpgsign", "false"]);
    std::fs::write(d.join(".gitignore"), "*.log\n").expect("ignore");
    std::fs::write(d.join("a.txt"), "a1\n").expect("a");
    std::fs::write(d.join("b.txt"), "b1\n").expect("b");
    std::fs::create_dir_all(d.join("src")).expect("src");
    std::fs::write(d.join("src/c.txt"), "c1\n").expect("c");
    git(d, &["add", ".gitignore", "a.txt", "b.txt", "src/c.txt"]);
    git(d, &["commit", "-q", "-m", "base"]);
    dir
}

fn read(d: &Path, f: &str) -> Option<String> {
    std::fs::read_to_string(d.join(f)).ok()
}

#[tokio::test]
async fn rewind_restores_edits_deletions_and_removes_added_files() {
    let dir = repo();
    let d = dir.path();
    // State before the turn: an edit, a staged edit and an untracked file the owner already had.
    std::fs::write(d.join("a.txt"), "a2 before the turn\n").expect("a");
    std::fs::write(d.join("src/c.txt"), "c2 staged\n").expect("c");
    git(d, &["add", "src/c.txt"]);
    std::fs::write(d.join("notes.txt"), "mine\n").expect("notes");
    let refs_before = git(d, &["for-each-ref"]);
    let staged_before = git(d, &["diff", "--cached"]);

    let snap = snapshot(d).await.expect("snapshot").expect("a git repo");
    assert_eq!(git(d, &["for-each-ref"]), refs_before, "no new refs");
    assert!(git(d, &["stash", "list"]).is_empty(), "no stash entries");
    assert_eq!(git(d, &["diff", "--cached"]), staged_before, "the owner's index is untouched");

    // The turn: edits through any tool, including Bash.
    std::fs::write(d.join("a.txt"), "a3 by the turn\n").expect("a");
    std::fs::remove_file(d.join("b.txt")).expect("b");
    std::fs::write(d.join("notes.txt"), "changed by the turn\n").expect("notes");
    std::fs::create_dir_all(d.join("new")).expect("new");
    std::fs::write(d.join("new/n.txt"), "added\n").expect("n");
    std::fs::write(d.join("debug.log"), "ignored\n").expect("log");

    let plan = plan_rewind(d, &snap).await.expect("plan");
    let got: Vec<(&str, FileChange)> = plan.iter().map(|f| (f.path.as_str(), f.change)).collect();
    assert_eq!(
        got,
        vec![("a.txt", FileChange::Modified), ("b.txt", FileChange::Deleted), ("new/n.txt", FileChange::Added), ("notes.txt", FileChange::Modified)],
        "ignored files are not part of it"
    );
    assert_eq!(read(d, "a.txt").as_deref(), Some("a3 by the turn\n"), "planning changes nothing");

    apply_rewind(d, &snap, &plan).await.expect("rewind");
    assert_eq!(read(d, "a.txt").as_deref(), Some("a2 before the turn\n"));
    assert_eq!(read(d, "b.txt").as_deref(), Some("b1\n"));
    assert_eq!(read(d, "notes.txt").as_deref(), Some("mine\n"), "untracked files are restored too");
    assert_eq!(read(d, "src/c.txt").as_deref(), Some("c2 staged\n"));
    assert!(!d.join("new/n.txt").exists(), "a file the turn added is deleted");
    assert_eq!(read(d, "debug.log").as_deref(), Some("ignored\n"), "ignored files are never touched");
    assert_eq!(git(d, &["diff", "--cached"]), staged_before, "the index is untouched by the rewind");
    assert_eq!(git(d, &["for-each-ref"]), refs_before);
    assert!(plan_rewind(d, &snap).await.expect("plan again").is_empty(), "back at the checkpoint");
}

#[tokio::test]
async fn rewind_refuses_paths_outside_the_project_and_non_repositories() {
    let plain = tempfile::tempdir().expect("tempdir");
    assert!(snapshot(plain.path()).await.expect("no error").is_none(), "no checkpoint outside git");

    let dir = repo();
    let d = dir.path();
    let snap = snapshot(d).await.expect("snapshot").expect("repo");
    let evil = vec![longhaul_app_lib::chat::checkpoint::RewindFile { path: "../outside.txt".into(), change: FileChange::Added }];
    let outside = d.parent().expect("parent").join("outside.txt");
    std::fs::write(&outside, "keep").expect("outside");
    assert!(apply_rewind(d, &snap, &evil).await.is_err(), "a path that leaves the project is refused");
    assert!(outside.exists());
    let _ = std::fs::remove_file(outside);
}

#[tokio::test]
async fn a_repository_without_commits_still_snapshots() {
    let dir = tempfile::tempdir().expect("tempdir");
    let d = dir.path();
    git(d, &["init", "-q", "-b", "main"]);
    // Pin line endings: Git for Windows turns on core.autocrlf system wide, which would rewrite LF as CRLF on restore.
    git(d, &["config", "core.autocrlf", "false"]);
    std::fs::write(d.join("first.txt"), "1\n").expect("first");
    let snap = snapshot(d).await.expect("snapshot").expect("repo");
    std::fs::write(d.join("first.txt"), "2\n").expect("edit");
    std::fs::write(d.join("second.txt"), "new\n").expect("second");
    let plan = plan_rewind(d, &snap).await.expect("plan");
    apply_rewind(d, &snap, &plan).await.expect("rewind");
    assert_eq!(read(d, "first.txt").as_deref(), Some("1\n"));
    assert!(!d.join("second.txt").exists());
}
