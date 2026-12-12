//! Fold, replay and the demo ledger (unit P1.2).

use std::collections::HashMap;

use proptest::prelude::*;
use longhaul_core::api::*;
use longhaul_core::ids::*;
use longhaul_core::model::*;
use longhaul_store::fold::{self, Folder, MAX_EPISODES, PROGRESS_KEEP, ROUNDS_MAX};
use longhaul_store::replay::Replayer;
use longhaul_store::{Chain, Redactor, demo, verify_records};
use serde_json::json;

const T0: i64 = 1_796_936_400_000;

fn ob(id: &str, parent: Option<&str>) -> Obligation {
    Obligation {
        id: Oid::new(id),
        parent: parent.map(Oid::new),
        title: format!("title {id}"),
        spec: format!("spec {id}"),
        deps: parent.map(|p| vec![Oid::new(p)]).unwrap_or_default(),
        rank: 2,
        risk: Risk::Low,
        oracle: Oracle {
            id: OracleId::new(format!("K{id}")),
            tier: Tier::T0,
            kind: OracleKind::Command { cmd: "pnpm test".into(), cwd: None, timeout_s: 60 },
            pinned: vec![],
            admission: None,
            held_out: false,
        },
        role: Role::Builder,
        status: ObStatus::Open,
        budget: Budget { reopens_left: 1, escalations_left: 1, attempts_left: 3 },
        session: None,
        notes_for_next: vec![],
        weight: 1.0,
    }
}

fn spec(provider: ProviderKind) -> ModelSpec {
    ModelSpec { provider, model: "sonnet".into(), effort: Some(Effort::Medium) }
}

fn fuel(episodes_left: u32) -> Fuel {
    Fuel { episodes_left, tokens_left: 1_000, steer_fuel: 2, wall_ms_left: None }
}

fn claim(cid: &str) -> Claim {
    Claim {
        cid: Cid::new(cid),
        proposition: format!("prop {cid}"),
        evidence: vec![],
        verifier: Verifier::ObligationCheck { oid: Oid::new("O1") },
    }
}

fn envelope(mid: &str, thread: &str, round: u32, claims: Vec<Claim>, from: Party) -> Envelope {
    Envelope {
        mid: Mid::new(mid),
        kind: MsgKind::Challenge,
        from,
        to: Party::RoleAt { role: Role::Builder, oid: Oid::new("O1") },
        thread: Tid::new(thread),
        reply_to: None,
        round,
        body: json!({ "note": "why" }),
        claims,
        refs: vec![],
        ts: T0,
    }
}

fn card(id: &str) -> ReviewCard {
    ReviewCard {
        id: CardId::new(id),
        kind: CardKind::Question { oid: None },
        title: "t".into(),
        detail: "d".into(),
        options: vec![],
        priority: 1.0,
        created: T0,
    }
}

fn knob(id: &str, value: f64) -> Knob {
    Knob {
        id: KnobId::new(id),
        label: id.into(),
        css_var: format!("--{id}"),
        unit: "px".into(),
        kind: KnobKind::Continuous,
        min: 0.0,
        max: 16.0,
        value,
        range_lo: 0.0,
        range_hi: 16.0,
        answers: 0,
        importance: 0.5,
    }
}

fn sample(window: &str, status: &str, util: f64) -> QuotaSample {
    QuotaSample {
        provider: ProviderKind::Claude,
        window: window.into(),
        utilization: Some(util),
        resets_at: None,
        status: status.into(),
        source: QuotaSource::Observed,
        at: T0,
    }
}

fn proposal(text: &str) -> SteerProposal {
    SteerProposal { ops: vec![SteerOp::Note { oid: Oid::new("O1"), text: text.into() }], rationale: text.into() }
}

fn chain(events: Vec<Event>) -> Vec<Record> {
    let mut c = Chain::new();
    for (i, e) in events.into_iter().enumerate() {
        c.push(T0 + 1_000 * i as i64, e).unwrap();
    }
    c.into_records()
}

fn created() -> Event {
    Event::RunCreated { run: RunId::new("R1"), config: demo::demo_config() }
}

fn obl<'a>(v: &'a RunView, id: &str) -> &'a ObligationView {
    v.obligations.iter().find(|o| o.obligation.id.0 == id).expect("obligation")
}

