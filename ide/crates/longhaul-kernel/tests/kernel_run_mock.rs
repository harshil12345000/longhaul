//! P6.1: the kernel core against the mock provider, on a throwaway node project.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use longhaul_core::api::{Command, RunStatus};
use longhaul_core::*;
use longhaul_kernel::Kernel;
use longhaul_provider::{MockOutcome, MockProvider, Script};
use longhaul_store::Store;

async fn start(k: &Kernel, f: &Fixture, plan: Vec<ObligationDraft>) -> RunId {
    let run = k.create_run("tiny shop math", &f.repo, None, None).await.expect("run created");
    k.command(Command::SubmitPlan { run: run.clone(), drafts: plan }).await.expect("plan submitted");
    k.command(Command::ApprovePlan { run: run.clone() }).await.expect("plan approved");
    k.command(Command::Start { run: run.clone() }).await.expect("run started");
    run
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_obligations_retire_in_order_and_a_failed_oracle_restores_and_charges_one_attempt() {
    let f = fixture();
    let mock = Arc::new(MockProvider::new(happy_script()));
    let k = Kernel::open(cfg(&f, mock.clone(), clock())).await.expect("kernel opens");
    let run = start(&k, &f, two_plan()).await;
    let snap = settle(&k, &run).await;
    assert_eq!(snap.status, RunStatus::Finished, "the run finishes");

    let view = k.view(&run).await.expect("view");
    let o1 = ob(&view, "O1");
    let o2 = ob(&view, "O2");
    assert_eq!(o1.obligation.status, ObStatus::Discharged);
    assert_eq!(o2.obligation.status, ObStatus::Discharged);
    assert_eq!(o1.attempts_used, 0, "a passing first attempt charges nothing");
    assert_eq!(o2.attempts_used, 1, "the failed oracle charged exactly one attempt");
    assert_eq!(o2.obligation.budget.attempts_left, caps().attempts_per_obligation - 1);
    assert!(o2.obligation.notes_for_next.iter().any(|n| n.contains("mul(3, 4) should be 12")), "the failure output reaches notes_for_next: {:?}", o2.obligation.notes_for_next);

    // One commit per retire, on the run branch, in order.
    let recs = records(&f.data, &run);
    let commits: Vec<(Oid, String, Vec<String>)> = recs
        .iter()
        .filter_map(|r| match &r.event {
            Event::RetireCommit { oid, commit, files, .. } => Some((oid.clone(), commit.clone(), files.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].0, Oid::new("O1"));
    assert_eq!(commits[1].0, Oid::new("O2"));
    assert_eq!(commits[0].2, vec!["lib/add.js".to_string()]);
    assert_eq!(commits[1].2, vec!["lib/mul.js".to_string()], "the restored scratch file of the failed attempt is not committed");
    let branch = format!("longhaul/{run}");
    assert_eq!(git(&f.repo, &["rev-parse", "--abbrev-ref", "HEAD"]), branch);
    let log = git(&f.repo, &["rev-list", &format!("{}..HEAD", f.base)]);
    assert_eq!(log.lines().count(), 2, "exactly one commit per retire");
    assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), commits[1].1);

    // The failed attempt was restored.
    let restores: Vec<&Record> = recs.iter().filter(|r| matches!(r.event, Event::RetireRestore { .. })).collect();
    assert_eq!(restores.len(), 1);
    if let Event::RetireRestore { oid, to_commit, .. } = &restores[0].event {
        assert_eq!(oid.as_str(), "O2");
        assert_eq!(to_commit, &commits[0].1, "restored to the last green commit");
    }
    let attempt_charges = recs.iter().filter(|r| matches!(r.event, Event::BudgetCharged { charge: Charge::Attempt, .. })).count();
    assert_eq!(attempt_charges, 1);

    // The checkout equals the last green commit: same HEAD, nothing modified, nothing untracked left behind.
    assert_eq!(view.summary.head_commit, commits[1].1);
    assert_eq!(git(&f.repo, &["status", "--porcelain", "--untracked-files=all"]), "");
    assert!(!f.repo.join("lib/scratch.txt").exists());

    // The ledger verifies and the view is the fold of the ledger.
    let store = Store::open(&f.data).unwrap();
    assert!(store.verify(&run).unwrap().ok);
    assert_eq!(longhaul_store::fold::fold(&recs), view);
    assert!(matches!(recs.last().map(|r| &r.event), Some(Event::RunFinished { .. })));

    // The owner's branch never moved: all work is on the run branch.
    assert_eq!(git(&f.repo, &["rev-parse", "main"]), f.base);

    // The digest proves each task: red on the base commit, green on the commit that landed it.
    let d = k.digest(&run).await.unwrap();
    let p2 = d.proofs.iter().find(|p| p.oid.as_str() == "O2").unwrap();
    assert!(p2.red_on_base);
    assert_eq!(p2.base_sha, f.base);
    assert_eq!(p2.head_sha.as_deref(), Some(commits[1].1.as_str()));
    assert_eq!(p2.head_exit, Some(0));
    assert_eq!(d.actuals.episodes, 3);
    assert_eq!((d.actuals.retires, d.actuals.restores), (2, 1));
    assert!(d.why.iter().any(|w| w.what == "restored" && w.reason.contains("mul(3, 4) should be 12")));

    // HEAD passed the pinned checks after every retire and every restore.
    assert_head_green_at_every_retire_and_restore(&f.repo, &recs, &branch);

    // The mock saw one request per episode; the second mul attempt resumed the same session.
    let reqs = mock.requests();
    assert_eq!(reqs.len(), 3);
    assert_eq!(reqs[1].oid, Oid::new("O2"));
    assert_eq!(reqs[1].session, reqs[2].session);
    assert!(!reqs[1].resume && reqs[2].resume, "the second attempt resumes the obligation's session");
    assert!(reqs.iter().all(|r| r.allowed_tools.iter().any(|t| t == "Bash(node checks/o1.js)")), "the oracle commands are allowlisted");
    assert!(reqs[2].prompt.contains("mul(3, 4) should be 12"), "the next attempt sees the failure");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_plan_gate_and_a_clean_tree_are_required() {
    let f = fixture();
    let mock = Arc::new(MockProvider::new(happy_script()));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let run = k.create_run("gate", &f.repo, None, None).await.unwrap();
    let err = k.command(Command::Start { run: run.clone() }).await.unwrap_err();
    assert!(err.reason.contains("plan"), "{err}");
    k.command(Command::SubmitPlan { run: run.clone(), drafts: two_plan() }).await.unwrap();
    let err = k.command(Command::Start { run: run.clone() }).await.unwrap_err();
    assert!(err.reason.contains("approve"), "{err}");
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    std::fs::write(f.repo.join("README.md"), "edited by the owner\n").unwrap();
    let err = k.command(Command::Start { run: run.clone() }).await.unwrap_err();
    assert!(err.reason.contains("uncommitted"), "{err}");
    assert_eq!(k.view(&run).await.unwrap().summary.status, RunStatus::Ready);
    git(&f.repo, &["checkout", "--", "README.md"]);
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn admission_rejects_a_green_oracle_and_its_dependents() {
    let f = fixture();
    std::fs::write(f.repo.join("lib/add.js"), ADD_OK).unwrap();
    git(&f.repo, &["add", "lib/add.js"]);
    git(&f.repo, &["commit", "-q", "-m", "add exists already"]);
    let mock = Arc::new(MockProvider::new(happy_script()));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let run = k.create_run("green", &f.repo, None, None).await.unwrap();
    let mut plan = two_plan();
    plan.push(draft("sub", "o3.js", &[]));
    k.command(Command::SubmitPlan { run: run.clone(), drafts: plan }).await.unwrap();
    let view = k.view(&run).await.unwrap();
    assert_eq!(view.summary.status, RunStatus::PlanReview);
    assert_eq!(view.obligations.len(), 1, "only sub is admitted");
    assert_eq!(view.obligations[0].obligation.id, Oid::new("O1"), "ids are dense and deterministic");
    assert_eq!(view.obligations[0].obligation.title, "make o3.js pass");
    let adm = view.obligations[0].obligation.oracle.admission.as_ref().expect("admitted");
    assert!(adm.red_on_base && adm.stable);
    let recs = records(&f.data, &run);
    let rejected: Vec<(String, String)> = recs
        .iter()
        .filter_map(|r| match &r.event {
            Event::OracleRejected { key, reason } => Some((key.clone(), reason.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(rejected.len(), 2);
    assert_eq!(rejected[0].0, "add");
    assert!(rejected[0].1.contains("already passes"), "{}", rejected[0].1);
    assert_eq!(rejected[1].0, "mul");
    assert!(rejected[1].1.contains("add"), "{}", rejected[1].1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn touching_a_pinned_file_is_rejected_restored_and_charged() {
    let f = fixture();
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::clean("cheated").with_file("checks/o1.js", "process.exit(0);\n"))
        .on_attempt("O1", 2, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK));
    let mock = Arc::new(MockProvider::new(script));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let run = start(&k, &f, vec![draft("add", "o1.js", &[])]).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let view = k.view(&run).await.unwrap();
    assert_eq!(ob(&view, "O1").attempts_used, 1);
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Discharged);
    assert_eq!(view.violations, 1);
    let recs = records(&f.data, &run);
    assert!(recs.iter().any(|r| matches!(&r.event, Event::Violation { kind, .. } if kind == "pinned_file")));
    // The candidate oracle never ran on the cheating change.
    let first_restore = recs.iter().position(|r| matches!(r.event, Event::RetireRestore { .. })).unwrap();
    assert!(!recs[..first_restore].iter().any(|r| matches!(r.event, Event::OracleRun { phase: OraclePhase::Candidate, .. })));
    let check = std::fs::read_to_string(f.repo.join("checks/o1.js")).unwrap();
    assert!(check.contains("require('../lib/add.js')"), "the pinned check is back");
    assert_head_green_at_every_retire_and_restore(&f.repo, &recs, &format!("longhaul/{run}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exhausted_attempts_escalate_once_then_park_and_block_dependents() {
    let f = fixture();
    // add never passes: 2 attempts on the first rung, 1 after the escalation.
    let script = Script::new().on_oid("O1", MockOutcome::clean("tried").with_file("lib/add.js", "exports.add = () => 0;\n")).on_oid("O3", MockOutcome::clean("wrote sub").with_file("lib/sub.js", SUB_OK));
    let mock = Arc::new(MockProvider::new(script));
    let k = Kernel::open(cfg(&f, mock.clone(), clock())).await.unwrap();
    let mut plan = two_plan();
    plan.push(draft("sub", "o3.js", &[]));
    let run = start(&k, &f, plan).await;
    let snap = settle(&k, &run).await;
    assert_eq!(snap.status, RunStatus::Finished, "parking blocks dependents, never the run");
    let view = k.view(&run).await.unwrap();
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Parked);
    assert_eq!(ob(&view, "O2").obligation.status, ObStatus::Blocked);
    assert_eq!(ob(&view, "O3").obligation.status, ObStatus::Discharged);
    assert_eq!(ob(&view, "O1").attempts_used, 3);
    let models: Vec<String> = mock.requests().iter().filter(|r| r.oid.as_str() == "O1").map(|r| r.model.model.clone()).collect();
    assert_eq!(models, vec!["mock-small", "mock-small", "mock-big"], "one escalation up the ladder");
    let recs = records(&f.data, &run);
    assert_eq!(recs.iter().filter(|r| matches!(r.event, Event::BudgetCharged { charge: Charge::Escalation, .. })).count(), 1);
    let Some(Event::RunFinished { summary }) = recs.last().map(|r| &r.event) else { panic!("finished last") };
    assert!(summary.contains("1 parked"), "{summary}");
    assert_eq!(git(&f.repo, &["status", "--porcelain", "--untracked-files=all"]), "");
    assert_head_green_at_every_retire_and_restore(&f.repo, &recs, &format!("longhaul/{run}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_expired_lease_kills_the_episode_and_charges_an_attempt() {
    let f = fixture();
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::clean("slow").with_sleep(Duration::from_secs(30)))
        .on_attempt("O1", 2, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK));
    let mock = Arc::new(MockProvider::new(script));
    let mut c = cfg(&f, mock, clock());
    c.lease = Duration::from_millis(300);
    let k = Kernel::open(c).await.unwrap();
    let run = start(&k, &f, vec![draft("add", "o1.js", &[])]).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let recs = records(&f.data, &run);
    assert!(recs.iter().any(|r| matches!(r.event, Event::EpisodeEnded { exit: ExitClass::Timeout, .. })));
    assert_eq!(ob(&k.view(&run).await.unwrap(), "O1").attempts_used, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn global_episode_cap_stops_the_run_with_a_reason() {
    let f = fixture();
    let script = Script::new().on_oid("O1", MockOutcome::clean("tried").with_file("lib/add.js", "exports.add = () => 0;\n"));
    let mock = Arc::new(MockProvider::new(script));
    let k = Kernel::open(cfg(&f, mock.clone(), clock())).await.unwrap();
    let run = k.create_run("capped", &f.repo, Some(Caps { max_episodes: 2, ..caps() }), None).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![draft("add", "o1.js", &[])] }).await.unwrap();
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Stopped);
    assert_eq!(mock.requests().len(), 2);
    let recs = records(&f.data, &run);
    let Some(Event::RunStopped { reason }) = recs.last().map(|r| &r.event) else { panic!("stopped last") };
    assert!(reason.contains("episode"), "{reason}");
}

/// The ledger may not live inside the repository the run works on (a builder could rewrite it, and an ignored
/// data folder is invisible to the guard).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_data_folder_inside_the_repository_is_refused() {
    let f = fixture();
    for inner in [f.repo.join(".longhaul"), f.repo.join("lib").join("ledger")] {
        let mock = Arc::new(MockProvider::new(Script::new()));
        let mut c = cfg(&f, mock, clock());
        c.data_dir = inner.clone();
        let k = Kernel::open(c).await.unwrap();
        let err = k.create_run("ledger in the repo", &f.repo, None, None).await.unwrap_err();
        assert_eq!(err.command, "create_run");
        assert!(err.reason.contains("inside the repository"), "{}: {err}", inner.display());
        assert!(k.runs().await.unwrap().is_empty(), "nothing was recorded");
        k.shutdown().await;
    }
    // A data folder beside the repository is fine.
    let mock = Arc::new(MockProvider::new(Script::new()));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    k.create_run("ledger beside the repo", &f.repo, None, None).await.expect("a data folder outside the repository is allowed");
}

/// FB1: the regression half of a retire. O2's first attempt writes a correct mul but breaks add (O1, already
/// retired): its own check passes, O1's regression check fails, the change is restored and one attempt is charged.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_that_breaks_a_retired_check_is_restored_and_charged() {
    let f = fixture();
    const MUL_ALONE: &str = "exports.mul = (a, b) => a * b;\n";
    const ADD_BROKEN: &str = "exports.add = () => 0;\n";
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK))
        .on_attempt("O2", 1, MockOutcome::clean("wrote mul, broke add").with_file("lib/mul.js", MUL_ALONE).with_file("lib/add.js", ADD_BROKEN))
        .on_attempt("O2", 2, MockOutcome::clean("wrote mul").with_file("lib/mul.js", MUL_ALONE));
    let mock = Arc::new(MockProvider::new(script));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let run = start(&k, &f, two_plan()).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let recs = records(&f.data, &run);
    let regression_fail = recs.iter().position(|r| {
        matches!(&r.event, Event::OracleRun { oid, phase: OraclePhase::Regression, exit_code, .. } if oid.as_str() == "O1" && *exit_code != Some(0))
    });
    let regression_fail = regression_fail.expect("O1's check ran as a regression check and failed");
    let restore = recs[regression_fail..]
        .iter()
        .find_map(|r| match &r.event {
            Event::RetireRestore { oid, reason, .. } if oid.as_str() == "O2" => Some(reason.clone()),
            _ => None,
        })
        .expect("O2's change was restored");
    assert!(restore.contains("broke the check of O1"), "{restore}");
    let view = k.view(&run).await.unwrap();
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Discharged);
    assert_eq!(ob(&view, "O2").obligation.status, ObStatus::Discharged);
    assert_eq!(ob(&view, "O2").attempts_used, 1, "breaking a retired check costs one attempt");
    let commits: Vec<Vec<String>> = recs
        .iter()
        .filter_map(|r| match &r.event {
            Event::RetireCommit { files, .. } => Some(files.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(commits, vec![vec!["lib/add.js".to_string()], vec!["lib/mul.js".to_string()]], "the broken add never lands");
    assert_eq!(std::fs::read_to_string(f.repo.join("lib/add.js")).unwrap(), ADD_OK);
    assert_eq!(git(&f.repo, &["status", "--porcelain", "--untracked-files=all"]), "");
    assert_head_green_at_every_retire_and_restore(&f.repo, &recs, &format!("longhaul/{run}"));
}

/// FB5: a provider failure after the episode wrote a file. The file is removed by the restore (the next attempt
/// starts from the last green commit), and the failure is not charged as an attempt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_network_failure_after_a_write_restores_the_tree_and_charges_nothing() {
    let f = fixture();
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::exit(ExitClass::Network).with_file("lib/add.js", ADD_OK).with_file("lib/scratch.txt", "temp"))
        .on_attempt("O1", 2, MockOutcome::clean("wrote nothing"))
        .on_attempt("O1", 3, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK));
    let mock = Arc::new(MockProvider::new(script));
    let mut c = cfg(&f, mock.clone(), clock());
    c.provider_backoff = Duration::from_millis(200);
    let k = Kernel::open(c).await.unwrap();
    let run = start(&k, &f, vec![draft("add", "o1.js", &[])]).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let recs = records(&f.data, &run);
    assert!(recs.iter().any(|r| matches!(r.event, Event::EpisodeEnded { exit: ExitClass::Network, .. })));
    let first = recs
        .iter()
        .find_map(|r| match &r.event {
            Event::RetireRestore { eid, reason, to_commit, .. } if eid.as_str() == "E1" => Some((reason.clone(), to_commit.clone())),
            _ => None,
        })
        .expect("the failed episode was restored");
    assert!(first.0.contains("nothing was charged"), "{}", first.0);
    assert_eq!(first.1, f.base);
    // The second attempt saw no leftover add.js: its check failed and that (only) was charged.
    let candidates: Vec<Option<i32>> = recs
        .iter()
        .filter_map(|r| match &r.event {
            Event::OracleRun { phase: OraclePhase::Candidate, exit_code, .. } => Some(*exit_code),
            _ => None,
        })
        .collect();
    assert_eq!(candidates.len(), 2, "{candidates:?}");
    assert_ne!(candidates[0], Some(0), "the leftover file of the failed episode was removed");
    assert_eq!(candidates[1], Some(0));
    let view = k.view(&run).await.unwrap();
    assert_eq!(ob(&view, "O1").attempts_used, 1, "the network failure was not charged");
    assert_eq!(mock.requests().len(), 3);
    let commit_files = recs.iter().find_map(|r| match &r.event {
        Event::RetireCommit { files, .. } => Some(files.clone()),
        _ => None,
    });
    assert_eq!(commit_files, Some(vec!["lib/add.js".to_string()]), "the retire commit holds the work of the clean attempt");
    assert!(!f.repo.join("lib/scratch.txt").exists());
    assert_eq!(git(&f.repo, &["status", "--porcelain", "--untracked-files=all"]), "");
    assert_head_green_at_every_retire_and_restore(&f.repo, &recs, &format!("longhaul/{run}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_longhaul_checkout_itself_is_refused() {
    let f = fixture();
    let mock = Arc::new(MockProvider::new(Script::new()));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    // The repository that holds this crate, a folder inside it, and a folder that contains it.
    let mut root = manifest.to_path_buf();
    while !root.join(".git").exists() {
        root = root.parent().expect("the crate lives in a git checkout").to_path_buf();
    }
    for path in [root.clone(), manifest.to_path_buf(), root.parent().unwrap().to_path_buf()] {
        let err = k.create_run("self", &path, None, None).await.unwrap_err();
        assert!(err.reason.contains("Longhaul source"), "{}: {err}", path.display());
    }
    assert!(k.runs().await.unwrap().is_empty(), "nothing was recorded");

    // The override lets it through the self hosting check (it may still fail later for other reasons).
    let mock = Arc::new(MockProvider::new(Script::new()));
    let mut c = cfg(&f, mock, clock());
    c.allow_self = true;
    c.data_dir = f.dir.path().join("data2");
    let k2 = Kernel::open(c).await.unwrap();
    if let Err(err) = k2.create_run("self", &root, None, None).await {
        assert!(!err.reason.contains("Longhaul source"), "{err}");
    }
}
