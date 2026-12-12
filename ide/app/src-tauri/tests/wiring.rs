//! Wiring oracle.
//! Fails until every command the frontend calls is registered, the capability grants only the main
//! window, and the content security policy is set.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

fn app_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn invoked_commands() -> BTreeSet<String> {
    let api = fs::read_to_string(app_dir().join("src/lib/ipc/api.ts")).expect("read api.ts");
    let mut out = BTreeSet::new();
    // call<...>("name", ...) and call("name", ...)
    let bytes = api.as_bytes();
    let mut i = 0;
    while let Some(pos) = api[i..].find("call<").or_else(|| api[i..].find("call(")) {
        let start = i + pos;
        if let Some(q) = api[start..].find('"') {
            let from = start + q + 1;
            if let Some(end) = api[from..].find('"') {
                let name = &api[from..from + end];
                if name.chars().all(|c| c.is_ascii_lowercase() || c == '_') && !name.is_empty() {
                    out.insert(name.to_string());
                }
                i = from + end;
                continue;
            }
        }
        i = start + 5;
        if i >= bytes.len() {
            break;
        }
    }
    out
}

#[test]
fn every_frontend_command_is_registered_in_generate_handler() {
    let lib = fs::read_to_string(app_dir().join("src-tauri/src/lib.rs")).expect("read lib.rs");
    let handler = lib
        .split("generate_handler!")
        .nth(1)
        .expect("lib.rs must call tauri::generate_handler!");
    let block: String = handler.chars().take_while(|c| *c != ';').collect();
    let cmds = invoked_commands();
    assert!(cmds.len() >= 40, "expected at least 40 commands in api.ts, found {}", cmds.len());
    let missing: Vec<_> = cmds.iter().filter(|c| !block.contains(c.as_str())).collect();
    assert!(missing.is_empty(), "commands called by the frontend but not registered: {missing:?}");
}

#[test]
fn capability_grants_only_the_main_window() {
    let dir = app_dir().join("src-tauri/capabilities");
    let mut found = false;
    for entry in fs::read_dir(dir).expect("capabilities dir") {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let windows: Vec<String> = v["windows"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default();
        assert!(windows.iter().all(|w| w == "main"), "capability {path:?} grants windows {windows:?}");
        assert!(v.get("remote").is_none(), "capability {path:?} must not grant remote urls");
        found = true;
    }
    assert!(found, "no capability file found");
}

#[test]
fn content_security_policy_is_set() {
    let conf: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(app_dir().join("src-tauri/tauri.conf.json")).unwrap()).unwrap();
    assert!(!conf["app"]["security"]["csp"].is_null(), "csp must not be null");
}
