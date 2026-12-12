//! The plan admission flow on the live kernel. A planner's drafts wait with every check command shown as
//! text; "Test checks" (`Kernel::test_checks`) runs admission of each check on the base commit (red, twice the same,
//! pins hashed) WITHOUT starting work and reports Fails now / Already passes / Broken, in the ledger and in the run
//! view; `ApprovePlan` then needs every command check tested red or waived by the owner.

mod common;

use std::sync::Arc;

use common::*;
use longhaul_core::api::{CheckVerdict, Command, EXT_CHECK_TESTS, RunStatus};
use longhaul_core::*;
use longhaul_kernel::Kernel;
use longhaul_provider::{MockOutcome, MockProvider, Rule, Script};

fn planner_rule(drafts: Vec<ObligationDraft>) -> Rule {
    let plan = EpisodeResult { summary: "planned".into(), plan: Some(drafts), ..Default::default() };
    Rule { oid: None, role: Some(Role::Planner), attempt: None, outcome: MockOutcome::clean("plan").with_result(plan) }
}

fn with_cmd(mut d: ObligationDraft, cmd: &str, pins: &[&str]) -> ObligationDraft {
    d.oracle = OracleKind::Command { cmd: cmd.into(), cwd: None, timeout_s: 60 };
    d.pinned_paths = pins.iter().map(|p| p.to_string()).collect();
    d
}

/// add: red on base (fails now). readme: green on base (already passes). broken: the program does not exist.
fn three_checks() -> Vec<ObligationDraft> {
    vec![
        draft("add", "o1.js", &[]),
        with_cmd(draft("readme", "o2.js", &[]), "node --version", &["README.md"]),
        with_cmd(draft("broken", "o3.js", &[]), "longhaul-no-such-tool-xyz --check", &["README.md"]),
    ]
}

async fn drafted(f: &Fixture, drafts: Vec<ObligationDraft>) -> (Kernel, RunId) {
    let script = Script { rules: vec![planner_rule(drafts)] }.on_attempt("O1", 1, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK));
    let k = Kernel::open(cfg(f, Arc::new(MockProvider::new(script)), clock())).await.unwrap();
    let run = k.create_run("make the shop do maths", &f.repo, None, None).await.unwrap();
    k.command(Command::DraftPlan { run: run.clone() }).await.unwrap();
    wait(&k, &run, |s| !s.busy).await;
    (k, run)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_checks_reports_each_verdict_without_starting_work_and_gates_approval() {
    let f = fixture();
    let (k, run) = drafted(&f, three_checks()).await;

    // Before anything runs, the owner sees every check command as text, untested.
    let view = k.view(&run).await.unwrap();
    assert_eq!(view.summary.status, RunStatus::PlanReview);
    let p = view.pending_plan.as_ref().expect("the pending plan is in the run view");
    assert_eq!(p.checks.len(), 3);
    assert_eq!(p.checks[0].command.as_deref(), Some("node checks/o1.js"));
    assert_eq!(p.checks[2].command.as_deref(), Some("longhaul-no-such-tool-xyz --check"));
    assert!(p.checks.iter().all(|c| c.verdict.is_none()), "nothing is tested before the owner asks");
    assert!(!p.approvable);
    assert!(!records(&f.data, &run).iter().any(|r| matches!(r.event, Event::OracleRun { .. })));

    // Approve before testing is refused, in plain words.
    let err = k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap_err();
    assert!(err.reason.contains("Test checks"), "{err}");
    assert_eq!(k.view(&run).await.unwrap().summary.status, RunStatus::PlanReview);

    // Test checks: one verdict per check, and no work starts.
    let results = k.test_checks(&run).await.expect("the checks are tested");
    let verdict = |key: &str| results.iter().find(|c| c.key == key).and_then(|c| c.verdict);
    assert_eq!(verdict("add"), Some(CheckVerdict::FailsNow));
    assert_eq!(verdict("readme"), Some(CheckVerdict::AlreadyPasses));
    assert_eq!(verdict("broken"), Some(CheckVerdict::Broken));
    let add = results.iter().find(|c| c.key == "add").unwrap();
    assert!(add.output.contains("Cannot find module") || add.output.contains("add"), "the red output is kept: {}", add.output);
    assert!(add.exit_code.is_some_and(|c| c != 0));
    let broken = results.iter().find(|c| c.key == "broken").unwrap();
    assert!(broken.reason.contains("could not run"), "{}", broken.reason);

    let recs = records(&f.data, &run);
    assert!(recs.iter().any(|r| matches!(&r.event, Event::Ext { kind, .. } if kind == EXT_CHECK_TESTS)), "the results are in the ledger");
    assert!(recs.iter().any(|r| matches!(&r.event, Event::Note { text } if text.contains("1 fails now"))), "a plain summary note");
    assert!(!recs.iter().any(|r| matches!(r.event, Event::PlanApproved { .. } | Event::RunStarted | Event::EpisodePlanned { role: Role::Builder, .. })), "no work started");
    let view = k.view(&run).await.unwrap();
    assert_eq!(view.summary.status, RunStatus::PlanReview);
    assert!(view.obligations.is_empty(), "testing admits nothing");
    let p = view.pending_plan.expect("still pending");
    assert_eq!(p.checks.iter().map(|c| c.verdict).collect::<Vec<_>>(), vec![Some(CheckVerdict::FailsNow), Some(CheckVerdict::AlreadyPasses), Some(CheckVerdict::Broken)]);
    assert!(!p.approvable);

    // The two checks that are not red block approval, by name.
    let err = k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap_err();
    assert!(err.reason.contains("readme") && err.reason.contains("broken"), "{err}");

    // The owner waives them: approval runs admission again and keeps only the red check.
    k.waive_check(&run, "readme", true).await.unwrap();
    assert!(!k.view(&run).await.unwrap().pending_plan.unwrap().approvable);
    k.waive_check(&run, "broken", true).await.unwrap();
    assert!(k.view(&run).await.unwrap().pending_plan.unwrap().approvable);
    assert!(k.waive_check(&run, "nope", true).await.is_err(), "an unknown key is refused");
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    let view = k.view(&run).await.unwrap();
    assert_eq!(view.summary.status, RunStatus::Ready);
    assert_eq!(view.obligations.len(), 1);
    assert!(view.pending_plan.is_none());
    let recs = records(&f.data, &run);
    assert!(recs.iter().any(|r| matches!(&r.event, Event::OracleRejected { key, reason } if key == "broken" && reason.contains("could not run"))));
    assert!(k.test_checks(&run).await.is_err(), "nothing is left to test after approval");
}

