//! P3.3: live smoke tests. The ONLY place a real model is called. Both are `#[ignore]`d and run by
//! name. Lean flags, the cheapest model, effort low, a 0.05 dollar cap, a fresh scratch folder.
//! A missing CLI fails the test loudly (the check requires "1 passed").

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::req;
use longhaul_core::{Effort, ExitClass, ProviderKind, Role};
use longhaul_provider::{
    ClaudeProvider, CodexProvider, EpisodeRequest, ProgressSink, Provider, schema,
};
use serde_json::json;

/// The scratch root: `LONGHAUL_E2E_SCRATCH` when set, otherwise `longhaul-e2e` in the system temp folder.
fn scratch_root() -> PathBuf {
    std::env::var_os("LONGHAUL_E2E_SCRATCH")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("longhaul-e2e"))
}

fn fresh_folder(prefix: &str) -> PathBuf {
    let dir = scratch_root().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("create the scratch folder");
    dir
}

fn printing_sink() -> ProgressSink {
    Arc::new(|e| {
        println!(
            "progress: {}{}",
            e.label,
            e.detail.map(|d| format!(" ({d})")).unwrap_or_default()
        )
    })
}

fn builder_request(cwd: &Path, provider: ProviderKind, model: &str) -> EpisodeRequest {
    let mut r = req(cwd, provider, model);
    r.role = Role::Builder;
    r.model.effort = Some(Effort::Low);
    r.prompt = format!(
        "Create a file named hello.txt in the folder {} containing exactly the word pong and nothing else. \
         Use the Write tool once, then stop.",
        cwd.display()
    );
    r.allowed_tools = vec!["Write".into(), "Read".into()];
    r.result_schema = Some(schema::episode_result_schema());
    r.lease = Duration::from_secs(240);
    r.max_budget_usd = Some(0.05);
    r
}

#[tokio::test]
#[ignore = "calls a real model; run by name"]
async fn live_haiku_builder_episode() {
    let p = ClaudeProvider::default();
    let version = p.version().await.unwrap_or_else(|| {
        panic!("the claude CLI was not found on PATH; this live test cannot run without it")
    });
    let cwd = fresh_folder("haiku");
    let r = builder_request(&cwd, ProviderKind::Claude, "haiku");
    let started = Instant::now();
    let out = p.run(r, printing_sink()).await;
    let secs = started.elapsed().as_secs_f64();
    let u = &out.usage;
    println!(
        "claude {version}: exit {:?}, {secs:.1} s, input {} output {} cache read {} cache creation {} tokens, cost {:?} USD, session {:?}, result parsed {}",
        out.exit,
        u.input_tokens,
        u.output_tokens,
        u.cache_read_tokens,
        u.cache_creation_tokens,
        u.cost_usd,
        out.session_id,
        out.result.is_some()
    );
    let report = json!({
        "test": "live_haiku_builder_episode",
        "claude_version": version,
        "model": "haiku",
        "effort": "low",
        "exit": out.exit,
        "seconds": (secs * 10.0).round() / 10.0,
        "input_tokens": u.input_tokens,
        "output_tokens": u.output_tokens,
        "cache_read_tokens": u.cache_read_tokens,
        "cache_creation_tokens": u.cache_creation_tokens,
        "cost_usd": u.cost_usd,
        "session_id": out.session_id,
        "result_parsed": out.result.is_some(),
        "quota_samples": out.quota.len(),
    });
    let report_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reports/live-episode.json");
    std::fs::write(&report_path, serde_json::to_string_pretty(&report).unwrap())
        .expect("write the report");

    assert_eq!(out.exit, ExitClass::Clean, "final text: {}", out.final_text);
    let hello = std::fs::read_to_string(cwd.join("hello.txt")).expect("hello.txt was created");
    assert!(hello.contains("pong"), "hello.txt holds {hello:?}");
    assert!(u.output_tokens > 0, "usage was recorded");
    assert!(
        u.input_tokens + u.cache_read_tokens + u.cache_creation_tokens > 0,
        "usage was recorded"
    );
    let cost = u.cost_usd.expect("cost was recorded");
    assert!(cost > 0.0 && cost <= 0.05, "cost {cost} within the cap");
}

#[tokio::test]
#[ignore = "calls a real model through codex; run by name"]
async fn live_codex_episode() {
    let p = CodexProvider::default();
    let version = p
        .version()
        .await
        .unwrap_or_else(|| panic!("the codex CLI was not found on PATH"));
    let cwd = fresh_folder("codex");
    let mut r = builder_request(&cwd, ProviderKind::Codex, "gpt-5.5-codex-mini");
    // Codex has no Write tool name; it edits through its own sandbox (workspace-write).
    r.prompt = format!(
        "Create a file named hello.txt in the folder {} containing exactly the word pong and nothing else, then stop.",
        cwd.display()
    );
    r.result_schema = None;
    let out = p.run(r, printing_sink()).await;
    println!(
        "codex {version}: exit {:?}, usage {:?}, session {:?}",
        out.exit, out.usage, out.session_id
    );
    assert_eq!(out.exit, ExitClass::Clean, "final text: {}", out.final_text);
    let hello = std::fs::read_to_string(cwd.join("hello.txt")).expect("hello.txt was created");
    assert!(hello.contains("pong"));
    assert!(out.usage.output_tokens > 0);
}
