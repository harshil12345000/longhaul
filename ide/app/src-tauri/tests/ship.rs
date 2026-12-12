//! End of a job: push a branch, open a pull request through `gh`, delete a finished `longhaul/`
//! branch. Never push to or delete main, never force.

use longhaul_app_lib::ship::{ShipState, validate_push_branch};
use longhaul_app_lib::system::proc::Launcher;
use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(dir).output().expect("git");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A work repo with a local bare "origin" (no network).
fn repos() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let origin = dir.path().join("origin.git");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).expect("work");
    git(dir.path(), &["init", "-q", "--bare", "-b", "main", &origin.to_string_lossy()]);
    git(&work, &["init", "-q", "-b", "main"]);
    git(&work, &["config", "user.email", "t@example.com"]);
    git(&work, &["config", "user.name", "Test"]);
    git(&work, &["config", "commit.gpgsign", "false"]);
    git(&work, &["remote", "add", "origin", &origin.to_string_lossy()]);
    std::fs::write(work.join("a.txt"), "a\n").expect("a");
    git(&work, &["add", "a.txt"]);
    git(&work, &["commit", "-q", "-m", "base"]);
    git(&work, &["push", "-q", "origin", "main"]);
    git(&work, &["checkout", "-q", "-b", "longhaul/run-1"]);
    std::fs::write(work.join("b.txt"), "b\n").expect("b");
    git(&work, &["add", "b.txt"]);
    git(&work, &["commit", "-q", "-m", "work"]);
    (dir, work, origin)
}

#[test]
fn branch_names_that_must_never_be_pushed_are_refused() {
    for bad in ["main", "master", "", "-f", "--force", "refs/heads/main", "HEAD", "a b", "x:main", "+main"] {
        assert!(validate_push_branch(bad).is_err(), "{bad:?}");
    }
    assert!(validate_push_branch("longhaul/run-1").is_ok());
    assert!(validate_push_branch("feature/dark-mode").is_ok());
}

#[tokio::test]
async fn push_sends_the_branch_and_never_main() {
    let (_dir, work, origin) = repos();
    let ship = ShipState::new(None);
    ship.push_branch(&work.to_string_lossy(), "longhaul/run-1").await.expect("push");
    let head = git(&work, &["rev-parse", "HEAD"]);
    assert_eq!(git(&origin, &["rev-parse", "refs/heads/longhaul/run-1"]), head, "the branch reached origin");
    assert_eq!(git(&work, &["rev-parse", "--abbrev-ref", "longhaul/run-1@{upstream}"]), "origin/longhaul/run-1", "tracking is set");

    git(&work, &["checkout", "-q", "main"]);
    std::fs::write(work.join("c.txt"), "c\n").expect("c");
    git(&work, &["add", "c.txt"]);
    git(&work, &["commit", "-q", "-m", "local main"]);
    let main_before = git(&origin, &["rev-parse", "refs/heads/main"]);
    assert!(ship.push_branch(&work.to_string_lossy(), "main").await.is_err());
    assert_eq!(git(&origin, &["rev-parse", "refs/heads/main"]), main_before, "main was not pushed");
    assert!(ship.push_branch(&work.to_string_lossy(), "no-such-branch").await.is_err());
}

#[tokio::test]
async fn delete_only_removes_finished_longhaul_branches() {
    let (_dir, work, _origin) = repos();
    let ship = ShipState::new(None);
    let cwd = work.to_string_lossy().into_owned();
    assert!(ship.branch_delete(&cwd, "longhaul/run-1").await.is_err(), "not the current branch");
    git(&work, &["checkout", "-q", "main"]);
    git(&work, &["branch", "feature-x"]);
    assert!(ship.branch_delete(&cwd, "feature-x").await.is_err(), "only longhaul/ branches");
    assert!(ship.branch_delete(&cwd, "main").await.is_err());
    assert!(ship.branch_delete(&cwd, "longhaul/../main").await.is_err());
    ship.branch_delete(&cwd, "longhaul/run-1").await.expect("delete");
    assert!(!git(&work, &["branch", "--list"]).contains("longhaul/run-1"));
    assert!(git(&work, &["branch", "--list"]).contains("feature-x"));
}

