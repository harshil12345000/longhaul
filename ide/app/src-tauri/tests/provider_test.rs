//! `provider_test` (V2-settings request 1): one tiny prompt through each provider kind, against fakes only
//! (no real third party call), with a time limit that kills the tree, a short reply and plain errors that
//! never contain an environment value.

use longhaul_app_lib::system::proc::Launcher;
use longhaul_app_lib::system::provider_test::{ProviderTestSpec, ProviderTester, split_command};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::time::Duration;

fn script(dir: &Path, name: &str, body: &str) -> String {
    let p = dir.join(name);
    std::fs::write(&p, body).expect("script");
    p.to_string_lossy().into_owned()
}

fn spec(kind: &str) -> ProviderTestSpec {
    ProviderTestSpec { kind: kind.into(), name: "Test tool".into(), ..ProviderTestSpec::default() }
}

#[test]
fn commands_split_on_spaces_and_keep_quoted_paths() {
    assert_eq!(split_command(r#"node "C:\My Tools\x.cjs" --flag"#), vec!["node", r"C:\My Tools\x.cjs", "--flag"]);
    assert_eq!(split_command("  aider  --yes "), vec!["aider", "--yes"]);
    assert!(split_command("   ").is_empty());
}

#[tokio::test]
async fn a_cli_answers_through_stdin_or_an_argument_with_a_cleared_environment() {
    let dir = tempfile::tempdir().expect("tempdir");
    let echo = script(
        dir.path(),
        "echo.cjs",
        "let s=''; process.stdin.on('data', d => s += d).on('end', () => { const arg = process.argv[2] ?? ''; \
         console.log('got: ' + (arg || s).trim() + ' | secret ' + (process.env.LONGHAUL_TEST_SECRET ? 'present' : 'absent') + ' | ' + 'x'.repeat(400)); });",
    );
    let tester = ProviderTester::default();
    let mut s = spec("cli");
    s.command = Some(format!("node \"{echo}\""));
    let r = tester.test(&s).await;
    assert!(r.ok, "{r:?}");
    let reply = r.reply.expect("reply");
    assert!(reply.starts_with("got: Reply with the single word ready"), "{reply}");
    assert!(reply.contains("secret absent"), "the child's environment is cleared: {reply}");
    assert!(reply.chars().count() <= 200, "the reply is cut to 200 characters");
    assert!(r.error.is_none());

    s.prompt_via = Some("arg".into());
    let r = tester.test(&s).await;
    assert!(r.reply.as_deref().is_some_and(|t| t.starts_with("got: Reply with the single word ready")), "{r:?}");
}

#[tokio::test]
async fn a_hanging_cli_is_cut_off_and_a_missing_one_is_explained() {
    let dir = tempfile::tempdir().expect("tempdir");
    let hang = script(dir.path(), "hang.cjs", "setTimeout(() => {}, 60000);");
    let tester = ProviderTester { limit: Duration::from_secs(2), ..ProviderTester::default() };
    let mut s = spec("cli");
    s.command = Some(format!("node \"{hang}\""));
    let r = tester.test(&s).await;
    assert!(!r.ok);
    // Measured about 2.1 s (the 2 s limit plus node start). Five times that is the bound.
    assert!(r.took_ms < 10_000, "{}", r.took_ms);
    assert!(r.error.as_deref().is_some_and(|e| e.contains("did not answer")), "{r:?}");

    s.command = Some(dir.path().join("no-such-tool.exe").to_string_lossy().into_owned());
    let r = tester.test(&s).await;
    assert!(!r.ok && r.error.is_some(), "{r:?}");
    s.command = None;
    assert!(!tester.test(&s).await.ok, "a cli needs a command");
    assert!(tester.test(&spec("telepathy")).await.error.is_some_and(|e| e.contains("Unknown provider kind")));
}

#[tokio::test]
async fn claude_goes_through_the_episode_path() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("args.json");
    let fake = script(
        dir.path(),
        "claude.cjs",
        &format!(
            "require('fs').writeFileSync({:?}, JSON.stringify(process.argv.slice(2))); let s=''; process.stdin.on('data', d => s += d).on('end', () => {{ \
             const sid = '00000000-0000-4000-8000-000000000009'; \
             const out = o => process.stdout.write(JSON.stringify(o) + '\\n'); \
             out({{type:'system', subtype:'init', session_id: sid, model:'claude-haiku-5-5', tools: [], cwd: process.cwd()}}); \
             out({{type:'assistant', session_id: sid, message:{{id:'m1', model:'claude-haiku-5-5', role:'assistant', content:[{{type:'text', text:'ready'}}], usage:{{}}}}}}); \
             out({{type:'result', subtype:'success', is_error:false, result:'ready', session_id: sid, total_cost_usd: 0.0001, num_turns: 1, duration_ms: 5, usage:{{}}}}); }});",
            log.to_string_lossy()
        ),
    );
    let tester = ProviderTester { claude: Some(Launcher::node_script(&fake)), ..ProviderTester::default() };
    let r = tester.test(&spec("claude")).await;
    assert!(r.ok, "{r:?}");
    assert_eq!(r.reply.as_deref(), Some("ready"));
    let args: Vec<String> = serde_json::from_str(&std::fs::read_to_string(&log).expect("args")).expect("json");
    let joined = args.join(" ");
    assert!(joined.contains("--model haiku"), "{joined}");
    assert!(joined.contains("--strict-mcp-config") && joined.contains("--no-session-persistence"), "lean flags: {joined}");
    assert!(!joined.contains("dangerously") && !joined.contains("bypassPermissions"));
}

/// One request: returns the request headers and body, answers `status` with `body`.
fn api_server(status: u16, body: &'static str) -> (String, std::sync::mpsc::Receiver<(String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://127.0.0.1:{}/v1", listener.local_addr().expect("addr").port());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut headers = String::new();
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
                headers.push_str(&line);
            }
            let mut b = vec![0u8; len];
            let _ = reader.read_exact(&mut b);
            let _ = tx.send((headers, String::from_utf8_lossy(&b).into_owned()));
            let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    (url, rx)
}

