//! P6.4: the `longhaul` command line, run as a real binary against a throwaway repository and the mock provider.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn longhaul(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_longhaul")).args(args).env_remove("LONGHAUL_ALLOW_SELF").output().expect("the binary runs")
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(dir).output().expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repository whose check `node checks/o1.js` needs `lib/add.js`.
fn repo(dir: &Path) -> PathBuf {
    let repo = dir.join("shop");
    std::fs::create_dir_all(repo.join("checks")).unwrap();
    std::fs::write(repo.join("checks/o1.js"), "const { add } = require('../lib/add.js');\nif (add(2, 3) !== 5) process.exit(1);\n").unwrap();
    std::fs::write(repo.join("README.md"), "shop\n").unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Test Owner"]);
    git(&repo, &["config", "user.email", "owner@example.invalid"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    git(&repo, &["add", "checks/o1.js", "README.md"]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    repo
}

const PLAN: &str = r#"{
  "goal": "add numbers",
  "caps": { "max_episodes": 6, "max_tokens": 100000, "max_wall_minutes": null, "max_steer_fuel": 0,
            "attempts_per_obligation": 2, "escalations_per_obligation": 0, "reopens_per_obligation": 0 },
  "drafts": [ { "key": "add", "parent": null, "title": "write add", "spec": "add(2, 3) is 5", "deps": [],
                "risk": "low", "role": "builder", "oracle": { "type": "command", "cmd": "node checks/o1.js", "cwd": null, "timeout_s": 60 },
                "tier": "t0", "pinned_paths": ["checks/o1.js"], "held_out": false, "weight": 1.0 } ]
}"#;

fn write(dir: &Path, name: &str, body: &str) -> String {
    let p = dir.join(name);
    std::fs::write(&p, body).unwrap();
    p.to_string_lossy().to_string()
}

fn run_id(out: &str) -> String {
    let line = out.lines().find(|l| l.starts_with("run ")).unwrap_or_else(|| panic!("no run line in:\n{out}"));
    line.split_whitespace().nth(1).unwrap().to_string()
}

#[test]
fn a_headless_mock_run_retires_and_the_ledger_verifies_and_replays() {
    let d = tempfile::tempdir().unwrap();
    let repo = repo(d.path());
    let plan = write(d.path(), "plan.json", PLAN);
    let script = write(d.path(), "mock.json", r#"[ { "oid": "O1", "files": [["lib/add.js", "exports.add = (a, b) => a + b;\n"]] } ]"#);
    let data = d.path().join("data");
    let data_s = data.to_string_lossy().to_string();
    let repo_s = repo.to_string_lossy().to_string();
    let o = longhaul(&["run", "--repo", &repo_s, "--plan", &plan, "--provider", "mock", "--mock-script", &script, "--data-dir", &data_s]);
    let out = text(&o);
    assert_eq!(o.status.code(), Some(0), "{out}");
    assert!(out.contains("Worst case: 6 episodes"), "the bound is printed before the run: {out}");
    assert!(out.lines().any(|l| l.starts_with("retired O1 ")), "{out}");
    assert!(out.contains("1 of 1 obligations done"), "{out}");
    let run = run_id(&out);
    assert_eq!(git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]), format!("longhaul/{run}"));

    let v = longhaul(&["verify-ledger", "--data-dir", &data_s, "--run", &run]);
    assert_eq!(v.status.code(), Some(0), "{}", text(&v));
    assert!(text(&v).contains("ledger ok"), "{}", text(&v));

    let r = longhaul(&["replay", "--data-dir", &data_s, "--run", &run]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    let rt = text(&r);
    assert!(rt.contains("finished"), "{rt}");
    assert!(rt.contains("O1 discharged"), "{rt}");
}

#[test]
fn a_run_that_parks_work_exits_1() {
    let d = tempfile::tempdir().unwrap();
    let repo = repo(d.path());
    let plan = write(d.path(), "plan.json", PLAN);
    let script = write(d.path(), "mock.json", r#"[ { "files": [["lib/add.js", "exports.add = () => 0;\n"]] } ]"#);
    let data = d.path().join("data").to_string_lossy().to_string();
    let o = longhaul(&["run", "--repo", &repo.to_string_lossy(), "--plan", &plan, "--provider", "mock", "--mock-script", &script, "--data-dir", &data]);
    let out = text(&o);
    assert_eq!(o.status.code(), Some(1), "{out}");
    assert!(out.contains("parked O1"), "{out}");
    assert!(out.lines().filter(|l| l.starts_with("restored O1 ")).count() == 2, "{out}");
}

#[test]
fn bound_prints_the_worst_case() {
    let d = tempfile::tempdir().unwrap();
    let plan = write(d.path(), "plan.json", PLAN);
    let o = longhaul(&["bound", "--plan", &plan]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    let t = text(&o);
    assert!(t.contains("Worst case: 6 episodes, 100000 tokens, no time limit"), "{t}");
    assert!(t.contains("1 obligation"), "{t}");
}

#[test]
fn demo_writes_a_ledger_that_verifies_and_jsonl() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("demo-data");
    let o = longhaul(&["demo", "--out", &db.to_string_lossy()]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert!(db.join("longhaul.db").exists());
    let v = longhaul(&["verify-ledger", "--data-dir", &db.to_string_lossy(), "--run", "demo-shop-1"]);
    assert_eq!(v.status.code(), Some(0), "{}", text(&v));
    let jsonl = d.path().join("demo.jsonl");
    let o = longhaul(&["demo", "--out", &jsonl.to_string_lossy()]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    let body = std::fs::read_to_string(&jsonl).unwrap();
    let n = body.lines().count();
    assert!(n > 50, "{n} lines");
    for line in body.lines() {
        let rec: serde_json::Value = serde_json::from_str(line).expect("each line is a record");
        assert!(rec.get("hash").is_some());
    }
}

#[test]
fn a_tampered_ledger_fails_verification() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("demo-data");
    assert_eq!(longhaul(&["demo", "--out", &db.to_string_lossy()]).status.code(), Some(0));
    // Edit one record behind the ledger's back, with no outside tool: flip the case of a word inside a recorded
    // event in the database file itself (same length, so SQLite still reads the page).
    let file = db.join("longhaul.db");
    let wal = db.join("longhaul.db-wal");
    assert!(!wal.exists() || std::fs::metadata(&wal).unwrap().len() == 0, "the demo writer checkpointed its log on close");
    let mut bytes = std::fs::read(&file).unwrap();
    let needle = b"survives a change of time zone";
    let mut hits = 0;
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            // "survives" becomes "SURVIVES".
            for b in &mut bytes[i..i + 8] {
                b.make_ascii_uppercase();
            }
            hits += 1;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    assert!(hits > 0, "the demo ledger holds the text to tamper with");
    std::fs::write(&file, &bytes).unwrap();
    let v = longhaul(&["verify-ledger", "--data-dir", &db.to_string_lossy(), "--run", "demo-shop-1"]);
    assert_eq!(v.status.code(), Some(1), "{}", text(&v));
    assert!(text(&v).contains("ledger broken at record"), "{}", text(&v));
}

/// A data folder inside the repository is refused with a plain reason and exit code 2, even when the folder is
/// ignored by git (where the guard could not see a builder rewrite the ledger).
#[test]
fn a_data_folder_inside_the_repository_exits_2() {
    let d = tempfile::tempdir().unwrap();
    let repo = repo(d.path());
    std::fs::write(repo.join(".gitignore"), ".longhaul/\n").unwrap();
    git(&repo, &["add", ".gitignore"]);
    git(&repo, &["commit", "-q", "-m", "ignore the data folder"]);
    let plan = write(d.path(), "plan.json", PLAN);
    let script = write(d.path(), "mock.json", r#"[ { "oid": "O1", "files": [["lib/add.js", "exports.add = (a, b) => a + b;\n"]] } ]"#);
    let data = repo.join(".longhaul").to_string_lossy().to_string();
    let o = longhaul(&["run", "--repo", &repo.to_string_lossy(), "--plan", &plan, "--provider", "mock", "--mock-script", &script, "--data-dir", &data]);
    let out = text(&o);
    assert_eq!(o.status.code(), Some(2), "{out}");
    assert!(out.contains("inside the repository"), "{out}");
    assert_eq!(git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]), "main", "no run branch was made");
}

/// A repository with two checks that say why they fail and print a line when they pass.
fn two_check_repo(dir: &Path) -> PathBuf {
    let repo = dir.join("maths");
    std::fs::create_dir_all(repo.join("checks")).unwrap();
    let check = |name: &str, f: &str, call: &str, want: &str| {
        format!(
            "let m; try {{ m = require('../lib/{f}.js'); }} catch (e) {{ console.error('{f} is missing'); process.exit(1); }}\nif (m.{f}({call}) !== {want}) {{ console.error('{f} is wrong'); process.exit(1); }}\nconsole.log('{name} ok');\n"
        )
    };
    std::fs::write(repo.join("checks/o1.js"), check("o1", "add", "2, 3", "5")).unwrap();
    std::fs::write(repo.join("checks/o2.js"), check("o2", "mul", "3, 4", "12")).unwrap();
    std::fs::write(repo.join("README.md"), "maths\n").unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Test Owner"]);
    git(&repo, &["config", "user.email", "owner@example.invalid"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    git(&repo, &["add", "checks/o1.js", "checks/o2.js", "README.md"]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    repo
}

const TWO_PLAN: &str = r#"{
  "goal": "add and multiply",
  "drafts": [
    { "key": "add", "parent": null, "title": "write add", "spec": "add(2, 3) is 5", "deps": [], "risk": "low", "role": "builder",
      "oracle": { "type": "command", "cmd": "node checks/o1.js", "cwd": null, "timeout_s": 60 },
      "tier": "t0", "pinned_paths": ["checks/o1.js"], "held_out": false, "weight": 1.0 },
    { "key": "mul", "parent": null, "title": "write mul", "spec": "mul(3, 4) is 12", "deps": ["add"], "risk": "low", "role": "builder",
      "oracle": { "type": "command", "cmd": "node checks/o2.js", "cwd": null, "timeout_s": 60 },
      "tier": "t0", "pinned_paths": ["checks/o2.js"], "held_out": false, "weight": 1.0 }
  ]
}"#;

/// D1 (live run 1): the plan's `routing` replaces the built in ladder, so a plan that says haiku gets haiku. The
/// Claude CLI here is a fake (a node script through `LONGHAUL_CLAUDE_BIN`) that records the arguments it gets, writes
/// the answer and reports a cost of one cent. D2: that cost is printed by `run` and by `replay`.
#[test]
fn the_plans_routing_reaches_the_claude_cli_and_the_cost_is_printed() {
    let d = tempfile::tempdir().unwrap();
    let repo = repo(d.path());
    let argv_log = d.path().join("argv.log");
    let fake = format!(
        r#"const fs = require('fs');
let input = '';
process.stdin.setEncoding('utf8');
process.stdin.on('data', (c) => (input += c));
let done = false;
const finish = () => {{
  if (done) return;
  done = true;
  fs.appendFileSync({log}, JSON.stringify(process.argv.slice(2)) + '\n');
  if (process.argv.includes('--version')) {{ process.stdout.write('9.9.9 (Fake CLI)\n'); return; }}
  fs.mkdirSync('lib', {{ recursive: true }});
  fs.writeFileSync('lib/add.js', 'exports.add = (a, b) => a + b;\n');
  const sid = '00000000-0000-4000-8000-000000000001';
  process.stdout.write(JSON.stringify({{ type: 'system', subtype: 'init', session_id: sid, model: 'claude-haiku-5-5' }}) + '\n');
  process.stdout.write(JSON.stringify({{ type: 'result', subtype: 'success', is_error: false, result: 'wrote add', session_id: sid, total_cost_usd: 0.01, usage: {{ input_tokens: 5, output_tokens: 7 }} }}) + '\n');
}};
process.stdin.on('end', finish);
process.stdin.on('error', finish);
"#,
        log = serde_json::to_string(&argv_log.to_string_lossy()).unwrap()
    );
    let fake_path = write(d.path(), "fake-claude.js", &fake);
    let plan = PLAN.replacen(
        "\"drafts\"",
        r#""routing": { "planner": [], "builder": [ { "provider": "claude", "model": "haiku", "effort": "low" } ],
                     "reviewer": [], "judge": [], "navigator": [], "critic": [] },
  "drafts""#,
        1,
    );
    let plan = write(d.path(), "plan.json", &plan);
    let data = d.path().join("data").to_string_lossy().to_string();
    // Hermetic: PATH holds only the folders of node and git, so a real Claude Code can never be found here.
    let exe = |name: &str| if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path)
        .filter(|p| (p.join(exe("node")).is_file() || p.join(exe("git")).is_file()) && !p.join(exe("claude")).exists() && !p.join("claude.cmd").exists())
        .collect();
    assert!(dirs.iter().any(|p| p.join(exe("node")).is_file()), "node is on PATH");
    let o = Command::new(env!("CARGO_BIN_EXE_longhaul"))
        .args(["run", "--repo", &repo.to_string_lossy(), "--plan", &plan, "--provider", "claude", "--data-dir", &data])
        .env_remove("LONGHAUL_ALLOW_SELF")
        .env("PATH", std::env::join_paths(dirs).unwrap())
        .env("LONGHAUL_CLAUDE_BIN", &fake_path)
        .output()
        .expect("the binary runs");
    let out = text(&o);
    assert_eq!(o.status.code(), Some(0), "{out}");
    let log = std::fs::read_to_string(&argv_log).unwrap_or_else(|e| panic!("the fake CLI ran ({e}):\n{out}"));
    let calls: Vec<Vec<String>> = log.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let builder = calls.iter().find(|a| a.iter().any(|x| x == "--model")).unwrap_or_else(|| panic!("an episode call: {log}"));
    let after = |flag: &str| builder.iter().position(|x| x == flag).and_then(|i| builder.get(i + 1)).cloned();
    assert_eq!(after("--model").as_deref(), Some("haiku"), "{builder:?}");
    assert_eq!(after("--effort").as_deref(), Some("low"), "{builder:?}");
    assert!(!log.contains("sonnet") && !log.contains("opus"), "the built in ladder was not used: {log}");
    assert!(out.contains("cost $0.01"), "the run prints its cost: {out}");

    let run = run_id(&out);
    let r = longhaul(&["replay", "--data-dir", &data, "--run", &run]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r));
    assert!(text(&r).contains("cost $0.01"), "replay prints the cost: {}", text(&r));
}

/// D1: a plan field the command line does not know is refused with a plain message instead of being dropped.
#[test]
fn an_unknown_plan_field_is_refused_with_exit_2() {
    let d = tempfile::tempdir().unwrap();
    let plan = write(d.path(), "plan.json", &PLAN.replacen("\"drafts\"", "\"routnig\": {}, \"drafts\"", 1));
    let o = longhaul(&["bound", "--plan", &plan]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(text(&o).contains("routnig"), "the message names the field: {}", text(&o));
}

/// D2: a run whose episodes report no cost says so instead of printing $0.
#[test]
fn a_mock_run_says_its_cost_was_not_reported() {
    let d = tempfile::tempdir().unwrap();
    let repo = repo(d.path());
    let plan = write(d.path(), "plan.json", PLAN);
    let script = write(d.path(), "mock.json", r#"[ { "oid": "O1", "files": [["lib/add.js", "exports.add = (a, b) => a + b;\n"]] } ]"#);
    let data = d.path().join("data").to_string_lossy().to_string();
    let o = longhaul(&["run", "--repo", &repo.to_string_lossy(), "--plan", &plan, "--provider", "mock", "--mock-script", &script, "--data-dir", &data]);
    let out = text(&o);
    assert_eq!(o.status.code(), Some(0), "{out}");
    assert!(out.contains("cost not reported"), "{out}");
    let r = longhaul(&["replay", "--data-dir", &data, "--run", &run_id(&out)]);
    assert!(text(&r).contains("cost not reported"), "{}", text(&r));
}

/// D4: `longhaul digest` prints, for the mock two task run, each proof (the check's failing output on the base
/// commit, the commit that landed it and the passing output there), the actuals with the cost, the checkpoints and
/// the Why list; `--json` gives the same as JSON.
#[test]
fn digest_prints_proofs_actuals_checkpoints_and_why() {
    let d = tempfile::tempdir().unwrap();
    let repo = two_check_repo(d.path());
    let plan = write(d.path(), "plan.json", TWO_PLAN);
    let script = write(
        d.path(),
        "mock.json",
        r#"[ { "oid": "O1", "files": [["lib/add.js", "exports.add = (a, b) => a + b;\n"]] },
            { "oid": "O2", "attempt": 1, "files": [["lib/mul.js", "exports.mul = (a, b) => a + b;\n"]] },
            { "oid": "O2", "attempt": 2, "files": [["lib/mul.js", "exports.mul = (a, b) => a * b;\n"]] } ]"#,
    );
    let data = d.path().join("data").to_string_lossy().to_string();
    let o = longhaul(&["run", "--repo", &repo.to_string_lossy(), "--plan", &plan, "--provider", "mock", "--mock-script", &script, "--data-dir", &data]);
    let out = text(&o);
    assert_eq!(o.status.code(), Some(0), "{out}");
    let run = run_id(&out);
    let head = git(&repo, &["rev-parse", "HEAD"]);

    let g = longhaul(&["digest", "--data-dir", &data, "--run", &run]);
    let t = text(&g);
    assert_eq!(g.status.code(), Some(0), "{t}");
    assert!(t.contains("add is missing") && t.contains("mul is missing"), "the red output on base: {t}");
    assert!(t.contains("o1 ok") && t.contains("o2 ok"), "the passing output on the landing commit: {t}");
    assert!(t.contains(&head[..10]), "the landing commit of the last task: {t}");
    assert!(t.contains("3 episodes"), "the actuals: {t}");
    assert!(t.contains("cost not reported"), "{t}");
    assert!(t.to_lowercase().contains("checkpoints"), "{t}");
    assert!(t.contains("restored") && t.contains("mul is wrong"), "the Why list has the restore and its reason: {t}");

    let j = longhaul(&["digest", "--data-dir", &data, "--run", &run, "--json"]);
    assert_eq!(j.status.code(), Some(0), "{}", text(&j));
    let v: serde_json::Value = serde_json::from_slice(&j.stdout).expect("--json prints JSON");
    assert_eq!(v["proofs"].as_array().map(Vec::len), Some(2));
    assert!(v["proofs"][0]["base_output"].as_str().is_some_and(|s| s.contains("add is missing")));
    assert_eq!(v["checkpoints"].as_array().map(Vec::len), Some(2));
    assert_eq!(v["actuals"]["episodes"], 3);
    assert!(v["actuals"]["cost_usd"].is_null());

    let missing = longhaul(&["digest", "--data-dir", &data, "--run", "nope"]);
    assert_eq!(missing.status.code(), Some(2), "{}", text(&missing));
}

#[test]
fn usage_errors_exit_2() {
    assert_eq!(longhaul(&[]).status.code(), Some(2));
    assert_eq!(longhaul(&["run"]).status.code(), Some(2));
    assert_eq!(longhaul(&["frobnicate"]).status.code(), Some(2));
    let d = tempfile::tempdir().unwrap();
    let missing = d.path().join("nope.json");
    let o = longhaul(&["bound", "--plan", &missing.to_string_lossy()]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    // A folder that is not a repository is a usage error with a plain reason.
    let plan = write(d.path(), "plan.json", PLAN);
    let o = longhaul(&["run", "--repo", &d.path().to_string_lossy(), "--plan", &plan, "--provider", "mock", "--data-dir", &d.path().join("data").to_string_lossy()]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(text(&o).contains("not the root of a git repository"), "{}", text(&o));
}
