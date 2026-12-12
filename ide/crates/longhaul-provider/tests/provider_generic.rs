//! P3.4: a generic agent CLI provider, configured from JSON, tested against a fake CLI (node script).

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::*;
use longhaul_core::{ExitClass, ProviderKind};
use longhaul_provider::generic::{
    GenericCliCfg, GenericCliProvider, GenericError, PromptVia, REDACTED, build_invocation, redact,
    test_prompt, test_prompt_within,
};
use longhaul_provider::{EpisodeOutcome, EpisodeRequest, Provider, null_sink, schema};

fn script() -> String {
    fixture("fake/fake-generic.js")
        .to_string_lossy()
        .into_owned()
}

/// A config that runs the fake with `extra` template arguments.
fn cfg(extra: &[&str]) -> GenericCliCfg {
    let mut args = vec![script()];
    args.extend(extra.iter().map(|s| s.to_string()));
    GenericCliCfg {
        display_name: "Fake agent".into(),
        command: node().to_string_lossy().into_owned(),
        args,
        ..GenericCliCfg::default()
    }
}

fn greq(cwd: &Path) -> EpisodeRequest {
    let mut r = req(cwd, ProviderKind::Mock, "");
    r.lease = Duration::from_secs(30);
    r
}

async fn run(c: GenericCliCfg, r: EpisodeRequest) -> EpisodeOutcome {
    GenericCliProvider::new(c).run(r, null_sink()).await
}

// ---------------------------------------------------------------- config

