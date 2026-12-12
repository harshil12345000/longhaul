//! Helpers shared by the provider integration tests. No network, no real model.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use longhaul_core::{Effort, Eid, ModelSpec, Oid, ProviderKind, Role};
use longhaul_provider::process::resolve_program;
use longhaul_provider::{EpisodeRequest, ProgressEvent, ProgressSink};

pub fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

/// `node`, which runs the fake CLI. The tests need it; fail loudly when it is missing.
pub fn node() -> PathBuf {
    let p = resolve_program(Path::new("node"));
    assert!(
        p.is_absolute(),
        "node is required on PATH to run the fake CLI"
    );
    p
}

pub fn fake_prefix() -> Vec<String> {
    vec![fixture("fake/fake-cli.js").to_string_lossy().into_owned()]
}

pub fn req(cwd: &Path, provider: ProviderKind, model: &str) -> EpisodeRequest {
    EpisodeRequest {
        eid: Eid::new("E1"),
        oid: Oid::new("O1"),
        role: Role::Builder,
        model: ModelSpec {
            provider,
            model: model.into(),
            effort: Some(Effort::Low),
        },
        cwd: cwd.to_path_buf(),
        prompt: "Say pong.".into(),
        system_append: None,
        allowed_tools: vec!["Read".into(), "Write".into()],
        read_only: false,
        session: None,
        resume: false,
        result_schema: None,
        lease: Duration::from_secs(60),
        env: Vec::new(),
        add_dirs: Vec::new(),
        max_budget_usd: None,
    }
}

pub fn collector() -> (ProgressSink, Arc<Mutex<Vec<ProgressEvent>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    let sink: ProgressSink = Arc::new(move |e| s2.lock().unwrap().push(e));
    (sink, seen)
}

pub fn labels(seen: &Arc<Mutex<Vec<ProgressEvent>>>) -> Vec<String> {
    seen.lock()
        .unwrap()
        .iter()
        .map(|e| e.label.clone())
        .collect()
}

/// Write JSON lines to `dir/name` and return the path.
pub fn write_jsonl(dir: &Path, name: &str, lines: &[serde_json::Value]) -> PathBuf {
    let p = dir.join(name);
    let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(&p, body).unwrap();
    p
}

pub fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[cfg(windows)]
pub fn pid_alive(pid: u32) -> bool {
    let out = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .expect("tasklist");
    String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
}

#[cfg(not(windows))]
pub fn pid_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Poll until the pid is gone, up to 10 s. Process exit after a job kill takes a few ms.
pub fn wait_dead(pid: u32) -> bool {
    for _ in 0..100 {
        if !pid_alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Read the pids the fake wrote, waiting up to 20 s for the file.
pub async fn read_pids(path: &Path) -> Vec<u32> {
    for _ in 0..200 {
        if let Ok(t) = std::fs::read_to_string(path) {
            let pids: Vec<u32> = t
                .split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            if !pids.is_empty() {
                return pids;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the fake never wrote its pid file");
}
