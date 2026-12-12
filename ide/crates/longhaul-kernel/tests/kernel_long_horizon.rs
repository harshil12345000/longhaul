//! What a live run and the long horizon in chat need from the kernel.
//!
//! - O3: admission records the failing run of each check on the base commit, before the plan.
//! - D2: the digest sums what the episodes cost.
//! - D3: a builder may run its own check as `cd <its folder> && <check>`, and its prompt says it need not `cd`.
//! - Chat: `CreateRun` carries the chat's context into the planner prompt (bounded) and remembers the chat, so a
//!   reopened chat finds its job, even after the kernel restarts.
//! - Guard: a change to the checkout between episodes pauses the run before a builder starts; nothing is kept and
//!   the owner's change is not touched.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use longhaul_core::api::{Command, KernelEvent, RunStatus};
use longhaul_core::*;
use longhaul_kernel::{CONTEXT_MAX_CHARS, Kernel, RunExtras};
use longhaul_provider::{MockOutcome, MockProvider, Rule, Script};
use longhaul_store::Store;

async fn start(k: &Kernel, f: &Fixture, plan: Vec<ObligationDraft>) -> RunId {
    let run = k.create_run("tiny shop math", &f.repo, None, None).await.expect("run created");
    k.command(Command::SubmitPlan { run: run.clone(), drafts: plan }).await.expect("plan submitted");
    k.command(Command::ApprovePlan { run: run.clone() }).await.expect("plan approved");
    k.command(Command::Start { run: run.clone() }).await.expect("run started");
    run
}

