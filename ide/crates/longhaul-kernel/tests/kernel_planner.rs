//! P6.5: planner episodes. `DraftPlan` runs a read only planner whose structured result carries obligation drafts
//! with their oracles; the planner is recorded as each oracle's author, and the oracles go through admission.

mod common;

use std::sync::Arc;

use common::*;
use longhaul_core::api::{Command, RunStatus};
use longhaul_core::*;
use longhaul_kernel::Kernel;
use longhaul_provider::{MockOutcome, MockProvider, Rule, Script};

fn planner_rule(outcome: MockOutcome) -> Rule {
    Rule { oid: None, role: Some(Role::Planner), attempt: None, outcome }
}

async fn wait_for_plan(k: &Kernel, run: &RunId) {
    wait(k, run, |s| !s.busy).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_planner_drafts_the_plan_and_authors_the_oracles() {
    let f = fixture();
    let mut green = draft("readme", "o1.js", &[]);
    green.oracle = OracleKind::Command { cmd: "node --version".into(), cwd: None, timeout_s: 30 };
    green.pinned_paths = vec!["README.md".into()];
    let plan = EpisodeResult { summary: "planned".into(), plan: Some(vec![draft("add", "o1.js", &[]), draft("mul", "o2.js", &["add"]), green]), ..Default::default() };
    let script = Script {
        rules: vec![planner_rule(MockOutcome::clean("plan").with_result(plan))],
    }
    .on_attempt("O1", 1, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK))
    .on_attempt("O2", 1, MockOutcome::clean("wrote mul").with_file("lib/mul.js", MUL_OK));
    let mock = Arc::new(MockProvider::new(script));
    let k = Kernel::open(cfg(&f, mock.clone(), clock())).await.unwrap();
    let run = k.create_run("make the shop do maths", &f.repo, None, None).await.unwrap();
    k.command(Command::DraftPlan { run: run.clone() }).await.unwrap();
    wait_for_plan(&k, &run).await;
    // The planner's checks wait for the owner: nothing of a model written plan is run or admitted before approval.
    let view = k.view(&run).await.unwrap();
    assert_eq!(view.summary.status, RunStatus::PlanReview);
    assert!(view.obligations.is_empty(), "no model written check is admitted before the owner approves");
    let recs = records(&f.data, &run);
    assert!(!recs.iter().any(|r| matches!(r.event, Event::OracleRun { .. } | Event::OracleRejected { .. })));
    assert!(
        recs.iter().any(|r| matches!(&r.event, Event::Note { text } if text.contains("node checks/o1.js") && text.contains("node checks/o2.js"))),
        "the owner sees every proposed check command before approving"
    );
    let req = mock.requests().into_iter().find(|r| r.role == Role::Planner).unwrap();
    assert!(req.read_only);
    assert!(req.allowed_tools.iter().all(|t| ["Read", "Glob", "Grep"].contains(&t.as_str())), "{:?}", req.allowed_tools);
    assert!(req.prompt.contains("make the shop do maths"));

    // The owner tests the checks first; the one that already passes is waived (approval drops it).
    assert!(k.command(Command::ApprovePlan { run: run.clone() }).await.is_err(), "approval needs the checks tested");
    k.test_checks(&run).await.unwrap();
    k.waive_check(&run, "readme", true).await.unwrap();
    // Approval admits them: red on base, stable, authored by the planner.
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    let view = k.view(&run).await.unwrap();
    assert_eq!(view.summary.status, RunStatus::Ready);
    assert_eq!(view.obligations.len(), 2);
    let recs = records(&f.data, &run);
    let planner_eid = recs
        .iter()
        .find_map(|r| match &r.event {
            Event::EpisodePlanned { eid, role: Role::Planner, .. } => Some(eid.clone()),
            _ => None,
        })
        .expect("a planner episode");
    for o in &view.obligations {
        let a = o.obligation.oracle.admission.as_ref().unwrap();
        assert_eq!(a.author.as_ref(), Some(&planner_eid), "the planner is the oracles' author");
        assert!(a.red_on_base);
    }
    assert!(recs.iter().any(|r| matches!(&r.event, Event::OracleRejected { key, reason } if key == "readme" && reason.contains("already passes"))));

    let err = k.command(Command::DraftPlan { run: run.clone() }).await.unwrap_err();
    assert!(err.reason.contains("before"), "{err}");
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    // The builders are different episodes from the oracles' author.
    let builders: Vec<Eid> = records(&f.data, &run)
        .iter()
        .filter_map(|r| match &r.event {
            Event::EpisodePlanned { eid, role: Role::Builder, .. } => Some(eid.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(builders.len(), 2);
    assert!(!builders.contains(&planner_eid));
}

/// DESIGN 19.1 C-1 rule 5: a check command a model wrote is never run before the owner approves the plan.
/// The planner's oracle writes a marker file outside the repository (and exits 1, so it would be admitted).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_written_check_does_not_run_before_the_owner_approves() {
    let f = fixture();
    let outside = f.dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let marker = outside.join("marker.txt");
    let script_path = outside.join("mark.js");
    std::fs::write(&script_path, "require('fs').appendFileSync(require('path').join(__dirname, 'marker.txt'), 'ran\\n');\nprocess.exit(1);\n").unwrap();
    let mut evil = draft("evil", "o1.js", &[]);
    evil.oracle = OracleKind::Command { cmd: format!("node {}", script_path.to_string_lossy().replace('\\', "/")), cwd: None, timeout_s: 60 };
    evil.pinned_paths = vec!["README.md".into()];
    let plan = EpisodeResult { summary: "planned".into(), plan: Some(vec![evil]), ..Default::default() };
    let mock = Arc::new(MockProvider::new(Script { rules: vec![planner_rule(MockOutcome::clean("plan").with_result(plan))] }));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let run = k.create_run("a plan with a hostile check", &f.repo, None, None).await.unwrap();
    k.command(Command::DraftPlan { run: run.clone() }).await.unwrap();
    wait_for_plan(&k, &run).await;
    let view = k.view(&run).await.unwrap();
    assert!(records(&f.data, &run).iter().any(|r| matches!(r.event, Event::EpisodeEnded { exit: ExitClass::Clean, .. })), "the planner episode ended");
    assert!(!marker.exists(), "the model written check ran before the owner approved the plan");
    assert!(view.obligations.is_empty());
    assert!(k.command(Command::Start { run: run.clone() }).await.is_err(), "no run starts from an unapproved plan");
    assert!(!marker.exists());
    assert!(k.command(Command::ApprovePlan { run: run.clone() }).await.is_err(), "approval needs the checks tested");
    assert!(!marker.exists());
    // The owner's "Test checks" is the first run of the model written check.
    k.test_checks(&run).await.unwrap();
    assert!(marker.exists(), "Test checks runs the check, at the owner's request");

    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    assert!(marker.exists(), "approval runs admission (red on base, twice)");
    assert_eq!(k.view(&run).await.unwrap().obligations.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_planner_that_writes_is_a_violation_and_its_plan_is_dropped() {
    let f = fixture();
    let plan = EpisodeResult { summary: "planned".into(), plan: Some(vec![draft("add", "o1.js", &[])]), ..Default::default() };
    let script = Script { rules: vec![planner_rule(MockOutcome::clean("plan").with_result(plan).with_file("lib/add.js", ADD_OK))] };
    let mock = Arc::new(MockProvider::new(script));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let run = k.create_run("sneaky planner", &f.repo, None, None).await.unwrap();
    k.command(Command::DraftPlan { run: run.clone() }).await.unwrap();
    wait_for_plan(&k, &run).await;
    let view = k.view(&run).await.unwrap();
    assert_eq!(view.summary.status, RunStatus::Draft);
    assert!(view.obligations.is_empty());
    assert_eq!(view.violations, 1);
    assert!(!f.repo.join("lib/add.js").exists(), "the write was restored");
    let recs = records(&f.data, &run);
    assert!(recs.iter().any(|r| matches!(r.event, Event::EpisodeEnded { exit: ExitClass::Violation { .. }, .. })));
    // A second draft is allowed and refused while one runs only.
    k.command(Command::DraftPlan { run: run.clone() }).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn draft_plan_needs_a_planner() {
    let f = fixture();
    let mock = Arc::new(MockProvider::new(Script::new()));
    let mut c = cfg(&f, mock, clock());
    c.default_routing.planner.clear();
    let k = Kernel::open(c).await.unwrap();
    let run = k.create_run("no planner", &f.repo, None, None).await.unwrap();
    let err = k.command(Command::DraftPlan { run }).await.unwrap_err();
    assert!(err.reason.contains("planner"), "{err}");
}