#[test]
fn every_variant_folds() {
    let o1 = Oid::new("O1");
    let e1 = Eid::new("E1");
    let cfg = demo::demo_config();
    let events = vec![
        created(),                                                                          // 0
        Event::PlanAdmitted { obligations: vec![ob("O1", None), ob("O2", Some("O1")), ob("O3", Some("O1"))] },
        Event::OracleRejected { key: "k9".into(), reason: "already green".into() },
        Event::PlanApproved { by: Actor::Owner },
        Event::RunStarted,
        Event::EpisodePlanned {                                                             // 5
            eid: e1.clone(),
            oid: o1.clone(),
            role: Role::Builder,
            model: spec(ProviderKind::Claude),
            attempt: 1,
            lease_s: 600,
            closure: "abc".into(),
        },
        Event::Status { oid: o1.clone(), status: ObStatus::Active },
        Event::EpisodeStarted { eid: e1.clone(), session: Some("sess-1".into()) },
        Event::EpisodeProgress { eid: e1.clone(), label: "p1".into(), detail: None },
        Event::EpisodeEnded {
            eid: e1.clone(),
            exit: ExitClass::Clean,
            result: Some(EpisodeResult {
                summary: "did it".into(),
                notes_for_next: vec!["check rounding".into()],
                ..Default::default()
            }),
            usage: Usage { input_tokens: 10, output_tokens: 5, ..Default::default() },
        },
        Event::OracleRun {                                                                  // 10
            oid: o1.clone(),
            oracle: OracleId::new("KO1"),
            phase: OraclePhase::Candidate,
            exit_code: Some(1),
            output: "\n  1 failed: total was 11\nmore".into(),
            duration_ms: 5,
        },
        Event::BudgetCharged {
            oid: Some(o1.clone()),
            charge: Charge::Attempt,
            budget_left: Some(Budget { reopens_left: 1, escalations_left: 1, attempts_left: 2 }),
            fuel_left: fuel(9),
        },
        Event::RetireCommit { oid: o1.clone(), eid: e1.clone(), commit: "c1".into(), files: vec!["a".into()] },
        Event::Status { oid: o1.clone(), status: ObStatus::Discharged },
        Event::Message { envelope: envelope("M1", "T1", 1, vec![claim("C1"), claim("C2")], Party::Episode { eid: e1.clone() }) },
        Event::Attested { cid: Cid::new("C1"), outcome: Attestation::Verified, evidence: "ok".into() }, // 15
        Event::Attested { cid: Cid::new("C2"), outcome: Attestation::Refuted, evidence: "no".into() },
        Event::Steered {
            trigger: Some(SteerTrigger::BoundExceedsQuota),
            by: None,
            proposal: proposal("a"),
            verdict: SteerVerdict::Applied,
        },
        Event::Quota { sample: sample("five_hour", "allowed_warning", 0.8) },
        Event::ProviderPaused { provider: ProviderKind::Codex, until: Some(T0 + 60_000), reason: "limit".into() },
        Event::CardCreated { card: card("Q1") },                                            // 20
        Event::CardCreated { card: card("Q2") },
        Event::CardResolved { card: CardId::new("Q1"), verdict: CardVerdict::Accept, by: Actor::Owner },
        Event::KnobSet { knob: knob("radius", 4.0) },
        Event::KnobSet { knob: knob("radius", 6.0) },
        Event::Violation { eid: Some(e1.clone()), kind: "pinned_file".into(), detail: "x".into() }, // 25
        Event::Note { text: "hello".into() },
        Event::Ext { kind: "taste.query".into(), data: json!({ "q": 1 }) },
        Event::RetireRestore { oid: o1.clone(), eid: e1.clone(), to_commit: "c0".into(), reason: "regression".into() },
        Event::RunPaused { reason: "night".into() },
    ];
    let records = chain(events);
    let mut f = Folder::new();
    let mut statuses = vec![];
    for r in &records {
        f.apply(r);
        statuses.push(f.view().summary.status);
    }
    use RunStatus::*;
    assert_eq!(&statuses[..5], &[Draft, PlanReview, PlanReview, Ready, Running]);
    assert_eq!(*statuses.last().unwrap(), Paused);

    let mut f2 = Folder::new();
    for r in &records {
        f2.apply(r);
    }
    f2.apply(&chain(vec![Event::RunResumed]).remove(0));
    assert_eq!(f2.view().summary.status, Running);
    let mut f3 = f2.clone();
    f2.apply(&chain(vec![Event::RunStopped { reason: "x".into() }]).remove(0));
    assert_eq!(f2.view().summary.status, Stopped);
    f3.apply(&chain(vec![Event::RunFinished { summary: "x".into() }]).remove(0));
    assert_eq!(f3.view().summary.status, Finished);

    let v = f.view();
    assert_eq!(v.summary.run, RunId::new("R1"));
    assert_eq!(v.summary.goal, cfg.goal);
    assert_eq!(v.summary.created, T0);
    assert_eq!(v.summary.started, Some(T0 + 4_000));
    assert_eq!(v.summary.updated, T0 + 29_000);
    assert_eq!(v.summary.head_commit, "c0", "restore moves the head back");
    assert_eq!(v.config.as_ref(), Some(&cfg));
    assert_eq!(v.bound, Some(Bound { episodes: cfg.caps.max_episodes, tokens: cfg.caps.max_tokens, wall_minutes: cfg.caps.max_wall_minutes }));
    assert_eq!(v.last_seq, 29);

    // Obligations
    assert_eq!(v.obligations.len(), 3);
    let o = obl(&v, "O1");
    assert_eq!(o.children, vec![Oid::new("O2"), Oid::new("O3")]);
    assert_eq!(o.obligation.status, ObStatus::Discharged);
    assert_eq!(o.attempts_used, 1);
    assert_eq!(o.obligation.budget.attempts_left, 2);
    assert_eq!(o.last_episode, Some(e1.clone()));
    assert_eq!(o.last_failure.as_deref(), Some("regression"));
    assert_eq!(o.discharged_commit, None, "restore clears the commit");
    assert_eq!(o.obligation.session.as_deref(), Some("sess-1"));
    assert_eq!(o.obligation.notes_for_next, vec!["check rounding".to_string()]);
    assert!(obl(&v, "O2").children.is_empty());

    // Episodes
    assert_eq!(v.episodes.len(), 1);
    let e = &v.episodes[0];
    assert_eq!(e.state, EpisodeState::Ended);
    assert_eq!(e.exit, Some(ExitClass::Clean));
    assert_eq!(e.started, Some(T0 + 7_000));
    assert_eq!(e.ended, Some(T0 + 9_000));
    assert_eq!(e.usage.input_tokens, 10);
    assert_eq!(e.progress, vec!["p1".to_string()]);
    assert_eq!(e.summary.as_deref(), Some("did it"));

    // Threads and claims
    assert_eq!(v.threads.len(), 1);
    let t = &v.threads[0];
    assert_eq!(t.oid, Some(o1.clone()));
    assert_eq!(t.rounds_used, 1);
    assert_eq!(t.rounds_max, ROUNDS_MAX);
    assert!(t.open);
    assert_eq!(t.claims.iter().map(|c| c.outcome).collect::<Vec<_>>(), vec![Some(Attestation::Verified), Some(Attestation::Refuted)]);

    // Steering, cards, knobs, fuel, violations
    assert_eq!(v.steering.len(), 1);
    assert_eq!(v.steering[0].seq, 17);
    assert_eq!(v.steering[0].ts, T0 + 17_000);
    assert_eq!(v.cards.iter().map(|c| c.id.0.as_str()).collect::<Vec<_>>(), vec!["Q2"]);
    assert_eq!(v.knobs.len(), 1);
    assert_eq!(v.knobs[0].value, 6.0);
    assert_eq!(v.fuel, Some(fuel(9)));
    assert_eq!(v.violations, 1);

    // Side state the RunView has no field for yet.
    assert_eq!(f.ext().len(), 1);
    assert_eq!(f.ext()[0].kind, "taste.query");
    assert_eq!(f.ext()[0].seq, 27);
    assert_eq!(f.notes().len(), 1);
    assert_eq!(f.rejected_oracles(), &[("k9".to_string(), "already green".to_string())]);
    let codex = f.providers().iter().find(|p| p.provider == ProviderKind::Codex).unwrap();
    assert!(matches!(codex.health, ProviderHealth::Paused { .. }));
    let claude = f.providers().iter().find(|p| p.provider == ProviderKind::Claude).unwrap();
    assert_eq!(claude.quota.len(), 1);
    assert_eq!(claude.quota[0].status, "allowed_warning");

    // Resume and a second quota sample for the same window replace the old state.
    let mut more = Chain::resume(records.clone());
    let resumed = more.push(T0 + 40_000, Event::ProviderResumed { provider: ProviderKind::Codex }).unwrap().clone();
    assert_eq!(resumed.seq, 30);
    assert_eq!(resumed.prev, records.last().unwrap().hash);
    f.apply(&resumed);
    let codex = f.providers().iter().find(|p| p.provider == ProviderKind::Codex).unwrap();
    assert_eq!(codex.health, ProviderHealth::Ready);
}

