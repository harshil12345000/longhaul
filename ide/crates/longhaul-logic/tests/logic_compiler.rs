//! P4.4: the context compiler.

mod common;

use common::*;
use proptest::prelude::*;
use longhaul_core::api::*;
use longhaul_core::*;
use longhaul_logic::{compile, failure_hash, role_frame, Closure, MailItem, ProjectFrame, LAYER_NAMES};
use sha2::{Digest, Sha256};

fn build_view() -> (Obligation, RunView) {
    // O1 root (rank 2) -> O1a child (rank 1, discharged) and O1b child (rank 1, this one, depends on O1a)
    let root = ob("O1");
    let mut dep = with_parent(ob("O1a"), "O1");
    dep.status = ObStatus::Discharged;
    dep.rank = 1;
    dep.title = "Cart totals".to_string();
    dep.oracle = command_oracle("O1a", "cargo test --test cart_totals");
    let mut me = with_deps(with_parent(ob("O1b"), "O1"), &["O1a"]);
    me.rank = 1;
    me.title = "Checkout form".to_string();
    me.spec = "The checkout form submits and shows a receipt.".to_string();
    me.oracle = command_oracle("O1b", "cargo test --test checkout_form");
    let mut v = view(vec![root, dep, me.clone()]);
    view_mut(&mut v, "O1a").discharged_commit = Some("1a2b3c4d5e6f".to_string());
    (me, v)
}

fn layer<'a>(c: &'a Closure, name: &str) -> &'a str {
    let l = c.layers.iter().find(|l| l.name == name).unwrap_or_else(|| panic!("layer {name}"));
    &c.text[l.start..l.start + l.len]
}

// ---------------------------------------------------------------------------------------------
// shape: the hash, the order, the layers
// ---------------------------------------------------------------------------------------------

#[test]
fn the_same_inputs_give_the_same_closure_and_hash() {
    let (me, v) = build_view();
    let mail = vec![mail_item("M1", "reviewer", MsgKind::Challenge, "Totals round the wrong way.")];
    let a = compile(&me, &v, &mail, Role::Builder, &project());
    let b = compile(&me, &v, &mail, Role::Builder, &project());
    assert_eq!(a, b);
    assert_eq!(a.hash, b.hash);
}

#[test]
fn the_hash_is_sha256_of_the_text() {
    let (me, v) = build_view();
    let c = compile(&me, &v, &[], Role::Builder, &project());
    assert_eq!(c.hash, hex::encode(Sha256::digest(c.text.as_bytes())));
    assert_eq!(c.hash.len(), 64);
}

#[test]
fn any_changed_input_changes_the_hash() {
    let (me, v) = build_view();
    let base = compile(&me, &v, &[], Role::Builder, &project()).hash;
    let mut p = project();
    p.charter.push('!');
    assert_ne!(base, compile(&me, &v, &[], Role::Builder, &p).hash);
    assert_ne!(base, compile(&me, &v, &[], Role::Reviewer, &project()).hash);
    let mut me2 = me.clone();
    me2.spec.push_str(" Also on mobile.");
    assert_ne!(base, compile(&me2, &v, &[], Role::Builder, &project()).hash);
    let mail = vec![mail_item("M1", "reviewer", MsgKind::Challenge, "Look again.")];
    assert_ne!(base, compile(&me, &v, &mail, Role::Builder, &project()).hash);
}

#[test]
fn layers_come_in_the_fixed_order_and_tile_the_text() {
    let (me, v) = build_view();
    let c = compile(&me, &v, &[], Role::Builder, &project());
    let names: Vec<&str> = c.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, LAYER_NAMES);
    assert_eq!(names, ["role", "project", "goal", "dependencies", "history", "notes", "mail", "ask"]);
    let mut at = 0;
    for l in &c.layers {
        assert_eq!(l.start, at, "layer {} starts where the last one ended", l.name);
        assert_eq!(l.hash, hex::encode(Sha256::digest(&c.text.as_bytes()[l.start..l.start + l.len])));
        at += l.len;
    }
    assert_eq!(at, c.text.len());
}

#[test]
fn a_change_late_in_the_closure_leaves_the_early_layers_byte_identical() {
    // Cache affinity: the stable prefix must not move when only the volatile layers change.
    let (me, v) = build_view();
    let a = compile(&me, &v, &[], Role::Builder, &project());
    let mut me2 = me.clone();
    me2.notes_for_next = vec!["vitest needs forks on Windows".to_string()];
    let b = compile(&me2, &v, &[mail_item("M1", "builder", MsgKind::Handoff, "Done X.")], Role::Builder, &project());
    for name in ["role", "project", "goal", "dependencies", "history"] {
        assert_eq!(layer(&a, name), layer(&b, name), "{name}");
    }
    assert_ne!(layer(&a, "notes"), layer(&b, "notes"));
    assert_ne!(layer(&a, "mail"), layer(&b, "mail"));
}

