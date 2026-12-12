//! Through the kernel bridge, on the live kernel with only the mock provider: "Test checks" and
//! waivers reach the kernel and the pushed views carry the verdicts; a job holds the machine awake from Start until
//! it ends.

use longhaul_app_lib::kernel_bridge::live::LiveHost;
use longhaul_app_lib::kernel_bridge::{BridgeError, KernelBridge, KernelSink};
use longhaul_core::api::{CheckVerdict, Command, KernelEvent, RunStatus};
use longhaul_core::*;
use longhaul_kernel::provider::{MockOutcome, MockProvider, Rule, Script};
use longhaul_kernel::{KernelCfg, Providers, mock_routing};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;

fn git(repo: &Path, args: &[&str]) {
    let out = std::process::Command::new("git").args(args).current_dir(repo).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").output().expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A repository whose check `node checks/o1.js` needs `lib/add.js` (red on base).
fn repo(dir: &Path) -> PathBuf {
    let repo = dir.join("shop");
    std::fs::create_dir_all(repo.join("checks")).unwrap();
    std::fs::write(repo.join("README.md"), "tiny shop\n").unwrap();
    std::fs::write(repo.join("checks/o1.js"), "const { add } = require('../lib/add.js');\nif (add(2, 3) !== 5) process.exit(1);\n").unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Test Owner"]);
    git(&repo, &["config", "user.email", "owner@example.invalid"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    git(&repo, &["add", "README.md", "checks/o1.js"]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    repo
}

fn draft(key: &str, cmd: &str, pins: &[&str]) -> ObligationDraft {
    ObligationDraft {
        key: key.into(),
        parent: None,
        title: format!("task {key}"),
        spec: "make it pass".into(),
        deps: vec![],
        risk: Risk::Low,
        role: Role::Builder,
        oracle: OracleKind::Command { cmd: cmd.into(), cwd: None, timeout_s: 60 },
        tier: Tier::T0,
        pinned_paths: pins.iter().map(|p| p.to_string()).collect(),
        held_out: false,
        weight: 1.0,
    }
}

fn live(dir: &Path, script: Script) -> KernelBridge {
    let script = Arc::new(Mutex::new(Some(script)));
    let factory = LiveHost::factory(move |data_dir| {
        let s = script.lock().unwrap().take().unwrap_or_default();
        let mut cfg = KernelCfg::new(data_dir, Providers::new().with(Arc::new(MockProvider::new(s))));
        cfg.default_routing = mock_routing();
        cfg
    });
    KernelBridge::new(dir.join("data"), factory, None)
}

type Seen = Arc<Mutex<Vec<KernelEvent>>>;

fn collector() -> (KernelSink, Seen) {
    let seen: Seen = Arc::default();
    let s = seen.clone();
    (Arc::new(move |e| s.lock().unwrap().push(e)), seen)
}

async fn create(b: &KernelBridge, repo: &Path) -> RunId {
    b.open(&repo.to_string_lossy()).await.expect("open");
    b.command(Command::CreateRun { goal: "add numbers".into(), repo_path: repo.to_string_lossy().into(), caps: None, routing: None, context: None, origin_chat: None }).await.expect("create");
    b.runs().await.into_iter().find(|r| !b.replays().is_replay(&r.run)).expect("a live run").run
}

/// Waits (bounded) until `pred` holds for the run's view.
async fn until_view(b: &KernelBridge, run: &RunId, what: &str, pred: impl Fn(&longhaul_core::api::RunView) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        if let Ok(v) = b.view(run).await
            && pred(&v)
        {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_checks_and_waivers_go_through_the_bridge_and_views_carry_the_verdicts() {
    let dir = tempfile::tempdir().unwrap();
    let repo = repo(dir.path());
    let plan = EpisodeResult {
        summary: "planned".into(),
        plan: Some(vec![draft("add", "node checks/o1.js", &["checks/o1.js"]), draft("readme", "node --version", &["README.md"])]),
        ..Default::default()
    };
    let script = Script { rules: vec![Rule { oid: None, role: Some(Role::Planner), attempt: None, outcome: MockOutcome::clean("plan").with_result(plan) }] };
    let b = live(dir.path(), script);
    let (sink, seen) = collector();
    b.subscribe(sink);
    let run = create(&b, &repo).await;
    b.command(Command::DraftPlan { run: run.clone() }).await.expect("draft");
    until_view(&b, &run, "the pending plan", |v| v.pending_plan.is_some()).await;
    let p = b.view(&run).await.unwrap().pending_plan.unwrap();
    assert_eq!(p.checks[0].command.as_deref(), Some("node checks/o1.js"), "the commands are shown before testing");

    let err = b.command(Command::ApprovePlan { run: run.clone() }).await.expect_err("untested checks block approval");
    assert!(matches!(&err, BridgeError::Refused(r) if r.contains("Test checks")), "{err:?}");
    let results = b.test_checks(&run).await.expect("tested");
    assert_eq!(results.iter().map(|c| c.verdict).collect::<Vec<_>>(), vec![Some(CheckVerdict::FailsNow), Some(CheckVerdict::AlreadyPasses)]);
    let view = b.view(&run).await.unwrap();
    assert_eq!(view.summary.status, RunStatus::PlanReview, "testing starts no work");
    assert_eq!(view.pending_plan.as_ref().unwrap().checks[1].verdict, Some(CheckVerdict::AlreadyPasses));
    // The pushed views carry the verdicts too (the UI never sees the checks fall back to untested).
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let pushed = seen.lock().unwrap().iter().rev().find_map(|e| match e {
            KernelEvent::View { view } if view.summary.run == run => Some(view.clone()),
            _ => None,
        });
        if pushed.as_ref().and_then(|v| v.pending_plan.as_ref()).is_some_and(|p| p.checks[0].verdict == Some(CheckVerdict::FailsNow)) {
            break;
        }
        assert!(Instant::now() < deadline, "no pushed view with the verdicts");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    b.waive_check(&run, "readme", true).await.expect("waive");
    b.command(Command::ApprovePlan { run: run.clone() }).await.expect("approve after waiving");
    assert_eq!(b.view(&run).await.unwrap().obligations.len(), 1);

    let replay = b.replay_open("demo").await.unwrap();
    assert!(matches!(b.test_checks(&replay).await, Err(BridgeError::ReadOnly)));
    assert!(matches!(b.waive_check(&replay, "x", true).await, Err(BridgeError::ReadOnly)));
    assert!(matches!(b.test_checks(&RunId::new("r-missing")).await, Err(BridgeError::UnknownRun(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_job_holds_the_machine_awake_from_start_until_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let repo = repo(dir.path());
    let script = Script::new().on_attempt("O1", 1, MockOutcome::clean("wrote add").with_file("lib/add.js", "exports.add = (a, b) => a + b;\n"));
    let b = live(dir.path(), script);
    let (tx, mut rx) = mpsc::unbounded_channel::<bool>();
    b.set_keep_awake(Arc::new(move |on| {
        let _ = tx.send(on);
    }));
    let run = create(&b, &repo).await;
    b.command(Command::SubmitPlan { run: run.clone(), drafts: vec![draft("add", "node checks/o1.js", &["checks/o1.js"])] }).await.expect("plan");
    b.command(Command::ApprovePlan { run: run.clone() }).await.expect("approve");
    until_view(&b, &run, "ready", |v| v.summary.status == RunStatus::Ready).await;
    assert!(rx.try_recv().is_err(), "nothing holds the machine awake before Start");

    b.command(Command::Start { run: run.clone() }).await.expect("start");
    let first = tokio::time::timeout(Duration::from_secs(60), rx.recv()).await.expect("keep awake is asked for in time");
    assert_eq!(first, Some(true), "on at Start");
    let second = tokio::time::timeout(Duration::from_secs(120), rx.recv()).await.expect("released in time");
    assert_eq!(second, Some(false), "off when the job ends");
    assert_eq!(b.view(&run).await.unwrap().summary.status, RunStatus::Finished);
    assert!(rx.try_recv().is_err(), "switched exactly twice");
}
