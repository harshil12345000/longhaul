//! P4.3: steering triggers and the navigator validator.

mod common;

use common::*;
use proptest::prelude::*;
use longhaul_core::api::*;
use longhaul_core::*;
use longhaul_logic::{failure_hash, triggers, validate_ops, validate_proposal, FrozenSet, RejectReason, Rejection};

fn parked(o: Obligation) -> Obligation {
    with_status(o, ObStatus::Parked)
}

fn done(o: Obligation) -> Obligation {
    with_status(o, ObStatus::Discharged)
}

fn status_record(oid_: &str, status: ObStatus) -> Record {
    record(10, Event::Status { oid: oid(oid_), status })
}

fn oracle_run(oid_: &str, phase: OraclePhase, exit_code: Option<i32>, output: &str) -> Record {
    record(11, Event::OracleRun { oid: oid(oid_), oracle: OracleId::new("OR-1"), phase, exit_code, output: output.to_string(), duration_ms: 5 })
}

fn steered(trigger: SteerTrigger) -> SteerEntry {
    SteerEntry {
        seq: 5,
        ts: 5,
        trigger: Some(trigger),
        proposal: SteerProposal { ops: vec![], rationale: String::new() },
        verdict: SteerVerdict::Applied,
    }
}

// ---------------------------------------------------------------------------------------------
// triggers: two parks in one subtree
// ---------------------------------------------------------------------------------------------

fn family() -> Vec<Obligation> {
    vec![ob("P"), with_parent(ob("C1"), "P"), with_parent(ob("C2"), "P"), with_parent(ob("C3"), "P")]
}

#[test]
fn one_park_in_a_subtree_is_not_a_trigger() {
    let mut obs = family();
    obs[1] = parked(obs[1].clone());
    assert!(triggers(&view(obs), &status_record("C1", ObStatus::Parked)).is_empty());
}

#[test]
fn the_second_park_in_a_subtree_triggers_once_for_that_subtree() {
    let mut obs = family();
    obs[1] = parked(obs[1].clone());
    obs[2] = parked(obs[2].clone());
    assert_eq!(triggers(&view(obs), &status_record("C2", ObStatus::Parked)), vec![SteerTrigger::TwoParksInSubtree { parent: oid("P") }]);
}

#[test]
fn parks_count_through_grandchildren_and_name_the_nearest_subtree_with_two() {
    let obs = vec![
        ob("P"),
        with_parent(ob("Q"), "P"),
        parked(with_parent(ob("G1"), "Q")),
        parked(with_parent(ob("C2"), "P")),
    ];
    // G1's own parent Q holds one park; the subtree under P holds two.
    assert_eq!(triggers(&view(obs), &status_record("G1", ObStatus::Parked)), vec![SteerTrigger::TwoParksInSubtree { parent: oid("P") }]);
}

#[test]
fn parks_in_different_subtrees_do_not_add_up() {
    let obs = vec![ob("P1"), parked(with_parent(ob("C1"), "P1")), ob("P2"), parked(with_parent(ob("C2"), "P2"))];
    assert!(triggers(&view(obs), &status_record("C2", ObStatus::Parked)).is_empty());
}

#[test]
fn a_status_change_that_is_not_a_park_or_a_top_level_park_is_not_a_trigger() {
    let mut obs = family();
    obs[1] = parked(obs[1].clone());
    obs[2] = parked(obs[2].clone());
    let v = view(obs);
    assert!(triggers(&v, &status_record("C2", ObStatus::Open)).is_empty());
    let roots = view(vec![parked(ob("A")), parked(ob("B"))]);
    assert!(triggers(&roots, &status_record("B", ObStatus::Parked)).is_empty());
}

#[test]
fn a_subtree_already_handled_is_not_triggered_again() {
    let mut obs = family();
    obs[1] = parked(obs[1].clone());
    obs[2] = parked(obs[2].clone());
    obs[3] = parked(obs[3].clone());
    let mut v = view(obs);
    assert_eq!(triggers(&v, &status_record("C3", ObStatus::Parked)).len(), 1);
    v.steering.push(steered(SteerTrigger::TwoParksInSubtree { parent: oid("P") }));
    assert!(triggers(&v, &status_record("C3", ObStatus::Parked)).is_empty());
}

// ---------------------------------------------------------------------------------------------
// triggers: parent check failed after children passed
// ---------------------------------------------------------------------------------------------

fn parent_with_children(children: [ObStatus; 2]) -> RunView {
    view(vec![ob("P"), with_status(with_parent(ob("C1"), "P"), children[0]), with_status(with_parent(ob("C2"), "P"), children[1])])
}

#[test]
fn a_failing_parent_check_after_its_children_passed_is_a_trigger() {
    for phase in [OraclePhase::Candidate, OraclePhase::Regression, OraclePhase::HeldOut] {
        let v = parent_with_children([ObStatus::Discharged, ObStatus::Discharged]);
        assert_eq!(
            triggers(&v, &oracle_run("P", phase, Some(1), "integration test failed")),
            vec![SteerTrigger::ParentCheckFailedAfterChildren { parent: oid("P") }],
            "{phase:?}"
        );
    }
}

#[test]
fn provisional_and_accepted_children_count_as_passed() {
    let v = parent_with_children([ObStatus::Provisional, ObStatus::Accepted]);
    assert_eq!(triggers(&v, &oracle_run("P", OraclePhase::Candidate, Some(2), "x")), vec![SteerTrigger::ParentCheckFailedAfterChildren { parent: oid("P") }]);
}