// ---------------------------------------------------------------------------------------------
// layer 1: the role frame
// ---------------------------------------------------------------------------------------------

#[test]
fn every_role_has_its_own_short_frame_with_the_rule_that_matters() {
    let frames: Vec<(Role, &[&str])> = vec![
        (Role::Builder, &["smallest change", "pinned", "longhaul-result"]),
        (Role::Reviewer, &["failing test", "concede"]),
        (Role::Judge, &["blind", "viewport", "selector"]),
        (Role::Navigator, &["steer"]),
        (Role::Planner, &["oracle", "fails today"]),
        (Role::Critic, &["failing check"]),
        (Role::Researcher, &["read only"]),
    ];
    for (role, needles) in frames {
        let f = role_frame(role).to_lowercase();
        for n in needles {
            assert!(f.contains(n), "{role:?} frame should mention {n:?}: {f}");
        }
        assert!(f.len() < 900, "{role:?} frame is short");
    }
}

#[test]
fn frames_differ_by_role_and_do_not_change_between_obligations() {
    let (me, v) = build_view();
    let mut other = ob("O9");
    other.title = "Something else".to_string();
    let a = compile(&me, &v, &[], Role::Builder, &project());
    let b = compile(&other, &v, &[], Role::Builder, &project());
    assert_eq!(layer(&a, "role"), layer(&b, "role"));
    assert_eq!(layer(&a, "project"), layer(&b, "project"));
    let r = compile(&me, &v, &[], Role::Reviewer, &project());
    assert_ne!(layer(&a, "role"), layer(&r, "role"));
    assert!(layer(&a, "role").contains(role_frame(Role::Builder)));
}

// ---------------------------------------------------------------------------------------------
// layer 2: the project frame
// ---------------------------------------------------------------------------------------------

#[test]
fn the_project_frame_carries_charter_repo_map_and_style_rules() {
    let (me, v) = build_view();
    let c = compile(&me, &v, &[], Role::Builder, &project());
    let p = layer(&c, "project");
    assert!(p.contains("Build a small shop. Keep it boring and correct."));
    assert!(p.contains("src/checkout.rs"));
    assert!(p.contains("No dashes in UI copy"));
    assert!(p.contains("Sentence case"));
}

#[test]
fn an_empty_project_frame_still_compiles() {
    let (me, v) = build_view();
    let c = compile(&me, &v, &[], Role::Builder, &ProjectFrame::default());
    assert_eq!(c.layers.len(), 8);
}

// ---------------------------------------------------------------------------------------------
// layer 3: the goal chain
// ---------------------------------------------------------------------------------------------

#[test]
fn the_goal_chain_runs_from_the_run_goal_through_the_root_to_this_obligation() {
    let (me, v) = build_view();
    let c = compile(&me, &v, &[], Role::Builder, &project());
    let g = layer(&c, "goal");
    let goal = g.find("Ship the demo shop checkout").expect("run goal");
    let root = g.find("Title of O1").expect("root title");
    let this = g.find("Checkout form").expect("this title");
    assert!(goal < root && root < this, "{g}");
    assert!(g.contains("Spec of O1"));
    assert!(g.contains("The checkout form submits and shows a receipt."));
    // the sibling is not part of the chain
    assert!(!g.contains("Cart totals"));
}

#[test]
fn a_parent_loop_in_the_view_does_not_hang_the_compiler() {
    let mut a = with_parent(ob("A"), "B");
    a.title = "A".to_string();
    let b = with_parent(ob("B"), "A");
    let v = view(vec![a.clone(), b]);
    let c = compile(&a, &v, &[], Role::Builder, &project());
    assert_eq!(c.layers.len(), 8);
}

#[test]
fn an_obligation_missing_from_the_view_still_compiles() {
    let v = view(vec![]);
    let me = with_parent(ob("O7"), "O404");
    let c = compile(&me, &v, &[], Role::Builder, &project());
    assert!(layer(&c, "goal").contains("Title of O7"));
}

// ---------------------------------------------------------------------------------------------
// layer 4: dependency digests
// ---------------------------------------------------------------------------------------------

