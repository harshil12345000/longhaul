//! System (unit P7.5): app info over the whole process tree, provider detection with a hard timeout and
//! no secret reads, keep awake, link validation, the usage store and the LONGHAUL_* overrides.

use longhaul_app_lib::system::paths::{claude_home_from, data_dir_from};
use longhaul_app_lib::system::proc::Launcher;
use longhaul_app_lib::system::procinfo::ProcessMonitor;
use longhaul_app_lib::system::providers::{Cli, detect, logged_in, parse_version};
use longhaul_app_lib::system::usage::UsageStore;
use longhaul_app_lib::system::{SystemState, keep_awake::KeepAwake, validate_external_url};
use longhaul_core::{ProviderKind, QuotaSample, QuotaSource};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn script(dir: &Path, name: &str, body: &str) -> Launcher {
    let p = dir.join(name);
    std::fs::write(&p, body).expect("script");
    Launcher::node_script(p)
}

#[test]
fn only_web_and_mail_links_open() {
    for ok in ["https://example.com", "http://localhost:1420/x?y=1#z", "HTTPS://Example.com/a", "mailto:someone@example.com"] {
        assert!(validate_external_url(ok).is_ok(), "{ok} should open");
    }
    for bad in [
        "file:///C:/Windows/System32/calc.exe",
        "javascript:alert(1)",
        "ms-settings:privacy",
        "C:\\Windows\\notepad.exe",
        "https://",
        "https:///path",
        "http://exa mple.com",
        "https://example.com/\nnext",
        "mailto:",
        "",
        "vscode://file/c:/x",
    ] {
        assert!(validate_external_url(bad).is_err(), "{bad:?} must be refused");
    }
}

#[test]
fn versions_parse_from_both_clis() {
    assert_eq!(parse_version("2.1.334 (Claude Code)\n").as_deref(), Some("2.1.334"));
    assert_eq!(parse_version("codex-cli 0.167.0").as_deref(), Some("0.167.0"));
    assert_eq!(parse_version("v1.2").as_deref(), Some("1.2"));
    assert_eq!(parse_version("no version here"), None);
}

#[tokio::test]
async fn detect_reports_version_and_sign_in_without_reading_the_secret() {
    let dir = tempfile::tempdir().expect("tempdir");
    let launcher = script(dir.path(), "claude.mjs", "console.log('2.1.334 (Claude Code)');");
    let home = dir.path().join("claude-home");
    std::fs::create_dir_all(&home).expect("home");

    let info = detect(Cli::Claude, Some(launcher.clone()), &home, Duration::from_secs(10)).await;
    assert_eq!(info.kind, "claude");
    assert_eq!(info.version.as_deref(), Some("2.1.334"));
    assert!(info.path.as_deref().is_some_and(|p| p.ends_with("claude.mjs") && !p.contains('\\')), "{:?}", info.path);
    if !cfg!(target_os = "macos") {
        assert_eq!(info.logged_in, Some(false));
        assert!(info.detail.as_deref().is_some_and(|d| d.contains("sign in")), "{:?}", info.detail);
    }

    std::fs::write(home.join(".credentials.json"), "{\"secret\":\"sk-THIS-MUST-NEVER-LEAVE\"}").expect("creds");
    let info = detect(Cli::Claude, Some(launcher), &home, Duration::from_secs(10)).await;
    assert_eq!(info.logged_in, Some(true));
    assert_eq!(info.detail.as_deref(), Some("Ready."));
    let shown = serde_json::to_string(&info).expect("json");
    assert!(!shown.contains("sk-THIS"), "nothing from the credentials file is returned");

    let codex_home = dir.path().join("codex-home");
    std::fs::create_dir_all(&codex_home).expect("codex home");
    std::fs::write(codex_home.join("auth.json"), "{}").expect("auth");
    assert_eq!(logged_in(Cli::Codex, &codex_home), Some(true));
}