fn cost(usd: f64) -> Usage {
    Usage { input_tokens: 10, output_tokens: 20, cache_read_tokens: 0, cache_creation_tokens: 0, cost_usd: Some(usd) }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn admission_records_the_red_output_of_every_check_before_the_plan() {
    let f = fixture();
    let mock = Arc::new(MockProvider::new(happy_script()));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let run = k.create_run("tiny shop math", &f.repo, None, None).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: two_plan() }).await.unwrap();
    let recs = records(&f.data, &run);
    let plan_at = recs.iter().position(|r| matches!(&r.event, Event::PlanAdmitted { obligations } if !obligations.is_empty())).expect("the plan");
    for oid in ["O1", "O2"] {
        let (at, exit, output) = recs
            .iter()
            .enumerate()
            .find_map(|(i, r)| match &r.event {
                Event::OracleRun { oid: o, phase: OraclePhase::Admission, exit_code, output, .. } if o.as_str() == oid => Some((i, *exit_code, output.clone())),
                _ => None,
            })
            .unwrap_or_else(|| panic!("an admission run for {oid}"));
        assert!(at < plan_at, "{oid}: the red run is recorded before the plan");
        assert_ne!(exit, Some(0), "{oid}: the check fails on base");
        assert!(output.contains("Cannot find module"), "{oid}: the red output is kept: {output:?}");
    }
    assert!(Store::open(&f.data).unwrap().verify(&run).unwrap().ok, "the chain verifies");
    assert_eq!(longhaul_store::fold::fold(&recs), k.view(&run).await.unwrap(), "the fold still equals the view");

    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let d = k.digest(&run).await.unwrap();
    for p in &d.proofs {
        assert!(p.base_exit.is_some_and(|c| c != 0), "{}: {p:?}", p.oid);
        assert!(p.base_output.as_deref().is_some_and(|o| o.contains("Cannot find module")), "{}: {p:?}", p.oid);
    }
    // A failing admission run is not a failure of the work: nothing reports a last failure for O1.
    assert!(ob(&k.view(&run).await.unwrap(), "O1").last_failure.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_digest_sums_what_the_episodes_cost() {
    let f = fixture();
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK).with_usage(cost(0.01)))
        .on_attempt("O2", 1, MockOutcome::clean("wrong mul").with_file("lib/mul.js", MUL_WRONG).with_usage(cost(0.02)))
        .on_attempt("O2", 2, MockOutcome::clean("fixed mul").with_file("lib/mul.js", MUL_OK));
    let k = Kernel::open(cfg(&f, Arc::new(MockProvider::new(script)), clock())).await.unwrap();
    let run = start(&k, &f, two_plan()).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let d = k.digest(&run).await.unwrap();
    let usd = d.actuals.cost_usd.expect("two episodes reported a cost");
    assert!((usd - 0.03).abs() < 1e-9, "{usd}");

    // No episode reported a cost: the digest says so instead of claiming zero.
    let g = fixture();
    let k2 = Kernel::open(cfg(&g, Arc::new(MockProvider::new(happy_script())), clock())).await.unwrap();
    let run2 = start(&k2, &g, two_plan()).await;
    settle(&k2, &run2).await;
    assert_eq!(k2.digest(&run2).await.unwrap().actuals.cost_usd, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_builder_may_run_its_own_check_after_cd_into_its_folder_and_is_told_it_need_not() {
    let f = fixture();
    let mock = Arc::new(MockProvider::new(happy_script()));
    let k = Kernel::open(cfg(&f, mock.clone(), clock())).await.unwrap();
    let run = start(&k, &f, vec![draft("add", "o1.js", &[])]).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let root = match &records(&f.data, &run)[0].event {
        Event::RunCreated { config, .. } => config.repo_path.clone(),
        other => panic!("seq 0 is {other:?}"),
    };
    let req = mock.requests().into_iter().find(|r| r.role == Role::Builder).expect("a builder request");
    let tools = &req.allowed_tools;
    assert!(tools.contains(&"Bash(node checks/o1.js)".to_string()), "{tools:?}");
    assert!(tools.contains(&format!("Bash(cd {root} && node checks/o1.js)")), "{tools:?}");
    assert!(tools.contains(&format!("Bash(cd \"{root}\" && node checks/o1.js)")), "{tools:?}");
    assert!(!tools.iter().any(|t| t.starts_with("Bash(cd") && (t.contains('*') || t.contains(";"))), "no wildcard cd rule: {tools:?}");
    assert!(!tools.iter().any(|t| t.contains("&&") && !t.ends_with("&& node checks/o1.js)")), "only the declared check follows cd: {tools:?}");
    assert!(req.prompt.contains("repository root"), "{}", req.prompt);
    assert!(req.prompt.contains("without `cd`"), "{}", req.prompt);
    assert!(req.prompt.contains("`node checks/o1.js`"), "{}", req.prompt);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_chat_context_reaches_the_planner_bounded_and_a_reopened_chat_finds_its_run() {
    let f = fixture();
    let planner = Rule { oid: None, role: Some(Role::Planner), attempt: None, outcome: MockOutcome::clean("no plan yet") };
    let mock = Arc::new(MockProvider::new(Script { rules: vec![planner] }));
    let k = Kernel::open(cfg(&f, mock.clone(), clock())).await.unwrap();
    let context = format!("PLAN TURN: add then multiply, keep the API small.\n{}", "x".repeat(50_000));
    k.command(Command::CreateRun {
        goal: "make the shop do maths".into(),
        repo_path: f.repo.to_string_lossy().into(),
        caps: None,
        routing: None,
        context: Some(context),
        origin_chat: Some("chat-42".into()),
    })
    .await
    .unwrap();
    let run = k.run_for_chat("chat-42").await.unwrap().expect("the chat finds its run");
    assert_eq!(k.runs().await.unwrap()[0].run, run);
    assert_eq!(k.run_for_chat("chat-7").await.unwrap(), None);

    k.command(Command::DraftPlan { run: run.clone() }).await.unwrap();
    wait(&k, &run, |s| !s.busy).await;
    let req = mock.requests().into_iter().find(|r| r.role == Role::Planner).expect("a planner request");
    assert!(req.prompt.contains("PLAN TURN: add then multiply"), "the planner sees the chat's context");
    let xs = req.prompt.split(|c| c != 'x').map(str::len).max().unwrap_or(0);
    assert!(xs > 1_000 && xs <= CONTEXT_MAX_CHARS, "the context is kept but bounded: {xs} characters");
    assert_eq!(CONTEXT_MAX_CHARS, 8_000, "about 2k tokens");

    // The link survives a restart of the kernel.
    k.shutdown().await;
    drop(k);
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    assert_eq!(k.run_for_chat("chat-42").await.unwrap(), Some(run.clone()));

    // The same through the Rust API, without a chat: nothing is linked.
    let other = k.create_run_with("plain run", &f.repo, None, None, RunExtras::default()).await.unwrap();
    assert_ne!(other, run);
    assert_eq!(k.run_for_chat("chat-42").await.unwrap(), Some(run), "the newest run of that chat, not just the newest run");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_outside_an_episode_pauses_the_run_before_a_builder_starts() {
    let f = fixture();
    // The first attempt hits a network failure: the provider pauses for a short backoff, which is the window in
    // which the owner edits a tracked file.
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::exit(ExitClass::Network))
        .on_attempt("O1", 2, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK));
    let mock = Arc::new(MockProvider::new(script));
    let mut c = cfg(&f, mock.clone(), clock());
    c.provider_backoff = Duration::from_millis(1500);
    let k = Kernel::open(c).await.unwrap();
    let mut events = k.subscribe();
    let run = start(&k, &f, vec![draft("add", "o1.js", &[])]).await;
    tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            if let Ok(KernelEvent::Record { record }) = events.recv().await
                && matches!(record.event, Event::ProviderPaused { .. })
            {
                break;
            }
        }
    })
    .await
    .expect("the provider pauses");
    std::fs::write(f.repo.join("README.md"), "the owner's own edit\n").unwrap();

    let snap = wait(&k, &run, |s| s.status == RunStatus::Paused && !s.busy).await;
    assert_eq!(snap.status, RunStatus::Paused);
    let recs = records(&f.data, &run);
    let reason = recs
        .iter()
        .rev()
        .find_map(|r| match &r.event {
            Event::RunPaused { reason } => Some(reason.clone()),
            _ => None,
        })
        .expect("a pause with a reason");
    assert!(reason.contains("changed outside"), "{reason}");
    assert!(reason.contains("README.md"), "the reason names the file: {reason}");
    assert_eq!(std::fs::read_to_string(f.repo.join("README.md")).unwrap(), "the owner's own edit\n", "the owner's change is untouched");
    assert_eq!(mock.requests().len(), 1, "no builder started on the changed tree");
    assert!(!recs.iter().any(|r| matches!(r.event, Event::RetireCommit { .. })), "nothing was kept");

    // Resume is refused while the change is there; once it is gone the run finishes.
    let err = k.command(Command::Resume { run: run.clone() }).await.unwrap_err();
    assert!(err.reason.contains("uncommitted"), "{err}");
    git(&f.repo, &["checkout", "--", "README.md"]);
    k.command(Command::Resume { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    assert_eq!(ob(&k.view(&run).await.unwrap(), "O1").obligation.status, ObStatus::Discharged);
}