#[test]
fn a_dependency_digest_says_what_changed_and_which_check_passed() {
    let (me, mut v) = build_view();
    v.episodes.push(episode("E1", "O1a", Role::Builder, 1, Some(ExitClass::Clean), Some("Added totals with integer cents")));
    view_mut(&mut v, "O1a").last_episode = Some(Eid::new("E1"));
    let c = compile(&me, &v, &[], Role::Builder, &project());
    let d = layer(&c, "dependencies");
    assert!(d.contains("O1a"), "{d}");
    assert!(d.contains("Cart totals"));
    assert!(d.contains("1a2b3c4"), "short commit: {d}");
    assert!(d.contains("Added totals with integer cents"));
    assert!(d.contains("cargo test --test cart_totals"), "the check that passed: {d}");
}

#[test]
fn no_dependencies_says_so() {
    let (_, v) = build_view();
    let c = compile(&ob("O1"), &v, &[], Role::Builder, &project());
    assert!(layer(&c, "dependencies").contains("None"));
}

#[test]
fn an_unknown_dependency_is_named_not_dropped() {
    let (_, v) = build_view();
    let me = with_deps(ob("O5"), &["O404"]);
    let c = compile(&me, &v, &[], Role::Builder, &project());
    assert!(layer(&c, "dependencies").contains("O404"));
}

#[test]
fn a_provisional_dependency_is_marked_as_waiting_for_the_owner() {
    let (me, mut v) = build_view();
    view_mut(&mut v, "O1a").obligation.status = ObStatus::Provisional;
    let c = compile(&me, &v, &[], Role::Builder, &project());
    assert!(layer(&c, "dependencies").to_lowercase().contains("provisional"));
}

// ---------------------------------------------------------------------------------------------
// layer 5: attempt history
// ---------------------------------------------------------------------------------------------

#[test]
fn a_first_attempt_has_no_history() {
    let (me, v) = build_view();
    let c = compile(&me, &v, &[], Role::Builder, &project());
    assert!(layer(&c, "history").contains("No earlier attempts"));
}

#[test]
fn history_lists_the_last_three_finished_attempts_oldest_first() {
    let (me, mut v) = build_view();
    for (i, s) in ["first idea", "second idea", "third idea", "fourth idea"].iter().enumerate() {
        v.episodes.push(episode(&format!("E{i}"), "O1b", Role::Builder, i as u32 + 1, Some(ExitClass::Clean), Some(s)));
    }
    view_mut(&mut v, "O1b").attempts_used = 4;
    let c = compile(&me, &v, &[], Role::Builder, &project());
    let h = layer(&c, "history");
    assert!(!h.contains("first idea"), "only the last three: {h}");
    let p2 = h.find("second idea").unwrap();
    let p3 = h.find("third idea").unwrap();
    let p4 = h.find("fourth idea").unwrap();
    assert!(p2 < p3 && p3 < p4);
    assert!(h.contains("Do not repeat"));
}

#[test]
fn history_skips_infrastructure_failures_running_episodes_and_other_obligations() {
    let (me, mut v) = build_view();
    v.episodes.push(episode("E1", "O1b", Role::Builder, 1, Some(ExitClass::Auth), Some("login expired")));
    v.episodes.push(episode("E2", "O1b", Role::Builder, 2, Some(ExitClass::Limit { resets_at: None }), Some("usage limit")));
    v.episodes.push(episode("E3", "O1b", Role::Builder, 3, None, Some("still running")));
    v.episodes.push(episode("E4", "O1b", Role::Builder, 3, Some(ExitClass::Cancelled), Some("cancelled idea")));
    v.episodes.push(episode("E5", "O1a", Role::Builder, 1, Some(ExitClass::Clean), Some("other obligation idea")));
    let c = compile(&me, &v, &[], Role::Builder, &project());
    let h = layer(&c, "history");
    for s in ["login expired", "usage limit", "still running", "cancelled idea", "other obligation idea"] {
        assert!(!h.contains(s), "{s} must not be in the history: {h}");
    }
    assert!(h.contains("No earlier attempts"));
}

#[test]
fn history_says_how_a_timeout_and_a_violation_ended() {
    let (me, mut v) = build_view();
    v.episodes.push(episode("E1", "O1b", Role::Builder, 1, Some(ExitClass::Timeout), Some("tried a rewrite")));
    v.episodes.push(episode("E2", "O1b", Role::Builder, 2, Some(ExitClass::Violation { detail: "edited tests/cart.rs".to_string() }), Some("tried editing the test")));
    let h = layer(&compile(&me, &v, &[], Role::Builder, &project()), "history").to_lowercase();
    assert!(h.contains("ran out of time"), "{h}");
    assert!(h.contains("edited tests/cart.rs"), "{h}");
}

