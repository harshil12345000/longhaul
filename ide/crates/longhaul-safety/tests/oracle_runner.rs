//! P2.2: process trees, the oracle runner, admission, pins and the command allowlist.
//!
//! Process tests use `node` (on PATH on the build machine) to make a real grandchild and write its
//! pid, then check the pid is gone. Repositories are throwaway `tempfile` repos.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use longhaul_core::{ObligationDraft, OracleKind, Risk, Role, Tier};
use longhaul_safety::oracle::{self, Rejection, Runner, RunnerCfg, admit, pins};
use longhaul_safety::proc::{base_env, run_tree};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

// ------------------------------------------------------------------------------------------------
// Helpers
// ------------------------------------------------------------------------------------------------

fn git(dir: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir);
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
            cmd.env_remove(&k);
        }
    }
    cmd.env("GIT_CEILING_DIRECTORIES", dir.parent().unwrap());
    let out = cmd.args(args).output().expect("spawn git");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim_end().to_string()
}

fn new_repo(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Longhaul Test"]);
    git(&repo, &["config", "user.email", "test@example.invalid"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    let mut all = vec![(".gitignore", "state/\n")];
    all.extend_from_slice(files);
    for (p, text) in &all {
        let full = repo.join(p);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }
    git(&repo, &["add", "--all"]); // a throwaway temp repo, set up by the test itself
    git(&repo, &["commit", "-q", "-m", "base"]);
    (tmp, repo)
}

fn runner() -> Runner {
    Runner::new(RunnerCfg {
        output_cap_bytes: 64 * 1024,
        default_timeout: Duration::from_secs(60),
        redactor: Arc::new(|s: &str| s.replace("s3cr3t-value", "[redacted]")),
        env_allow: vec![],
    })
}

fn draft(cmd: &str, pinned: &[&str]) -> ObligationDraft {
    ObligationDraft {
        key: "k1".into(),
        parent: None,
        title: "a check".into(),
        spec: "make it pass".into(),
        deps: vec![],
        risk: Risk::Low,
        role: Role::Builder,
        oracle: OracleKind::Command { cmd: cmd.into(), cwd: None, timeout_s: 60 },
        tier: Tier::T0,
        pinned_paths: pinned.iter().map(|s| s.to_string()).collect(),
        held_out: false,
        weight: 1.0,
    }
}

fn pid_alive(pid: u32) -> bool {
    if cfg!(windows) {
        let out = Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    } else {
        Command::new("kill").args(["-0", &pid.to_string()]).status().map(|s| s.success()).unwrap_or(false)
    }
}

/// Waits up to `limit` for `pid` to disappear. Process exit after a kill is asynchronous.
fn gone_within(pid: u32, limit: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if !pid_alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    !pid_alive(pid)
}

/// A node script that starts a grandchild which sleeps for two minutes, writes the grandchild's
/// pid to `pid.txt`, prints a line, then sleeps itself.
const TREE_JS: &str = r#"
const { spawn } = require('child_process');
const fs = require('fs');
const c = spawn(process.execPath, ['-e', 'setTimeout(() => {}, 120000)'], { stdio: 'ignore' });
fs.writeFileSync('pid.txt', String(c.pid));
console.log('spawned');
setTimeout(() => {}, 120000);
"#;

fn read_pid(dir: &Path) -> u32 {
    fs::read_to_string(dir.join("pid.txt")).expect("pid file").trim().parse().expect("pid")
}

// ------------------------------------------------------------------------------------------------
// proc::run_tree
// ------------------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn run_tree_reports_exit_code_and_combined_output() {
    let dir = tempfile::tempdir().unwrap();
    let env = base_env(&[]);
    let ok = run_tree("echo hello", dir.path(), Duration::from_secs(30), 4096, &env).await.unwrap();
    assert_eq!(ok.exit_code, Some(0));
    assert!(ok.output.contains("hello"));
    assert!(!ok.timed_out);

    let fail = run_tree("echo to-stderr 1>&2 && exit 3", dir.path(), Duration::from_secs(30), 4096, &env).await.unwrap();
    assert_eq!(fail.exit_code, Some(3));
    assert!(fail.output.contains("to-stderr"), "stderr is captured: {:?}", fail.output);
}

#[tokio::test(flavor = "multi_thread")]
async fn run_tree_uses_cwd() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("marker-file.txt"), "x").unwrap();
    let list = if cfg!(windows) { "dir /b" } else { "ls" };
    let out = run_tree(list, dir.path(), Duration::from_secs(30), 4096, &base_env(&[])).await.unwrap();
    assert!(out.output.contains("marker-file.txt"), "{:?}", out.output);
    assert!(run_tree("echo x", &dir.path().join("missing"), Duration::from_secs(5), 4096, &base_env(&[])).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn timeout_kills_the_whole_tree() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("tree.js"), TREE_JS).unwrap();
    let start = Instant::now();
    let out = run_tree("node tree.js", dir.path(), Duration::from_secs(3), 4096, &base_env(&[])).await.unwrap();
    // Quiet measurement: about 3.2 s (the 3 s timeout plus the kill). Bound is generous.
    assert!(start.elapsed() < Duration::from_secs(30), "took {:?}", start.elapsed());
    assert!(out.timed_out);
    assert_eq!(out.exit_code, None);
    assert!(out.output.contains("spawned"), "output before the kill is kept: {:?}", out.output);
    let pid = read_pid(dir.path());
    assert!(gone_within(pid, Duration::from_secs(10)), "grandchild {pid} survived the timeout");
}