#[test]
fn config_json_defaults_round_trip_and_files() {
    let c = GenericCliCfg::from_json(r#"{"display_name":"Aider","command":"aider"}"#).unwrap();
    assert_eq!(c.display_name, "Aider");
    assert_eq!(c.prompt_via, PromptVia::Stdin);
    assert!(c.args.is_empty() && c.pass_env.is_empty());
    assert_eq!(c.kind, ProviderKind::Mock);
    assert!(c.output_cap > 0);
    let mut full = cfg(&["--echo-prompt"]);
    full.prompt_via = PromptVia::File;
    full.model_flag = Some("--model".into());
    full.default_model = Some("small".into());
    full.pass_env = vec!["MY_TOKEN".into()];
    full.kind = ProviderKind::Codex;
    full.version_args = vec!["-V".into()];
    full.cwd = Some(PathBuf::from("C:/work"));
    let back = GenericCliCfg::from_json(&full.to_json()).unwrap();
    assert_eq!(back, full);
    assert!(full.to_json().contains("\"prompt_via\": \"file\""));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agent.json");
    full.save(&path).unwrap();
    assert_eq!(GenericCliCfg::load(&path).unwrap(), full);
    assert!(matches!(
        GenericCliCfg::load(&dir.path().join("missing.json")),
        Err(GenericError::Io(_))
    ));
    assert!(matches!(
        GenericCliCfg::from_json("{nope"),
        Err(GenericError::Json(_))
    ));
}

#[test]
fn config_validation() {
    assert!(cfg(&[]).validate().is_ok());
    let mut c = cfg(&["--dangerously-skip-permissions"]);
    assert!(matches!(c.validate(), Err(GenericError::Invalid(_))));
    c = cfg(&["--sandbox", "danger-full-access"]);
    assert!(c.validate().is_err());
    c = cfg(&[]);
    c.command = "  ".into();
    assert!(c.validate().is_err());
    c = cfg(&[]);
    c.pass_env = vec!["BAD=NAME".into()];
    assert!(c.validate().is_err());
    c = cfg(&[]);
    c.model_flag = Some("--dangerously-anything".into());
    assert!(c.validate().is_err());
    // Loading refuses an invalid config too.
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("bad.json");
    std::fs::write(
        &p,
        r#"{"display_name":"x","command":"x","args":["--dangerously-skip-permissions"]}"#,
    )
    .unwrap();
    assert!(matches!(
        GenericCliCfg::load(&p),
        Err(GenericError::Invalid(_))
    ));
}

#[test]
fn invocation_placeholders_model_and_prompt_routes() {
    let cwd = Path::new("C:/work/repo");
    let pf = Path::new("C:/tmp/p.txt");
    let mut c = cfg(&["--cwd", "{cwd}", "--echo-prompt"]);
    c.model_flag = Some("--model".into());
    c.default_model = Some("small".into());

    let inv = build_invocation(&c, "hi there", cwd, None, pf).unwrap();
    assert_eq!(
        inv.args,
        vec![
            script(),
            "--cwd".into(),
            "C:/work/repo".into(),
            "--echo-prompt".into(),
            "--model".into(),
            "small".into()
        ]
    );
    assert_eq!(inv.stdin, "hi there");
    assert!(!inv.uses_prompt_file);

    let inv = build_invocation(&c, "hi", cwd, Some("big"), pf).unwrap();
    assert_eq!(
        inv.args[inv.args.len() - 2..],
        ["--model".to_string(), "big".to_string()]
    );

    c.prompt_via = PromptVia::Argument;
    let inv = build_invocation(&c, "hi", cwd, None, pf).unwrap();
    assert_eq!(
        inv.args.last().unwrap(),
        "hi",
        "appended when the template has no {{prompt}}"
    );
    assert_eq!(inv.stdin, "");
    let c2 = GenericCliCfg {
        args: vec!["-m={prompt}".into(), "--x".into()],
        prompt_via: PromptVia::Argument,
        ..c.clone()
    };
    let inv = build_invocation(&c2, "hi", cwd, None, pf).unwrap();
    assert_eq!(inv.args[..2], ["-m=hi".to_string(), "--x".to_string()]);

    c.prompt_via = PromptVia::File;
    let inv = build_invocation(&c, "hi", cwd, None, pf).unwrap();
    assert!(inv.uses_prompt_file);
    assert_eq!(inv.args.last().unwrap(), &pf.to_string_lossy());
    let c3 = GenericCliCfg {
        args: vec!["--file".into(), "{prompt_file}".into()],
        prompt_via: PromptVia::File,
        model_flag: None,
        ..c.clone()
    };
    let inv = build_invocation(&c3, "hi", cwd, None, pf).unwrap();
    assert_eq!(
        inv.args,
        vec!["--file".to_string(), pf.to_string_lossy().into_owned()]
    );

    // A dangerous word inside the prompt is data, not a flag; a dangerous template is refused.
    let inv = build_invocation(&c2, "--dangerously-skip-permissions", cwd, None, pf).unwrap();
    assert_eq!(inv.args[0], "-m=--dangerously-skip-permissions");
    assert!(
        build_invocation(
            &cfg(&["--dangerously-skip-permissions"]),
            "x",
            cwd,
            None,
            pf
        )
        .is_err()
    );
}

#[test]
fn redaction() {
    let secrets = vec!["s3cr3t-value".to_string(), "ab".to_string()];
    assert_eq!(
        redact("token=s3cr3t-value; ab", &secrets),
        format!("token={REDACTED}; ab")
    );
}

// ---------------------------------------------------------------- running

#[tokio::test]
async fn stdin_prompt_and_result_fence() {
    let dir = tempfile::tempdir().unwrap();
    let reply = "done\n```longhaul-result\n{\"summary\":\"said pong\"}\n```";
    let c = cfg(&["--echo-prompt", "--reply", reply]);
    let mut r = greq(dir.path());
    r.system_append = Some("Be brief.".into());
    r.result_schema = Some(schema::episode_result_schema());
    let out = run(c, r).await;
    assert_eq!(out.exit, ExitClass::Clean);
    assert!(
        out.final_text.starts_with("prompt: Say pong.\n\nBe brief."),
        "{}",
        out.final_text
    );
    assert!(
        out.final_text.contains("```longhaul-result\n{\"summary\""),
        "instruction reached the CLI"
    );
    assert_eq!(out.result.unwrap().summary, "said pong");
    assert_eq!(out.usage, Default::default());
}

#[tokio::test]
async fn prompt_as_argument_and_as_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = cfg(&["--echo-prompt", "--prompt", "{prompt}"]);
    c.prompt_via = PromptVia::Argument;
    let out = run(c, greq(dir.path())).await;
    assert_eq!(out.exit, ExitClass::Clean);
    assert_eq!(out.final_text.trim(), "prompt: Say pong.");

    let args_out = dir.path().join("args.json");
    let ao = args_out.to_string_lossy().into_owned();
    let mut c = cfg(&[
        "--echo-prompt",
        "--args-out",
        &ao,
        "--prompt-file",
        "{prompt_file}",
    ]);
    c.prompt_via = PromptVia::File;
    let out = run(c, greq(dir.path())).await;
    assert_eq!(out.exit, ExitClass::Clean);
    assert_eq!(out.final_text.trim(), "prompt: Say pong.");
    let argv: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(&args_out).unwrap()).unwrap();
    let file = &argv[argv.iter().position(|a| a == "--prompt-file").unwrap() + 1];
    assert!(
        !Path::new(file).exists(),
        "the prompt file is removed after the episode"
    );
}