#[test]
fn identical_approaches_are_listed_once_with_a_count() {
    let (me, mut v) = build_view();
    for i in 0..3 {
        v.episodes.push(episode(&format!("E{i}"), "O1b", Role::Builder, i + 1, Some(ExitClass::Clean), Some("rounded in the view layer")));
    }
    let h = layer(&compile(&me, &v, &[], Role::Builder, &project()), "history").to_string();
    assert_eq!(h.matches("rounded in the view layer").count(), 1, "{h}");
    assert!(h.contains("3 times"), "{h}");
}

#[test]
fn the_latest_failure_output_is_shown_once_with_its_hash() {
    let (me, mut v) = build_view();
    v.episodes.push(episode("E1", "O1b", Role::Builder, 1, Some(ExitClass::Clean), Some("tried a")));
    view_mut(&mut v, "O1b").last_failure = Some("assertion failed: total == 1050\n  left: 1049".to_string());
    let c = compile(&me, &v, &[], Role::Builder, &project());
    let h = layer(&c, "history");
    assert_eq!(h.matches("assertion failed: total == 1050").count(), 1);
    assert!(h.contains(&failure_hash("assertion failed: total == 1050\n  left: 1049")[..8]));
}

#[test]
fn a_huge_failure_output_is_cut_in_the_middle_and_keeps_head_and_tail() {
    let (me, mut v) = build_view();
    let big = format!("HEAD-MARK {} TAIL-MARK", "x".repeat(50_000));
    view_mut(&mut v, "O1b").last_failure = Some(big);
    let c = compile(&me, &v, &[], Role::Builder, &project());
    let h = layer(&c, "history");
    assert!(h.len() < 4_000, "history is capped, got {}", h.len());
    assert!(h.contains("HEAD-MARK") && h.contains("TAIL-MARK"));
    assert!(h.contains("cut"));
}

#[test]
fn failure_hash_ignores_colour_timing_and_spacing_but_not_content() {
    let a = "\u{1b}[31mFAILED\u{1b}[0m test cart::totals in 0.31s\n  left: 1049";
    let b = "FAILED test cart::totals in 0.29s   left: 1049";
    let c = "FAILED test cart::totals in 0.29s   left: 1050";
    assert_eq!(failure_hash(a), failure_hash(b));
    assert_ne!(failure_hash(a), failure_hash(c));
    assert_eq!(failure_hash(a).len(), 64);
}

// ---------------------------------------------------------------------------------------------
// layer 6: notes for the next attempt
// ---------------------------------------------------------------------------------------------

#[test]
fn notes_for_next_are_capped_at_five_lines() {
    let (mut me, v) = build_view();
    me.notes_for_next = (1..=8).map(|i| format!("note-{i}")).collect();
    let c = compile(&me, &v, &[], Role::Builder, &project());
    let n = layer(&c, "notes");
    for i in 1..=5 {
        assert!(n.contains(&format!("note-{i}")), "{n}");
    }
    for i in 6..=8 {
        assert!(!n.contains(&format!("note-{i}")), "{n}");
    }
}

#[test]
fn a_note_with_newlines_counts_each_line_and_blank_lines_do_not_count() {
    let (mut me, v) = build_view();
    me.notes_for_next = vec!["a1\n\na2\na3".to_string(), "b1".to_string(), "b2".to_string(), "b3".to_string()];
    let n = layer(&compile(&me, &v, &[], Role::Builder, &project()), "notes").to_string();
    for s in ["a1", "a2", "a3", "b1", "b2"] {
        assert!(n.contains(s), "{s} in {n}");
    }
    assert!(!n.contains("b3"));
}

#[test]
fn no_notes_says_so() {
    let (me, v) = build_view();
    assert!(layer(&compile(&me, &v, &[], Role::Builder, &project()), "notes").contains("None"));
}

// ---------------------------------------------------------------------------------------------
// layer 5b: mail
// ---------------------------------------------------------------------------------------------

