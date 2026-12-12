//! P4.1: measure, fuel, bound, routing ladder and ready set.

mod common;

use common::*;
use proptest::prelude::*;
use longhaul_core::*;
use longhaul_logic::{
    bound, charge_attempt, classify_charge, decreases, escalate, judge_pair, next_ready, pick, reopen, spend_episode, spend_steer, tighten,
    ChargeClass, Exhausted, Measure, Step,
};

fn b(reopens: u32, escalations: u32, attempts: u32) -> Budget {
    Budget { reopens_left: reopens, escalations_left: escalations, attempts_left: attempts }
}

fn f(episodes: u32, tokens: u64, steer: u32) -> Fuel {
    Fuel { episodes_left: episodes, tokens_left: tokens, steer_fuel: steer, wall_ms_left: Some(1_000) }
}

// ---------------------------------------------------------------------------------------------
// budget transitions
// ---------------------------------------------------------------------------------------------

#[test]
fn charge_attempt_takes_one_attempt_and_nothing_else() {
    let next = charge_attempt(b(2, 1, 3)).unwrap();
    assert_eq!(next, b(2, 1, 2));
    assert_eq!(charge_attempt(b(0, 0, 1)).unwrap(), b(0, 0, 0));
}

#[test]
fn charge_attempt_with_none_left_is_exhausted() {
    assert_eq!(charge_attempt(b(2, 1, 0)), Err(Exhausted::Attempts));
}

#[test]
fn escalate_resets_attempts_to_one_and_spends_an_escalation() {
    assert_eq!(escalate(b(2, 1, 0)).unwrap(), b(2, 0, 1));
    assert_eq!(escalate(b(2, 3, 2)).unwrap(), b(2, 2, 1));
}

#[test]
fn escalate_with_none_left_is_exhausted() {
    assert_eq!(escalate(b(2, 0, 0)), Err(Exhausted::Escalations));
}

#[test]
fn reopen_spends_a_reopen_and_resets_the_rest_from_caps() {
    let c = caps();
    let next = reopen(b(2, 0, 0), &c).unwrap();
    assert_eq!(next, b(1, c.escalations_per_obligation, c.attempts_per_obligation));
}

#[test]
fn reopen_with_none_left_is_exhausted() {
    assert_eq!(reopen(b(0, 1, 3), &caps()), Err(Exhausted::Reopens));
}

// ---------------------------------------------------------------------------------------------
// fuel
// ---------------------------------------------------------------------------------------------

#[test]
fn spend_episode_takes_an_episode_and_the_tokens() {
    let next = spend_episode(f(10, 1_000, 3), 400).unwrap();
    assert_eq!(next.episodes_left, 9);
    assert_eq!(next.tokens_left, 600);
    assert_eq!(next.steer_fuel, 3);
    assert_eq!(next.wall_ms_left, Some(1_000));
}

#[test]
fn spend_episode_exact_tokens_lands_on_zero() {
    assert_eq!(spend_episode(f(1, 500, 0), 500).unwrap().tokens_left, 0);
}

#[test]
fn spend_episode_overshoot_is_recorded_as_zero_left_never_negative() {
    let next = spend_episode(f(5, 100, 0), 250).unwrap();
    assert_eq!(next.tokens_left, 0);
    assert_eq!(next.episodes_left, 4);
}

#[test]
fn spend_episode_refuses_when_nothing_is_left() {
    assert_eq!(spend_episode(f(0, 1_000, 0), 10), Err(Exhausted::Episodes));
    assert_eq!(spend_episode(f(3, 0, 0), 10), Err(Exhausted::Tokens));
}

#[test]
fn spend_steer_takes_fuel_and_refuses_overdraft() {
    assert_eq!(spend_steer(f(1, 1, 3), 2).unwrap().steer_fuel, 1);
    assert_eq!(spend_steer(f(1, 1, 3), 0).unwrap().steer_fuel, 3);
    assert_eq!(spend_steer(f(1, 1, 1), 2), Err(Exhausted::SteerFuel));
    assert_eq!(spend_steer(f(1, 1, 0), 1), Err(Exhausted::SteerFuel));
}

// ---------------------------------------------------------------------------------------------
// tighten
// ---------------------------------------------------------------------------------------------

