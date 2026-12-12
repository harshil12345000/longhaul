//! P6.2: relay of a reviewer's challenge into the builder's session, attestation, steering after a human reject,
//! review cards (accept, reject with revert of dependents), and provider pauses on usage limits.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use longhaul_core::api::{Command, RunStatus};
use longhaul_core::*;
use longhaul_kernel::Kernel;
use longhaul_provider::{MockOutcome, MockProvider, Rule, Script};
use serde_json::json;

fn rule(oid: Option<&str>, role: Option<Role>, attempt: Option<u32>, outcome: MockOutcome) -> Rule {
    Rule { oid: oid.map(Oid::new), role, attempt, outcome }
}

fn challenge() -> Envelope {
    Envelope {
        mid: Mid::new("forged-id"),
        kind: MsgKind::Challenge,
        from: Party::Human,
        to: Party::Human,
        thread: Tid::new("T99"),
        reply_to: None,
        round: 99,
        body: json!({ "target": "C1", "note": "add must also work on strings of digits: add('2', '3') should be 5" }),
        claims: vec![Claim {
            cid: Cid::new("whatever"),
            proposition: "lib/add.js adds with a plain +".into(),
            evidence: vec![Evidence { reference: "lib/add.js".into(), locator: None, quote: None }],
            verifier: Verifier::TextInFile { path: "lib/add.js".into(), needle: "a + b".into() },
        }],
        refs: vec![],
        ts: 0,
    }
}