#[tokio::test]
async fn gh_detection_and_pr_create_go_through_the_gh_cli() {
    let (dir, work, _origin) = repos();
    let log = dir.path().join("gh.log");
    let script = dir.path().join("gh.cjs");
    std::fs::write(
        &script,
        format!(
            r#"const fs = require('fs'); const args = process.argv.slice(2);
let body = ''; try {{ body = fs.readFileSync(0, 'utf8'); }} catch {{}}
fs.appendFileSync({log:?}, JSON.stringify({{ args, body }}) + '\n');
if (args[0] === '--version') {{ console.log('gh version 2.83.0 (2026-11-01)'); process.exit(0); }}
if (args[0] === 'auth') {{ process.exit(0); }}
if (args[0] === 'pr' && args[1] === 'create') {{ console.log('Creating pull request...'); console.log('https://github.example/o/r/pull/7'); process.exit(0); }}
process.exit(1);"#,
            log = log.to_string_lossy()
        ),
    )
    .expect("script");
    let ship = ShipState::new(Some(Launcher::node_script(&script)));
    let info = ship.gh_detect().await;
    assert!(info.installed);
    assert_eq!(info.version.as_deref(), Some("2.83.0"));
    assert_eq!(info.logged_in, Some(true));

    let cwd = work.to_string_lossy().into_owned();
    let url = ship.pr_create(&cwd, "longhaul/run-1", "Dark mode", "Adds the switch.\n\nMade with Longhaul.").await.expect("pr");
    assert_eq!(url, "https://github.example/o/r/pull/7");
    let calls: Vec<serde_json::Value> = std::fs::read_to_string(&log).expect("log").lines().map(|l| serde_json::from_str(l).expect("json")).collect();
    let pr = calls.iter().find(|c| c["args"][0] == "pr").expect("pr call");
    let args: Vec<&str> = pr["args"].as_array().expect("args").iter().filter_map(|a| a.as_str()).collect();
    assert_eq!(args, vec!["pr", "create", "--head", "longhaul/run-1", "--title", "Dark mode", "--body-file", "-"]);
    assert_eq!(pr["body"], "Adds the switch.\n\nMade with Longhaul.", "the body goes through stdin");

    assert!(ship.pr_create(&cwd, "main", "x", "y").await.is_err(), "no pull request from main");
    assert!(ship.pr_create(&cwd, "longhaul/run-1", "  ", "y").await.is_err(), "a title is needed");

    let missing = ShipState::new(Some(Launcher::new(dir.path().join("no-gh.exe"))));
    let none = missing.gh_detect().await;
    assert!(!none.installed && none.version.is_none());
    assert!(missing.pr_create(&cwd, "longhaul/run-1", "t", "b").await.is_err());
}

// ---- PR and CI status: `gh pr view <branch> --json ...`, read only, through a fake gh. ----

use longhaul_app_lib::ship::{PrCheckState, PrReview, PrState, parse_pr_status};

/// The exact fields asked of `gh pr view` (names checked against `gh pr view --help`, JSON FIELDS).
const PR_FIELDS: &str = "number,url,state,isDraft,statusCheckRollup,reviewDecision,mergeable,reviewRequests";

/// A fake `gh` that logs its arguments and answers `pr view` with `stdout`, `stderr` and `code`.
fn fake_gh(dir: &Path, name: &str, stdout: &str, stderr: &str, code: i32) -> (ShipState, std::path::PathBuf) {
    let log = dir.join(format!("{name}.log"));
    let script = dir.join(format!("{name}.cjs"));
    std::fs::write(
        &script,
        format!(
            r#"const fs = require('fs'); const args = process.argv.slice(2);
fs.appendFileSync({log:?}, JSON.stringify({{ args, env: {{ prompt: process.env.GH_PROMPT_DISABLED || null }} }}) + '\n');
if (args[0] === 'pr' && args[1] === 'view') {{ process.stdout.write({stdout:?}); process.stderr.write({stderr:?}); process.exit({code}); }}
process.exit(1);"#,
            log = log.to_string_lossy()
        ),
    )
    .expect("script");
    (ShipState::new(Some(Launcher::node_script(&script))), log)
}

fn calls(log: &Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(log).unwrap_or_default().lines().map(|l| serde_json::from_str(l).expect("json")).collect()
}

const OPEN_PR: &str = r#"{"number":12,"url":"https://github.example/o/r/pull/12","state":"OPEN","isDraft":false,
"mergeable":"MERGEABLE","reviewDecision":"REVIEW_REQUIRED","reviewRequests":[{"login":"reviewer-one"}],
"statusCheckRollup":[
 {"__typename":"CheckRun","name":"build","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://ci.example/1"},
 {"__typename":"CheckRun","name":"test","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://ci.example/2"},
 {"__typename":"CheckRun","name":"lint","status":"IN_PROGRESS","conclusion":"","detailsUrl":"https://ci.example/3"},
 {"__typename":"StatusContext","context":"deploy/preview","state":"SUCCESS","targetUrl":"https://preview.example"},
 {"__typename":"StatusContext","context":"coverage","state":"ERROR","targetUrl":null}
]}"#;

