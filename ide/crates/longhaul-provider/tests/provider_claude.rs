//! P3.1: the Claude adapter against the sanitized real captures and a fake `claude` (node script).

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::*;
use longhaul_core::{ExitClass, ProviderKind, QuotaSource, Role};
use longhaul_provider::claude::{ClaudeStream, claude_args, stdin_text};
use longhaul_provider::{
    ArgError, ClaudeCfg, ClaudeProvider, EpisodeOutcome, EpisodeRequest, Provider, null_sink,
    run_cancellable, schema,
};
use serde_json::json;

fn provider() -> ClaudeProvider {
    ClaudeProvider::new(ClaudeCfg {
        path: node(),
        prefix_args: fake_prefix(),
        ..ClaudeCfg::default()
    })
}

fn claude_req(cwd: &Path) -> EpisodeRequest {
    req(cwd, ProviderKind::Claude, "haiku")
}

async fn run_fixture(fixture_path: &Path, extra: &[(&str, &str)]) -> EpisodeOutcome {
    let dir = tempfile::tempdir().unwrap();
    let mut r = claude_req(dir.path());
    let f = fixture_path.to_string_lossy().into_owned();
    let mut pairs = vec![("FAKE_FIXTURE", f.as_str())];
    pairs.extend_from_slice(extra);
    r.env = env(&pairs);
    provider().run(r, null_sink()).await
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

const DANGEROUS: [&str; 4] = [
    "dangerously",
    "bypassPermissions",
    "--bare",
    "danger-full-access",
];

// ---------------------------------------------------------------- arguments

#[test]
fn lean_args_exact_set() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = claude_req(dir.path());
    r.allowed_tools = s(&["Read", "Write", "Bash(cargo test*)"]);
    r.max_budget_usd = Some(0.05);
    let args = claude_args(&r, false).unwrap();
    assert_eq!(
        args,
        s(&[
            "-p",
            "--input-format",
            "text",
            "--output-format",
            "stream-json",
            "--verbose",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--setting-sources",
            "project",
            "--permission-mode",
            "dontAsk",
            "--no-session-persistence",
            "--model",
            "haiku",
            "--effort",
            "low",
            "--tools",
            "Read,Write,Bash",
            "--allowedTools",
            "Read",
            "Write",
            "Bash(cargo test*)",
            "--max-budget-usd",
            "0.05",
        ])
    );
}

#[test]
fn partial_messages_add_dirs_and_system_append() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = claude_req(dir.path());
    r.add_dirs = vec![dir.path().join("extra")];
    r.system_append = Some("Line one.\nLine two.".into());
    let args = claude_args(&r, true).unwrap();
    assert_eq!(args[6], "--include-partial-messages");
    let i = args.iter().position(|a| a == "--add-dir").unwrap();
    assert_eq!(args[i + 1], dir.path().join("extra").to_string_lossy());
    let j = args
        .iter()
        .position(|a| a == "--append-system-prompt")
        .unwrap();
    assert_eq!(args[j + 1], "Line one.\nLine two.");
}

#[test]
fn session_first_attempt_then_resume() {
    let dir = tempfile::tempdir().unwrap();
    let id = "6f1c9a52-3d0e-4b8f-9a77-2c1d5e4f8a90";
    let mut r = claude_req(dir.path());
    r.session = Some(id.into());
    let first = claude_args(&r, false).unwrap();
    assert!(first.windows(2).any(|w| w == ["--session-id", id]));
    assert!(
        !first
            .iter()
            .any(|a| a == "--no-session-persistence" || a == "--resume")
    );
    r.resume = true;
    let later = claude_args(&r, false).unwrap();
    assert!(later.windows(2).any(|w| w == ["--resume", id]));
    assert!(
        !later
            .iter()
            .any(|a| a == "--no-session-persistence" || a == "--session-id")
    );
    r.session = Some("not-a-uuid".into());
    assert!(matches!(
        claude_args(&r, false),
        Err(ArgError::BadSession(_))
    ));
}