#[tokio::test]
async fn api_keys_are_read_from_the_environment_and_never_shown() {
    let tester = ProviderTester::default();
    let mut s = spec("api");
    s.key_env = Some("LONGHAUL_TEST_KEY_MISSING_7".into());
    s.base_url = Some("https://api.example.com/v1".into());
    s.model = Some("m".into());
    let r = tester.test(&s).await;
    assert_eq!(r.error.as_deref(), Some("The environment variable LONGHAUL_TEST_KEY_MISSING_7 is not set."));

    // SAFETY: a variable name only this test uses; no other thread reads it.
    unsafe { std::env::set_var("LONGHAUL_TEST_KEY_PRESENT_7", "sk-test-NEVER-SHOW") };
    let (url, rx) = api_server(200, r#"{"choices":[{"message":{"role":"assistant","content":"ready"}}]}"#);
    s.key_env = Some("LONGHAUL_TEST_KEY_PRESENT_7".into());
    s.base_url = Some(url);
    let r = tester.test(&s).await;
    assert!(r.ok, "{r:?}");
    assert_eq!(r.reply.as_deref(), Some("ready"));
    let (headers, body) = rx.recv_timeout(Duration::from_secs(5)).expect("request");
    assert!(headers.contains("Bearer sk-test-NEVER-SHOW"), "the key reaches the API as a header");
    assert!(headers.starts_with("POST /v1/chat/completions"), "{headers}");
    let v: serde_json::Value = serde_json::from_str(&body).expect("json body");
    assert_eq!(v["messages"][0]["content"], "Reply with the single word ready");

    let (url, _rx) = api_server(401, r#"{"error":"bad key sk-test-NEVER-SHOW"}"#);
    s.base_url = Some(url);
    let r = tester.test(&s).await;
    assert!(!r.ok);
    let shown = serde_json::to_string(&r).expect("json");
    assert!(!shown.contains("sk-test-NEVER-SHOW"), "{shown}");
    assert!(r.error.as_deref().is_some_and(|e| e.contains("refused the key in LONGHAUL_TEST_KEY_PRESENT_7")), "{r:?}");

    s.key_env = Some("NOT A NAME".into());
    assert!(tester.test(&s).await.error.is_some_and(|e| e.contains("environment variable")));
}