#[tokio::test]
async fn runs_in_the_request_folder() {
    let dir = tempfile::tempdir().unwrap();
    let c = cfg(&["--print-cwd", "--reply", "{cwd}"]);
    let out = run(c, greq(dir.path())).await;
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap();
    let lines: Vec<&str> = out.final_text.lines().collect();
    assert_eq!(
        canon(Path::new(lines[0].trim_start_matches("cwd: "))),
        canon(dir.path())
    );
    assert_eq!(canon(Path::new(lines[1])), canon(dir.path()));
}

#[tokio::test]
async fn only_named_env_passes_and_its_value_is_redacted() {
    let dir = tempfile::tempdir().unwrap();
    let name = if cfg!(windows) {
        "COMPUTERNAME"
    } else {
        "HOME"
    };
    let value = std::env::var(name).expect("the test needs this variable");
    assert!(value.len() >= 4);
    assert!(
        std::env::var("CARGO_PKG_NAME").is_ok(),
        "cargo sets this for tests"
    );
    let mut c = cfg(&[
        "--print-env",
        name,
        "--print-env",
        "CARGO_PKG_NAME",
        "--stderr",
        &format!("oops {value}"),
        "--exit",
        "1",
    ]);
    c.pass_env = vec![name.to_string()];
    let out = run(c.clone(), greq(dir.path())).await;
    assert!(!out.final_text.contains(&value), "{}", out.final_text);
    assert!(
        out.final_text.contains(&format!("env:{name}={REDACTED}")),
        "{}",
        out.final_text
    );
    assert!(
        out.final_text.contains("env:CARGO_PKG_NAME=(unset)"),
        "an unnamed variable does not pass"
    );
    match &out.exit {
        ExitClass::CliCrash { detail } => assert!(!detail.contains(&value), "{detail}"),
        other => panic!("{other:?}"),
    }
    assert!(!out.log_blob.unwrap_or_default().contains(&value));
}

#[tokio::test]
async fn nonzero_exits_classify_from_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        ("Error: 401 Unauthorized. Please log in.", ExitClass::Auth),
        ("request failed: ECONNRESET", ExitClass::Network),
        (
            "You have reached your usage limit",
            ExitClass::Limit { resets_at: None },
        ),
    ];
    for (stderr, want) in cases {
        let out = run(cfg(&["--stderr", stderr, "--exit", "1"]), greq(dir.path())).await;
        assert_eq!(out.exit, want, "{stderr}");
        assert!(out.result.is_none());
    }
    let out = run(
        cfg(&["--stderr", "segfault in module x", "--exit", "7"]),
        greq(dir.path()),
    )
    .await;
    assert!(
        matches!(&out.exit, ExitClass::CliCrash { detail } if detail.contains("exit code 7") && detail.contains("segfault")),
        "{:?}",
        out.exit
    );
    let out = run(cfg(&[]), greq(dir.path())).await;
    assert!(
        matches!(out.exit, ExitClass::CliCrash { .. }),
        "exit 0 with no output is not clean: {:?}",
        out.exit
    );
}