#[test]
fn mail_is_rendered_with_the_author_role_facts_and_unverified_claims() {
    let (me, v) = build_view();
    let mut m = mail_item("M1", "reviewer", MsgKind::Challenge, "The rounding fails for 10.005.");
    m.facts = vec!["tests/round.rs fails on the current checkout".to_string()];
    m.unverified = vec!["the bug is in format_money".to_string()];
    let c = compile(&me, &v, &[m], Role::Builder, &project());
    let t = layer(&c, "mail");
    assert!(t.contains("reviewer"));
    assert!(t.contains("The rounding fails for 10.005."));
    let facts = t.find("tests/round.rs fails").expect("fact");
    let unv = t.find("the bug is in format_money").expect("unverified");
    let fact_head = t.to_lowercase().find("checked").expect("a checked heading");
    let unv_head = t.to_lowercase().find("unverified").expect("an unverified heading");
    assert!(fact_head < facts && facts < unv_head && unv_head < unv, "{t}");
}

#[test]
fn no_mail_says_so() {
    let (me, v) = build_view();
    assert!(layer(&compile(&me, &v, &[], Role::Builder, &project()), "mail").contains("None"));
}

#[test]
fn mail_keeps_the_order_it_was_given_and_is_capped_at_about_fifteen_hundred_tokens() {
    let (me, v) = build_view();
    let mail: Vec<MailItem> = (0..40).map(|i| mail_item(&format!("M{i}"), "reviewer", MsgKind::Challenge, &format!("point-{i:02} {}", "y".repeat(400)))).collect();
    let c = compile(&me, &v, &mail, Role::Builder, &project());
    let m = layer(&c, "mail");
    assert!(m.len() <= 6_500, "mail layer is capped, got {}", m.len());
    assert!(m.contains("point-00"), "newest (first given) survives");
    assert!(!m.contains("point-39"), "the oldest is cut");
    let p0 = m.find("point-00").unwrap();
    let p1 = m.find("point-01").unwrap();
    assert!(p0 < p1);
}

#[test]
fn mail_never_names_a_model_or_a_family() {
    // The closure adds no model names of its own. (Authors arrive as roles from deliverable_mail.)
    let (me, mut v) = build_view();
    v.episodes.push(episode("E1", "O1b", Role::Builder, 1, Some(ExitClass::Clean), Some("tried a")));
    let t = compile(&me, &v, &[mail_item("M1", "reviewer", MsgKind::Challenge, "x")], Role::Builder, &project()).text.to_lowercase();
    for banned in ["sonnet", "opus", "haiku", "gpt-5", "codex", "claude"] {
        assert!(!t.contains(banned), "{banned} leaked into the closure");
    }
}

// ---------------------------------------------------------------------------------------------
// layer 7: the ask
// ---------------------------------------------------------------------------------------------

#[test]
fn the_ask_has_the_spec_the_exact_command_and_the_pinned_files() {
    let (mut me, mut v) = build_view();
    pin(&mut me, "tests/checkout_form.rs");
    pin(&mut me, "tests/fixtures/cart.json");
    view_mut(&mut v, "O1b").obligation = me.clone();
    let c = compile(&me, &v, &[], Role::Builder, &project());
    let a = layer(&c, "ask");
    assert!(a.contains("The checkout form submits and shows a receipt."));
    assert!(a.contains("`cargo test --test checkout_form`"), "{a}");
    assert!(a.contains("tests/checkout_form.rs"));
    assert!(a.contains("tests/fixtures/cart.json"));
    assert!(a.to_lowercase().contains("do not touch") || a.to_lowercase().contains("must not"), "{a}");
}

#[test]
fn the_ask_lists_the_pinned_files_of_other_oracles_too_without_duplicates() {
    let (mut me, mut v) = build_view();
    pin(&mut me, "tests/shared.rs");
    view_mut(&mut v, "O1b").obligation = me.clone();
    pin(&mut view_mut(&mut v, "O1a").obligation, "tests/shared.rs");
    pin(&mut view_mut(&mut v, "O1a").obligation, "tests/cart_totals.rs");
    let a = layer(&compile(&me, &v, &[], Role::Builder, &project()), "ask").to_string();
    assert_eq!(a.matches("tests/shared.rs").count(), 1, "{a}");
    assert!(a.contains("tests/cart_totals.rs"));
}

#[test]
fn a_panel_rubric_oracle_is_described_with_its_viewports() {
    let (mut me, v) = build_view();
    me.oracle.kind = OracleKind::PanelRubric { rubric: "Hero is clear and uncluttered".to_string(), viewports: vec![390, 1440] };
    let a = layer(&compile(&me, &v, &[], Role::Builder, &project()), "ask").to_string();
    assert!(a.contains("Hero is clear and uncluttered"));
    assert!(a.contains("390") && a.contains("1440"));
}

