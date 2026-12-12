//! P3.2: the scripted mock provider and the Codex adapter (documented-shape fixtures, fake `codex`).

mod common;

use std::path::Path;
use std::time::Duration;

use common::*;
use longhaul_core::{
    EpisodeResult, ExitClass, Handoff, Oid, ProviderKind, QuotaSample, QuotaSource, Role, Usage,
};
use longhaul_provider::codex::{SchemaFiles, codex_args, codex_stdin};
use longhaul_provider::{
    CodexCfg, CodexProvider, EpisodeOutcome, EpisodeRequest, MockOutcome, MockProvider, Provider,
    Script, null_sink, schema,
};
use serde_json::json;

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

// ================================================================ mock

fn mock_req(cwd: &Path, oid: &str, role: Role) -> EpisodeRequest {
    let mut r = req(cwd, ProviderKind::Mock, "mock");
    r.oid = Oid::new(oid);
    r.role = role;
    r
}

#[tokio::test]
async fn mock_rules_by_oid_and_attempt_then_role() {
    let dir = tempfile::tempdir().unwrap();
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::exit(ExitClass::Network))
        .on_attempt("O1", 2, MockOutcome::clean("second try"))
        .on_role(Role::Reviewer, MockOutcome::clean("looks fine"));
    let p = MockProvider::new(script);
    let a = p
        .run(mock_req(dir.path(), "O1", Role::Builder), null_sink())
        .await;
    let b = p
        .run(mock_req(dir.path(), "O1", Role::Builder), null_sink())
        .await;
    let c = p
        .run(mock_req(dir.path(), "O2", Role::Reviewer), null_sink())
        .await;
    let d = p
        .run(mock_req(dir.path(), "O1", Role::Builder), null_sink())
        .await;
    assert_eq!(a.exit, ExitClass::Network);
    assert!(a.result.is_none());
    assert_eq!(b.exit, ExitClass::Clean);
    assert_eq!(b.result.unwrap().summary, "second try");
    assert_eq!(c.result.unwrap().summary, "looks fine");
    assert!(
        matches!(&d.exit, ExitClass::CliCrash { detail } if detail.contains("O1 attempt 3")),
        "{:?}",
        d.exit
    );
    let seen = p.requests();
    assert_eq!(seen.len(), 4);
    assert_eq!(seen[2].oid, Oid::new("O2"));
    assert_eq!(seen[2].role, Role::Reviewer);
    assert_eq!(p.kind(), ProviderKind::Mock);
    assert_eq!(p.version().await.as_deref(), Some("mock"));
}

#[tokio::test]
async fn mock_writes_real_files_and_reports_everything() {
    let dir = tempfile::tempdir().unwrap();
    let result = EpisodeResult {
        summary: "built".into(),
        handoff: Some(Handoff {
            done: s(&["a"]),
            not_done: vec![],
            next_step: "test".into(),
            risks: vec![],
            refs: vec![],
        }),
        notes_for_next: s(&["note"]),
        ..EpisodeResult::default()
    };
    let usage = Usage {
        input_tokens: 10,
        output_tokens: 20,
        cache_read_tokens: 3,
        cache_creation_tokens: 4,
        cost_usd: Some(0.01),
    };
    let quota = QuotaSample {
        provider: ProviderKind::Claude,
        window: "five_hour".into(),
        utilization: Some(0.4),
        resets_at: Some(1),
        status: "allowed".into(),
        source: QuotaSource::Observed,
        at: 0,
    };
    let outcome = MockOutcome::clean("built")
        .with_result(result.clone())
        .with_file("src/new.rs", "pub fn f() {}\n")
        .with_file("hello.txt", "pong")
        .with_usage(usage.clone())
        .with_quota(quota.clone())
        .with_session("S1")
        .with_progress("Write src/new.rs");
    let p = MockProvider::new(Script::new().otherwise(outcome));
    let (sink, seen) = collector();
    let out = p.run(mock_req(dir.path(), "O9", Role::Builder), sink).await;
    assert_eq!(out.exit, ExitClass::Clean);
    assert_eq!(out.result, Some(result));
    assert_eq!(out.usage, usage);
    assert_eq!(out.quota, vec![quota]);
    assert_eq!(out.session_id.as_deref(), Some("S1"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("src/new.rs")).unwrap(),
        "pub fn f() {}\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("hello.txt")).unwrap(),
        "pong"
    );
    assert_eq!(labels(&seen), ["Write src/new.rs"]);
}

#[tokio::test]
async fn mock_returns_any_exit_class() {
    let dir = tempfile::tempdir().unwrap();
    let classes = [
        ExitClass::Clean,
        ExitClass::Auth,
        ExitClass::Network,
        ExitClass::Limit { resets_at: Some(5) },
        ExitClass::CliCrash {
            detail: "boom".into(),
        },
        ExitClass::Timeout,
        ExitClass::Violation {
            detail: "pinned".into(),
        },
        ExitClass::Cancelled,
    ];
    let mut script = Script::new();
    for (i, c) in classes.iter().enumerate() {
        script = script.on_oid(format!("O{i}").as_str(), MockOutcome::exit(c.clone()));
    }
    let p = MockProvider::new(script);
    for (i, c) in classes.iter().enumerate() {
        let out = p
            .run(
                mock_req(dir.path(), &format!("O{i}"), Role::Builder),
                null_sink(),
            )
            .await;
        assert_eq!(&out.exit, c);
    }
}