#[test]
fn tighten_accepts_equal_and_lower_caps() {
    let old = caps();
    assert_eq!(tighten(&old, &old).unwrap(), old);
    let mut lower = old.clone();
    lower.max_episodes = 10;
    lower.max_tokens = 5;
    lower.max_steer_fuel = 0;
    lower.attempts_per_obligation = 1;
    lower.escalations_per_obligation = 0;
    lower.reopens_per_obligation = 0;
    lower.max_wall_minutes = Some(60);
    assert_eq!(tighten(&old, &lower).unwrap(), lower);
}

#[test]
fn tighten_refuses_every_increase_and_names_the_field() {
    let old = caps();
    type Edit = Box<dyn Fn(&mut Caps)>;
    let cases: Vec<(&str, Edit)> = vec![
        ("max_episodes", Box::new(|c| c.max_episodes += 1)),
        ("max_tokens", Box::new(|c| c.max_tokens += 1)),
        ("max_steer_fuel", Box::new(|c| c.max_steer_fuel += 1)),
        ("attempts_per_obligation", Box::new(|c| c.attempts_per_obligation += 1)),
        ("escalations_per_obligation", Box::new(|c| c.escalations_per_obligation += 1)),
        ("reopens_per_obligation", Box::new(|c| c.reopens_per_obligation += 1)),
        ("max_wall_minutes", Box::new(|c| c.max_wall_minutes = Some(481))),
        ("max_wall_minutes", Box::new(|c| c.max_wall_minutes = None)),
    ];
    for (field, edit) in cases {
        let mut new = old.clone();
        edit(&mut new);
        let err = tighten(&old, &new).expect_err(field);
        assert_eq!(err.field, field);
    }
}

#[test]
fn tighten_allows_adding_a_wall_clock_cap_where_there_was_none() {
    let mut old = caps();
    old.max_wall_minutes = None;
    let mut new = old.clone();
    new.max_wall_minutes = Some(30);
    assert_eq!(tighten(&old, &new).unwrap().max_wall_minutes, Some(30));
}

// ---------------------------------------------------------------------------------------------
// bound
// ---------------------------------------------------------------------------------------------

#[test]
fn bound_is_the_global_caps_whatever_the_plan_looks_like() {
    let cfg = run_config();
    let empty = bound(&cfg, &[]);
    assert_eq!(empty.episodes, cfg.caps.max_episodes);
    assert_eq!(empty.tokens, cfg.caps.max_tokens);
    assert_eq!(empty.wall_minutes, cfg.caps.max_wall_minutes);
    let many: Vec<Obligation> = (0..30).map(|i| ob(&format!("O{i}"))).collect();
    assert_eq!(bound(&cfg, &many), empty);
}

#[test]
fn bound_keeps_an_absent_wall_clock_cap_absent() {
    let mut cfg = run_config();
    cfg.caps.max_wall_minutes = None;
    assert_eq!(bound(&cfg, &[]).wall_minutes, None);
}

// ---------------------------------------------------------------------------------------------
// the measure
// ---------------------------------------------------------------------------------------------

#[test]
fn decreases_is_strict() {
    let x = (b(1, 1, 1), f(5, 50, 2));
    assert!(!decreases(&x, &x));
    assert!(!decreases(&x, &(b(2, 1, 1), f(5, 50, 2))));
}

#[test]
fn every_legal_transition_decreases() {
    let c = caps();
    let fu = f(10, 1_000, 2);
    let start = (b(2, 1, 3), fu);

    // a failed attempt: one attempt, one episode, some tokens
    let after_attempt = (charge_attempt(start.0).unwrap(), spend_episode(start.1, 100).unwrap());
    assert!(decreases(&start, &after_attempt));
    // an attempt-free infrastructure episode still burns an episode
    assert!(decreases(&start, &(start.0, spend_episode(start.1, 0).unwrap())));
    // escalation
    let exhausted = (b(2, 1, 0), fu);
    assert!(decreases(&exhausted, &(escalate(exhausted.0).unwrap(), exhausted.1)));
    // reopen by the owner: the reset goes up in the low components but reopens fell, so it is a decrease
    let parked = (b(2, 0, 0), fu);
    assert!(decreases(&parked, &(reopen(parked.0, &c).unwrap(), parked.1)));
    // steer fuel spent on its own
    assert!(decreases(&start, &(start.0, spend_steer(start.1, 1).unwrap())));
}

#[test]
fn steer_fuel_sits_in_front_of_everything() {
    // Less steer fuel but more of everything else is still a decrease, and the reverse is not.
    let before = (b(0, 0, 0), f(1, 1, 3));
    let after = (b(9, 9, 9), f(9, 9, 2));
    assert!(decreases(&before, &after));
    assert!(!decreases(&after, &before));
}