#[test]
fn a_human_oracle_is_described_by_its_question() {
    let (mut me, v) = build_view();
    me.oracle.kind = OracleKind::Human { prompt: "Does this feel right?".to_string() };
    assert!(layer(&compile(&me, &v, &[], Role::Builder, &project()), "ask").contains("Does this feel right?"));
}

#[test]
fn held_out_oracles_never_reach_a_closure() {
    let (mut me, mut v) = build_view();
    // this obligation's own check is held out, and so is the dependency's
    me.oracle.held_out = true;
    me.oracle.kind = OracleKind::Command { cmd: "SECRET-OWN-COMMAND --all".to_string(), cwd: None, timeout_s: 9 };
    pin(&mut me, "tests/SECRET_OWN.rs");
    view_mut(&mut v, "O1b").obligation = me.clone();
    {
        let dep = view_mut(&mut v, "O1a");
        dep.obligation.oracle.held_out = true;
        dep.obligation.oracle.kind = OracleKind::Command { cmd: "SECRET-DEP-COMMAND".to_string(), cwd: None, timeout_s: 9 };
        pin(&mut dep.obligation, "tests/SECRET_DEP.rs");
    }
    // and an unrelated root with a held out check
    let mut other = ob("O9");
    other.oracle.held_out = true;
    other.oracle.kind = OracleKind::Command { cmd: "SECRET-OTHER".to_string(), cwd: None, timeout_s: 9 };
    pin(&mut other, "tests/SECRET_OTHER.rs");
    v.obligations.push(obview(other));
    for role in [Role::Builder, Role::Reviewer, Role::Judge, Role::Navigator, Role::Critic, Role::Planner, Role::Researcher] {
        let t = compile(&me, &v, &[], role, &project()).text;
        for secret in ["SECRET-OWN-COMMAND", "SECRET-DEP-COMMAND", "SECRET-OTHER", "SECRET_OWN", "SECRET_DEP", "SECRET_OTHER"] {
            assert!(!t.contains(secret), "{secret} leaked to {role:?}");
        }
    }
    let t = compile(&me, &v, &[], Role::Builder, &project()).text;
    assert!(t.to_lowercase().contains("held out"), "the builder is told a check exists and is held out");
}

#[test]
fn pins_are_listed_for_builders_only() {
    let (mut me, mut v) = build_view();
    pin(&mut me, "tests/checkout_form.rs");
    view_mut(&mut v, "O1b").obligation = me.clone();
    let for_reviewer = layer(&compile(&me, &v, &[], Role::Reviewer, &project()), "ask").to_string();
    assert!(!for_reviewer.contains("tests/checkout_form.rs"));
}

// ---------------------------------------------------------------------------------------------
// properties
// ---------------------------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Whatever the strings are (unicode, huge, control characters), compile does not panic, is deterministic and its layers tile the text.
    #[test]
    fn prop_compile_is_total_deterministic_and_tiled(
        title in "\\PC{0,200}", spec_text in "\\PC{0,300}", note in "\\PC{0,200}", failure in "\\PC{0,6000}",
        summary in "\\PC{0,200}", charter in "\\PC{0,300}", mail_text in "\\PC{0,500}", cmd in "\\PC{0,100}",
        role_ix in 0usize..7,
    ) {
        let roles = [Role::Planner, Role::Builder, Role::Reviewer, Role::Judge, Role::Navigator, Role::Critic, Role::Researcher];
        let (mut me, mut v) = build_view();
        me.title = title;
        me.spec = spec_text;
        me.notes_for_next = vec![note];
        me.oracle.kind = OracleKind::Command { cmd, cwd: None, timeout_s: 5 };
        view_mut(&mut v, "O1b").obligation = me.clone();
        view_mut(&mut v, "O1b").last_failure = Some(failure);
        v.episodes.push(episode("E1", "O1b", Role::Builder, 1, Some(ExitClass::Clean), Some(&summary)));
        let mut p = project();
        p.charter = charter;
        let mail = vec![mail_item("M1", "reviewer", MsgKind::Challenge, &mail_text)];
        let a = compile(&me, &v, &mail, roles[role_ix], &p);
        let b = compile(&me, &v, &mail, roles[role_ix], &p);
        prop_assert_eq!(&a, &b);
        let total: usize = a.layers.iter().map(|l| l.len).sum();
        prop_assert_eq!(total, a.text.len());
        prop_assert_eq!(a.layers.len(), 8);
        prop_assert!(a.text.len() < 60_000);
    }
}