#[tokio::test]
async fn detect_handles_missing_broken_and_hanging_clis() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path();

    let missing = detect(Cli::Codex, None, home, Duration::from_secs(3)).await;
    assert_eq!(missing.kind, "codex");
    assert!(missing.path.is_none() && missing.version.is_none() && missing.logged_in.is_none());
    assert_eq!(missing.detail.as_deref(), Some("Not installed."));

    let gone = detect(Cli::Claude, Some(Launcher::new(dir.path().join("no-such-claude.exe"))), home, Duration::from_secs(3)).await;
    assert!(gone.version.is_none());
    assert!(gone.detail.as_deref().is_some_and(|d| d.contains("could not start")), "{:?}", gone.detail);

    let failing = script(dir.path(), "fail.mjs", "process.exit(2);");
    let failed = detect(Cli::Claude, Some(failing), home, Duration::from_secs(10)).await;
    assert!(failed.version.is_none());
    assert!(failed.detail.as_deref().is_some_and(|d| d.contains("did not report")), "{:?}", failed.detail);

    let pid_file = dir.path().join("hang.pid");
    let hang = script(
        dir.path(),
        "hang.cjs",
        &format!("require('fs').writeFileSync({:?}, String(process.pid)); setTimeout(() => {{}}, 60000);", pid_file.to_string_lossy()),
    );
    let started = Instant::now();
    let hung = detect(Cli::Claude, Some(hang), home, Duration::from_secs(1)).await;
    // Measured: about 1.1 s (the 1 s timeout plus node start). Five times that is the bound.
    assert!(started.elapsed() < Duration::from_secs(6), "took {:?}", started.elapsed());
    assert!(hung.version.is_none());
    assert!(hung.detail.as_deref().is_some_and(|d| d.contains("did not answer within 1 second")), "{:?}", hung.detail);

    let pid: u32 = std::fs::read_to_string(&pid_file).expect("the hanging script ran").trim().parse().expect("pid");
    let mut gone = false;
    for _ in 0..50 {
        let mut sys = sysinfo::System::new();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(pid)]), true);
        if sys.process(sysinfo::Pid::from_u32(pid)).is_none() {
            gone = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(gone, "the hanging CLI (pid {pid}) was killed with its tree");
}

#[test]
fn the_monitor_counts_children_in_the_tree() {
    use std::io::BufRead;
    let dir = tempfile::tempdir().expect("tempdir");
    let sleeper = dir.path().join("sleep.mjs");
    // The child says "ready" once node runs our script, so the test waits on that event, not on a guess.
    std::fs::write(&sleeper, "console.log('ready'); setTimeout(() => {}, 60000);").expect("script");
    let mut child = std::process::Command::new("node").arg(&sleeper).stdout(std::process::Stdio::piped()).spawn().expect("node");
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.take().expect("stdout")).read_line(&mut line).expect("ready line");
    assert_eq!(line.trim(), "ready");

    let mut monitor = ProcessMonitor::new(std::process::id());
    // Under load the process table can lag a moment behind; sample until the child shows up (bounded).
    let deadline = Instant::now() + Duration::from_secs(30);
    let sample = loop {
        let s = monitor.sample();
        if s.pids.contains(&child.id()) || Instant::now() > deadline {
            break s;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(sample.pids[0], std::process::id(), "the root comes first");
    assert!(sample.pids.contains(&child.id()), "child {} in {:?}", child.id(), sample.pids);
    assert!(sample.memory_mb > 1.0, "the tree has memory: {}", sample.memory_mb);
    assert!((0.0..=100.0).contains(&sample.cpu_percent));
}

#[tokio::test]
async fn app_info_reports_version_tree_memory_and_the_data_dir() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = SystemState::new(dir.path().join("data"), Arc::new(UsageStore::new()));
    let info = state.app_info().await;
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert!(!info.os.is_empty());
    assert!(info.memory_mb > 1.0, "{}", info.memory_mb);
    assert!(info.uptime_s < 60);
    assert!(info.data_dir.ends_with("/data") && !info.data_dir.contains('\\'), "{}", info.data_dir);
}