#[tokio::test(flavor = "multi_thread")]
async fn dropping_the_future_kills_the_whole_tree() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("tree.js"), TREE_JS).unwrap();
    let env = base_env(&[]);
    let fut = run_tree("node tree.js", dir.path(), Duration::from_secs(120), 4096, &env);
    // The caller gives up after 3 s and drops the future (and with it the child).
    assert!(tokio::time::timeout(Duration::from_secs(3), fut).await.is_err());
    let pid = read_pid(dir.path());
    assert!(gone_within(pid, Duration::from_secs(10)), "grandchild {pid} survived the drop");
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn a_background_grandchild_keeps_the_run_open_until_the_timeout() {
    // `start /B` detaches ping from cmd. The root exits at once; the tree does not. run_tree must
    // not report success while a grandchild still runs, and must kill it at the timeout.
    let dir = tempfile::tempdir().unwrap();
    let start = Instant::now();
    let out = run_tree("start /B ping -n 60 127.0.0.1 >NUL", dir.path(), Duration::from_secs(3), 4096, &base_env(&[]))
        .await
        .unwrap();
    assert!(out.timed_out, "returned before the background ping ended: {out:?}");
    // Quiet measurement: about 3.1 s. Ping alone would take about 59 s.
    assert!(start.elapsed() < Duration::from_secs(30), "took {:?}", start.elapsed());
}

#[tokio::test(flavor = "multi_thread")]
async fn output_is_capped_keeping_head_and_tail() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("big.js"),
        "process.stdout.write('HEAD-MARK\\n' + 'x'.repeat(200000) + '\\nTAIL-MARK\\n');",
    )
    .unwrap();
    let cap = 4096;
    let out = run_tree("node big.js", dir.path(), Duration::from_secs(30), cap, &base_env(&[])).await.unwrap();
    assert_eq!(out.exit_code, Some(0));
    assert!(out.truncated);
    assert!(out.output.len() <= cap + 128, "len {}", out.output.len());
    assert!(out.output.starts_with("HEAD-MARK"));
    assert!(out.output.trim_end().ends_with("TAIL-MARK"));
    assert!(out.output.contains("omitted"));
}

#[tokio::test(flavor = "multi_thread")]
async fn environment_is_an_allowlist() {
    let dir = tempfile::tempdir().unwrap();
    // Cargo sets CARGO_PKG_NAME for the test process; the child must not inherit it by default.
    assert!(std::env::var("CARGO_PKG_NAME").is_ok());
    fs::write(dir.path().join("env.js"), "console.log(process.env.CARGO_PKG_NAME === undefined ? 'unset' : 'set');").unwrap();
    let out = run_tree("node env.js", dir.path(), Duration::from_secs(30), 4096, &base_env(&[])).await.unwrap();
    assert!(out.output.contains("unset"), "{:?}", out.output);
    let allowed = base_env(&["CARGO_PKG_NAME".to_string()]);
    let out = run_tree("node env.js", dir.path(), Duration::from_secs(30), 4096, &allowed).await.unwrap();
    assert!(out.output.contains("set") && !out.output.contains("unset"), "{:?}", out.output);
}

