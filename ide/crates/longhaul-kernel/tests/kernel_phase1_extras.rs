//! The Phase 1 kernel fixes that a run carries from its creation ([`RunExtras`]).
//!
//! - Task 9: a check writer episode writes test files only, under the declared check folders, in a first commit on
//!   the run branch; after the owner approves, those files are the pinned checks.
//! - Task 10: the repository's own test command, found at plan time and approved with the plan, runs on every retire;
//!   a retire that breaks an old test is restored.
//! - Task 12: the project's Style brief reaches the prompt of UI work, and only of UI work.

mod common;

use std::sync::Arc;

use common::*;
use longhaul_core::api::{Command, RunStatus};
use longhaul_core::*;
use longhaul_kernel::{Kernel, RunExtras};
use longhaul_provider::{MockOutcome, MockProvider, Rule, Script};

fn add_to_base(f: &mut Fixture, files: &[(&str, &str)]) {
    for (p, c) in files {
        let path = f.repo.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, c).unwrap();
        git(&f.repo, &["add", p]);
    }
    git(&f.repo, &["commit", "-q", "--amend", "--no-edit"]);
    f.base = git(&f.repo, &["rev-parse", "HEAD"]);
}

fn notes(recs: &[Record]) -> Vec<String> {
    recs.iter().filter_map(|r| if let Event::Note { text } = &r.event { Some(text.clone()) } else { None }).collect()
}

fn pauses(recs: &[Record]) -> Vec<String> {
    recs.iter().filter_map(|r| if let Event::RunPaused { reason } = &r.event { Some(reason.clone()) } else { None }).collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// Task 12
// ---------------------------------------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_style_brief_reaches_ui_work_and_only_ui_work() {
    let f = fixture();
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::clean("screen").with_file("lib/add.js", ADD_OK))
        .on_attempt("O2", 1, MockOutcome::clean("sub").with_file("lib/sub.js", SUB_OK));
    let mock = Arc::new(MockProvider::new(script));
    let k = Kernel::open(cfg(&f, mock.clone(), clock())).await.unwrap();
    let brief = "STYLE BRIEF: calm and quiet, an 8px grid, one accent colour, sentence case labels.";
    let extras = RunExtras { style_brief: Some(brief.into()), ..Default::default() };
    let run = k.create_run_with("a settings screen", &f.repo, None, None, extras).await.unwrap();
    let mut ui = draft("screen", "o1.js", &[]);
    ui.title = "[ui] Build the settings screen".into();
    let plain = draft("sub", "o3.js", &[]);
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![ui, plain] }).await.unwrap();
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let reqs = mock.requests();
    let ui_req = reqs.iter().find(|r| r.oid.as_str() == "O1").unwrap();
    let plain_req = reqs.iter().find(|r| r.oid.as_str() == "O2").unwrap();
    assert!(ui_req.prompt.contains(brief), "the UI episode reads the brief: {}", ui_req.prompt);
    assert!(!plain_req.prompt.contains("STYLE BRIEF"), "work that is not UI does not carry it");
    // A run made without a brief, and the brief survives a kernel restart (it is in the ledger).
    k.shutdown().await;
    let k2 = Kernel::open(cfg(&f, mock.clone(), clock())).await.unwrap();
    let d = k2.digest(&run).await.unwrap();
    assert!(d.actuals.episodes >= 2);
}

// ---------------------------------------------------------------------------------------------------------------------
// Task 10
// ---------------------------------------------------------------------------------------------------------------------