#[test]
fn fold_function_equals_folder() {
    let records = demo::demo_records();
    let mut f = Folder::new();
    for r in &records {
        f.apply(r);
    }
    assert_eq!(fold::fold(&records), f.view());
}

#[test]
fn episodes_keep_last_five_progress_labels_and_the_view_keeps_300_episodes() {
    let mut events = vec![created()];
    for i in 0..(MAX_EPISODES + 20) {
        events.push(Event::EpisodePlanned {
            eid: Eid::new(format!("E{i}")),
            oid: Oid::new("O1"),
            role: Role::Builder,
            model: spec(ProviderKind::Mock),
            attempt: 1,
            lease_s: 60,
            closure: String::new(),
        });
    }
    let last = Eid::new(format!("E{}", MAX_EPISODES + 19));
    for i in 0..8 {
        events.push(Event::EpisodeProgress { eid: last.clone(), label: format!("step {i}"), detail: None });
    }
    // Progress for an episode that fell out of the window is ignored, not a crash.
    events.push(Event::EpisodeProgress { eid: Eid::new("E0"), label: "late".into(), detail: None });
    let v = fold::fold(&chain(events));
    assert_eq!(v.episodes.len(), MAX_EPISODES);
    assert_eq!(v.episodes[0].eid, Eid::new("E20"));
    let e = v.episodes.last().unwrap();
    assert_eq!(e.eid, last);
    assert_eq!(e.progress.len(), PROGRESS_KEEP);
    assert_eq!(e.progress.first().unwrap(), "step 3");
    assert_eq!(e.progress.last().unwrap(), "step 7");
}