#[test]
fn a_parent_check_is_not_a_trigger_when_it_passed_did_not_run_or_a_child_is_not_done() {
    let all_done = parent_with_children([ObStatus::Discharged, ObStatus::Discharged]);
    assert!(triggers(&all_done, &oracle_run("P", OraclePhase::Candidate, Some(0), "ok")).is_empty());
    assert!(triggers(&all_done, &oracle_run("P", OraclePhase::Candidate, None, "timed out")).is_empty());
    assert!(triggers(&all_done, &oracle_run("P", OraclePhase::Admission, Some(1), "red on base is expected")).is_empty());
    let one_open = parent_with_children([ObStatus::Discharged, ObStatus::Open]);
    assert!(triggers(&one_open, &oracle_run("P", OraclePhase::Candidate, Some(1), "x")).is_empty());
    let one_parked = parent_with_children([ObStatus::Discharged, ObStatus::Parked]);
    assert!(triggers(&one_parked, &oracle_run("P", OraclePhase::Candidate, Some(1), "x")).is_empty());
}

#[test]
fn a_failing_leaf_is_not_a_parent_failure() {
    let v = parent_with_children([ObStatus::Discharged, ObStatus::Discharged]);
    assert!(triggers(&v, &oracle_run("C1", OraclePhase::Candidate, Some(1), "x")).is_empty());
}

// ---------------------------------------------------------------------------------------------
// triggers: human reject
// ---------------------------------------------------------------------------------------------

fn card(id: &str, kind: CardKind) -> ReviewCard {
    ReviewCard { id: CardId::new(id), kind, title: "t".into(), detail: "d".into(), options: vec![], priority: 1.0, created: 0 }
}

fn resolved(card_id: &str, verdict: CardVerdict, by: Actor) -> Record {
    record(12, Event::CardResolved { card: CardId::new(card_id), verdict, by })
}

#[test]
fn an_owner_reject_of_a_provisional_card_is_a_trigger() {
    let mut v = view(vec![ob("O2")]);
    v.cards.push(card("K1", CardKind::Provisional { oid: oid("O2") }));
    assert_eq!(triggers(&v, &resolved("K1", CardVerdict::Reject { reason: "too cramped".into() }, Actor::Owner)), vec![SteerTrigger::HumanReject { oid: oid("O2") }]);
}

#[test]
fn a_reject_of_a_question_card_about_an_obligation_is_a_trigger_too() {
    let mut v = view(vec![ob("O2")]);
    v.cards.push(card("K2", CardKind::Question { oid: Some(oid("O2")) }));
    assert_eq!(triggers(&v, &resolved("K2", CardVerdict::Reject { reason: "no".into() }, Actor::Owner)), vec![SteerTrigger::HumanReject { oid: oid("O2") }]);
}

#[test]
fn accepts_picks_kernel_actors_and_unknown_cards_are_not_human_rejects() {
    let mut v = view(vec![ob("O2")]);
    v.cards.push(card("K1", CardKind::Provisional { oid: oid("O2") }));
    v.cards.push(card("K3", CardKind::Question { oid: None }));
    v.cards.push(card("K4", CardKind::CopyPick { key: "hero".into() }));
    assert!(triggers(&v, &resolved("K1", CardVerdict::Accept, Actor::Owner)).is_empty());
    assert!(triggers(&v, &resolved("K1", CardVerdict::Pick { option: "a".into() }, Actor::Owner)).is_empty());
    assert!(triggers(&v, &resolved("K1", CardVerdict::Reject { reason: "x".into() }, Actor::Kernel)).is_empty());
    assert!(triggers(&v, &resolved("K9", CardVerdict::Reject { reason: "x".into() }, Actor::Owner)).is_empty());
    assert!(triggers(&v, &resolved("K3", CardVerdict::Reject { reason: "x".into() }, Actor::Owner)).is_empty());
    assert!(triggers(&v, &resolved("K4", CardVerdict::Reject { reason: "x".into() }, Actor::Owner)).is_empty());
}

// ---------------------------------------------------------------------------------------------
// triggers: panel split
// ---------------------------------------------------------------------------------------------

fn ext(kind: &str, data: serde_json::Value) -> Record {
    record(13, Event::Ext { kind: kind.to_string(), data })
}

#[test]
fn a_recorded_panel_split_is_a_trigger() {
    let v = view(vec![ob("O2")]);
    assert_eq!(triggers(&v, &ext("panel.split", serde_json::json!({ "oid": "O2" }))), vec![SteerTrigger::PanelSplit { oid: oid("O2") }]);
}

#[test]
fn a_panel_verdict_with_mixed_votes_is_a_split_and_unanimous_votes_are_not() {
    let v = view(vec![ob("O2")]);
    assert_eq!(
        triggers(&v, &ext("panel.verdict", serde_json::json!({ "oid": "O2", "votes": [true, false, true, true] }))),
        vec![SteerTrigger::PanelSplit { oid: oid("O2") }]
    );
    assert!(triggers(&v, &ext("panel.verdict", serde_json::json!({ "oid": "O2", "votes": [true, true, true, true] }))).is_empty());
    assert!(triggers(&v, &ext("panel.verdict", serde_json::json!({ "oid": "O2", "votes": [false, false] }))).is_empty());
    assert!(triggers(&v, &ext("panel.verdict", serde_json::json!({ "oid": "O2", "votes": [] }))).is_empty());
}

#[test]
fn other_ext_kinds_and_malformed_panel_data_are_ignored() {
    let v = view(vec![ob("O2")]);
    assert!(triggers(&v, &ext("taste.query", serde_json::json!({ "oid": "O2" }))).is_empty());
    assert!(triggers(&v, &ext("panel.split", serde_json::json!({ "oid": 7 }))).is_empty());
    assert!(triggers(&v, &ext("panel.split", serde_json::json!("O2"))).is_empty());
    assert!(triggers(&v, &ext("panel.verdict", serde_json::json!({ "oid": "O2", "votes": "yes" }))).is_empty());
    assert!(triggers(&v, &ext("panel.split", serde_json::json!({ "oid": "O404" }))).is_empty(), "an obligation that does not exist");
}