#[test]
fn read_only_denies_writes() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = claude_req(dir.path());
    r.role = Role::Reviewer;
    r.read_only = true;
    r.allowed_tools = s(&["Read", "Grep", "Edit", "Write", "Bash"]);
    let a = claude_args(&r, false).unwrap();
    let after = |flag: &str| -> Vec<String> {
        let i = a.iter().position(|x| x == flag).unwrap();
        a[i + 1..]
            .iter()
            .take_while(|x| !x.starts_with("--"))
            .cloned()
            .collect()
    };
    assert_eq!(after("--tools"), s(&["Read,Grep"]));
    assert_eq!(after("--allowedTools"), s(&["Read", "Grep"]));
    assert_eq!(
        after("--disallowedTools"),
        s(&["Edit", "Write", "NotebookEdit", "Bash"])
    );

    r.allowed_tools = s(&["Read", "Bash(git diff*)"]);
    let a = claude_args(&r, false).unwrap();
    let i = a.iter().position(|x| x == "--disallowedTools").unwrap();
    assert!(
        !a[i..].iter().any(|x| x == "Bash"),
        "read only Bash patterns stay allowed"
    );
    assert!(a.iter().any(|x| x == "Bash(git diff*)"));
}

#[test]
fn no_dangerous_flag_ever() {
    let dir = tempfile::tempdir().unwrap();
    let id = "6f1c9a52-3d0e-4b8f-9a77-2c1d5e4f8a90";
    for read_only in [false, true] {
        for session in [None, Some(id.to_string())] {
            for resume in [false, true] {
                for partial in [false, true] {
                    for tools in [
                        vec![],
                        s(&["Read"]),
                        s(&["Bash", "Edit", "Write", "Read", "Grep", "Glob"]),
                    ] {
                        let mut r = claude_req(dir.path());
                        r.read_only = read_only;
                        r.session = session.clone();
                        r.resume = resume;
                        r.allowed_tools = tools;
                        r.max_budget_usd = Some(1.0);
                        let a = claude_args(&r, partial).unwrap();
                        for arg in &a {
                            for bad in DANGEROUS {
                                assert!(!arg.contains(bad), "{arg} in {a:?}");
                            }
                        }
                        let pm = a.iter().position(|x| x == "--permission-mode").unwrap();
                        assert_eq!(a[pm + 1], "dontAsk");
                    }
                }
            }
        }
    }
    let mut r = claude_req(dir.path());
    r.model.model = "--dangerously-skip-permissions".into();
    assert!(claude_args(&r, false).is_err());
    r.model.model = "haiku".into();
    r.allowed_tools = s(&["--dangerously-skip-permissions"]);
    assert!(claude_args(&r, false).is_err());
}

#[tokio::test]
async fn argv_and_stdin_reach_the_cli_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let args_out = dir.path().join("args.json");
    let stdin_out = dir.path().join("stdin.txt");
    let mut r = claude_req(dir.path());
    r.allowed_tools = s(&["Read", "Bash(cargo test --lib \"a b\")"]);
    r.system_append = Some("Two\nlines & \"quotes\" %PATH%".into());
    r.result_schema = Some(schema::episode_result_schema());
    let fx = fixture("claude/pong-lean.jsonl")
        .to_string_lossy()
        .into_owned();
    r.env = env(&[
        ("FAKE_FIXTURE", &fx),
        ("FAKE_ARGS_OUT", &args_out.to_string_lossy()),
        ("FAKE_STDIN_OUT", &stdin_out.to_string_lossy()),
    ]);
    let expected = claude_args(&r, false).unwrap();
    let expected_stdin = stdin_text(&r);
    let out = provider().run(r, null_sink()).await;
    assert_eq!(out.exit, ExitClass::Clean);
    let got: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(&args_out).unwrap()).unwrap();
    assert_eq!(got, expected);
    let stdin = std::fs::read_to_string(&stdin_out).unwrap();
    assert_eq!(stdin, expected_stdin);
    assert!(stdin.starts_with("Say pong."));
    assert!(stdin.contains("```longhaul-result"));
}

// ---------------------------------------------------------------- parsing the real captures