#[test]
fn a_thread_closes_at_the_round_cap() {
    let events = vec![
        created(),
        Event::Message { envelope: envelope("M1", "T1", 1, vec![], Party::Human) },
        Event::Message { envelope: envelope("M2", "T1", ROUNDS_MAX, vec![], Party::Kernel) },
        Event::Message { envelope: envelope("M3", "T2", 1, vec![], Party::Obligation { oid: Oid::new("O7") }) },
    ];
    let v = fold::fold(&chain(events));
    assert_eq!(v.threads.len(), 2);
    assert_eq!(v.threads[0].messages.len(), 2);
    assert_eq!(v.threads[0].rounds_used, ROUNDS_MAX);
    assert!(!v.threads[0].open);
    assert_eq!(v.threads[1].oid, Some(Oid::new("O1")), "the recipient names the obligation");
}

#[test]
fn the_empty_fold_is_a_draft() {
    let v = fold::fold(&[]);
    assert_eq!(v.summary.status, RunStatus::Draft);
    assert!(v.obligations.is_empty() && v.config.is_none() && v.fuel.is_none());
    assert_eq!(v.last_seq, 0);
}

// ---- generated event sequences ----------------------------------------------------------------

fn make_event(choice: u8, a: u8, b: u8) -> Event {
    let oid = Oid::new(format!("O{}", a % 4));
    let eid = Eid::new(format!("E{}", a % 6));
    let statuses = [ObStatus::Open, ObStatus::Active, ObStatus::Discharged, ObStatus::Provisional, ObStatus::Parked, ObStatus::Blocked];
    match choice % 30 {
        0 => created(),
        1 => Event::PlanAdmitted {
            obligations: vec![ob(&format!("O{}", a % 4), None), ob(&format!("O{}", b % 4 + 4), Some(&format!("O{}", a % 4)))],
        },
        2 => Event::OracleRejected { key: format!("k{a}"), reason: "r".into() },
        3 => Event::PlanApproved { by: Actor::Owner },
        4 => Event::RunStarted,
        5 => Event::RunPaused { reason: "p".into() },
        6 => Event::RunResumed,
        7 => Event::RunStopped { reason: "s".into() },
        8 => Event::RunFinished { summary: "f".into() },
        9 => Event::EpisodePlanned {
            eid,
            oid,
            role: if b.is_multiple_of(2) { Role::Builder } else { Role::Reviewer },
            model: spec(if b.is_multiple_of(3) { ProviderKind::Codex } else { ProviderKind::Claude }),
            attempt: u32::from(b % 3),
            lease_s: 60,
            closure: String::new(),
        },
        10 => Event::EpisodeStarted { eid, session: Some(format!("s{b}")) },
        11 => Event::EpisodeProgress { eid, label: format!("l{b}"), detail: None },
        12 => Event::EpisodeEnded {
            eid,
            exit: if b.is_multiple_of(2) { ExitClass::Clean } else { ExitClass::Timeout },
            result: None,
            usage: Usage { input_tokens: u64::from(b), ..Default::default() },
        },
        13 => Event::OracleRun {
            oid,
            oracle: OracleId::new("K"),
            phase: OraclePhase::Candidate,
            exit_code: Some(i32::from(b % 2)),
            output: format!("out {b}"),
            duration_ms: 1,
        },
        14 => Event::RetireCommit { oid, eid, commit: format!("c{b}"), files: vec![] },
        15 => Event::RetireRestore { oid, eid, to_commit: format!("c{b}"), reason: "r".into() },
        16 => Event::Status { oid, status: statuses[usize::from(b) % statuses.len()] },
        17 => Event::BudgetCharged {
            oid: if b.is_multiple_of(2) { Some(oid) } else { None },
            charge: if b.is_multiple_of(3) { Charge::Attempt } else { Charge::Episode },
            budget_left: None,
            fuel_left: fuel(u32::from(b)),
        },
        18 => Event::Message {
            envelope: envelope(&format!("M{a}{b}"), &format!("T{}", a % 2), u32::from(b % 4), vec![claim(&format!("C{}", b % 3))], Party::Kernel),
        },
        19 => Event::Attested {
            cid: Cid::new(format!("C{}", a % 3)),
            outcome: if b.is_multiple_of(2) { Attestation::Verified } else { Attestation::Refuted },
            evidence: String::new(),
        },
        20 => Event::Steered {
            trigger: None,
            by: Some(eid),
            proposal: proposal("p"),
            verdict: if b.is_multiple_of(2) { SteerVerdict::Applied } else { SteerVerdict::Rejected { reason: "no".into() } },
        },
        21 => Event::Quota { sample: sample(if b.is_multiple_of(2) { "five_hour" } else { "seven_day" }, "allowed", f64::from(b) / 255.0) },
        22 => Event::ProviderPaused { provider: ProviderKind::Claude, until: None, reason: "r".into() },
        23 => Event::ProviderResumed { provider: ProviderKind::Claude },
        24 => Event::CardCreated { card: card(&format!("Q{}", a % 3)) },
        25 => Event::CardResolved { card: CardId::new(format!("Q{}", a % 3)), verdict: CardVerdict::Accept, by: Actor::Owner },
        26 => Event::KnobSet { knob: knob(&format!("k{}", a % 2), f64::from(b)) },
        27 => Event::Violation { eid: None, kind: "k".into(), detail: "d".into() },
        28 => Event::Note { text: format!("n{b}") },
        _ => Event::Ext { kind: "x.y".into(), data: json!({ "b": b }) },
    }
}