// ---------------------------------------------------------------------------------------------
// triggers: same failure on two siblings
// ---------------------------------------------------------------------------------------------

fn siblings(fail1: Option<&str>, fail2: Option<&str>) -> RunView {
    let mut v = view(vec![ob("P"), with_parent(ob("S1"), "P"), with_parent(ob("S2"), "P"), with_parent(ob("S3"), "P")]);
    view_mut(&mut v, "S1").last_failure = fail1.map(str::to_string);
    view_mut(&mut v, "S2").last_failure = fail2.map(str::to_string);
    v
}

#[test]
fn the_same_failure_on_two_siblings_is_a_trigger_with_the_failure_hash() {
    let v = siblings(Some("error[E0432]: unresolved import `crate::money` (took 1.2s)"), Some("error[E0432]: unresolved import `crate::money` (took 3.4s)"));
    let got = triggers(&v, &oracle_run("S2", OraclePhase::Candidate, Some(101), "error[E0432]: unresolved import `crate::money` (took 3.4s)"));
    assert_eq!(got, vec![SteerTrigger::SameFailureOnSiblings { hash: failure_hash("error[E0432]: unresolved import `crate::money` (took 1.2s)") }]);
}

#[test]
fn the_event_output_is_used_even_when_the_view_has_not_caught_up() {
    let v = siblings(Some("boom: no such table"), None);
    let got = triggers(&v, &oracle_run("S2", OraclePhase::Candidate, Some(1), "boom: no such table"));
    assert_eq!(got.len(), 1);
}

#[test]
fn different_failures_a_lone_sibling_or_other_parents_are_not_a_trigger() {
    let v = siblings(Some("boom: no such table"), Some("assertion failed: total"));
    assert!(triggers(&v, &oracle_run("S2", OraclePhase::Candidate, Some(1), "assertion failed: total")).is_empty());
    let lone = siblings(None, Some("boom"));
    assert!(triggers(&lone, &oracle_run("S2", OraclePhase::Candidate, Some(1), "boom")).is_empty());
    // same text, different parents
    let mut other = view(vec![ob("P"), with_parent(ob("S1"), "P"), ob("Q"), with_parent(ob("T1"), "Q")]);
    view_mut(&mut other, "S1").last_failure = Some("boom".into());
    assert!(triggers(&other, &oracle_run("T1", OraclePhase::Candidate, Some(1), "boom")).is_empty());
    // roots are not siblings
    let mut roots = view(vec![ob("A"), ob("B")]);
    view_mut(&mut roots, "A").last_failure = Some("boom".into());
    assert!(triggers(&roots, &oracle_run("B", OraclePhase::Candidate, Some(1), "boom")).is_empty());
}

#[test]
fn a_passing_or_unrun_check_never_triggers_a_failure_rule() {
    let v = siblings(Some("boom"), Some("boom"));
    assert!(triggers(&v, &oracle_run("S2", OraclePhase::Candidate, Some(0), "boom")).is_empty());
    assert!(triggers(&v, &oracle_run("S2", OraclePhase::Candidate, None, "boom")).is_empty());
    assert!(triggers(&v, &oracle_run("S2", OraclePhase::Admission, Some(1), "boom")).is_empty());
}

#[test]
fn a_shared_failure_already_handled_is_not_triggered_again() {
    let mut v = siblings(Some("boom"), Some("boom"));
    let first = triggers(&v, &oracle_run("S2", OraclePhase::Candidate, Some(1), "boom"));
    assert_eq!(first.len(), 1);
    v.steering.push(steered(first[0].clone()));
    assert!(triggers(&v, &oracle_run("S2", OraclePhase::Candidate, Some(1), "boom")).is_empty());
}

// ---------------------------------------------------------------------------------------------
// triggers: stalemate
// ---------------------------------------------------------------------------------------------

fn thread(id: &str, used: u32, max: u32, open: bool) -> ThreadView {
    ThreadView { thread: Tid::new(id), oid: Some(oid("O1")), messages: vec![], claims: vec![], rounds_used: used, rounds_max: max, open }
}

fn message_in(thread_id: &str) -> Record {
    let mut e = envelope("M9", MsgKind::Challenge, Party::Human, Party::Human);
    e.thread = Tid::new(thread_id);
    record(14, Event::Message { envelope: e })
}

#[test]
fn an_open_thread_that_used_all_its_rounds_is_a_stalemate() {
    let mut v = view(vec![ob("O1")]);
    v.threads.push(thread("T1", 3, 3, true));
    assert_eq!(triggers(&v, &message_in("T1")), vec![SteerTrigger::Stalemate { thread: Tid::new("T1") }]);
}

#[test]
fn a_thread_with_rounds_left_a_closed_thread_or_another_thread_is_not_a_stalemate() {
    let mut v = view(vec![ob("O1")]);
    v.threads.push(thread("T1", 2, 3, true));
    v.threads.push(thread("T2", 3, 3, false));
    v.threads.push(thread("T3", 3, 3, true));
    v.threads.push(thread("T4", 0, 0, true));
    assert!(triggers(&v, &message_in("T1")).is_empty());
    assert!(triggers(&v, &message_in("T2")).is_empty());
    assert!(triggers(&v, &message_in("T4")).is_empty(), "a thread with no round cap is not a stalemate");
    assert!(triggers(&v, &message_in("T404")).is_empty());
    // the stalemate belongs to the thread of the message, not to any other full thread
    assert_eq!(triggers(&v, &message_in("T3")), vec![SteerTrigger::Stalemate { thread: Tid::new("T3") }]);
}