#[test]
fn reopens_outrank_escalations_and_attempts() {
    let fu = f(3, 3, 3);
    assert!(decreases(&(b(2, 0, 0), fu), &(b(1, 9, 9), fu)));
    assert!(decreases(&(b(1, 2, 0), fu), &(b(1, 1, 9), fu)));
    assert!(!decreases(&(b(1, 1, 9), fu), &(b(1, 2, 0), fu)));
}

#[test]
fn wall_clock_is_not_part_of_the_measure() {
    let before = (b(1, 1, 1), Fuel { wall_ms_left: Some(10), ..f(2, 2, 2) });
    let after = (b(1, 1, 1), Fuel { wall_ms_left: Some(5), ..f(2, 2, 2) });
    assert!(!decreases(&before, &after));
    assert_eq!(Measure::key(&before.0, &before.1), Measure::key(&after.0, &after.1));
}

#[test]
fn measure_methods_agree_with_the_free_function() {
    let x = (b(1, 1, 1), f(5, 50, 2));
    let y = (b(1, 1, 0), f(4, 40, 2));
    assert_eq!(Measure::decreases(&x, &y), decreases(&x, &y));
    assert!(Measure::key(&y.0, &y.1) < Measure::key(&x.0, &x.1));
}

#[test]
fn step_says_attempt_then_escalate_then_exhausted() {
    assert_eq!(Measure::step(&b(2, 1, 3)), Step::Attempt);
    assert_eq!(Measure::step(&b(2, 1, 0)), Step::Escalate);
    assert_eq!(Measure::step(&b(2, 0, 0)), Step::Exhausted);
    assert_eq!(Measure::step(&b(0, 0, 0)), Step::Exhausted);
}

#[test]
fn fuel_ok_needs_episodes_tokens_and_wall_clock() {
    assert!(Measure::fuel_ok(&f(1, 1, 0)));
    assert!(!Measure::fuel_ok(&f(0, 1, 0)));
    assert!(!Measure::fuel_ok(&f(1, 0, 0)));
    assert!(!Measure::fuel_ok(&Fuel { wall_ms_left: Some(0), ..f(1, 1, 0) }));
    assert!(Measure::fuel_ok(&Fuel { wall_ms_left: None, ..f(1, 1, 0) }));
}

// ---------------------------------------------------------------------------------------------
// classify_charge
// ---------------------------------------------------------------------------------------------

#[test]
fn infrastructure_failures_charge_the_provider_never_an_attempt() {
    for exit in [
        ExitClass::Auth,
        ExitClass::Network,
        ExitClass::Limit { resets_at: Some(1_800_000_000) },
        ExitClass::Limit { resets_at: None },
        ExitClass::CliCrash { detail: "exit 101".to_string() },
    ] {
        for passed in [None, Some(false), Some(true)] {
            assert_eq!(classify_charge(&exit, passed), ChargeClass::Provider, "{exit:?} {passed:?}");
        }
    }
}

#[test]
fn timeout_and_violation_charge_an_attempt() {
    for exit in [ExitClass::Timeout, ExitClass::Violation { detail: "touched a pinned file".to_string() }] {
        for passed in [None, Some(false), Some(true)] {
            assert_eq!(classify_charge(&exit, passed), ChargeClass::Attempt, "{exit:?} {passed:?}");
        }
    }
}

#[test]
fn a_clean_episode_charges_an_attempt_only_when_its_oracle_failed() {
    assert_eq!(classify_charge(&ExitClass::Clean, Some(false)), ChargeClass::Attempt);
    assert_eq!(classify_charge(&ExitClass::Clean, Some(true)), ChargeClass::Nothing);
    // the oracle has not run yet: nothing to charge
    assert_eq!(classify_charge(&ExitClass::Clean, None), ChargeClass::Nothing);
}

#[test]
fn a_cancelled_episode_charges_nothing() {
    for passed in [None, Some(false), Some(true)] {
        assert_eq!(classify_charge(&ExitClass::Cancelled, passed), ChargeClass::Nothing);
    }
}

#[test]
fn charge_class_bridges_to_the_core_charge() {
    assert_eq!(ChargeClass::Attempt.to_charge(ProviderKind::Claude), Some(Charge::Attempt));
    assert_eq!(ChargeClass::Provider.to_charge(ProviderKind::Codex), Some(Charge::Provider { provider: ProviderKind::Codex }));
    assert_eq!(ChargeClass::Nothing.to_charge(ProviderKind::Mock), None);
}