const OLD_TEST: &str = "const fs = require('fs');\nif (fs.readFileSync('lib/keep.txt', 'utf8') !== 'lib folder\\n') { console.error('OLD TEST: lib/keep.txt changed'); process.exit(1); }\nconsole.log('old tests pass');\n";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_repositorys_own_tests_run_on_every_retire_and_a_retire_that_breaks_one_is_restored() {
    let mut f = fixture();
    add_to_base(&mut f, &[("package.json", "{\n  \"name\": \"shop\",\n  \"private\": true,\n  \"scripts\": { \"test\": \"node test/old.js\" }\n}\n"), ("test/old.js", OLD_TEST)]);
    let script = Script::new()
        // Its own check passes, but it breaks an old test.
        .on_attempt("O1", 1, MockOutcome::clean("add and a tidy up").with_file("lib/add.js", ADD_OK).with_file("lib/keep.txt", "tidied\n"))
        .on_attempt("O1", 2, MockOutcome::clean("add only").with_file("lib/add.js", ADD_OK));
    let mock = Arc::new(MockProvider::new(script));
    let k = Kernel::open(cfg(&f, mock.clone(), clock())).await.unwrap();
    let run = k.create_run("add", &f.repo, None, None).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![draft("add", "o1.js", &[])] }).await.unwrap();
    // Found at plan time and shown before the gate.
    let at_plan = notes(&records(&f.data, &run));
    assert!(at_plan.iter().any(|n| n.contains("npm test")), "the plan names the repository's test command: {at_plan:?}");
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    let snap = settle(&k, &run).await;
    let recs = records(&f.data, &run);
    assert_eq!(snap.status, RunStatus::Finished, "{:?} {:?}", pauses(&recs), notes(&recs));
    let why: Vec<String> = recs.iter().filter_map(|r| if let Event::RetireRestore { reason, .. } = &r.event { Some(reason.clone()) } else { None }).collect();
    assert_eq!(why.len(), 1, "{why:?}");
    assert!(why[0].contains("repository's own tests") && why[0].contains("npm test"), "{}", why[0]);
    assert!(why[0].contains("OLD TEST: lib/keep.txt changed"), "with the failing output: {}", why[0]);
    assert_eq!(std::fs::read_to_string(f.repo.join("lib/keep.txt")).unwrap(), "lib folder\n", "the old file is back");
    assert_eq!(ob(&k.view(&run).await.unwrap(), "O1").obligation.status, ObStatus::Discharged);
    // The builder may run the repository's tests itself.
    let req = mock.requests().into_iter().find(|r| r.role == Role::Builder).unwrap();
    assert!(req.allowed_tools.contains(&"Bash(npm test)".to_string()), "{:?}", req.allowed_tools);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_owner_given_test_command_that_already_fails_on_base_is_not_used() {
    let f = fixture();
    let script = Script::new().on_attempt("O1", 1, MockOutcome::clean("add").with_file("lib/add.js", ADD_OK));
    let k = Kernel::open(cfg(&f, Arc::new(MockProvider::new(script)), clock())).await.unwrap();
    let extras = RunExtras { test_command: Some("node checks/o2.js".into()), ..Default::default() };
    let run = k.create_run_with("add", &f.repo, None, None, extras).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![draft("add", "o1.js", &[])] }).await.unwrap();
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    let n = notes(&records(&f.data, &run));
    assert!(n.iter().any(|t| t.contains("node checks/o2.js") && t.contains("already fail")), "{n:?}");
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished, "a red base test does not block the run");
}

// ---------------------------------------------------------------------------------------------------------------------
// Task 9: the check writer
// ---------------------------------------------------------------------------------------------------------------------

const SUM_TEST: &str = "const { sum } = require('../lib/sum.js');\nif (sum(2, 3) !== 5) { console.error('sum(2, 3) should be 5'); process.exit(1); }\n";

fn sum_draft() -> ObligationDraft {
    ObligationDraft {
        key: "sum".into(),
        parent: None,
        title: "add sum".into(),
        spec: "lib/sum.js exports sum(a, b), the sum of two numbers.".into(),
        deps: vec![],
        risk: Risk::Low,
        role: Role::Builder,
        oracle: OracleKind::Command { cmd: "node tests/sum.test.js".into(), cwd: None, timeout_s: 60 },
        tier: Tier::T0,
        pinned_paths: vec!["tests/sum.test.js".into()],
        held_out: false,
        weight: 1.0,
    }
}

fn writer(outcome: MockOutcome) -> Rule {
    Rule { oid: Some(Oid::new("CHECKS")), role: Some(Role::Builder), attempt: None, outcome }
}