#[test]
fn a_stalemate_already_handled_is_not_triggered_again() {
    let mut v = view(vec![ob("O1")]);
    v.threads.push(thread("T1", 3, 3, true));
    v.steering.push(steered(SteerTrigger::Stalemate { thread: Tid::new("T1") }));
    assert!(triggers(&v, &message_in("T1")).is_empty());
}

// ---------------------------------------------------------------------------------------------
// triggers: the bound exceeds what is left
// ---------------------------------------------------------------------------------------------

fn five_open() -> Vec<Obligation> {
    (1..=5).map(|i| ob(&format!("O{i}"))).collect()
}

#[test]
fn a_plan_that_cannot_finish_inside_the_remaining_episodes_triggers_a_prune() {
    // five obligations, each with 3 attempts and 1 escalation: worst case 20 episodes
    let mut v = view(five_open());
    v.fuel = Some(Fuel { episodes_left: 19, ..fuel() });
    for last in [
        record(20, Event::PlanApproved { by: Actor::Owner }),
        record(21, Event::RunStarted),
        record(22, Event::BudgetCharged { oid: None, charge: Charge::Episode, budget_left: None, fuel_left: fuel() }),
    ] {
        assert_eq!(triggers(&v, &last), vec![SteerTrigger::BoundExceedsQuota], "{last:?}");
    }
}

#[test]
fn a_plan_that_fits_is_not_a_trigger_and_finished_or_parked_work_does_not_count() {
    let mut v = view(five_open());
    v.fuel = Some(Fuel { episodes_left: 20, ..fuel() });
    assert!(triggers(&v, &record(20, Event::RunStarted)).is_empty());
    let obs = vec![done(ob("O1")), parked(ob("O2")), with_status(ob("O3"), ObStatus::Blocked), ob("O4")];
    let mut v = view(obs);
    v.fuel = Some(Fuel { episodes_left: 4, ..fuel() });
    assert!(triggers(&v, &record(20, Event::RunStarted)).is_empty(), "only O4 counts: 3 attempts and 1 escalation is 4");
    v.fuel = None;
    assert!(triggers(&v, &record(20, Event::RunStarted)).is_empty());
}

#[test]
fn a_running_obligation_counts_with_what_is_left_of_its_budget() {
    let mut running = with_status(ob("O1"), ObStatus::Active);
    running.budget = Budget { reopens_left: 2, escalations_left: 0, attempts_left: 1 };
    let mut v = view(vec![running]);
    v.fuel = Some(Fuel { episodes_left: 0, ..fuel() });
    assert_eq!(triggers(&v, &record(20, Event::RunStarted)), vec![SteerTrigger::BoundExceedsQuota]);
    v.fuel = Some(Fuel { episodes_left: 1, ..fuel() });
    assert!(triggers(&v, &record(20, Event::RunStarted)).is_empty());
}

#[test]
fn the_prune_is_asked_for_once_and_only_on_budget_events() {
    let mut v = view(five_open());
    v.fuel = Some(Fuel { episodes_left: 3, ..fuel() });
    assert!(triggers(&v, &record(20, Event::Note { text: "hi".into() })).is_empty());
    assert!(triggers(&v, &record(20, Event::Quota { sample: QuotaSample { provider: ProviderKind::Claude, window: "five_hour".into(), utilization: Some(0.5), resets_at: None, status: "allowed".into(), source: QuotaSource::Observed, at: 0 } })).is_empty());
    assert_eq!(triggers(&v, &record(21, Event::RunStarted)).len(), 1);
    v.steering.push(steered(SteerTrigger::BoundExceedsQuota));
    assert!(triggers(&v, &record(22, Event::RunStarted)).is_empty());
}

#[test]
fn unrelated_events_trigger_nothing() {
    let v = view(family());
    for ev in [
        Event::Note { text: "x".into() },
        Event::RunResumed,
        Event::EpisodeStarted { eid: Eid::new("E1"), session: None },
        Event::ProviderResumed { provider: ProviderKind::Claude },
    ] {
        assert!(triggers(&v, &record(30, ev)).is_empty());
    }
}

// ---------------------------------------------------------------------------------------------
// validate_proposal: what a navigator may do
// ---------------------------------------------------------------------------------------------

fn nav_view() -> RunView {
    // P (rank 2) with children C1 (rank 1, open), C2 (rank 1, parked), C3 (rank 1, discharged);
    // L (rank 0, open); A (active); D (discharged, rank 1) with E depending on it.
    let p = ob("P");
    let c1 = with_rank(with_parent(ob("C1"), "P"), 1);
    let c2 = parked(with_rank(with_parent(ob("C2"), "P"), 1));
    let c3 = done(with_rank(with_parent(ob("C3"), "P"), 1));
    let l = with_rank(ob("L"), 0);
    let a = with_status(ob("A"), ObStatus::Active);
    let d = done(with_rank(ob("D"), 1));
    let e = with_deps(ob("E"), &["D"]);
    let mut v = view(vec![p, c1, c2, c3, l, a, d, e]);
    v.fuel = Some(fuel());
    v
}

fn proposal(ops: Vec<SteerOp>) -> SteerProposal {
    SteerProposal { ops, rationale: "because".to_string() }
}

fn frozen() -> FrozenSet {
    let mut f = FrozenSet::new();
    f.add("docs/charter.md");
    f.add("rubrics/hero.md");
    f.add("tests/pinned_oracle.rs");
    f
}

fn run(ops: Vec<SteerOp>) -> Result<Vec<SteerOp>, Rejection> {
    validate_proposal(&proposal(ops), &nav_view(), &fuel(), &frozen())
}

