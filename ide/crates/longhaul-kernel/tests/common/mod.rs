//! Shared fixtures for the kernel tests: a throwaway git repository with a tiny node project whose checks
//! are scripts, plans, routing that only uses the mock provider, and helpers that inspect the ledger.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command as Proc;
use std::sync::Arc;
use std::time::Duration;

use longhaul_core::api::{RunStatus, RunView};
use longhaul_core::*;
use longhaul_kernel::{Kernel, KernelCfg, Providers, Snapshot};
use longhaul_provider::{MockOutcome, MockProvider, Script};
use longhaul_store::{ManualClock, Store};

/// A fixed start time, so ledgers are deterministic.
pub const T0: i64 = 1_796_936_400_000;

/// Run git in `dir` (test repositories only) and return stdout.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Proc::new("git").args(args).current_dir(dir).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").output().expect("git runs");
    assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A temp folder holding a fresh repository with one commit: `checks/o1.js` needs `lib/add.js`,
/// `checks/o2.js` needs `lib/mul.js`, `checks/o3.js` needs `lib/sub.js`. All three are red on base.
pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub repo: PathBuf,
    pub data: PathBuf,
    pub base: String,
}

pub fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = dir.path().join("shop");
    std::fs::create_dir_all(repo.join("checks")).unwrap();
    std::fs::create_dir_all(repo.join("lib")).unwrap();
    std::fs::write(repo.join("README.md"), "tiny shop\n").unwrap();
    std::fs::write(repo.join("lib/keep.txt"), "lib folder\n").unwrap();
    std::fs::write(
        repo.join("checks/o1.js"),
        "const { add } = require('../lib/add.js');\nif (add(2, 3) !== 5) { console.error('add is wrong'); process.exit(1); }\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("checks/o2.js"),
        "const { mul } = require('../lib/mul.js');\nif (mul(3, 4) !== 12) { console.error('mul(3, 4) should be 12'); process.exit(1); }\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("checks/o3.js"),
        "const { sub } = require('../lib/sub.js');\nif (sub(5, 3) !== 2) { console.error('sub is wrong'); process.exit(1); }\n",
    )
    .unwrap();
    std::fs::write(repo.join(".gitignore"), "node_modules/\n").unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Test Owner"]);
    git(&repo, &["config", "user.email", "owner@example.invalid"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    git(&repo, &["add", "README.md", "lib/keep.txt", "checks/o1.js", "checks/o2.js", "checks/o3.js", ".gitignore"]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    let base = git(&repo, &["rev-parse", "HEAD"]);
    let data = dir.path().join("data");
    Fixture { dir, repo, data, base }
}

pub const ADD_OK: &str = "exports.add = (a, b) => a + b;\n";
pub const MUL_WRONG: &str = "exports.mul = (a, b) => a + b;\n";
pub const MUL_OK: &str = "const { add } = require('./add.js');\nexports.mul = (a, b) => { let s = 0; for (let i = 0; i < b; i++) s = add(s, a); return s; };\n";
pub const SUB_OK: &str = "exports.sub = (a, b) => a - b;\n";

pub fn mock_spec() -> ModelSpec {
    ModelSpec { provider: ProviderKind::Mock, model: "mock-small".into(), effort: None }
}

pub fn mock_big() -> ModelSpec {
    ModelSpec { provider: ProviderKind::Mock, model: "mock-big".into(), effort: None }
}

/// Routing with only mock models. Reviewer, judge, navigator and critic ladders are empty unless asked for.
pub fn routing() -> Routing {
    Routing {
        planner: vec![mock_spec()],
        builder: vec![mock_spec(), mock_big()],
        reviewer: vec![],
        judge: vec![],
        navigator: vec![],
        critic: vec![],
    }
}

pub fn caps() -> Caps {
    Caps {
        max_episodes: 30,
        max_tokens: 1_000_000,
        max_wall_minutes: None,
        max_steer_fuel: 4,
        attempts_per_obligation: 2,
        escalations_per_obligation: 1,
        reopens_per_obligation: 1,
    }
}

/// A command oracle draft: `node checks/<file>`, pinned to the check file.
pub fn draft(key: &str, check: &str, deps: &[&str]) -> ObligationDraft {
    ObligationDraft {
        key: key.into(),
        parent: None,
        title: format!("make {check} pass"),
        spec: format!("Write the code so that node checks/{check} exits 0."),
        deps: deps.iter().map(|d| d.to_string()).collect(),
        risk: Risk::Low,
        role: Role::Builder,
        oracle: OracleKind::Command { cmd: format!("node checks/{check}"), cwd: None, timeout_s: 60 },
        tier: Tier::T0,
        pinned_paths: vec![format!("checks/{check}")],
        held_out: false,
        weight: 1.0,
    }
}

/// The two obligation plan: add, then mul (which depends on add).
pub fn two_plan() -> Vec<ObligationDraft> {
    vec![draft("add", "o1.js", &[]), draft("mul", "o2.js", &["add"])]
}

pub fn clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(T0))
}