#[tokio::test(start_paused = true)]
async fn mock_sleep_is_virtual() {
    let dir = tempfile::tempdir().unwrap();
    let p = MockProvider::new(
        Script::new().otherwise(MockOutcome::clean("slow").with_sleep(Duration::from_secs(3600))),
    );
    let t0 = tokio::time::Instant::now();
    let wall = std::time::Instant::now();
    let out = p
        .run(mock_req(dir.path(), "O1", Role::Builder), null_sink())
        .await;
    assert_eq!(out.exit, ExitClass::Clean);
    assert!(t0.elapsed() >= Duration::from_secs(3600));
    assert!(wall.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn mock_refuses_paths_outside_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    for bad in ["../escape.txt", "C:/abs.txt", "/abs.txt"] {
        let p = MockProvider::new(
            Script::new().otherwise(MockOutcome::clean("x").with_file(bad, "no")),
        );
        let out = p
            .run(mock_req(dir.path(), "O1", Role::Builder), null_sink())
            .await;
        assert!(
            matches!(out.exit, ExitClass::CliCrash { .. }),
            "{bad}: {:?}",
            out.exit
        );
    }
    assert!(!dir.path().parent().unwrap().join("escape.txt").exists());
}

// ================================================================ codex

fn codex_req(cwd: &Path) -> EpisodeRequest {
    req(cwd, ProviderKind::Codex, "gpt-5.5-codex")
}

fn codex() -> CodexProvider {
    CodexProvider::new(CodexCfg {
        path: node(),
        prefix_args: fake_prefix(),
        ..CodexCfg::default()
    })
}

async fn run_codex(r: EpisodeRequest) -> EpisodeOutcome {
    codex().run(r, null_sink()).await
}

#[test]
fn codex_args_builder_and_reviewer() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().to_string_lossy().into_owned();
    let r = codex_req(dir.path());
    assert_eq!(
        codex_args(&r, None).unwrap(),
        s(&[
            "exec",
            "--json",
            "-s",
            "workspace-write",
            "-C",
            &cwd,
            "--skip-git-repo-check",
            "--ephemeral",
            "-m",
            "gpt-5.5-codex",
            "-c",
            "model_reasoning_effort=low",
            "-"
        ])
    );
    let mut ro = codex_req(dir.path());
    ro.read_only = true;
    ro.role = Role::Reviewer;
    let a = codex_args(&ro, None).unwrap();
    assert_eq!(a[2..4], s(&["-s", "read-only"]));
}

#[test]
fn codex_args_schema_resume_and_safety() {
    let dir = tempfile::tempdir().unwrap();
    let schema_p = dir.path().join("schema.json");
    let out_p = dir.path().join("last.txt");
    let mut r = codex_req(dir.path());
    r.session = Some("thread-7".into());
    r.resume = true;
    let files = SchemaFiles {
        schema: &schema_p,
        last_message: &out_p,
    };
    let a = codex_args(&r, Some(files)).unwrap();
    assert!(
        !a.iter().any(|x| x == "--ephemeral"),
        "a kept session is not ephemeral"
    );
    let i = a.iter().position(|x| x == "--output-schema").unwrap();
    assert_eq!(a[i + 1], schema_p.to_string_lossy());
    assert_eq!(a[i + 2], "-o");
    assert_eq!(a[a.len() - 3..], s(&["resume", "thread-7", "-"]));
    assert!(
        a.iter().position(|x| x == "-C").unwrap() < a.iter().position(|x| x == "resume").unwrap()
    );
    for read_only in [false, true] {
        let mut r = codex_req(dir.path());
        r.read_only = read_only;
        for arg in codex_args(&r, Some(files)).unwrap() {
            assert!(
                !arg.contains("danger") && !arg.contains("bypass") && arg != "--approve-for-me",
                "{arg}"
            );
        }
    }
    let mut bad = codex_req(dir.path());
    bad.model.model = "--dangerously-bypass-approvals-and-sandbox".into();
    assert!(codex_args(&bad, None).is_err());
}

#[test]
fn codex_stdin_appends_system_and_instruction() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = codex_req(dir.path());
    r.system_append = Some("Be brief.".into());
    r.result_schema = Some(schema::episode_result_schema());
    let with_file = codex_stdin(&r, true);
    assert_eq!(with_file, "Say pong.\n\nBe brief.");
    let without = codex_stdin(&r, false);
    assert!(without.contains("```longhaul-result"));
}