// ---------------------------------------------------------------------------------------------
// ladder: pick
// ---------------------------------------------------------------------------------------------

#[test]
fn pick_uses_the_first_entry_by_default() {
    let r = routing();
    assert_eq!(pick(Role::Builder, 0, 0, &r), Some(spec(ProviderKind::Claude, "sonnet")));
    assert_eq!(pick(Role::Planner, 0, 0, &r), Some(spec(ProviderKind::Claude, "opus")));
    assert_eq!(pick(Role::Reviewer, 0, 0, &r), Some(spec(ProviderKind::Codex, "gpt-5-codex")));
    assert_eq!(pick(Role::Navigator, 0, 0, &r), Some(spec(ProviderKind::Claude, "opus")));
    assert_eq!(pick(Role::Critic, 0, 0, &r), Some(spec(ProviderKind::Codex, "gpt-5-codex")));
}

#[test]
fn pick_moves_up_the_ladder_on_escalation_and_stops_at_the_top() {
    let r = routing();
    assert_eq!(pick(Role::Builder, 0, 1, &r), Some(spec(ProviderKind::Claude, "opus")));
    assert_eq!(pick(Role::Builder, 0, 2, &r), Some(spec(ProviderKind::Codex, "gpt-5-codex")));
    assert_eq!(pick(Role::Builder, 0, 99, &r), Some(spec(ProviderKind::Codex, "gpt-5-codex")));
}

#[test]
fn pick_ignores_the_attempt_number_for_builders() {
    // Retries keep the model so the Claude session can be resumed; only escalation changes it.
    let r = routing();
    for attempt in 0..6 {
        assert_eq!(pick(Role::Builder, attempt, 0, &r), Some(spec(ProviderKind::Claude, "sonnet")));
    }
}

#[test]
fn pick_has_no_answer_for_an_empty_ladder_or_for_researchers() {
    let mut r = routing();
    r.builder.clear();
    assert_eq!(pick(Role::Builder, 0, 0, &r), None);
    assert_eq!(pick(Role::Researcher, 0, 0, &routing()), None);
}

#[test]
fn judge_pair_takes_the_first_entry_of_two_different_families() {
    let r = routing();
    let (a, c) = judge_pair(&r).unwrap();
    assert_eq!(a, spec(ProviderKind::Claude, "opus"));
    assert_eq!(c, spec(ProviderKind::Codex, "gpt-5-codex"));
    assert_ne!(a.provider, c.provider);
}

#[test]
fn judge_pair_needs_two_families() {
    let mut r = routing();
    r.judge = vec![spec(ProviderKind::Claude, "opus"), spec(ProviderKind::Claude, "fable")];
    assert_eq!(judge_pair(&r), None);
    r.judge.clear();
    assert_eq!(judge_pair(&r), None);
}

#[test]
fn pick_for_judges_alternates_between_the_two_families() {
    let r = routing();
    let first = pick(Role::Judge, 0, 0, &r).unwrap();
    let second = pick(Role::Judge, 1, 0, &r).unwrap();
    assert_ne!(first.provider, second.provider);
    assert_eq!(pick(Role::Judge, 2, 0, &r), Some(first));
    assert_eq!(pick(Role::Judge, 3, 0, &r), Some(second));
}

#[test]
fn pick_for_judges_refuses_a_single_family_panel() {
    let mut r = routing();
    r.judge = vec![spec(ProviderKind::Claude, "opus")];
    assert_eq!(pick(Role::Judge, 0, 0, &r), None);
}

// ---------------------------------------------------------------------------------------------
// ladder: next_ready
// ---------------------------------------------------------------------------------------------

fn ids(v: Vec<Oid>) -> Vec<String> {
    v.into_iter().map(|o| o.0).collect()
}

#[test]
fn next_ready_orders_by_weight_then_id() {
    let obs = vec![
        with_weight(ob("O3"), 1.0),
        with_weight(ob("O1"), 1.0),
        with_weight(ob("O2"), 5.0),
        with_weight(ob("O4"), 0.5),
    ];
    assert_eq!(ids(next_ready(&obs)), vec!["O2", "O1", "O3", "O4"]);
}

#[test]
fn next_ready_counts_discharged_provisional_and_accepted_dependencies_as_satisfied() {
    for status in [ObStatus::Discharged, ObStatus::Provisional, ObStatus::Accepted] {
        let obs = vec![with_status(ob("O1"), status), with_deps(ob("O2"), &["O1"])];
        assert_eq!(ids(next_ready(&obs)), vec!["O2"], "{status:?}");
    }
}