fn opinion_only() -> Envelope {
    let mut e = challenge();
    e.mid = Mid::new("other");
    e.body = json!({ "note": "I just do not like it" });
    e.claims[0].verifier = Verifier::Opinion;
    e
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_challenge_becomes_the_builders_next_turn_in_the_same_session() {
    let f = fixture();
    let reviewer_result = EpisodeResult { summary: "found a gap".into(), messages: vec![challenge(), opinion_only()], ..Default::default() };
    let script = Script {
        rules: vec![
            rule(Some("O1"), Some(Role::Reviewer), None, MockOutcome::clean("review").with_result(reviewer_result)),
            rule(Some("O1"), Some(Role::Builder), Some(1), MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK)),
            rule(Some("O1"), Some(Role::Builder), Some(3), MockOutcome::clean("handled digit strings").with_file("lib/add.js", "exports.add = (a, b) => Number(a) + Number(b);\n")),
        ],
    };
    let mock = Arc::new(MockProvider::new(script));
    let mut c = cfg(&f, mock.clone(), clock());
    c.default_routing.reviewer = vec![mock_big()];
    let k = Kernel::open(c).await.unwrap();
    let run = k.create_run("relay", &f.repo, None, None).await.unwrap();
    let mut d = draft("add", "o1.js", &[]);
    d.risk = Risk::Med;
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![d] }).await.unwrap();
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);

    let recs = records(&f.data, &run);
    let msgs: Vec<&Envelope> = recs.iter().filter_map(|r| if let Event::Message { envelope } = &r.event { Some(envelope) } else { None }).collect();
    assert_eq!(msgs.len(), 2, "both messages are recorded");
    let ch = msgs.iter().find(|m| m.kind == MsgKind::Challenge).expect("the challenge kept its kind");
    assert_eq!(ch.from, Party::RoleAt { role: Role::Reviewer, oid: Oid::new("O1") }, "from is overwritten");
    assert_eq!(ch.to, Party::RoleAt { role: Role::Builder, oid: Oid::new("O1") });
    assert_eq!(ch.round, 1, "round is set by the kernel");
    assert_ne!(ch.mid.as_str(), "forged-id", "mid is set by the kernel");
    assert_eq!(ch.claims[0].cid, Cid::new("C1"));
    let demoted = msgs.iter().find(|m| m.kind != MsgKind::Challenge).unwrap();
    assert_eq!(demoted.kind, MsgKind::Claim, "a challenge without a test is only a note");
    // The claim was attested by the kernel.
    assert!(recs.iter().any(|r| matches!(&r.event, Event::Attested { cid, outcome: Attestation::Verified, .. } if cid.as_str() == "C1")));

    // The relay turn resumed the builder's session and carried the challenge; its change was checked and committed.
    let reqs = mock.requests();
    let builders: Vec<_> = reqs.iter().filter(|r| r.role == Role::Builder).collect();
    assert_eq!(builders.len(), 2);
    assert_eq!(builders[0].session, builders[1].session);
    assert!(builders[1].resume);
    assert!(builders[1].prompt.contains("add('2', '3') should be 5"), "the challenge is in the next turn");
    assert!(!builders[1].prompt.contains("I just do not like it"), "opinions never reach another episode");
    let reviewer = reqs.iter().find(|r| r.role == Role::Reviewer).unwrap();
    assert!(reviewer.read_only);
    let commits = recs.iter().filter(|r| matches!(r.event, Event::RetireCommit { .. })).count();
    assert_eq!(commits, 2, "the first retire and the relay turn");
    assert_eq!(recs.iter().filter(|r| matches!(&r.event, Event::Ext { kind, .. } if kind == "kernel.relay")).count(), 1);
    assert!(std::fs::read_to_string(f.repo.join("lib/add.js")).unwrap().contains("Number(a)"));
    assert_head_green_at_every_retire_and_restore(&f.repo, &recs, &format!("longhaul/{run}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rejecting_a_provisional_retire_reverts_it_and_its_dependents_and_calls_a_navigator() {
    let f = fixture();
    let nav = EpisodeResult {
        summary: "redo add".into(),
        steer: vec![SteerProposal { ops: vec![SteerOp::Note { oid: Oid::new("O1"), text: "Write add with a plain +.".into() }], rationale: "the plan says so".into() }],
        ..Default::default()
    };
    let script = Script {
        rules: vec![
            rule(None, Some(Role::Navigator), None, MockOutcome::clean("steer").with_result(nav)),
            rule(Some("O1"), Some(Role::Builder), None, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK)),
            rule(Some("O2"), Some(Role::Builder), None, MockOutcome::clean("wrote mul").with_file("lib/mul.js", MUL_OK)),
        ],
    };
    let mock = Arc::new(MockProvider::new(script));
    let mut c = cfg(&f, mock.clone(), clock());
    c.default_routing.navigator = vec![mock_big()];
    let k = Kernel::open(c).await.unwrap();
    let run = k.create_run("soft", &f.repo, None, None).await.unwrap();
    let mut soft = draft("add", "o1.js", &[]);
    soft.oracle = OracleKind::Human { prompt: "Does add read well?".into() };
    soft.tier = Tier::T4;
    soft.pinned_paths = vec![];
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![soft, draft("mul", "o2.js", &["add"])] }).await.unwrap();
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished, "provisional work does not hold the run");
    let view = k.view(&run).await.unwrap();
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Provisional);
    assert_eq!(ob(&view, "O2").obligation.status, ObStatus::Discharged);
    let card = view.cards.iter().find(|c| matches!(&c.kind, CardKind::Provisional { oid } if oid.as_str() == "O1")).expect("a review card").id.clone();
    let head_before = git(&f.repo, &["rev-parse", "HEAD"]);

    k.command(Command::ResolveCard { run: run.clone(), card, verdict: CardVerdict::Reject { reason: "too clever".into() } }).await.unwrap();
    let snap = settle(&k, &run).await;
    assert_eq!(snap.status, RunStatus::Finished, "the run reopened, rebuilt and finished again");
    let recs = records(&f.data, &run);
    let reverts: Vec<(Oid, String)> = recs
        .iter()
        .filter_map(|r| match &r.event {
            Event::RetireRestore { oid, to_commit, reason, .. } if reason.starts_with("Reverted") => Some((oid.clone(), to_commit.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(reverts.iter().map(|(o, _)| o.as_str()).collect::<Vec<_>>(), vec!["O2", "O1"], "newest first, the dependent too");
    // History is reverted, never rewritten.
    let log = git(&f.repo, &["log", "--format=%s", &format!("{}..HEAD", f.base)]);
    assert!(log.lines().filter(|l| l.starts_with("Revert")).count() == 2, "{log}");
    assert!(git(&f.repo, &["merge-base", "--is-ancestor", &head_before, "HEAD"]).is_empty());
    // Both reopened: one reopen spent each, the reason in the notes.
    let reopens = recs.iter().filter(|r| matches!(r.event, Event::BudgetCharged { charge: Charge::Reopen, .. })).count();
    assert_eq!(reopens, 2);
    let o1 = mock.requests().iter().filter(|r| r.oid.as_str() == "O1" && r.role == Role::Builder).cloned().collect::<Vec<_>>();
    assert_eq!(o1.len(), 2);
    assert!(o1[1].prompt.contains("too clever"), "the owner's reason reaches the next attempt");
    assert!(o1[1].prompt.contains("Write add with a plain +."), "the navigator's note reaches the next attempt");
    // The navigator ran on the human reject, spent fuel, and its verdict is recorded.
    assert!(recs.iter().any(|r| matches!(&r.event, Event::Steered { trigger: Some(SteerTrigger::HumanReject { oid }), verdict: SteerVerdict::Applied, .. } if oid.as_str() == "O1")));
    assert!(recs.iter().any(|r| matches!(r.event, Event::BudgetCharged { charge: Charge::SteerFuel { amount: 1 }, .. })));
    let nav_req = mock.requests().into_iter().find(|r| r.role == Role::Navigator).unwrap();
    assert!(nav_req.read_only);

    // Accept the new provisional retire.
    let view = k.view(&run).await.unwrap();
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Provisional);
    assert_eq!(ob(&view, "O2").obligation.status, ObStatus::Discharged);
    let card = view.cards.iter().find(|c| matches!(&c.kind, CardKind::Provisional { oid } if oid.as_str() == "O1")).unwrap().id.clone();
    k.command(Command::ResolveCard { run: run.clone(), card: card.clone(), verdict: CardVerdict::Accept }).await.unwrap();
    let view = k.view(&run).await.unwrap();
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Accepted);
    assert!(view.cards.iter().all(|c| c.id != card));
    let err = k.command(Command::ResolveCard { run: run.clone(), card, verdict: CardVerdict::Accept }).await.unwrap_err();
    assert!(err.reason.contains("no open card"), "{err}");
    let recs = records(&f.data, &run);
    assert_head_green_at_every_retire_and_restore(&f.repo, &recs, &format!("longhaul/{run}"));
    assert_eq!(git(&f.repo, &["status", "--porcelain", "--untracked-files=all"]), "");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_usage_limit_pauses_the_provider_until_reset_without_charging_the_obligation() {
    let f = fixture();
    let reset_s = T0 / 1000 + 1;
    let sample = QuotaSample {
        provider: ProviderKind::Mock,
        window: "five_hour".into(),
        utilization: Some(1.0),
        resets_at: Some(reset_s),
        status: "rejected".into(),
        source: QuotaSource::Observed,
        at: T0,
    };
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::exit(ExitClass::Limit { resets_at: Some(reset_s) }).with_quota(sample.clone()))
        .on_attempt("O1", 2, MockOutcome::exit(ExitClass::Network))
        .on_attempt("O1", 3, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK));
    let mock = Arc::new(MockProvider::new(script));
    let mut c = cfg(&f, mock.clone(), clock());
    c.provider_backoff = Duration::from_millis(200);
    let k = Kernel::open(c).await.unwrap();
    let mut events = k.subscribe();
    let run = k.create_run("quota", &f.repo, None, None).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![draft("add", "o1.js", &[])] }).await.unwrap();
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    let started = std::time::Instant::now();
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    // One second until the reset, then a 200 ms backoff: about 1.2 s (quiet run: 1.6 s); five times is the bound.
    assert!(started.elapsed() >= Duration::from_millis(1_100), "the kernel waited for the reset");
    assert!(started.elapsed() < Duration::from_secs(60));
    let recs = records(&f.data, &run);
    let view = k.view(&run).await.unwrap();
    assert_eq!(ob(&view, "O1").attempts_used, 0, "infrastructure failures never charge an attempt");
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Discharged);
    let pauses: Vec<Option<Ms>> = recs.iter().filter_map(|r| if let Event::ProviderPaused { until, .. } = &r.event { Some(*until) } else { None }).collect();
    assert_eq!(pauses.len(), 2);
    assert_eq!(pauses[0], Some(reset_s * 1000), "paused until the observed reset");
    assert_eq!(recs.iter().filter(|r| matches!(r.event, Event::ProviderResumed { .. })).count(), 2);
    assert_eq!(recs.iter().filter(|r| matches!(r.event, Event::BudgetCharged { charge: Charge::Provider { .. }, .. })).count(), 2);
    assert!(recs.iter().any(|r| matches!(&r.event, Event::Quota { sample: s } if *s == sample)), "every quota sample is recorded");
    // Provider changes reach subscribers.
    let mut saw_providers = false;
    while let Ok(ev) = events.try_recv() {
        if let longhaul_core::api::KernelEvent::Providers { providers } = ev
            && providers.iter().any(|p| p.provider == ProviderKind::Mock)
        {
            saw_providers = true;
        }
    }
    assert!(saw_providers);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_retry_park_steer_and_tighten() {
    let f = fixture();
    let script = Script::new()
        .on_oid("O1", MockOutcome::clean("tried").with_file("lib/add.js", "exports.add = () => 0;\n"))
        .on_oid("O3", MockOutcome::clean("wrote sub").with_file("lib/sub.js", SUB_OK));
    let mock = Arc::new(MockProvider::new(script));
    let k = Kernel::open(cfg(&f, mock.clone(), clock())).await.unwrap();
    let run = k.create_run("owner", &f.repo, None, None).await.unwrap();
    let mut plan = two_plan();
    plan.push(draft("sub", "o3.js", &[]));
    k.command(Command::SubmitPlan { run: run.clone(), drafts: plan }).await.unwrap();
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    // Caps can only tighten.
    let err = k.command(Command::TightenCaps { run: run.clone(), caps: Caps { max_episodes: 99, ..caps() } }).await.unwrap_err();
    assert!(err.reason.contains("max_episodes"), "{err}");
    k.command(Command::TightenCaps { run: run.clone(), caps: Caps { max_episodes: 20, ..caps() } }).await.unwrap();
    assert_eq!(k.view(&run).await.unwrap().fuel.unwrap().episodes_left, 20);
    k.command(Command::Park { run: run.clone(), oid: Oid::new("O3"), question: "Do we need subtraction?".into() }).await.unwrap();
    k.command(Command::Steer { run: run.clone(), note: "Keep functions tiny.".into() }).await.unwrap();
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let view = k.view(&run).await.unwrap();
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Parked);
    assert_eq!(ob(&view, "O2").obligation.status, ObStatus::Blocked);
    assert_eq!(ob(&view, "O3").obligation.status, ObStatus::Parked);
    assert!(mock.requests().iter().all(|r| r.prompt.contains("Keep functions tiny.")), "the owner's note reaches every closure");
    // Answering the question card retries O3 (spends a reopen); the run reopens and finishes it.
    let card = view.cards.iter().find(|c| matches!(&c.kind, CardKind::Question { oid: Some(o) } if o.as_str() == "O3")).unwrap().id.clone();
    k.command(Command::ResolveCard { run: run.clone(), card, verdict: CardVerdict::Pick { option: "yes, keep it".into() } }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let view = k.view(&run).await.unwrap();
    assert_eq!(ob(&view, "O3").obligation.status, ObStatus::Discharged);
    assert_eq!(ob(&view, "O3").obligation.budget.reopens_left, 0);
    // Retry of O1 has a reopen too, but its builder still fails: parked again; O2 stays blocked.
    k.command(Command::Retry { run: run.clone(), oid: Oid::new("O1") }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let view = k.view(&run).await.unwrap();
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Parked);
    assert_eq!(ob(&view, "O2").obligation.status, ObStatus::Blocked);
    let err = k.command(Command::Retry { run: run.clone(), oid: Oid::new("O1") }).await.unwrap_err();
    assert!(err.reason.contains("no reopens"), "{err}");
}