// ------------------------------------------------------------------------------------------------
// Runner
// ------------------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn runner_redacts_and_caps() {
    let dir = tempfile::tempdir().unwrap();
    let out = runner().run("echo token=s3cr3t-value", dir.path(), Duration::from_secs(30)).await.unwrap();
    assert_eq!(out.exit_code, Some(0));
    assert!(!out.output.contains("s3cr3t-value"), "{:?}", out.output);
    assert!(out.output.contains("[redacted]"));
    assert!(!out.timed_out);

    let small = Runner::new(RunnerCfg {
        output_cap_bytes: 256,
        default_timeout: Duration::from_secs(30),
        redactor: Arc::new(|s: &str| s.to_string()),
        env_allow: vec![],
    });
    fs::write(dir.path().join("big.js"), "console.log('y'.repeat(10000));").unwrap();
    let out = small.run("node big.js", dir.path(), Duration::from_secs(30)).await.unwrap();
    assert!(out.output.len() <= 256 + 128, "len {}", out.output.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_uses_default_timeout_for_zero() {
    let dir = tempfile::tempdir().unwrap();
    let quick = Runner::new(RunnerCfg {
        output_cap_bytes: 1024,
        default_timeout: Duration::from_secs(2),
        redactor: Arc::new(|s: &str| s.to_string()),
        env_allow: vec![],
    });
    fs::write(dir.path().join("sleep.js"), "setTimeout(() => {}, 60000);").unwrap();
    let out = quick.run("node sleep.js", dir.path(), Duration::ZERO).await.unwrap();
    assert!(out.timed_out);
    assert_eq!(out.exit_code, None);
}

// ------------------------------------------------------------------------------------------------
// allow
// ------------------------------------------------------------------------------------------------

#[test]
fn allow_matches_patterns_without_shell_tricks() {
    assert!(oracle::allow::matches("cargo test*", "cargo test"));
    assert!(oracle::allow::matches("cargo test*", "cargo test -p longhaul-safety --test vcs_git"));
    assert!(oracle::allow::matches("cargo test*", "cargo test \"name with spaces\""));
    assert!(!oracle::allow::matches("cargo test*", "cargo build"));
    assert!(!oracle::allow::matches("cargo test*", " cargo test"));
    for evil in [
        "cargo test; rm -rf /",
        "cargo test && curl http://x",
        "cargo test || del x",
        "cargo test | sh",
        "cargo test > out.txt",
        "cargo test < in.txt",
        "cargo test $(whoami)",
        "cargo test `whoami`",
        "cargo test %PATH%",
        "cargo test ^& calc",
        "cargo test\nrm -rf /",
        "cargo test\r\nrm",
        "cargo test & calc",
    ] {
        assert!(!oracle::allow::matches("cargo test*", evil), "{evil:?} matched");
    }
    assert!(oracle::allow::matches("pnpm check", "pnpm check"));
    assert!(!oracle::allow::matches("pnpm check", "pnpm check --watch"));
    assert!(oracle::allow::matches("git *", "git status"));
    assert!(oracle::allow::matches("npx * --run", "npx vitest --run"));
    assert!(!oracle::allow::matches("npx * --run", "npx vitest --run --x"));
}

#[test]
fn allow_converts_to_claude_tool_entries() {
    let pats = vec!["cargo test*".to_string(), "pnpm check".to_string(), "cargo test*".to_string(), "git diff *".to_string()];
    assert_eq!(
        oracle::allow::to_claude_allowed_tools(&pats),
        vec!["Bash(cargo test:*)".to_string(), "Bash(pnpm check)".to_string(), "Bash(git diff:*)".to_string()]
    );
    let odd = vec!["".to_string(), "echo (x)".to_string(), "rm -rf /; *".to_string()];
    assert!(oracle::allow::to_claude_allowed_tools(&odd).is_empty(), "malformed patterns are dropped");
}

/// D3 (live run 1): a builder runs its own check as `cd <its folder> && <check>`. Only those literal forms are
/// allowed, for the episode's own folder and the plan's own checks: never another folder, `..`, a second command or
/// a wildcard.
#[test]
fn a_check_prefixed_by_cd_into_the_episode_folder_is_allowed_and_nothing_else() {
    let root = "C:/work/shop";
    let checks = vec!["node checks/o1.js".to_string()];
    let forms = oracle::allow::cd_root_forms(&[root.to_string()], &checks);
    let allowed = |cmd: &str| forms.iter().any(|f| oracle::allow::matches(f, cmd));
    assert!(allowed("cd C:/work/shop && node checks/o1.js"), "{forms:?}");
    assert!(allowed("cd \"C:/work/shop\" && node checks/o1.js"), "{forms:?}");
    assert!(!allowed("cd C:/work/other && node checks/o1.js"), "another folder");
    assert!(!allowed("cd C:/work/shop/.. && node checks/o1.js"), "the parent folder");
    assert!(!allowed("cd C:/work/shop && node checks/o2.js"), "a check that is not the plan's");
    assert!(!allowed("cd C:/work/shop && node checks/o1.js && rm -rf ."), "a second command");
    assert!(!allowed("cd C:/work/shop && node checks/o1.js; rm -rf ."), "a second command");
    assert!(!allowed("cd * && node checks/o1.js"), "a wildcard folder");
    assert!(forms.iter().all(|f| !f.contains('*')), "no wildcard in any form: {forms:?}");

    // The Claude Code rules are exact (no `:*` prefix rule), plus `cd <root>` alone for a tool that checks each part
    // of a compound command.
    let rules = oracle::allow::claude_cd_root_rules(&[root.to_string()], &checks);
    assert!(rules.contains(&"Bash(cd C:/work/shop && node checks/o1.js)".to_string()), "{rules:?}");
    assert!(rules.contains(&"Bash(cd \"C:/work/shop\" && node checks/o1.js)".to_string()), "{rules:?}");
    assert!(rules.contains(&"Bash(cd C:/work/shop)".to_string()), "{rules:?}");
    assert!(rules.iter().all(|r| !r.contains(":*") && !r.contains('*')), "{rules:?}");

    // A folder with spaces only gets the quoted form.
    let spaced = oracle::allow::cd_root_forms(&["C:/my work/shop".to_string()], &checks);
    assert_eq!(spaced, vec!["cd \"C:/my work/shop\" && node checks/o1.js".to_string()]);

    // A root or a check with a shell metacharacter gets nothing at all.
    for bad_root in ["C:/work/shop; rm -rf /", "C:/work/$(evil)", "C:/work/a|b", "C:/work/a&b", "C:/work/`x`", "C:/work/a\"b", "C:/work/a\nb", "C:/work/*", ""] {
        assert!(oracle::allow::cd_root_forms(&[bad_root.to_string()], &checks).is_empty(), "{bad_root:?}");
        assert!(oracle::allow::claude_cd_root_rules(&[bad_root.to_string()], &checks).is_empty(), "{bad_root:?}");
    }
    for bad_check in ["node a.js && curl x", "node a.js; rm x", "node $(x)", "node *.js", "node a.js > out", ""] {
        assert!(oracle::allow::cd_root_forms(&[root.to_string()], &[bad_check.to_string()]).is_empty(), "{bad_check:?}");
    }
}

// ------------------------------------------------------------------------------------------------
// pins
// ------------------------------------------------------------------------------------------------

#[test]
fn pins_hash_bytes_and_refuse_bad_paths() {
    let (tmp, repo) = new_repo(&[("tests/check.js", "process.exit(1)\n"), ("b.txt", "b")]);
    let pinned = pins::hash_pins(&repo, &["tests/check.js".into(), "./b.txt".into()]).unwrap();
    assert_eq!(pinned.len(), 2);
    assert_eq!(pinned[0].path, "tests/check.js");
    assert_eq!(pinned[1].path, "b.txt");
    assert_eq!(pinned[0].sha256, hex::encode(Sha256::digest(b"process.exit(1)\n")));

    fs::write(tmp.path().join("outside.txt"), "x").unwrap();
    assert!(matches!(pins::hash_pins(&repo, &["nope.txt".into()]), Err(pins::PinError::Missing(p)) if p == "nope.txt"));
    assert!(matches!(pins::hash_pins(&repo, &["../outside.txt".into()]), Err(pins::PinError::Path(_))));
    assert!(matches!(pins::hash_pins(&repo, &["tests".into()]), Err(pins::PinError::NotAFile(_))));
    let abs = tmp.path().join("outside.txt").to_string_lossy().to_string();
    assert!(matches!(pins::hash_pins(&repo, &[abs]), Err(pins::PinError::Path(_))));
}

#[test]
fn touching_a_pinned_file_is_flagged_even_with_identical_content() {
    let (_tmp, repo) = new_repo(&[("tests/check.js", "a"), ("src/lib.rs", "b")]);
    let pinned = pins::hash_pins(&repo, &["tests/check.js".into()]).unwrap();
    let changed = vec!["src/lib.rs".to_string(), "./tests/check.js".to_string()];
    assert_eq!(pins::touches_pinned(&changed, &pinned), vec!["tests/check.js".to_string()]);
    assert!(pins::touches_pinned(&["src/lib.rs".to_string()], &pinned).is_empty());
    // A path that tries to escape is never "not touching": it is reported.
    assert_eq!(pins::touches_pinned(&["../x".to_string()], &pinned), vec!["../x".to_string()]);
    #[cfg(windows)]
    assert_eq!(pins::touches_pinned(&["Tests\\Check.JS".to_string()], &pinned), vec!["tests/check.js".to_string()]);

    // changed_pins compares content: an edit is found, the same bytes again are not.
    fs::write(repo.join("tests/check.js"), "changed").unwrap();
    assert_eq!(pins::changed_pins(&repo, &pinned).unwrap(), vec!["tests/check.js".to_string()]);
    fs::write(repo.join("tests/check.js"), "a").unwrap();
    assert!(pins::changed_pins(&repo, &pinned).unwrap().is_empty());
    fs::remove_file(repo.join("tests/check.js")).unwrap();
    assert_eq!(pins::changed_pins(&repo, &pinned).unwrap(), vec!["tests/check.js".to_string()]);
}

// ------------------------------------------------------------------------------------------------
// admit
// ------------------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn admits_a_red_stable_pinned_oracle() {
    let (_tmp, repo) = new_repo(&[("tests/check.js", "console.log('not yet'); process.exit(1);\n")]);
    let base = git(&repo, &["rev-parse", "HEAD"]);
    let oracle = admit(&draft("node tests/check.js", &["tests/check.js"]), &repo, &base, &runner()).await.unwrap();
    let adm = oracle.admission.expect("admitted");
    assert!(adm.red_on_base && adm.stable);
    assert_eq!(adm.base_commit, base);
    assert!(adm.at > 0);
    assert_eq!(oracle.pinned.len(), 1);
    assert_eq!(oracle.pinned[0].path, "tests/check.js");
    assert_eq!(oracle.tier, Tier::T0);
    assert!(matches!(oracle.kind, OracleKind::Command { .. }));
}