fn reasons(r: Result<Vec<SteerOp>, Rejection>) -> Vec<RejectReason> {
    r.expect_err("should be rejected").reasons.into_iter().map(|o| o.reason).collect()
}

fn child(key: &str, parent: Option<&str>) -> ObligationDraft {
    let mut d = draft(key);
    d.parent = parent.map(str::to_string);
    d
}

#[test]
fn the_legal_operations_pass_through_unchanged() {
    let ops = vec![
        SteerOp::Reweight { oid: oid("C1"), weight: 9.0 },
        SteerOp::Note { oid: oid("C1"), text: "Try the integer cents helper first.".into() },
        SteerOp::Park { oid: oid("C1"), question: "Is gift wrap in scope?".into() },
        SteerOp::Split { oid: oid("C1"), children: vec![draft("c1a"), draft("c1b")] },
        SteerOp::Add { parent: Some(oid("P")), draft: draft("gap") },
        SteerOp::Drop { oid: oid("C2"), reason: "no longer needed after the redesign".into() },
    ];
    assert_eq!(run(ops.clone()).unwrap(), ops);
}

#[test]
fn illegal_operations_are_filtered_and_the_legal_ones_survive() {
    let good = SteerOp::Reweight { oid: oid("C1"), weight: 2.0 };
    let bad = SteerOp::Drop { oid: oid("C3"), reason: "tidy up".into() };
    let out = run(vec![bad.clone(), good.clone()]).unwrap();
    assert_eq!(out, vec![good.clone()]);
    let detail = validate_ops(&proposal(vec![bad, good]), &nav_view(), &fuel(), &frozen());
    assert_eq!(detail.legal.len(), 1);
    assert_eq!(detail.rejected.len(), 1);
    assert_eq!(detail.rejected[0].index, 0);
    assert_eq!(detail.rejected[0].reason, RejectReason::AlreadyDone(oid("C3")));
}

#[test]
fn a_proposal_with_nothing_legal_is_rejected_with_the_reasons() {
    let r = run(vec![SteerOp::Drop { oid: oid("C3"), reason: "x".into() }]).unwrap_err();
    assert_eq!(r.reasons.len(), 1);
    assert!(!r.to_string().is_empty());
    assert_eq!(reasons(run(vec![])), vec![RejectReason::EmptyProposal]);
}

#[test]
fn a_discharged_obligation_is_never_dropped_parked_or_split() {
    for done_id in ["C3", "D"] {
        assert_eq!(reasons(run(vec![SteerOp::Drop { oid: oid(done_id), reason: "x".into() }])), vec![RejectReason::AlreadyDone(oid(done_id))]);
        assert_eq!(reasons(run(vec![SteerOp::Park { oid: oid(done_id), question: "x?".into() }])), vec![RejectReason::AlreadyDone(oid(done_id))]);
        assert_eq!(reasons(run(vec![SteerOp::Split { oid: oid(done_id), children: vec![draft("k")] }])), vec![RejectReason::AlreadyDone(oid(done_id))]);
    }
    for status in [ObStatus::Provisional, ObStatus::Accepted] {
        let mut v = nav_view();
        view_mut(&mut v, "C1").obligation.status = status;
        let r = validate_proposal(&proposal(vec![SteerOp::Drop { oid: oid("C1"), reason: "x".into() }]), &v, &fuel(), &frozen());
        assert_eq!(reasons(r), vec![RejectReason::AlreadyDone(oid("C1"))], "{status:?}");
    }
}

#[test]
fn a_running_obligation_cannot_be_dropped_parked_or_split() {
    assert_eq!(reasons(run(vec![SteerOp::Drop { oid: oid("A"), reason: "x".into() }])), vec![RejectReason::Running(oid("A"))]);
    assert_eq!(reasons(run(vec![SteerOp::Park { oid: oid("A"), question: "x?".into() }])), vec![RejectReason::Running(oid("A"))]);
    assert_eq!(reasons(run(vec![SteerOp::Split { oid: oid("A"), children: vec![draft("k")] }])), vec![RejectReason::Running(oid("A"))]);
}

#[test]
fn unknown_obligations_are_refused_everywhere() {
    let ghost = oid("O404");
    for op in [
        SteerOp::Reweight { oid: ghost.clone(), weight: 1.0 },
        SteerOp::Note { oid: ghost.clone(), text: "x".into() },
        SteerOp::Park { oid: ghost.clone(), question: "x?".into() },
        SteerOp::Drop { oid: ghost.clone(), reason: "x".into() },
        SteerOp::Split { oid: ghost.clone(), children: vec![draft("k")] },
        SteerOp::Add { parent: Some(ghost.clone()), draft: draft("k") },
    ] {
        assert_eq!(reasons(run(vec![op.clone()])), vec![RejectReason::UnknownObligation(ghost.clone())], "{op:?}");
    }
}

#[test]
fn dropping_something_others_depend_on_is_refused_unless_they_go_too() {
    let mut v = nav_view();
    // E depends on D; make D not done so a drop is otherwise possible
    view_mut(&mut v, "D").obligation.status = ObStatus::Open;
    let drop_d = SteerOp::Drop { oid: oid("D"), reason: "obsolete".into() };
    let drop_e = SteerOp::Drop { oid: oid("E"), reason: "obsolete too".into() };
    let alone = validate_proposal(&proposal(vec![drop_d.clone()]), &v, &fuel(), &frozen());
    assert_eq!(reasons(alone), vec![RejectReason::DependedOn { oid: oid("D"), by: oid("E") }]);
    let both = validate_proposal(&proposal(vec![drop_d.clone(), drop_e.clone()]), &v, &fuel(), &frozen()).unwrap();
    assert_eq!(both, vec![drop_d.clone(), drop_e]);
    // if the dependent's own drop is illegal, the first one is refused too
    let mut v2 = v.clone();
    view_mut(&mut v2, "E").obligation.status = ObStatus::Active;
    let r = validate_proposal(&proposal(vec![drop_d, SteerOp::Drop { oid: oid("E"), reason: "x".into() }]), &v2, &fuel(), &frozen());
    let rs = reasons(r);
    assert!(rs.contains(&RejectReason::Running(oid("E"))));
    assert!(rs.contains(&RejectReason::DependedOn { oid: oid("D"), by: oid("E") }));
}