#[tokio::test]
async fn codex_fixture_parses_to_clean() {
    let dir = tempfile::tempdir().unwrap();
    let (sink, seen) = collector();
    let args_out = dir.path().join("args.json");
    let mut r = codex_req(dir.path());
    let fx = fixture("codex/builder-ok.jsonl")
        .to_string_lossy()
        .into_owned();
    r.env = env(&[
        ("FAKE_FIXTURE", &fx),
        ("FAKE_ARGS_OUT", &args_out.to_string_lossy()),
    ]);
    let expected = codex_args(&r, None).unwrap();
    let out = codex().run(r, sink).await;
    assert_eq!(out.exit, ExitClass::Clean);
    assert_eq!(
        out.session_id.as_deref(),
        Some("00000000-0000-4000-8000-0000000000c1")
    );
    assert_eq!(out.final_text, "Created hello.txt containing pong.");
    assert_eq!(out.usage.input_tokens, 24763 - 24448);
    assert_eq!(out.usage.cache_read_tokens, 24448);
    assert_eq!(out.usage.output_tokens, 122);
    assert_eq!(out.usage.cost_usd, None);
    let l = labels(&seen);
    assert_eq!(
        l,
        [
            "Session started",
            "Run powershell -Command Get-ChildItem",
            "Create hello.txt"
        ]
    );
    let got: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(&args_out).unwrap()).unwrap();
    assert_eq!(got, expected);
}

#[tokio::test]
async fn codex_usage_limit_is_limit() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = codex_req(dir.path());
    let fx = fixture("codex/usage-limit.jsonl")
        .to_string_lossy()
        .into_owned();
    r.env = env(&[("FAKE_FIXTURE", &fx), ("FAKE_EXIT", "1")]);
    let out = run_codex(r).await;
    assert!(
        matches!(out.exit, ExitClass::Limit { .. }),
        "{:?}",
        out.exit
    );
    assert!(out.result.is_none());
}

#[tokio::test]
async fn codex_auth_and_network_failures() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        (
            json!({"type":"error","message":"unexpected status 401 Unauthorized"}),
            ExitClass::Auth,
        ),
        (
            json!({"type":"turn.failed","error":{"message":"stream disconnected before completion: error sending request"}}),
            ExitClass::Network,
        ),
    ];
    for (i, (line, want)) in cases.into_iter().enumerate() {
        let f = write_jsonl(
            dir.path(),
            &format!("c{i}.jsonl"),
            &[json!({"type":"thread.started","thread_id":"t"}), line],
        );
        let mut r = codex_req(dir.path());
        let fs = f.to_string_lossy().into_owned();
        r.env = env(&[("FAKE_FIXTURE", &fs), ("FAKE_EXIT", "1")]);
        assert_eq!(run_codex(r).await.exit, want);
    }
}

#[tokio::test]
async fn codex_transient_error_then_success_is_clean() {
    let dir = tempfile::tempdir().unwrap();
    let f = write_jsonl(
        dir.path(),
        "r.jsonl",
        &[
            json!({"type":"thread.started","thread_id":"t"}),
            json!({"type":"error","message":"Reconnecting... 1/5"}),
            json!({"type":"item.completed","item":{"id":"i","type":"agent_message","text":"pong"}}),
            json!({"type":"turn.completed","usage":{"input_tokens":5,"cached_input_tokens":0,"output_tokens":1}}),
        ],
    );
    let mut r = codex_req(dir.path());
    let fs = f.to_string_lossy().into_owned();
    r.env = env(&[("FAKE_FIXTURE", &fs)]);
    let out = run_codex(r).await;
    assert_eq!(out.exit, ExitClass::Clean);
    assert_eq!(out.final_text, "pong");
}

#[tokio::test]
async fn codex_no_turn_is_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = codex_req(dir.path());
    r.env = env(&[
        ("FAKE_EXIT", "2"),
        ("FAKE_STDERR", "error: unexpected argument\n"),
    ]);
    assert!(matches!(
        run_codex(r).await.exit,
        ExitClass::CliCrash { .. }
    ));
}

#[tokio::test]
async fn codex_structured_result_from_output_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = codex_req(dir.path());
    r.result_schema = Some(schema::episode_result_schema());
    let fx = fixture("codex/builder-ok.jsonl")
        .to_string_lossy()
        .into_owned();
    let body = r#"{"summary":"made hello.txt","notes_for_next":["done"]}"#;
    r.env = env(&[("FAKE_FIXTURE", &fx), ("FAKE_O_CONTENT", body)]);
    let out = run_codex(r).await;
    assert_eq!(out.exit, ExitClass::Clean);
    let res = out.result.expect("result from -o file");
    assert_eq!(res.summary, "made hello.txt");
    assert_eq!(res.notes_for_next, ["done"]);
    assert_eq!(out.final_text, body);
}

#[tokio::test]
async fn codex_version_uses_the_cli() {
    assert_eq!(codex().version().await.as_deref(), Some("9.9.9 (Fake CLI)"));
}
