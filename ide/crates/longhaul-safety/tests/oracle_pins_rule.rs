//! Pins and the "Broken" verdict: admission refuses a check that pins a file that does not
//! exist with the pin rule in plain words, and a check whose command cannot run is "could not run", not red.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use longhaul_core::{ObligationDraft, OracleKind, Risk, Role, Tier};
use longhaul_safety::oracle::{Rejection, Runner, RunnerCfg, admit, pins};
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").args(args).current_dir(dir).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").output().expect("git");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn repo() -> (TempDir, PathBuf, String) {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(repo.join("test")).unwrap();
    fs::write(repo.join("test/add.test.js"), "process.exit(1);\n").unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Longhaul Test"]);
    git(&repo, &["config", "user.email", "test@example.invalid"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    git(&repo, &["add", "test/add.test.js"]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    let out = Command::new("git").args(["rev-parse", "HEAD"]).current_dir(&repo).output().unwrap();
    let base = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (tmp, repo, base)
}

fn runner() -> Runner {
    Runner::new(RunnerCfg { output_cap_bytes: 64 * 1024, default_timeout: Duration::from_secs(60), redactor: Arc::new(|s: &str| s.to_string()), env_allow: vec![] })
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

const RULE: &str = "only files that already exist and that no task changes";

#[tokio::test]
async fn a_pin_that_does_not_exist_yet_is_refused_with_the_pin_rule() {
    let (_t, repo, base) = repo();
    let err = admit(&draft("node test/add.test.js", &["src/add.js"]), &repo, &base, &runner()).await.unwrap_err();
    assert_eq!(err, Rejection::PinMissing("src/add.js".into()));
    let text = err.to_string();
    assert!(text.contains("src/add.js") && text.contains(RULE), "the refusal states the rule: {text}");
    let e = pins::hash_pins(&repo, &["src/add.js".to_string()]).unwrap_err();
    assert!(e.to_string().contains(RULE), "{e}");
}

#[tokio::test]
async fn a_command_that_cannot_run_is_not_a_red_check() {
    let (_t, repo, base) = repo();
    let err = admit(&draft("longhaul-no-such-tool-xyz --check", &["test/add.test.js"]), &repo, &base, &runner()).await.unwrap_err();
    assert!(matches!(err, Rejection::CannotRun(_)), "a missing program is not 'fails now': {err:?}");
    assert!(err.to_string().contains("could not run"), "{err}");
    // A real failing check is still admitted.
    let ok = admit(&draft("node test/add.test.js", &["test/add.test.js"]), &repo, &base, &runner()).await;
    assert!(ok.is_ok(), "{ok:?}");
}