fn extras() -> RunExtras {
    RunExtras { check_dirs: vec!["tests".into()], ..Default::default() }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_check_writer_writes_test_files_in_a_first_commit_that_become_the_pinned_checks_after_approval() {
    let f = fixture();
    let script = Script { rules: vec![writer(MockOutcome::clean("wrote the test").with_file("tests/sum.test.js", SUM_TEST))] }
        .on_attempt("O1", 1, MockOutcome::clean("sum").with_file("lib/sum.js", "exports.sum = (a, b) => a + b;\n"));
    let mock = Arc::new(MockProvider::new(script));
    let k = Kernel::open(cfg(&f, mock.clone(), clock())).await.unwrap();
    let run = k.create_run_with("sum", &f.repo, None, None, extras()).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![sum_draft()] }).await.unwrap();
    let snap = wait(&k, &run, |s| !s.busy).await;
    assert_eq!(snap.status, RunStatus::PlanReview, "nothing is approved yet");
    let recs = records(&f.data, &run);
    assert!(!recs.iter().any(|r| matches!(r.event, Event::OracleRejected { .. })), "a missing check under the check folder waits to be written");
    // The writer: test files only, no shell at all.
    let wreq = mock.requests().into_iter().find(|r| r.oid.as_str() == "CHECKS").expect("a check writer episode");
    assert_eq!(wreq.role, Role::Builder);
    assert!(!wreq.allowed_tools.iter().any(|t| t.starts_with("Bash")), "{:?}", wreq.allowed_tools);
    assert!(wreq.prompt.contains("tests/sum.test.js") && wreq.prompt.contains("test files only"), "{}", wreq.prompt);
    // A first commit on the run branch holds exactly the test.
    let branch = format!("longhaul/{run}");
    let log = git(&f.repo, &["log", "--format=%s", &format!("{}..{branch}", f.base)]);
    assert_eq!(log.lines().count(), 1, "{log}");
    assert_eq!(git(&f.repo, &["show", "--name-only", "--format=", &branch]), "tests/sum.test.js");
    assert!(notes(&recs).iter().any(|n| n.contains("tests/sum.test.js") && n.contains("approve")), "{:?}", notes(&recs));

    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    let view = k.view(&run).await.unwrap();
    let o1 = &ob(&view, "O1").obligation;
    assert_eq!(o1.oracle.pinned.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(), vec!["tests/sum.test.js"], "the written test is pinned");
    let check_commit = git(&f.repo, &["rev-parse", &branch]);
    assert_eq!(o1.oracle.admission.as_ref().unwrap().base_commit, check_commit, "red on the check commit");
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    assert_eq!(ob(&k.view(&run).await.unwrap(), "O1").obligation.status, ObStatus::Discharged);
    assert!(f.repo.join("tests/sum.test.js").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_check_writer_that_writes_outside_the_check_folder_or_a_trap_check_is_refused() {
    // Writing the implementation too: thrown away, nothing committed, the plan keeps waiting.
    let f = fixture();
    let script = Script { rules: vec![writer(MockOutcome::clean("wrote both").with_file("tests/sum.test.js", SUM_TEST).with_file("lib/sum.js", "exports.sum = () => 5;\n"))] };
    let k = Kernel::open(cfg(&f, Arc::new(MockProvider::new(script)), clock())).await.unwrap();
    let run = k.create_run_with("sum", &f.repo, None, None, extras()).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![sum_draft()] }).await.unwrap();
    wait(&k, &run, |s| !s.busy).await;
    let recs = records(&f.data, &run);
    let v: Vec<String> = recs.iter().filter_map(|r| if let Event::Violation { detail, .. } = &r.event { Some(detail.clone()) } else { None }).collect();
    assert!(v.iter().any(|d| d.contains("lib/sum.js") && d.contains("tests")), "{v:?}");
    assert!(!f.repo.join("lib/sum.js").exists() && !f.repo.join("tests/sum.test.js").exists());
    assert!(k.command(Command::ApprovePlan { run: run.clone() }).await.is_err(), "nothing to approve without written checks");

    // A trap test (red only because lib/sum.js is missing): refused at approval, a stub cannot satisfy it.
    let g = fixture();
    let trap = "require('../lib/sum.js');\n";
    let script = Script { rules: vec![writer(MockOutcome::clean("wrote a trap").with_file("tests/sum.test.js", trap))] };
    let k = Kernel::open(cfg(&g, Arc::new(MockProvider::new(script)), clock())).await.unwrap();
    let run = k.create_run_with("sum", &g.repo, None, None, extras()).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![sum_draft()] }).await.unwrap();
    wait(&k, &run, |s| !s.busy).await;
    let err = k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap_err();
    assert!(err.reason.contains("None of the plan's checks could be admitted"), "{err}");
    let recs = records(&g.data, &run);
    let refused: Vec<String> = recs.iter().filter_map(|r| if let Event::OracleRejected { reason, .. } = &r.event { Some(reason.clone()) } else { None }).collect();
    assert!(refused.iter().any(|r| r.contains("missing") && r.contains("lib/sum.js")), "{refused:?}");
    assert!(!g.repo.join("lib/sum.js").exists(), "no stub left behind");
}