#[tokio::test]
async fn output_is_capped() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = cfg(&["--reply", "first", "--big", "50000"]);
    c.output_cap = 1000;
    let out = run(c, greq(dir.path())).await;
    assert_eq!(out.exit, ExitClass::Clean);
    assert!(
        out.final_text.len() <= 1100,
        "{} bytes",
        out.final_text.len()
    );
    assert!(out.final_text.contains("first"));
}

#[tokio::test]
async fn timeout_kills_the_tree() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("pids.txt");
    let pf = pid_file.to_string_lossy().into_owned();
    let mut r = greq(dir.path());
    r.lease = Duration::from_secs(2);
    let t0 = Instant::now();
    let out = run(
        cfg(&[
            "--reply",
            "x",
            "--sleep",
            "120000",
            "--spawn-child",
            "--pid-out",
            &pf,
        ]),
        r,
    )
    .await;
    assert_eq!(out.exit, ExitClass::Timeout);
    // Quiet measurement: about 2.2 s; the bound is generous.
    assert!(t0.elapsed() < Duration::from_secs(20));
    let pids = read_pids(&pid_file).await;
    assert_eq!(pids.len(), 2);
    for pid in pids {
        assert!(wait_dead(pid), "pid {pid} survived");
    }
}

#[tokio::test]
async fn kind_and_version_come_from_config() {
    let mut c = cfg(&[]);
    c.kind = ProviderKind::Codex;
    // `command` is node, so the script path leads the version arguments.
    c.version_args = vec![script(), "--version".into()];
    let p = GenericCliProvider::new(c);
    assert_eq!(p.kind(), ProviderKind::Codex);
    assert_eq!(p.version().await.as_deref(), Some("fakegen 1.2.3"));
    let mut missing = cfg(&[]);
    missing.command = "longhaul-surely-missing-agent-cli".into();
    assert_eq!(GenericCliProvider::new(missing).version().await, None);
}

#[tokio::test]
async fn invalid_config_never_spawns() {
    let dir = tempfile::tempdir().unwrap();
    let args_out = dir.path().join("args.json");
    let ao = args_out.to_string_lossy().into_owned();
    let out = run(
        cfg(&["--args-out", &ao, "--dangerously-skip-permissions"]),
        greq(dir.path()),
    )
    .await;
    assert!(matches!(out.exit, ExitClass::CliCrash { .. }));
    assert!(!args_out.exists());
}

// ---------------------------------------------------------------- the Add provider wizard

#[tokio::test]
async fn test_prompt_ok() {
    let t = test_prompt(&cfg(&["--reply", "pong"])).await;
    assert!(t.ok, "{t:?}");
    assert_eq!(t.exit, ExitClass::Clean);
    assert_eq!(t.reply, "pong");
    assert!(t.message.contains("pong"), "{}", t.message);
}

#[tokio::test]
async fn test_prompt_failures_in_plain_words() {
    let mut missing = cfg(&[]);
    missing.command = "longhaul-surely-missing-agent-cli".into();
    let t = test_prompt(&missing).await;
    assert!(!t.ok);
    assert!(
        t.message.to_lowercase().contains("could not be started"),
        "{}",
        t.message
    );

    let t = test_prompt(&cfg(&["--stderr", "not logged in", "--exit", "1"])).await;
    assert!(!t.ok);
    assert_eq!(t.exit, ExitClass::Auth);
    assert!(
        t.message.to_lowercase().contains("sign in"),
        "{}",
        t.message
    );

    let t = test_prompt_within(&cfg(&["--sleep", "60000"]), Duration::from_secs(1)).await;
    assert!(!t.ok);
    assert_eq!(t.exit, ExitClass::Timeout);
    assert!(t.message.contains("1 second"), "{}", t.message);

    let t = test_prompt(&cfg(&[])).await;
    assert!(!t.ok);
    assert!(t.message.contains("printed no reply"), "{}", t.message);
    assert!(
        !t.message.contains(" - ") && !t.message.contains('\u{2014}'),
        "no dashes as punctuation: {}",
        t.message
    );
}