#[test]
fn next_ready_is_blocked_by_every_other_dependency_status() {
    for status in [ObStatus::Open, ObStatus::Active, ObStatus::Parked, ObStatus::Stale, ObStatus::Blocked] {
        let obs = vec![with_status(ob("O1"), status), with_deps(ob("O2"), &["O1"])];
        let ready = ids(next_ready(&obs));
        assert!(!ready.contains(&"O2".to_string()), "{status:?} should block, got {ready:?}");
    }
}

#[test]
fn a_parked_dependency_blocks_everything_downstream() {
    let obs = vec![
        with_status(ob("O1"), ObStatus::Parked),
        with_deps(ob("O2"), &["O1"]),
        with_deps(ob("O3"), &["O2"]),
        ob("O4"),
    ];
    assert_eq!(ids(next_ready(&obs)), vec!["O4"]);
}

#[test]
fn next_ready_only_lists_open_obligations() {
    let obs = vec![
        with_status(ob("O1"), ObStatus::Active),
        with_status(ob("O2"), ObStatus::Discharged),
        with_status(ob("O3"), ObStatus::Parked),
        with_status(ob("O4"), ObStatus::Blocked),
        with_status(ob("O5"), ObStatus::Stale),
        with_status(ob("O6"), ObStatus::Provisional),
        with_status(ob("O7"), ObStatus::Accepted),
        ob("O8"),
    ];
    assert_eq!(ids(next_ready(&obs)), vec!["O8"]);
}

#[test]
fn an_unknown_dependency_is_never_satisfied() {
    let obs = vec![with_deps(ob("O1"), &["O404"]), ob("O2")];
    assert_eq!(ids(next_ready(&obs)), vec!["O2"]);
}

#[test]
fn every_dependency_must_be_satisfied() {
    let obs = vec![
        with_status(ob("O1"), ObStatus::Discharged),
        ob("O2"),
        with_deps(ob("O3"), &["O1", "O2"]),
    ];
    assert_eq!(ids(next_ready(&obs)), vec!["O2"]);
}

#[test]
fn next_ready_survives_nan_weights_and_is_deterministic() {
    let obs = vec![with_weight(ob("O1"), f64::NAN), with_weight(ob("O2"), 2.0), with_weight(ob("O3"), f64::NAN)];
    let a = ids(next_ready(&obs));
    let b2 = ids(next_ready(&obs));
    assert_eq!(a.len(), 3);
    assert_eq!(a, b2);
}

#[test]
fn next_ready_of_nothing_is_nothing() {
    assert!(next_ready(&[]).is_empty());
}

// ---------------------------------------------------------------------------------------------
// properties
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Op {
    Attempt(u64),
    Escalate,
    Reopen,
    Steer(u32),
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0u64..5_000).prop_map(Op::Attempt),
        Just(Op::Escalate),
        Just(Op::Reopen),
        (0u32..3).prop_map(Op::Steer),
    ]
}

