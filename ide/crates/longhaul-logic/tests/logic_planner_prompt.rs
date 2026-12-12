//! The planner prompt states the full draft shape and the pin rule. P-pilot: without a paragraph
//! describing the draft shape the planner scored 0, and "pin the files it reads" made planners pin files still to be
//! written or files the work must change.

mod common;

use common::*;
use longhaul_core::*;
use longhaul_logic::compile;

fn planner_prompt() -> String {
    let mut plan = ob("PLAN");
    plan.role = Role::Planner;
    plan.title = "Draft the plan".into();
    plan.spec = "Goal: make the shop do maths".into();
    let v = view(vec![]);
    compile(&plan, &v, &[], Role::Planner, &project()).text
}

#[test]
fn the_planner_prompt_states_every_field_of_a_plan_item() {
    let text = planner_prompt();
    for f in ["\"key\"", "\"title\"", "\"spec\"", "\"deps\"", "\"oracle\"", "\"cmd\"", "\"pinned_paths\"", "\"changes\""] {
        assert!(text.contains(f), "the planner prompt must name {f}:\n{text}");
    }
    assert!(text.contains("\"plan\""), "it says where the plan goes");
}

#[test]
fn the_planner_prompt_states_the_pin_rule() {
    let text = planner_prompt();
    assert!(text.contains("only files that already exist and that no task changes"), "{text}");
    assert!(text.contains("never pin a file a task creates, edits, moves or deletes"), "{text}");
    assert!(text.contains("refused"), "it says what happens to a plan that breaks the rule: {text}");
}

#[test]
fn other_roles_do_not_pay_for_the_plan_format() {
    let o = ob("O1");
    let v = view(vec![o.clone()]);
    let text = compile(&o, &v, &[], Role::Builder, &project()).text;
    assert!(!text.contains("\"pinned_paths\""), "a builder's prompt has no plan format");
}