#[test]
fn keep_awake_turns_on_and_off_and_releases_on_drop() {
    let k = KeepAwake::new();
    assert!(!k.is_on());
    k.set(true).expect("on");
    assert!(k.is_on());
    k.set(true).expect("on twice is fine");
    k.set(false).expect("off");
    assert!(!k.is_on());
    k.set(true).expect("on again");
    drop(k);
}

fn sample(window: &str, at: i64, status: &str, source: QuotaSource) -> QuotaSample {
    QuotaSample { provider: ProviderKind::Claude, window: window.into(), utilization: Some(0.5), resets_at: Some(1_797_354_000), status: status.into(), source, at }
}

#[test]
fn usage_keeps_the_newest_sample_per_provider_and_window() {
    let store = UsageStore::new();
    assert!(store.snapshot().is_empty());
    store.record(sample("seven_day", 200, "allowed", QuotaSource::Observed));
    store.record(sample("seven_day", 100, "rejected", QuotaSource::Observed));
    store.record(sample("five_hour", 150, "allowed_warning", QuotaSource::Estimated));
    let mut codex = sample("five_hour", 10, "allowed", QuotaSource::Observed);
    codex.provider = ProviderKind::Codex;
    store.record(codex);
    let snap = store.snapshot();
    let keys: Vec<(ProviderKind, &str, &str)> = snap.iter().map(|s| (s.provider, s.window.as_str(), s.status.as_str())).collect();
    assert_eq!(
        keys,
        vec![
            (ProviderKind::Claude, "five_hour", "allowed_warning"),
            (ProviderKind::Claude, "seven_day", "allowed"),
            (ProviderKind::Codex, "five_hour", "allowed"),
        ]
    );
    assert_eq!(snap[0].source, QuotaSource::Estimated, "the label travels with the sample");
}

#[test]
fn owner_data_overrides_replace_the_real_folders() {
    assert_eq!(claude_home_from(Some("T:/fake-claude".into())), PathBuf::from("T:/fake-claude"));
    assert_eq!(data_dir_from(Some("T:/fake-data".into()), Some(PathBuf::from("C:/real"))), PathBuf::from("T:/fake-data"));
    assert_eq!(data_dir_from(None, Some(PathBuf::from("C:/real"))), PathBuf::from("C:/real"));
}

#[test]
fn notification_clicks_map_back_to_their_chat_or_job() {
    use longhaul_app_lib::system::NotificationTarget;
    let target = |kind: &str, id: &str| NotificationTarget { kind: kind.into(), id: id.into() };
    let t = longhaul_app_lib::system::NotifyTargets::default();
    let a = t.remember(target("chat", "1"));
    let b = t.remember(target("job", "r7"));
    assert_ne!(a, b);
    assert_eq!(t.target(a), Some(target("chat", "1")));
    assert_eq!(t.target(b), Some(target("job", "r7")));
    for i in 0..150 {
        t.remember(target("chat", &format!("x{i}")));
    }
    assert_eq!(t.target(a), None, "old targets are dropped (bounded)");
    assert_eq!(t.target(9_999), None);

    // The click event payload is exactly what Shell.svelte's openTarget reads.
    let json = serde_json::to_value(target("job", "r7")).expect("json");
    assert_eq!(json, serde_json::json!({ "kind": "job", "id": "r7" }));
    assert_eq!(longhaul_app_lib::system::NOTIFICATION_CLICK_EVENT, "app://notification-click");

    // Only chats and jobs, with a short trimmed id.
    assert_eq!(target(" chat ", " c1 ").cleaned(), Some(target("chat", "c1")));
    assert_eq!(target("file", "x").cleaned(), None);
    assert_eq!(target("job", "  ").cleaned(), None);
    assert_eq!(target("job", &"y".repeat(500)).cleaned().map(|t| t.id.len()), Some(200));
}