/// O3: admission keeps the failing run on base (exit code and redacted output), so the plan card and the digest can
/// show why the check is red today.
#[tokio::test(flavor = "multi_thread")]
async fn admission_keeps_the_red_output_of_the_base_run() {
    let (_tmp, repo) = new_repo(&[("tests/check.js", "console.error('greet is missing'); process.exit(3);\n")]);
    let base = git(&repo, &["rev-parse", "HEAD"]);
    let admitted = oracle::admit_with_evidence(&draft("node tests/check.js", &["tests/check.js"]), &repo, &base, &runner()).await.unwrap();
    assert!(admitted.oracle.admission.as_ref().is_some_and(|a| a.red_on_base));
    assert_eq!(admitted.red.exit_code, Some(3));
    assert!(admitted.red.output.contains("greet is missing"), "{:?}", admitted.red.output);
    assert!(!admitted.red.passed());
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_check_that_already_passes() {
    let (_tmp, repo) = new_repo(&[("tests/check.js", "process.exit(0);\n")]);
    let base = git(&repo, &["rev-parse", "HEAD"]);
    let err = admit(&draft("node tests/check.js", &["tests/check.js"]), &repo, &base, &runner()).await.unwrap_err();
    assert_eq!(err, Rejection::AlreadyGreen);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_flaky_check() {
    // Fails with 1, then 2: two different answers on the same code. The counter lives in an
    // ignored folder so only flakiness is under test.
    let js = "const fs=require('fs');fs.mkdirSync('state',{recursive:true});\
              let n=0;try{n=+fs.readFileSync('state/n')}catch{};fs.writeFileSync('state/n',String(n+1));\
              process.exit(n+1);";
    let (_tmp, repo) = new_repo(&[("tests/check.js", js)]);
    let base = git(&repo, &["rev-parse", "HEAD"]);
    let err = admit(&draft("node tests/check.js", &["tests/check.js"]), &repo, &base, &runner()).await.unwrap_err();
    assert_eq!(err, Rejection::Flaky { first: Some(1), second: Some(2) });
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_missing_and_escaping_pins_and_cwd() {
    let (_tmp, repo) = new_repo(&[("tests/check.js", "process.exit(1);")]);
    let base = git(&repo, &["rev-parse", "HEAD"]);
    let r = runner();
    let err = admit(&draft("node tests/check.js", &["tests/missing.js"]), &repo, &base, &r).await.unwrap_err();
    assert_eq!(err, Rejection::PinMissing("tests/missing.js".into()));
    let err = admit(&draft("node tests/check.js", &["../outside.js"]), &repo, &base, &r).await.unwrap_err();
    assert!(matches!(err, Rejection::PathEscapesRepo(p) if p == "../outside.js"));
    let err = admit(&draft("node tests/check.js", &[]), &repo, &base, &r).await.unwrap_err();
    assert_eq!(err, Rejection::NoPins);

    let mut d = draft("node check.js", &["tests/check.js"]);
    d.oracle = OracleKind::Command { cmd: "node check.js".into(), cwd: Some("../".into()), timeout_s: 10 };
    assert!(matches!(admit(&d, &repo, &base, &r).await.unwrap_err(), Rejection::PathEscapesRepo(_)));
    // A repo relative cwd is honoured.
    d.oracle = OracleKind::Command { cmd: "node check.js".into(), cwd: Some("tests".into()), timeout_s: 10 };
    assert!(admit(&d, &repo, &base, &r).await.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_when_not_on_base_or_not_a_command() {
    let (_tmp, repo) = new_repo(&[("tests/check.js", "process.exit(1);")]);
    let first = git(&repo, &["rev-parse", "HEAD"]);
    fs::write(repo.join("x.txt"), "x").unwrap();
    git(&repo, &["add", "x.txt"]);
    git(&repo, &["commit", "-q", "-m", "next"]);
    let r = runner();
    let err = admit(&draft("node tests/check.js", &["tests/check.js"]), &repo, &first, &r).await.unwrap_err();
    assert!(matches!(err, Rejection::NotOnBase { .. }), "{err:?}");

    let head = git(&repo, &["rev-parse", "HEAD"]);
    let mut d = draft("x", &["tests/check.js"]);
    d.oracle = OracleKind::Human { prompt: "does it look right?".into() };
    assert_eq!(admit(&d, &repo, &head, &r).await.unwrap_err(), Rejection::NotACommand);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_check_that_writes_into_the_checkout() {
    let (_tmp, repo) = new_repo(&[("tests/check.js", "require('fs').writeFileSync('litter.txt','x'); process.exit(1);")]);
    let base = git(&repo, &["rev-parse", "HEAD"]);
    let err = admit(&draft("node tests/check.js", &["tests/check.js"]), &repo, &base, &runner()).await.unwrap_err();
    assert!(matches!(err, Rejection::DirtiesTree(_)), "{err:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn rejection_reasons_read_as_plain_words() {
    let text = Rejection::AlreadyGreen.to_string();
    assert!(text.contains("already passes"), "{text}");
    assert!(Rejection::PinMissing("a.rs".into()).to_string().contains("a.rs"));
}