#[tokio::test]
async fn clean_from_lean_capture() {
    let out = run_fixture(&fixture("claude/pong-lean.jsonl"), &[]).await;
    assert_eq!(out.exit, ExitClass::Clean);
    assert_eq!(out.final_text, "pong");
    assert_eq!(
        out.session_id.as_deref(),
        Some("00000000-0000-4000-8000-000000000001")
    );
    assert_eq!(out.usage.input_tokens, 2);
    assert_eq!(out.usage.output_tokens, 4);
    assert_eq!(out.usage.cache_read_tokens, 3377);
    assert_eq!(out.usage.cache_creation_tokens, 4056);
    assert_eq!(out.usage.cost_usd, Some(0.00084717));
    assert!(
        out.result.is_none(),
        "no longhaul-result fence in the capture"
    );
    assert!(
        out.log_blob
            .as_deref()
            .unwrap()
            .contains("\"type\":\"result\"")
    );
    let q = &out.quota;
    assert!(!q.is_empty());
    let week = q.iter().find(|s| s.window == "seven_day").unwrap();
    assert_eq!(week.utilization, Some(0.5));
    assert_eq!(week.resets_at, Some(1_797_354_000));
    assert_eq!(week.status, "allowed");
    assert_eq!(week.source, QuotaSource::Observed);
    assert_eq!(week.provider, ProviderKind::Claude);
}

#[test]
fn quota_status_comes_from_the_event_not_overage() {
    // The capture carries overageStatus "rejected" while the request was allowed: that is no limit.
    let text = std::fs::read_to_string(fixture("claude/pong-lean.jsonl")).unwrap();
    let mut st = ClaudeStream::new(Path::new("C:/work"), null_sink(), false);
    for l in text.lines() {
        st.feed_line(l);
    }
    let out = st.finish(&Default::default());
    assert_eq!(out.exit, ExitClass::Clean);
}

#[tokio::test]
async fn coarse_progress_from_streamed_capture() {
    let dir = tempfile::tempdir().unwrap();
    let (sink, seen) = collector();
    let mut r = claude_req(dir.path());
    let fx = fixture("claude/tool-read-streamed.jsonl")
        .to_string_lossy()
        .into_owned();
    r.env = env(&[("FAKE_FIXTURE", &fx)]);
    let out = provider().run(r, sink).await;
    assert_eq!(out.exit, ExitClass::Clean);
    assert_eq!(
        out.final_text,
        "The file says \"hello from the scratch file.\""
    );
    let l = labels(&seen);
    assert!(l.contains(&"Read hello.txt".to_string()), "{l:?}");
    assert_eq!(l.first().map(String::as_str), Some("Session started"));
    // 12 input_json and text deltas in the capture; progress stays coarse.
    assert!(l.len() <= 5, "{l:?}");
    // tool-read-streamed has two assistant turns; the result usage is the episode total.
    assert_eq!(out.usage.cost_usd, Some(0.0005356800000000001));
}