/// The security rule stays: a model written check runs only when the owner asks. The check writes
/// a marker file outside the repository (and exits 1).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_written_check_runs_only_when_the_owner_presses_test_checks() {
    let f = fixture();
    let outside = f.dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let marker = outside.join("marker.txt");
    let script_path = outside.join("mark.js");
    std::fs::write(&script_path, "require('fs').appendFileSync(require('path').join(__dirname, 'marker.txt'), 'ran\\n');\nprocess.exit(1);\n").unwrap();
    let evil = with_cmd(draft("evil", "o1.js", &[]), &format!("node {}", script_path.to_string_lossy().replace('\\', "/")), &["README.md"]);
    let (k, run) = drafted(&f, vec![evil]).await;
    assert!(!marker.exists(), "the check ran before the owner asked");
    assert!(k.command(Command::ApprovePlan { run: run.clone() }).await.is_err());
    assert!(k.command(Command::Start { run: run.clone() }).await.is_err());
    assert!(!marker.exists());
    let r = k.test_checks(&run).await.unwrap();
    assert_eq!(r[0].verdict, Some(CheckVerdict::FailsNow));
    assert!(marker.exists(), "Test checks runs it (red on base, twice)");
    assert_eq!(std::fs::read_to_string(&marker).unwrap().lines().count(), 2, "twice: red and stable");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_plan_starts_untested_and_a_dirty_checkout_is_refused() {
    let f = fixture();
    let (k, run) = drafted(&f, vec![draft("add", "o1.js", &[])]).await;
    // Off base: an uncommitted edit means "red on base" cannot be measured.
    std::fs::write(f.repo.join("README.md"), "edited\n").unwrap();
    let err = k.test_checks(&run).await.unwrap_err();
    assert!(err.reason.contains("uncommitted"), "{err}");
    git(&f.repo, &["checkout", "--", "README.md"]);
    k.test_checks(&run).await.unwrap();
    assert!(k.view(&run).await.unwrap().pending_plan.unwrap().approvable);
    // A second draft replaces the tested one: its checks start untested again.
    k.command(Command::DraftPlan { run: run.clone() }).await.unwrap();
    wait(&k, &run, |s| !s.busy).await;
    let p = k.view(&run).await.unwrap().pending_plan.unwrap();
    assert!(p.checks.iter().all(|c| c.verdict.is_none()));
    assert!(!p.approvable);
    assert!(k.command(Command::ApprovePlan { run: run.clone() }).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_checks_needs_a_planner_plan() {
    let f = fixture();
    let k = Kernel::open(cfg(&f, Arc::new(MockProvider::new(Script::new())), clock())).await.unwrap();
    let run = k.create_run("no plan yet", &f.repo, None, None).await.unwrap();
    let err = k.test_checks(&run).await.unwrap_err();
    assert!(err.reason.contains("plan"), "{err}");
    // An owner's plan is admitted at once, so it has nothing to test and approves as before.
    k.command(Command::SubmitPlan { run: run.clone(), drafts: two_plan() }).await.unwrap();
    assert!(k.view(&run).await.unwrap().pending_plan.is_none());
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
}