#[tokio::test]
async fn pr_status_reads_an_open_pr_with_mixed_checks() {
    let (dir, work, _origin) = repos();
    let (ship, log) = fake_gh(dir.path(), "open", OPEN_PR, "", 0);
    let s = ship.pr_status(&work.to_string_lossy(), "longhaul/run-1").await.expect("status").expect("a PR");
    assert_eq!(s.number, 12);
    assert_eq!(s.url, "https://github.example/o/r/pull/12");
    assert_eq!(s.state, PrState::Open);
    assert!(!s.draft);
    assert_eq!(s.mergeable, Some(true));
    assert_eq!(s.review, PrReview::Requested);
    assert_eq!((s.checks.passing, s.checks.failing, s.checks.pending, s.checks.total), (2, 2, 1, 5));
    let by: Vec<(&str, PrCheckState, Option<&str>)> = s.checks.items.iter().map(|i| (i.name.as_str(), i.state, i.url.as_deref())).collect();
    assert_eq!(
        by,
        vec![
            ("test", PrCheckState::Failing, Some("https://ci.example/2")),
            ("coverage", PrCheckState::Failing, None),
            ("lint", PrCheckState::Pending, Some("https://ci.example/3")),
            ("build", PrCheckState::Passing, Some("https://ci.example/1")),
            ("deploy/preview", PrCheckState::Passing, Some("https://preview.example")),
        ],
        "failing first, then pending, then passing"
    );

    let c = calls(&log);
    assert_eq!(c.len(), 1, "one gh call, nothing else");
    let args: Vec<&str> = c[0]["args"].as_array().expect("args").iter().filter_map(|a| a.as_str()).collect();
    assert_eq!(args, vec!["pr", "view", "longhaul/run-1", "--json", PR_FIELDS]);
    assert_eq!(c[0]["env"]["prompt"], "1", "gh never prompts");
}

