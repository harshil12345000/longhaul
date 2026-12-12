//! The planner's draft shape. The result schema names every field of a plan item, a plan in the
//! documented shape parses unaided, a malformed plan is a named error (never silently dropped), and a plan whose
//! check pins a file that a task changes is refused with that reason.

use longhaul_core::{OracleKind, Risk, Role, Tier};
use longhaul_provider::schema::{self, PlanError};
use serde_json::{Value, json};

fn required(v: &Value) -> Vec<String> {
    v["required"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default()
}

#[test]
fn the_planner_schema_names_every_field_of_a_plan_item() {
    let s = schema::planner_result_schema();
    let item = &s["properties"]["plan"]["items"];
    let req = required(item);
    for f in ["key", "title", "spec", "deps", "oracle", "pinned_paths", "changes"] {
        assert!(req.contains(&f.to_string()), "the plan item must require {f}: {req:?}");
        assert!(item["properties"].get(f).is_some(), "the plan item must describe {f}");
    }
    let oracle = &item["properties"]["oracle"];
    assert!(required(oracle).contains(&"cmd".to_string()), "a check needs its command: {oracle}");
    // The default schema every role gets still says which fields a plan item needs, in a few bytes.
    let lean = schema::episode_result_schema();
    let lean_req = required(&lean["properties"]["plan"]["items"]);
    for f in ["key", "title", "spec", "oracle", "pinned_paths", "changes"] {
        assert!(lean_req.contains(&f.to_string()), "{lean_req:?}");
    }
}

/// The shape the planner prompt documents, written the way a planner writes it (optional fields left out).
fn faithful() -> Value {
    json!({
        "summary": "two tasks",
        "plan": [
            { "key": "add", "title": "Write add", "spec": "add(2, 3) is 5", "deps": [],
              "oracle": { "cmd": "node checks/o1.js" }, "pinned_paths": ["checks/o1.js"], "changes": ["lib/add.js"] },
            { "key": "mul", "title": "Write mul", "spec": "mul(3, 4) is 12", "deps": ["add"],
              "oracle": { "type": "command", "cmd": "node checks/o2.js", "cwd": null, "timeout_s": 60 },
              "pinned_paths": ["checks/o2.js"], "changes": ["lib/mul.js"], "risk": "med", "weight": 2 }
        ]
    })
}

#[test]
fn a_plan_in_the_documented_shape_parses_unaided() {
    let r = schema::parse_result_value(faithful()).expect("an object");
    assert_eq!(r.plan_error, None);
    let plan = r.plan.expect("the plan parses");
    assert_eq!(plan.len(), 2);
    let add = &plan[0];
    assert_eq!(add.key, "add");
    assert_eq!(add.role, Role::Builder);
    assert_eq!(add.risk, Risk::Low);
    assert_eq!(add.tier, Tier::T0);
    assert!(!add.held_out);
    assert!(matches!(&add.oracle, OracleKind::Command { cmd, cwd: None, timeout_s } if cmd == "node checks/o1.js" && *timeout_s > 0));
    assert_eq!(plan[1].deps, vec!["add".to_string()]);
    assert_eq!(plan[1].risk, Risk::Med);
    assert!(matches!(&plan[1].oracle, OracleKind::Command { timeout_s: 60, .. }));
    // The same text through the fence, as Claude returns it.
    let text = format!("Here is the plan.\n```longhaul-result\n{}\n```\n", faithful());
    assert_eq!(schema::parse_last_fence(&text).and_then(|r| r.plan).map(|p| p.len()), Some(2));
}

#[test]
fn the_pilot_shape_is_a_named_error_not_a_silent_drop() {
    // P-pilot defect 2: the faithful prompt produced `desc` and a string oracle.
    let v = json!({ "summary": "s", "plan": [ { "key": "t1", "desc": "move the file", "oracle": "npm test" } ] });
    let r = schema::parse_result_value(v).expect("an object");
    assert!(r.plan.is_none(), "a malformed plan is not used");
    let e = r.plan_error.expect("a malformed plan is a named error");
    assert!(e.contains("t1") && e.contains("title"), "the error names the item and the missing field: {e}");

    let r = schema::parse_result_value(json!({ "summary": "s", "plan": "do it" })).unwrap();
    assert!(r.plan.is_none());
    assert!(r.plan_error.expect("named").contains("list"), "a plan that is not a list says so");

    let r = schema::parse_result_value(json!({ "summary": "s", "plan": [ { "key": "a", "title": "A", "spec": "s", "oracle": { "cmd": "" }, "pinned_paths": [], "changes": [] } ] })).unwrap();
    assert!(r.plan_error.expect("named").contains("command"), "an empty check command is named");

    let e = schema::parse_plan(&json!([{ "key": "a" }])).unwrap_err();
    assert!(matches!(e, PlanError::Item { index: 1, .. }), "{e:?}");

    // A role that returns no plan has no plan error.
    let r = schema::parse_result_value(json!({ "summary": "built" })).unwrap();
    assert_eq!((r.plan, r.plan_error), (None, None));
}

#[test]
fn a_check_that_pins_a_file_a_task_changes_refuses_the_plan() {
    // P-pilot defect 3: the planner pinned files the work must change.
    let mut v = faithful();
    v["plan"][1]["changes"] = json!(["lib/mul.js", "./checks/o1.js"]);
    let r = schema::parse_result_value(v).unwrap();
    assert!(r.plan.is_none(), "such a plan is refused");
    let e = r.plan_error.expect("with a reason");
    assert!(e.contains("checks/o1.js") && e.contains("add") && e.contains("mul"), "names the pin, the check and the task: {e}");
    assert!(e.contains("only files that already exist and that no task changes"), "states the rule: {e}");

    // A task pinning the very file it changes is refused the same way.
    let mut v = faithful();
    v["plan"][0]["pinned_paths"] = json!(["lib/add.js"]);
    let e = schema::parse_result_value(v).unwrap().plan_error.expect("refused");
    assert!(e.contains("lib/add.js"), "{e}");
}
