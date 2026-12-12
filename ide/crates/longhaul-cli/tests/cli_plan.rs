//! `longhaul plan` makes `DraftPlan` reachable from the command line. With a fake Claude (the provider's
//! fake CLI printing a canned stream) it prints the drafted plan, takes `--goal` and `--context-file`, never approves
//! and runs no check; a malformed plan is printed as a named error.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fake_cli() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../longhaul-provider/tests/fixtures/fake/fake-cli.js")
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(dir).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").output().expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn repo(dir: &Path) -> PathBuf {
    let repo = dir.join("shop");
    std::fs::create_dir_all(repo.join("checks")).unwrap();
    // The check writes a marker if it ever runs: `longhaul plan` must never run it.
    std::fs::write(repo.join("checks/o1.js"), "require('fs').writeFileSync(require('path').join(__dirname, '..', '..', 'ran.txt'), 'ran');\nprocess.exit(1);\n").unwrap();
    std::fs::write(repo.join("README.md"), "shop\n").unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Test Owner"]);
    git(&repo, &["config", "user.email", "owner@example.invalid"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    git(&repo, &["add", "checks/o1.js", "README.md"]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    repo
}

/// A Claude stream whose final result carries `result_json` in a longhaul-result fence.
fn stream(dir: &Path, result_json: &str) -> PathBuf {
    let text = format!("Here is the plan.\n```longhaul-result\n{result_json}\n```\n");
    let init = serde_json::json!({ "type": "system", "subtype": "init", "session_id": "00000000-0000-4000-8000-000000000009", "model": "fake" });
    let result = serde_json::json!({ "type": "result", "subtype": "success", "is_error": false, "result": text, "session_id": "00000000-0000-4000-8000-000000000009",
        "total_cost_usd": 0.001, "usage": { "input_tokens": 10, "output_tokens": 5 } });
    let p = dir.join("planner.jsonl");
    std::fs::write(&p, format!("{init}\n{result}\n")).unwrap();
    p
}

fn plan(dir: &Path, repo: &Path, fixture: &Path, extra: &[&str]) -> (Output, String) {
    let stdin_out = dir.join("planner-stdin.txt");
    let data = dir.join("data");
    let mut args = vec!["plan".to_string(), "--repo".into(), repo.to_string_lossy().into(), "--provider".into(), "claude".into(), "--data-dir".into(), data.to_string_lossy().into()];
    args.extend(extra.iter().map(|s| s.to_string()));
    let o = Command::new(env!("CARGO_BIN_EXE_longhaul"))
        .args(&args)
        .env_remove("LONGHAUL_ALLOW_SELF")
        .env("LONGHAUL_CLAUDE_BIN", fake_cli())
        .env("FAKE_FIXTURE", fixture)
        .env("FAKE_STDIN_OUT", &stdin_out)
        .output()
        .expect("the binary runs");
    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    (o, text)
}

const GOOD: &str = r#"{"summary": "one task", "plan": [{"key": "add", "title": "Write add", "spec": "add(2, 3) is 5", "deps": [],
  "oracle": {"cmd": "node checks/o1.js"}, "pinned_paths": ["checks/o1.js"], "changes": ["lib/add.js"]}]}"#;

#[test]
fn longhaul_plan_prints_the_drafted_plan_and_never_approves() {
    let d = tempfile::tempdir().unwrap();
    let repo = repo(d.path());
    let fixture = stream(d.path(), GOOD);
    let ctx = d.path().join("context.md");
    std::fs::write(&ctx, "SETTLED IN CHAT: keep the API to one function.\n").unwrap();
    let (o, out) = plan(d.path(), &repo, &fixture, &["--goal", "make the shop add numbers", "--context-file", &ctx.to_string_lossy()]);
    assert_eq!(o.status.code(), Some(0), "{out}");
    assert!(out.contains("add") && out.contains("Write add"), "the task is printed: {out}");
    assert!(out.contains("node checks/o1.js"), "the check command is printed as text: {out}");
    assert!(out.contains("checks/o1.js") && out.contains("lib/add.js"), "pins and changes are printed: {out}");
    assert!(out.contains("not approved"), "it says the plan waits for the owner: {out}");
    assert!(!d.path().join("ran.txt").exists(), "no check ran");

    // The planner saw the goal and the context file.
    let prompt = std::fs::read_to_string(d.path().join("planner-stdin.txt")).expect("the fake Claude got a prompt");
    assert!(prompt.contains("make the shop add numbers"), "{prompt}");
    assert!(prompt.contains("SETTLED IN CHAT: keep the API to one function."), "the context file reaches the planner");
    assert!(prompt.contains("\"pinned_paths\"") && prompt.contains("\"changes\""), "the planner is told the draft shape");

    // The ledger: a pending plan, never approved, no check run.
    let run = out.lines().find_map(|l| l.strip_prefix("run ")).and_then(|r| r.split_whitespace().next()).expect("a run line").to_string();
    let data = d.path().join("data").to_string_lossy().to_string();
    let r = Command::new(env!("CARGO_BIN_EXE_longhaul")).args(["replay", "--data-dir", &data, "--run", &run]).output().unwrap();
    let rt = String::from_utf8_lossy(&r.stdout).to_string();
    assert!(rt.contains("plan_review"), "the run waits for approval: {rt}");
}

#[test]
fn a_malformed_plan_is_printed_as_a_named_error() {
    let d = tempfile::tempdir().unwrap();
    let repo = repo(d.path());
    let fixture = stream(d.path(), r#"{"summary": "s", "plan": [{"key": "t1", "desc": "move it", "oracle": "npm test"}]}"#);
    let (o, out) = plan(d.path(), &repo, &fixture, &["--goal", "move the file"]);
    assert_eq!(o.status.code(), Some(1), "{out}");
    assert!(out.contains("could not be used") && out.contains("t1") && out.contains("title"), "the named error is shown: {out}");
}

#[test]
fn longhaul_plan_needs_a_goal() {
    let d = tempfile::tempdir().unwrap();
    let repo = repo(d.path());
    let fixture = stream(d.path(), GOOD);
    let (o, out) = plan(d.path(), &repo, &fixture, &[]);
    assert_eq!(o.status.code(), Some(2), "{out}");
}