#[test]
fn parks_notes_and_drops_need_words() {
    assert_eq!(reasons(run(vec![SteerOp::Park { oid: oid("C1"), question: "  ".into() }])), vec![RejectReason::EmptyText]);
    assert_eq!(reasons(run(vec![SteerOp::Note { oid: oid("C1"), text: "".into() }])), vec![RejectReason::EmptyText]);
    assert_eq!(reasons(run(vec![SteerOp::Drop { oid: oid("C1"), reason: "".into() }])), vec![RejectReason::EmptyText]);
    assert_eq!(reasons(run(vec![SteerOp::Note { oid: oid("C1"), text: "n".repeat(401) }])), vec![RejectReason::NoteTooLong]);
    assert!(run(vec![SteerOp::Note { oid: oid("C1"), text: "n".repeat(400) }]).is_ok());
}

#[test]
fn reweight_needs_a_finite_weight() {
    for w in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(reasons(run(vec![SteerOp::Reweight { oid: oid("C1"), weight: w }])), vec![RejectReason::BadWeight]);
    }
    assert!(run(vec![SteerOp::Reweight { oid: oid("C1"), weight: 0.0 }]).is_ok());
    assert!(run(vec![SteerOp::Reweight { oid: oid("C1"), weight: 1e9 }]).is_ok());
}

// ---------------------------------------------------------------------------------------------
// validate_proposal: split, add, rank, fuel
// ---------------------------------------------------------------------------------------------

#[test]
fn a_split_needs_children_and_every_child_needs_an_oracle() {
    assert_eq!(reasons(run(vec![SteerOp::Split { oid: oid("C1"), children: vec![] }])), vec![RejectReason::NoChildren(oid("C1"))]);
    let mut empty_cmd = draft("k1");
    empty_cmd.oracle = OracleKind::Command { cmd: "   ".into(), cwd: None, timeout_s: 30 };
    let mut empty_rubric = draft("k2");
    empty_rubric.oracle = OracleKind::PanelRubric { rubric: "".into(), viewports: vec![390] };
    let mut no_viewports = draft("k3");
    no_viewports.oracle = OracleKind::PanelRubric { rubric: "Clear hero".into(), viewports: vec![] };
    let mut empty_prompt = draft("k4");
    empty_prompt.oracle = OracleKind::Human { prompt: "".into() };
    for bad in [empty_cmd, empty_rubric, no_viewports, empty_prompt] {
        let key = bad.key.clone();
        let rs = reasons(run(vec![SteerOp::Split { oid: oid("C1"), children: vec![draft("good"), bad] }]));
        assert_eq!(rs, vec![RejectReason::NoOracle { key }]);
    }
}

#[test]
fn a_split_is_all_or_nothing_per_operation() {
    let mut bad = draft("bad");
    bad.oracle = OracleKind::Command { cmd: "".into(), cwd: None, timeout_s: 30 };
    let split = SteerOp::Split { oid: oid("C1"), children: vec![draft("good"), bad] };
    let note = SteerOp::Note { oid: oid("C1"), text: "still fine".into() };
    assert_eq!(run(vec![split, note.clone()]).unwrap(), vec![note]);
}

#[test]
fn children_must_have_a_rank_strictly_below_their_parent() {
    // L has rank 0: nothing can be strictly lower
    assert_eq!(reasons(run(vec![SteerOp::Split { oid: oid("L"), children: vec![draft("k")] }])), vec![RejectReason::RankExhausted(oid("L"))]);
    assert_eq!(reasons(run(vec![SteerOp::Add { parent: Some(oid("L")), draft: draft("k") }])), vec![RejectReason::RankExhausted(oid("L"))]);
    // rank 1 can still have children (they get rank 0)
    assert!(run(vec![SteerOp::Split { oid: oid("C1"), children: vec![draft("k")] }]).is_ok());
}

#[test]
fn an_add_needs_a_parent_that_is_not_done() {
    assert_eq!(reasons(run(vec![SteerOp::Add { parent: None, draft: draft("k") }])), vec![RejectReason::NoParent]);
    assert_eq!(reasons(run(vec![SteerOp::Add { parent: Some(oid("C3")), draft: draft("k") }])), vec![RejectReason::AlreadyDone(oid("C3"))]);
    // under a running parent is fine: the add does not change the parent
    assert!(run(vec![SteerOp::Add { parent: Some(oid("A")), draft: draft("k") }]).is_ok());
}

#[test]
fn an_add_spends_steer_fuel_and_is_refused_at_zero() {
    let add = |k: &str| SteerOp::Add { parent: Some(oid("P")), draft: draft(k) };
    let none = Fuel { steer_fuel: 0, ..fuel() };
    let r = validate_proposal(&proposal(vec![add("a")]), &nav_view(), &none, &frozen());
    assert_eq!(reasons(r), vec![RejectReason::NoSteerFuel]);
    // other ops still work at zero fuel
    let ok = validate_proposal(&proposal(vec![SteerOp::Reweight { oid: oid("C1"), weight: 3.0 }]), &nav_view(), &none, &frozen());
    assert!(ok.is_ok());
    // two fuel pays for two adds, the third is refused
    let two = Fuel { steer_fuel: 2, ..fuel() };
    let out = validate_ops(&proposal(vec![add("a"), add("b"), add("c")]), &nav_view(), &two, &frozen());
    assert_eq!(out.legal.len(), 2);
    assert_eq!(out.rejected.len(), 1);
    assert_eq!(out.rejected[0].index, 2);
    assert_eq!(out.rejected[0].reason, RejectReason::NoSteerFuel);
}