#[tokio::test]
async fn structured_result_from_last_fence() {
    let dir = tempfile::tempdir().unwrap();
    let text = "Done.\n```longhaul-result\n{\"summary\":\"draft\"}\n```\nFixed it.\n```longhaul-result\n{\"summary\":\"wrote hello.txt\",\"notes_for_next\":[\"vitest needs forks\"],\"handoff\":{\"done\":[\"hello.txt\"],\"next_step\":\"none\"}}\n```";
    let f = write_jsonl(
        dir.path(),
        "fence.jsonl",
        &[
            json!({"type":"system","subtype":"init","session_id":"s1","model":"haiku"}),
            json!({"type":"result","subtype":"success","is_error":false,"result":text,"session_id":"s1","total_cost_usd":0.001,
               "usage":{"input_tokens":5,"output_tokens":7,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}),
        ],
    );
    let out = run_fixture(&f, &[]).await;
    assert_eq!(out.exit, ExitClass::Clean);
    let r = out.result.expect("parsed result");
    assert_eq!(r.summary, "wrote hello.txt");
    assert_eq!(r.notes_for_next, ["vitest needs forks"]);
    assert_eq!(r.handoff.unwrap().done, ["hello.txt"]);
    assert_eq!(out.final_text, text);
}

// ---------------------------------------------------------------- classification

fn result_line(is_error: bool, subtype: &str, text: &str) -> serde_json::Value {
    json!({"type":"result","subtype":subtype,"is_error":is_error,"result":text,"session_id":"s1","total_cost_usd":0.0,
           "usage":{"input_tokens":0,"output_tokens":0}})
}

async fn classify_case(lines: &[serde_json::Value], extra: &[(&str, &str)]) -> ExitClass {
    let dir = tempfile::tempdir().unwrap();
    let f = write_jsonl(dir.path(), "case.jsonl", lines);
    run_fixture(&f, extra).await.exit
}

#[tokio::test]
async fn auth_from_result_text() {
    let c = classify_case(
        &[result_line(
            true,
            "success",
            "Invalid API key · Please run /login",
        )],
        &[("FAKE_EXIT", "1")],
    )
    .await;
    assert_eq!(c, ExitClass::Auth);
}

#[tokio::test]
async fn auth_from_assistant_error_field() {
    let c = classify_case(
        &[
            json!({"type":"assistant","error":"authentication_failed","message":{"id":"m1","content":[{"type":"text","text":"Not logged in"}]}}),
            result_line(true, "success", "Not logged in"),
        ],
        &[("FAKE_EXIT", "1")],
    )
    .await;
    assert_eq!(c, ExitClass::Auth);
}

#[tokio::test]
async fn auth_from_stderr_without_result() {
    let c = classify_case(
        &[],
        &[
            ("FAKE_EXIT", "1"),
            ("FAKE_STDERR", "Error: Not logged in. Please run /login\n"),
        ],
    )
    .await;
    assert_eq!(c, ExitClass::Auth);
}

#[tokio::test]
async fn network_from_stderr() {
    let c = classify_case(
        &[],
        &[
            ("FAKE_EXIT", "1"),
            ("FAKE_STDERR", "Error: read ECONNRESET\n"),
        ],
    )
    .await;
    assert_eq!(c, ExitClass::Network);
}

#[tokio::test]
async fn network_from_exhausted_api_retry() {
    let c = classify_case(
        &[
            json!({"type":"system","subtype":"init","session_id":"s1"}),
            json!({"type":"system","subtype":"api_retry","attempt":10,"max_retries":10,"retry_delay_ms":500,"error_status":503,"error":"server_error"}),
        ],
        &[("FAKE_EXIT", "1")],
    )
    .await;
    assert_eq!(c, ExitClass::Network);
}

#[tokio::test]
async fn retries_that_recover_are_clean() {
    let c = classify_case(
        &[
            json!({"type":"system","subtype":"api_retry","attempt":1,"max_retries":10,"error_status":529,"error":"overloaded"}),
            result_line(false, "success", "pong"),
        ],
        &[],
    )
    .await;
    assert_eq!(c, ExitClass::Clean);
}

#[tokio::test]
async fn limit_from_rejected_rate_limit_event() {
    let c = classify_case(
        &[
            json!({"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1797354000,"rateLimitType":"five_hour","utilization":1.0}}),
            result_line(true, "success", "You've hit your limit"),
        ],
        &[("FAKE_EXIT", "1")],
    )
    .await;
    assert_eq!(
        c,
        ExitClass::Limit {
            resets_at: Some(1_797_354_000)
        }
    );
}

#[tokio::test]
async fn limit_from_result_text() {
    let c = classify_case(
        &[result_line(
            true,
            "success",
            "Claude AI usage limit reached|1797354000",
        )],
        &[("FAKE_EXIT", "1")],
    )
    .await;
    assert_eq!(
        c,
        ExitClass::Limit {
            resets_at: Some(1_797_354_000)
        }
    );
}

#[tokio::test]
async fn limit_from_exhausted_rate_limit_retry() {
    let c = classify_case(
        &[json!({"type":"system","subtype":"api_retry","attempt":10,"max_retries":10,"error_status":429,"error":"rate_limit"})],
        &[("FAKE_EXIT", "1")],
    )
    .await;
    assert!(matches!(c, ExitClass::Limit { .. }), "{c:?}");
}

#[tokio::test]
async fn crash_on_nonzero_exit_without_result() {
    let c = classify_case(
        &[json!({"type":"system","subtype":"init","session_id":"s1"})],
        &[
            ("FAKE_EXIT", "3"),
            (
                "FAKE_STDERR",
                "TypeError: cannot read properties of undefined\n",
            ),
        ],
    )
    .await;
    assert!(
        matches!(&c, ExitClass::CliCrash { detail } if detail.contains("exit code 3") && detail.contains("TypeError")),
        "{c:?}"
    );
}

#[tokio::test]
async fn unknown_fast_failure_is_a_crash_not_clean() {
    let c = classify_case(&[], &[("FAKE_EXIT", "0")]).await;
    assert!(matches!(c, ExitClass::CliCrash { .. }), "{c:?}");
}

#[tokio::test]
async fn missing_cli_is_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let p = ClaudeProvider::new(ClaudeCfg {
        path: dir.path().join("no-such-claude.exe"),
        ..ClaudeCfg::default()
    });
    let out = p.run(claude_req(dir.path()), null_sink()).await;
    assert!(
        matches!(out.exit, ExitClass::CliCrash { .. }),
        "{:?}",
        out.exit
    );
    assert_eq!(p.version().await, None);
}

#[tokio::test]
async fn version_reads_the_first_line() {
    assert_eq!(
        provider().version().await.as_deref(),
        Some("9.9.9 (Fake CLI)")
    );
}

// ---------------------------------------------------------------- process rules

#[tokio::test]
async fn long_line_is_dropped_not_a_hang() {
    let dir = tempfile::tempdir().unwrap();
    let (sink, seen) = collector();
    let p = ClaudeProvider::new(ClaudeCfg {
        path: node(),
        prefix_args: fake_prefix(),
        max_line_bytes: 4096,
        ..ClaudeCfg::default()
    });
    let mut r = claude_req(dir.path());
    let fx = fixture("claude/pong-lean.jsonl")
        .to_string_lossy()
        .into_owned();
    r.env = env(&[("FAKE_FIXTURE", &fx), ("FAKE_LONG_LINE", "200000")]);
    let out = p.run(r, sink).await;
    assert_eq!(out.exit, ExitClass::Clean);
    assert_eq!(out.final_text, "pong");
    let notes: Vec<_> = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e.label == "Skipped an oversized output line")
        .cloned()
        .collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].detail.as_deref(), Some("200000 bytes"));
}