fn arb_records() -> impl Strategy<Value = Vec<Record>> {
    prop::collection::vec((any::<u8>(), any::<u8>(), any::<u8>()), 0..120).prop_map(|steps| {
        let mut events = vec![created()];
        events.extend(steps.into_iter().map(|(c, a, b)| make_event(c, a, b)));
        chain(events)
    })
}

#[test]
fn the_generator_covers_every_variant() {
    let names: std::collections::HashSet<String> = (0..30u8)
        .map(|c| serde_json::to_value(make_event(c, 1, 2)).unwrap()["type"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names.len(), 30, "one choice per Event variant");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prefix_property(records in arb_records()) {
        let mut f = Folder::new();
        for n in 0..=records.len() {
            prop_assert_eq!(fold::fold(&records[..n]), f.view());
            if n < records.len() {
                f.apply(&records[n]);
            }
        }
    }

    #[test]
    fn replay_seek_equals_fold_of_the_prefix(records in arb_records(), seeks in prop::collection::vec(any::<u16>(), 1..12)) {
        let mut r = Replayer::new(records.clone());
        prop_assert_eq!(r.len(), records.len());
        for s in seeks {
            let seq = u64::from(s) % (records.len() as u64 + 3);
            let n = records.iter().filter(|rec| rec.seq <= seq).count();
            let expected = fold::fold(&records[..n]);
            prop_assert_eq!(r.seek(seq), expected.clone());
            prop_assert_eq!(r.view(), expected);
        }
    }
}

#[test]
fn replay_timing_hints() {
    let mut c = Chain::new();
    c.push(T0, created()).unwrap();
    c.push(T0 + 2_000, Event::RunStarted).unwrap();
    c.push(T0 + 2_000, Event::Note { text: "same ms".into() }).unwrap();
    c.push(T0 + 10_000, Event::Note { text: "later".into() }).unwrap();
    let r = Replayer::new(c.into_records());
    assert_eq!(r.delay_ms(0, 1, 1.0), 2_000);
    assert_eq!(r.delay_ms(1, 2, 1.0), 0);
    assert_eq!(r.delay_ms(0, 3, 4.0), 2_500);
    assert_eq!(r.delay_ms(3, 0, 1.0), 0, "backwards is no wait");
    assert_eq!(r.delay_ms(0, 99, 1.0), 10_000, "past the end clamps to the last record");
    assert_eq!(r.delay_ms(0, 1, 0.0), 2_000, "a bad speed means real time");
    assert_eq!(r.delay_ms(0, 1, f64::NAN), 2_000);
    assert!(!r.is_empty());
    assert!(Replayer::new(vec![]).is_empty());
    assert_eq!(Replayer::new(vec![]).delay_ms(0, 5, 1.0), 0);
}

#[test]
fn replay_on_the_demo_ledger_seeks_back_and_forth() {
    let records = demo::demo_records();
    let mut r = Replayer::new(records.clone());
    let end = r.seek(u64::MAX);
    assert_eq!(end, fold::fold(&records));
    let early = r.seek(3);
    assert_eq!(early, fold::fold(&records[..4]));
    assert_eq!(r.position(), Some(3));
    assert_eq!(r.seek(u64::MAX), end);
}

// ---- the demo ledger --------------------------------------------------------------------------

#[test]
fn the_demo_ledger_is_deterministic_and_verifies() {
    let a = demo::demo_records();
    let b = demo::demo_records();
    assert_eq!(a, b);
    assert!((80..=140).contains(&a.len()), "about 110 events, got {}", a.len());
    let report = verify_records(&a);
    assert!(report.ok, "{report:?}");
    assert!(a.windows(2).all(|w| w[1].ts >= w[0].ts && w[1].seq == w[0].seq + 1));
    let span_h = (a.last().unwrap().ts - a[0].ts) as f64 / 3_600_000.0;
    assert!((0.5..12.0).contains(&span_h), "timestamps advance realistically: {span_h} h");
    let redactor = Redactor::new(&[]).unwrap();
    for r in &a {
        let text = serde_json::to_string(&r.event).unwrap();
        assert!(!redactor.contains_secret(&text), "seq {} looks like a secret: {text}", r.seq);
    }
}

#[test]
fn the_demo_ledger_folds_to_the_described_shape() {
    let records = demo::demo_records();
    let mut f = Folder::new();
    for r in &records {
        f.apply(r);
    }
    let v = f.view();
    assert_eq!(v.summary.status, RunStatus::Running);
    assert_eq!(v.summary.goal, demo::demo_config().goal);
    assert!(v.summary.repo_path.contains("tideline"));

    let mut count: HashMap<String, usize> = HashMap::new();
    for o in &v.obligations {
        *count.entry(format!("{:?}", o.obligation.status)).or_default() += 1;
    }
    // the demo night has 7 tasks.
    assert_eq!(v.obligations.len(), 7);
    assert_eq!(count.get("Discharged"), Some(&2));
    assert_eq!(count.get("Active"), Some(&1));
    assert_eq!(count.get("Provisional"), Some(&1));
    assert_eq!(count.get("Parked"), Some(&1));
    assert_eq!(count.get("Open"), Some(&2));
    assert!(v.obligations.iter().any(|o| !o.children.is_empty()), "one obligation has a child");
    let last_commit = records.iter().rev().find_map(|r| match &r.event {
        Event::RetireCommit { commit, .. } => Some(commit.clone()),
        _ => None,
    });
    assert_eq!(Some(v.summary.head_commit.clone()), last_commit);
    assert!(obl_status(&v, ObStatus::Discharged).iter().all(|o| o.discharged_commit.is_some()));

    let provisional = obl_status(&v, ObStatus::Provisional)[0].obligation.id.clone();
    let parked = obl_status(&v, ObStatus::Parked)[0].obligation.id.clone();
    assert!(v.cards.iter().any(|c| c.kind == CardKind::Provisional { oid: provisional.clone() }), "a review card for the provisional one");
    assert!(v.cards.iter().any(|c| c.kind == CardKind::Question { oid: Some(parked.clone()) }), "a question for the parked one");

    assert!(v.episodes.len() >= 4);
    let roles: std::collections::HashSet<_> = v.episodes.iter().map(|e| e.role).collect();
    let providers: std::collections::HashSet<_> = v.episodes.iter().map(|e| e.model.provider).collect();
    assert!(roles.len() >= 2 && providers.len() == 2, "{roles:?} {providers:?}");
    let active = obl_status(&v, ObStatus::Active)[0].obligation.id.clone();
    assert!(v.episodes.iter().any(|e| e.oid == active && e.state == EpisodeState::Running && !e.progress.is_empty()));

    assert_eq!(v.threads.len(), 1);
    let t = &v.threads[0];
    assert!(t.messages.iter().any(|m| m.kind == MsgKind::Challenge));
    let outcomes: Vec<_> = t.claims.iter().filter_map(|c| c.outcome).collect();
    assert!(outcomes.contains(&Attestation::Verified) && outcomes.contains(&Attestation::Refuted));

    assert_eq!(v.steering.len(), 2);
    assert!(v.steering.iter().any(|s| s.verdict == SteerVerdict::Applied));
    assert!(v.steering.iter().any(|s| matches!(s.verdict, SteerVerdict::Rejected { .. })));

    assert_eq!(v.violations, 1);
    assert!(v.fuel.is_some() && v.bound.is_some());
    assert!(!v.knobs.is_empty());

    let claude = f.providers().iter().find(|p| p.provider == ProviderKind::Claude).expect("claude state");
    assert!(claude.quota.iter().any(|q| q.status == "allowed_warning"));
    let paused = records.iter().any(|r| matches!(r.event, Event::ProviderPaused { .. }));
    let resumed = records.iter().any(|r| matches!(r.event, Event::ProviderResumed { .. }));
    assert!(paused && resumed);
    assert!(f.providers().iter().all(|p| p.health == ProviderHealth::Ready), "resumed by the end");
}

/// The demo is one night from 22:10 to 02:20, every command
/// check keeps its failing run on base (Prove it), two steps were thrown away with a plain reason and their rejected
/// diff, the kept steps changed 9 files, and the night used 21% of Claude's five hour window.
#[test]
fn the_demo_night_is_pinned_and_its_counts_match() {
    let records = demo::demo_records();
    let clock = |ts: i64| {
        let secs = ts.div_euclid(1_000).rem_euclid(86_400);
        (secs / 3_600, (secs % 3_600) / 60)
    };
    assert_eq!(clock(records[0].ts), (22, 10), "the night starts at 22:10");
    assert_eq!(clock(records.last().unwrap().ts), (2, 20), "and the recording ends at 02:20");
    let approved = records.iter().find(|r| matches!(r.event, Event::PlanApproved { .. })).unwrap();
    assert_eq!(clock(approved.ts), (22, 10), "22:10 plan approved");

    // Prove it: every admitted command check has its red run on base, before the plan.
    let plan_at = records.iter().position(|r| matches!(&r.event, Event::PlanAdmitted { obligations } if !obligations.is_empty())).unwrap();
    let view = fold::fold(&records);
    for o in &view.obligations {
        if !matches!(o.obligation.oracle.kind, OracleKind::Command { .. }) {
            continue;
        }
        let red = records[..plan_at].iter().find_map(|r| match &r.event {
            Event::OracleRun { oid, phase: OraclePhase::Admission, exit_code, output, .. } if *oid == o.obligation.id => Some((*exit_code, output.clone())),
            _ => None,
        });
        let (code, output) = red.unwrap_or_else(|| panic!("{} has its red run on base", o.obligation.id));
        assert!(code.is_some_and(|c| c != 0) && !output.is_empty(), "{}: {code:?} {output:?}", o.obligation.id);
    }
    assert!(view.obligations.iter().all(|o| o.obligation.status != ObStatus::Discharged || o.last_failure.is_none() || o.attempts_used > 0), "an admission run is not a failure of the work");

    // Two thrown away steps, each with a plain reason and its rejected diff right before it.
    let restores: Vec<usize> = records.iter().enumerate().filter(|(_, r)| matches!(r.event, Event::RetireRestore { .. })).map(|(i, _)| i).collect();
    assert_eq!(restores.len(), 2, "thrown away is not zero");
    for &i in &restores {
        let Event::RetireRestore { oid, eid, reason, .. } = &records[i].event else { unreachable!() };
        assert!(reason.ends_with('.') && reason.len() > 20, "a plain reason: {reason}");
        let diff = records[..i].iter().rev().find_map(|r| match &r.event {
            Event::Ext { kind, data } if kind == "kernel.rejected_diff" && data["eid"] == eid.as_str() => Some(data.clone()),
            _ => None,
        });
        let diff = diff.unwrap_or_else(|| panic!("the rejected diff of {eid}"));
        assert_eq!(diff["oid"], oid.as_str());
        assert!(diff["diff"].as_str().is_some_and(|d| d.contains("+++ b/")), "{diff}");
    }
    assert!(records.iter().any(|r| matches!(&r.event, Event::OracleRun { phase: OraclePhase::Candidate, exit_code: Some(c), .. } if *c != 0)), "one thrown away step has its failing check output");

    // 9 files kept, 21% of Claude's five hour window.
    let mut files = std::collections::BTreeSet::new();
    for r in &records {
        if let Event::RetireCommit { files: f, .. } = &r.event {
            files.extend(f.iter().cloned());
        }
    }
    assert_eq!(files.len(), 9, "{files:?}");
    let five: Vec<f64> = records
        .iter()
        .filter_map(|r| match &r.event {
            Event::Quota { sample } if sample.provider == ProviderKind::Claude && sample.window == "five_hour" => sample.utilization,
            _ => None,
        })
        .collect();
    let used = five.last().unwrap() - five.first().unwrap();
    assert!((used - 0.21).abs() < 1e-9, "the night used 21% of Claude: {five:?}");

    // The Codex usage wait sits inside the night: 00:40 to 02:10.
    let paused = records.iter().find(|r| matches!(r.event, Event::ProviderPaused { .. })).unwrap();
    let resumed = records.iter().find(|r| matches!(r.event, Event::ProviderResumed { .. })).unwrap();
    assert_eq!((clock(paused.ts), clock(resumed.ts)), ((0, 40), (2, 10)));
}

fn obl_status(v: &RunView, s: ObStatus) -> Vec<&ObligationView> {
    v.obligations.iter().filter(|o| o.obligation.status == s).collect()
}

#[test]
fn dump_demo_json_has_a_view_after_every_record() {
    let text = demo::dump_json().unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    let records = value["records"].as_array().unwrap();
    let views = value["views"].as_array().unwrap();
    assert_eq!(records.len(), demo::demo_records().len());
    assert_eq!(views.len(), records.len());
    let last: RunView = serde_json::from_value(views.last().unwrap().clone()).unwrap();
    assert_eq!(last, fold::fold(&demo::demo_records()));
    let first: Record = serde_json::from_value(records[0].clone()).unwrap();
    assert_eq!(first, demo::demo_records()[0]);
}