#[test]
fn pr_status_maps_merged_closed_draft_reviews_and_conflicts() {
    let merged = parse_pr_status(r#"{"number":3,"url":"https://g/p/3","state":"MERGED","isDraft":false,"mergeable":"UNKNOWN","reviewDecision":"APPROVED","reviewRequests":[],"statusCheckRollup":[]}"#).expect("merged");
    assert_eq!(merged.state, PrState::Merged);
    assert_eq!(merged.review, PrReview::Approved);
    assert_eq!(merged.mergeable, None);
    assert_eq!(merged.checks.total, 0);

    let closed = parse_pr_status(r#"{"number":4,"url":"https://g/p/4","state":"CLOSED","isDraft":true,"mergeable":"CONFLICTING","reviewDecision":"CHANGES_REQUESTED","reviewRequests":[],"statusCheckRollup":null}"#).expect("closed");
    assert_eq!(closed.state, PrState::Closed);
    assert!(closed.draft);
    assert_eq!(closed.mergeable, Some(false));
    assert_eq!(closed.review, PrReview::Changes);

    let quiet = parse_pr_status(r#"{"number":5,"url":"https://g/p/5","state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","reviewDecision":"","reviewRequests":[]}"#).expect("no review");
    assert_eq!(quiet.review, PrReview::None);
    let asked = parse_pr_status(r#"{"number":6,"url":"https://g/p/6","state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","reviewDecision":"","reviewRequests":[{"login":"a"}]}"#).expect("asked");
    assert_eq!(asked.review, PrReview::Requested, "a reviewer was asked even without a required review");

    // Every conclusion GitHub documents lands in one of the three states.
    let rollup = |conclusion: &str, status: &str| {
        let j = format!(r#"{{"number":1,"url":"https://g/p/1","state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","reviewDecision":"","reviewRequests":[],"statusCheckRollup":[{{"__typename":"CheckRun","name":"c","status":"{status}","conclusion":"{conclusion}","detailsUrl":""}}]}}"#);
        parse_pr_status(&j).expect("rollup").checks.items[0].state
    };
    for c in ["SUCCESS", "NEUTRAL", "SKIPPED"] {
        assert_eq!(rollup(c, "COMPLETED"), PrCheckState::Passing, "{c}");
    }
    for c in ["FAILURE", "TIMED_OUT", "CANCELLED", "ACTION_REQUIRED", "STARTUP_FAILURE", "STALE"] {
        assert_eq!(rollup(c, "COMPLETED"), PrCheckState::Failing, "{c}");
    }
    for s in ["QUEUED", "IN_PROGRESS", "PENDING", "REQUESTED", "WAITING"] {
        assert_eq!(rollup("", s), PrCheckState::Pending, "{s}");
    }
    assert!(parse_pr_status("not json").is_err());
    assert!(parse_pr_status(r#"{"number":1,"url":"javascript:alert(1)","state":"OPEN"}"#).is_err(), "only https links");
}

#[test]
fn pr_status_output_is_bounded() {
    let items: Vec<String> = (0..500)
        .map(|i| format!(r#"{{"__typename":"CheckRun","name":"{}","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://ci/{i}"}}"#, "n".repeat(400)))
        .collect();
    let j = format!(r#"{{"number":1,"url":"https://g/p/1","state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","reviewDecision":"","reviewRequests":[],"statusCheckRollup":[{}]}}"#, items.join(","));
    let s = parse_pr_status(&j).expect("big");
    assert_eq!(s.checks.total, 500, "counts cover every check");
    assert_eq!(s.checks.passing, 500);
    assert!(s.checks.items.len() <= 50, "at most 50 items kept");
    assert!(s.checks.items.iter().all(|i| i.name.chars().count() <= 120), "names are cut");
    assert!(parse_pr_status(&"x".repeat(3 * 1024 * 1024)).is_err(), "huge output is refused");
}

#[tokio::test]
async fn pr_status_is_none_when_the_branch_has_no_pr() {
    let (dir, work, _origin) = repos();
    let (ship, _log) = fake_gh(dir.path(), "nopr", "", "no pull requests found for branch \"longhaul/run-1\"\n", 1);
    assert_eq!(ship.pr_status(&work.to_string_lossy(), "longhaul/run-1").await.expect("ok"), None);
}

#[tokio::test]
async fn pr_status_says_sign_in_when_gh_is_logged_out_and_never_echoes_a_token() {
    let (dir, work, _origin) = repos();
    let cwd = work.to_string_lossy().into_owned();
    let (ship, _) = fake_gh(dir.path(), "out", "", "To get started with GitHub CLI, please run:  gh auth login\n", 4);
    let e = ship.pr_status(&cwd, "longhaul/run-1").await.expect_err("logged out");
    assert!(e.contains("gh auth login") && e.starts_with("Sign in"), "{e}");

    let (ship, _) = fake_gh(dir.path(), "tok", "", "HTTP 401: Bad credentials for token gho_abcdefghijklmnopqrstuvwxyz0123456789\n", 1);
    let e = ship.pr_status(&cwd, "longhaul/run-1").await.expect_err("bad token");
    assert!(!e.contains("gho_abcdefghijklmnop"), "the token is never shown: {e}");

    let (ship, _) = fake_gh(dir.path(), "other", "", &format!("{}\n", "z".repeat(2000)), 1);
    let e = ship.pr_status(&cwd, "longhaul/run-1").await.expect_err("other");
    assert!(e.chars().count() <= 240, "errors are short");
}

#[tokio::test]
async fn pr_status_needs_gh_and_a_plain_branch() {
    let (dir, work, _origin) = repos();
    let cwd = work.to_string_lossy().into_owned();
    let missing = ShipState::new(Some(Launcher::new(dir.path().join("no-gh.exe"))));
    let e = missing.pr_status(&cwd, "longhaul/run-1").await.expect_err("no gh");
    assert!(e.contains("gh") && e.contains("not installed"), "{e}");

    let (ship, log) = fake_gh(dir.path(), "refuse", OPEN_PR, "", 0);
    for bad in ["--web", "-w", "a b", "x:main", ""] {
        assert!(ship.pr_status(&cwd, bad).await.is_err(), "{bad:?}");
    }
    assert!(calls(&log).is_empty(), "a bad branch never reaches gh");
}

#[test]
fn ship_module_never_merges_or_turns_on_auto_merge() {
    let src = include_str!("../src/ship/mod.rs");
    for banned in ["\"merge\"", "--auto", "--admin", "\"--squash\"", "\"--rebase\""] {
        assert!(!src.contains(banned), "ship/mod.rs must not contain {banned}");
    }
}