proptest! {
    /// Every operation that succeeds strictly decreases the measure, so a run made of them cannot go on forever.
    #[test]
    fn prop_every_successful_transition_decreases(
        ops in proptest::collection::vec(op_strategy(), 0..200),
        attempts in 1u32..5, escalations in 0u32..4, reopens in 0u32..4,
        episodes in 1u32..60, tokens in 1u64..200_000, steer in 0u32..6,
    ) {
        let mut c = caps();
        c.attempts_per_obligation = attempts;
        c.escalations_per_obligation = escalations;
        c.reopens_per_obligation = reopens;
        let mut state = (b(reopens, escalations, attempts), f(episodes, tokens, steer));
        for op in ops {
            let next = match op {
                Op::Attempt(t) => match (charge_attempt(state.0), spend_episode(state.1, t)) {
                    (Ok(bu), Ok(fu)) => Some((bu, fu)),
                    _ => None,
                },
                Op::Escalate => escalate(state.0).ok().map(|bu| (bu, state.1)),
                Op::Reopen => reopen(state.0, &c).ok().map(|bu| (bu, state.1)),
                Op::Steer(n) => spend_steer(state.1, n).ok().filter(|_| n > 0).map(|fu| (state.0, fu)),
            };
            if let Some(next) = next {
                prop_assert!(decreases(&state, &next), "{:?} -> {:?}", state, next);
                state = next;
            }
        }
    }

    /// A loop that always charges, escalates or reopens until something is exhausted always stops, and within a computable number of steps.
    #[test]
    fn prop_a_budgeted_loop_ends(attempts in 1u32..6, escalations in 0u32..4, reopens in 0u32..4, pick_reopen in any::<bool>()) {
        let mut c = caps();
        c.attempts_per_obligation = attempts;
        c.escalations_per_obligation = escalations;
        c.reopens_per_obligation = reopens;
        let mut budget = b(reopens, escalations, attempts);
        let mut steps = 0u32;
        loop {
            match Measure::step(&budget) {
                Step::Attempt => budget = charge_attempt(budget).unwrap(),
                Step::Escalate => budget = escalate(budget).unwrap(),
                Step::Exhausted => {
                    if pick_reopen && budget.reopens_left > 0 {
                        budget = reopen(budget, &c).unwrap();
                    } else {
                        break;
                    }
                }
            }
            steps += 1;
            prop_assert!(steps <= (reopens + 1) * (attempts + 2 * escalations + 1), "ran {steps} steps");
        }
    }

    /// `tighten` accepts a change exactly when no field goes up, and then returns the new caps unchanged.
    #[test]
    fn prop_tighten_accepts_exactly_the_non_increasing(
        oe in 0u32..100, ot in 0u64..1000, os in 0u32..10, oa in 0u32..10, oc in 0u32..10, orr in 0u32..10, ow in proptest::option::of(0u32..1000),
        ne in 0u32..100, nt in 0u64..1000, ns in 0u32..10, na in 0u32..10, nc in 0u32..10, nr in 0u32..10, nw in proptest::option::of(0u32..1000),
    ) {
        let old = Caps { max_episodes: oe, max_tokens: ot, max_wall_minutes: ow, max_steer_fuel: os, attempts_per_obligation: oa, escalations_per_obligation: oc, reopens_per_obligation: orr };
        let new = Caps { max_episodes: ne, max_tokens: nt, max_wall_minutes: nw, max_steer_fuel: ns, attempts_per_obligation: na, escalations_per_obligation: nc, reopens_per_obligation: nr };
        let wall_ok = match (ow, nw) { (None, _) => true, (Some(_), None) => false, (Some(a), Some(b)) => b <= a };
        let tighter = ne <= oe && nt <= ot && ns <= os && na <= oa && nc <= oc && nr <= orr && wall_ok;
        match tighten(&old, &new) {
            Ok(c) => { prop_assert!(tighter); prop_assert_eq!(c, new); }
            Err(_) => prop_assert!(!tighter),
        }
    }

    /// `next_ready` returns only open obligations whose dependencies are satisfied, with weight descending and ids ascending.
    #[test]
    fn prop_next_ready_is_sound_and_sorted(
        statuses in proptest::collection::vec(0usize..8, 1..12),
        weights in proptest::collection::vec(0u8..4, 12),
        dep_bits in proptest::collection::vec(any::<u16>(), 12),
    ) {
        let all = [ObStatus::Open, ObStatus::Active, ObStatus::Discharged, ObStatus::Provisional, ObStatus::Accepted, ObStatus::Parked, ObStatus::Stale, ObStatus::Blocked];
        let n = statuses.len();
        let mut obs = Vec::new();
        for i in 0..n {
            let mut o = ob(&format!("O{i:02}"));
            o.status = all[statuses[i]];
            o.weight = f64::from(weights[i]);
            o.deps = (0..n).filter(|j| *j != i && dep_bits[i] & (1 << j) != 0).map(|j| oid(&format!("O{j:02}"))).collect();
            obs.push(o);
        }
        let ready = next_ready(&obs);
        let by_id: std::collections::HashMap<_, _> = obs.iter().map(|o| (o.id.clone(), o)).collect();
        let mut prev: Option<(f64, Oid)> = None;
        for id in &ready {
            let o = by_id[id];
            prop_assert_eq!(o.status, ObStatus::Open);
            for d in &o.deps {
                prop_assert!(matches!(by_id[d].status, ObStatus::Discharged | ObStatus::Provisional | ObStatus::Accepted));
            }
            if let Some((w, i)) = &prev {
                prop_assert!(*w > o.weight || (*w == o.weight && *i < o.id));
            }
            prev = Some((o.weight, o.id.clone()));
        }
        let expected = obs.iter().filter(|o| o.status == ObStatus::Open && o.deps.iter().all(|d| matches!(by_id[d].status, ObStatus::Discharged | ObStatus::Provisional | ObStatus::Accepted))).count();
        prop_assert_eq!(ready.len(), expected);
    }
}