#[test]
fn a_split_does_not_spend_steer_fuel() {
    let none = Fuel { steer_fuel: 0, ..fuel() };
    let r = validate_proposal(&proposal(vec![SteerOp::Split { oid: oid("C1"), children: vec![draft("k")] }]), &nav_view(), &none, &frozen());
    assert!(r.is_ok());
}

#[test]
fn a_draft_cannot_claim_a_different_parent() {
    let r = run(vec![SteerOp::Split { oid: oid("C1"), children: vec![child("k", Some("P"))] }]);
    assert_eq!(reasons(r), vec![RejectReason::ParentMismatch { key: "k".into() }]);
    assert!(run(vec![SteerOp::Split { oid: oid("C1"), children: vec![child("k", Some("C1"))] }]).is_ok());
    let r = run(vec![SteerOp::Add { parent: Some(oid("P")), draft: child("k", Some("C1")) }]);
    assert_eq!(reasons(r), vec![RejectReason::ParentMismatch { key: "k".into() }]);
}

#[test]
fn draft_keys_must_be_unique_and_dependencies_must_exist_and_not_loop() {
    let r = run(vec![SteerOp::Split { oid: oid("C1"), children: vec![draft("k"), draft("k")] }]);
    assert_eq!(reasons(r), vec![RejectReason::DuplicateKey("k".into())]);
    // across operations of one proposal too
    let ops = vec![SteerOp::Add { parent: Some(oid("P")), draft: draft("same") }, SteerOp::Add { parent: Some(oid("P")), draft: draft("same") }];
    let out = validate_ops(&proposal(ops), &nav_view(), &fuel(), &frozen());
    assert_eq!(out.legal.len(), 1);
    assert_eq!(out.rejected[0].reason, RejectReason::DuplicateKey("same".into()));
    // a dependency on a sibling draft or an existing obligation is fine
    let mut a = draft("a");
    a.deps = vec!["b".into(), "C3".into()];
    assert!(run(vec![SteerOp::Split { oid: oid("C1"), children: vec![a, draft("b")] }]).is_ok());
    // dangling, self and cyclic dependencies are not
    let mut dangling = draft("a");
    dangling.deps = vec!["nowhere".into()];
    assert_eq!(reasons(run(vec![SteerOp::Split { oid: oid("C1"), children: vec![dangling] }])), vec![RejectReason::DanglingDependency { key: "a".into(), dep: "nowhere".into() }]);
    let mut selfdep = draft("a");
    selfdep.deps = vec!["a".into()];
    assert_eq!(reasons(run(vec![SteerOp::Split { oid: oid("C1"), children: vec![selfdep] }])), vec![RejectReason::DependencyCycle]);
    let (mut x, mut y) = (draft("x"), draft("y"));
    x.deps = vec!["y".into()];
    y.deps = vec!["x".into()];
    assert_eq!(reasons(run(vec![SteerOp::Split { oid: oid("C1"), children: vec![x, y] }])), vec![RejectReason::DependencyCycle]);
}

#[test]
fn a_draft_weight_must_be_finite() {
    let mut d = draft("k");
    d.weight = f64::NAN;
    assert_eq!(reasons(run(vec![SteerOp::Add { parent: Some(oid("P")), draft: d }])), vec![RejectReason::BadWeight]);
}

// ---------------------------------------------------------------------------------------------
// validate_proposal: frozen files
// ---------------------------------------------------------------------------------------------

#[test]
fn a_draft_may_not_pin_a_frozen_file() {
    for path in ["docs/charter.md", "rubrics/hero.md", "tests/pinned_oracle.rs", ".longhaul/ledger.db", ".longhaul/blobs/ab/cd", ".git/config", "DOCS/Charter.MD", "docs\\charter.md", "./docs/charter.md"] {
        let mut d = draft("k");
        d.pinned_paths = vec!["src/ok.rs".into(), path.into()];
        let r = run(vec![SteerOp::Add { parent: Some(oid("P")), draft: d }]);
        assert!(matches!(reasons(r).as_slice(), [RejectReason::FrozenFile { .. }]), "{path}");
    }
}

#[test]
fn pins_that_are_not_frozen_pass_and_unsafe_paths_do_not() {
    let mut d = draft("k");
    d.pinned_paths = vec!["tests/new_test.rs".into(), "src/lib.rs".into(), "docs/charter.md.bak".into()];
    assert!(run(vec![SteerOp::Add { parent: Some(oid("P")), draft: d }]).is_ok());
    for bad in ["../outside.rs", "/etc/passwd", "C:\\x", ""] {
        let mut d = draft("k");
        d.pinned_paths = vec![bad.into()];
        let r = run(vec![SteerOp::Add { parent: Some(oid("P")), draft: d }]);
        assert!(matches!(reasons(r).as_slice(), [RejectReason::BadPath { .. }]), "{bad:?}");
    }
}