pub fn cfg(f: &Fixture, mock: Arc<MockProvider>, clock: Arc<ManualClock>) -> KernelCfg {
    let mut cfg = KernelCfg::new(f.data.clone(), Providers::new().with(mock));
    cfg.clock = clock;
    cfg.default_routing = routing();
    cfg.default_caps = caps();
    cfg.allow_self = false;
    cfg
}

/// The usual builder script: add passes on its first attempt, mul fails once and passes on its second.
pub fn happy_script() -> Script {
    Script::new()
        .on_attempt("O1", 1, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK))
        .on_attempt("O2", 1, MockOutcome::clean("wrote mul").with_file("lib/mul.js", MUL_WRONG).with_file("lib/scratch.txt", "temp"))
        .on_attempt("O2", 2, MockOutcome::clean("fixed mul").with_file("lib/mul.js", MUL_OK))
}

/// Wait (bounded) until the run's snapshot satisfies `pred`. A quiet settle takes under 15 s; 600 s leaves room for a
/// machine loaded by parallel builds.
pub async fn wait(k: &Kernel, run: &RunId, pred: impl Fn(&Snapshot) -> bool) -> Snapshot {
    tokio::time::timeout(Duration::from_secs(600), k.wait_until(run, pred)).await.expect("the run settles in time").expect("the run exists")
}

/// Wait until the run is not running and nothing is in flight.
pub async fn settle(k: &Kernel, run: &RunId) -> Snapshot {
    wait(k, run, |s| s.status != RunStatus::Running && !s.busy).await
}

pub fn records(data: &Path, run: &RunId) -> Vec<Record> {
    let store = Store::open(data).expect("store");
    store.records(run, 0, usize::MAX).expect("records")
}

pub fn ob<'a>(view: &'a RunView, oid: &str) -> &'a longhaul_core::api::ObligationView {
    view.obligations.iter().find(|o| o.obligation.id.as_str() == oid).unwrap_or_else(|| panic!("no obligation {oid}"))
}

pub fn kinds(records: &[Record]) -> Vec<String> {
    records
        .iter()
        .map(|r| serde_json::to_value(&r.event).ok().and_then(|v| v.get("type").and_then(|t| t.as_str()).map(str::to_string)).unwrap_or_default())
        .collect()
}

/// Run `cmd` through the shell in `dir`; true when it exits 0.
pub fn passes(dir: &Path, cmd: &str) -> bool {
    let status = if cfg!(windows) {
        Proc::new("cmd").args(["/D", "/S", "/C", cmd]).current_dir(dir).status()
    } else {
        Proc::new("sh").args(["-c", cmd]).current_dir(dir).status()
    };
    status.map(|s| s.success()).unwrap_or(false)
}

/// The invariant "HEAD passes the pinned checks", checked for every retire and restore in the ledger: check out the
/// commit the record names (detached, in the throwaway repository), and run the command oracle of every obligation
/// that was retired at that point. Ends back on `branch`.
pub fn assert_head_green_at_every_retire_and_restore(repo: &Path, records: &[Record], branch: &str) {
    let mut oracles: std::collections::HashMap<Oid, String> = Default::default();
    let mut retired: Vec<Oid> = Vec::new();
    let mut checked = 0;
    for r in records {
        match &r.event {
            Event::PlanAdmitted { obligations } => {
                for o in obligations {
                    if let OracleKind::Command { cmd, .. } = &o.oracle.kind {
                        oracles.insert(o.id.clone(), cmd.clone());
                    }
                }
            }
            Event::RetireCommit { oid, commit, .. } | Event::RetireRestore { oid, to_commit: commit, .. } => {
                if matches!(r.event, Event::RetireCommit { .. }) && !retired.contains(oid) {
                    retired.push(oid.clone());
                }
                if let Event::RetireRestore { reason, .. } = &r.event
                    && reason.starts_with("Reverted")
                {
                    retired.retain(|o| o != oid);
                }
                git(repo, &["checkout", "-q", "--detach", commit]);
                for o in &retired {
                    // Soft work (an owner or panel oracle) has no command to run.
                    let Some(cmd) = oracles.get(o) else { continue };
                    assert!(passes(repo, cmd), "HEAD {commit} must pass {o}'s check {cmd} (record {})", r.seq);
                }
                checked += 1;
            }
            _ => {}
        }
    }
    git(repo, &["checkout", "-q", branch]);
    assert!(checked > 0, "there was at least one retire or restore to check");
}