#[tokio::test]
async fn timeout_kills_the_whole_tree() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("pids.txt");
    let mut r = claude_req(dir.path());
    r.lease = Duration::from_secs(3);
    r.env = env(&[
        ("FAKE_SLEEP_MS", "120000"),
        ("FAKE_SPAWN_CHILD", "1"),
        ("FAKE_PID_OUT", &pid_file.to_string_lossy()),
    ]);
    let started = Instant::now();
    let out = provider().run(r, null_sink()).await;
    let took = started.elapsed();
    assert_eq!(out.exit, ExitClass::Timeout);
    // Quiet measurement: about 3.2 s (3 s lease plus the kill); 5x the overhead is generous.
    assert!(took < Duration::from_secs(20), "took {took:?}");
    let pids = read_pids(&pid_file).await;
    assert_eq!(pids.len(), 2, "fake and grandchild");
    for pid in pids {
        assert!(wait_dead(pid), "pid {pid} survived the timeout");
    }
}

#[tokio::test]
async fn cancel_kills_the_whole_tree() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("pids.txt");
    let mut r = claude_req(dir.path());
    r.env = env(&[
        ("FAKE_SLEEP_MS", "120000"),
        ("FAKE_SPAWN_CHILD", "1"),
        ("FAKE_PID_OUT", &pid_file.to_string_lossy()),
    ]);
    let p = provider();
    let pf = pid_file.clone();
    let cancel = async move {
        read_pids(&pf).await;
    };
    let out = run_cancellable(&p, r, null_sink(), cancel).await;
    assert_eq!(out.exit, ExitClass::Cancelled);
    let pids = read_pids(&pid_file).await;
    assert_eq!(pids.len(), 2);
    for pid in pids {
        assert!(wait_dead(pid), "pid {pid} survived the cancel");
    }
}