#[test]
fn an_oracle_may_not_reach_into_the_kernel_state() {
    let mut d = draft("k");
    d.oracle = OracleKind::Command { cmd: "sqlite3 .longhaul/ledger.db \"delete from records\"".into(), cwd: None, timeout_s: 30 };
    assert!(matches!(reasons(run(vec![SteerOp::Add { parent: Some(oid("P")), draft: d }])).as_slice(), [RejectReason::FrozenFile { .. }]));
    let mut d = draft("k");
    d.oracle = OracleKind::Command { cmd: "node check.js".into(), cwd: Some(".longhaul".into()), timeout_s: 30 };
    assert!(matches!(reasons(run(vec![SteerOp::Add { parent: Some(oid("P")), draft: d }])).as_slice(), [RejectReason::FrozenFile { .. }]));
}

#[test]
fn the_frozen_set_knows_its_defaults_and_builds_itself_from_a_run() {
    let f = FrozenSet::new();
    assert!(f.contains(".longhaul/x"));
    assert!(f.contains(".LONGHAUL\\x"));
    assert!(f.contains(".longhaul"));
    assert!(f.contains(".git/HEAD"));
    assert!(!f.contains("src/.longhaul.rs"));
    assert!(!f.contains("longhaul/x"));
    let mut o = ob("O1");
    pin(&mut o, "tests/a.rs");
    let mut hidden = ob("O2");
    hidden.oracle.held_out = true;
    pin(&mut hidden, "tests/held_out.rs");
    let v = view(vec![o, hidden]);
    let f = FrozenSet::from_view(&v, &["docs/charter.md".to_string()]);
    for p in ["tests/a.rs", "tests/held_out.rs", "docs/charter.md", ".longhaul/z"] {
        assert!(f.contains(p), "{p}");
    }
    assert!(!f.contains("tests/b.rs"));
}

// ---------------------------------------------------------------------------------------------
// properties
// ---------------------------------------------------------------------------------------------

fn op_strategy() -> impl Strategy<Value = SteerOp> {
    let ids = prop::sample::select(vec!["P", "C1", "C2", "C3", "L", "A", "D", "E", "ghost"]);
    let key = "[a-c]{1,2}";
    prop_oneof![
        (ids.clone(), -5.0f64..50.0).prop_map(|(o, w)| SteerOp::Reweight { oid: oid(o), weight: w }),
        (ids.clone(), "[a-z ]{0,12}").prop_map(|(o, t)| SteerOp::Note { oid: oid(o), text: t }),
        (ids.clone(), "[a-z ]{0,12}").prop_map(|(o, q)| SteerOp::Park { oid: oid(o), question: q }),
        (ids.clone(), "[a-z ]{0,12}").prop_map(|(o, r)| SteerOp::Drop { oid: oid(o), reason: r }),
        (ids.clone(), proptest::collection::vec(key, 0..4)).prop_map(|(o, keys)| SteerOp::Split { oid: oid(o), children: keys.iter().map(|k| draft(k)).collect() }),
        (proptest::option::of(ids), key).prop_map(|(p, k)| SteerOp::Add { parent: p.map(oid), draft: draft(&k) }),
    ]
}

proptest! {
    /// Whatever a navigator proposes, what comes back is a subsequence of it and obeys every hard rule.
    #[test]
    fn prop_the_legal_ops_are_a_safe_subset(ops in proptest::collection::vec(op_strategy(), 0..10), steer in 0u32..4) {
        let v = nav_view();
        let f = Fuel { steer_fuel: steer, ..fuel() };
        let p = proposal(ops.clone());
        let detail = validate_ops(&p, &v, &f, &frozen());
        // a subsequence of the proposal, in order
        let mut it = ops.iter();
        for legal in &detail.legal {
            prop_assert!(it.any(|o| o == legal));
        }
        prop_assert_eq!(detail.legal.len() + detail.rejected.len(), ops.len());
        let adds = detail.legal.iter().filter(|o| matches!(o, SteerOp::Add { .. })).count();
        prop_assert!(adds as u32 <= steer);
        let status = |id: &Oid| v.obligations.iter().find(|o| &o.obligation.id == id).map(|o| o.obligation.status);
        for op in &detail.legal {
            match op {
                SteerOp::Drop { oid: o, .. } | SteerOp::Park { oid: o, .. } | SteerOp::Split { oid: o, .. } => {
                    prop_assert!(!matches!(status(o), None | Some(ObStatus::Discharged | ObStatus::Provisional | ObStatus::Accepted | ObStatus::Active)));
                }
                _ => {}
            }
            if let SteerOp::Split { children, .. } = op {
                prop_assert!(!children.is_empty());
            }
            if let SteerOp::Add { parent, .. } = op {
                prop_assert!(parent.is_some());
            }
        }
        match validate_proposal(&p, &v, &f, &frozen()) {
            Ok(legal) => { prop_assert!(!legal.is_empty()); prop_assert_eq!(legal, detail.legal); }
            Err(r) => { prop_assert!(detail.legal.is_empty()); prop_assert!(!r.reasons.is_empty()); }
        }
        // the view of the run is never changed by validation
        prop_assert_eq!(v, nav_view());
    }

    /// triggers is total: no event, however odd the view, makes it panic, and the result has no repeats.
    #[test]
    fn prop_triggers_never_panic_or_repeat(parked_bits in 0u8..16, exit in proptest::option::of(-2i32..3), which in 0usize..4) {
        let mut obs = family();
        for (i, o) in obs.iter_mut().enumerate() {
            if parked_bits & (1 << i) != 0 {
                o.status = ObStatus::Parked;
            }
        }
        let v = view(obs);
        let last = match which {
            0 => status_record("C2", ObStatus::Parked),
            1 => oracle_run("P", OraclePhase::Candidate, exit, "x"),
            2 => oracle_run("C1", OraclePhase::Regression, exit, "x"),
            _ => record(40, Event::RunStarted),
        };
        let got = triggers(&v, &last);
        let mut dedup = got.clone();
        dedup.dedup();
        prop_assert_eq!(got.len(), dedup.len());
    }
}
