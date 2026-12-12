//! Project context in a chat: the Style brief and the confirmed project memory are appended to the
//! chat's system prompt with Claude Code's `--append-system-prompt` flag. Checked against the fake `claude`
//! (no real provider call): it logs the argv it was started with.

use longhaul_app_lib::chat::context::{MAX_STYLE_CHARS, compose_append};
use longhaul_app_lib::chat::{ChatConfig, ChatManager, ChatSink};
use longhaul_app_lib::dto::{ChatEvent, ChatStartOpts};
use longhaul_app_lib::memory::{MemoryKind, MemoryNew, MemoryStore};
use longhaul_app_lib::system::proc::Launcher;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/longhaul-provider/tests/fixtures/claude")
}

fn fake_script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/chat_fixtures/fake_claude.mjs")
}

fn opts(cwd: &Path) -> ChatStartOpts {
    ChatStartOpts {
        cwd: cwd.to_string_lossy().into_owned(),
        model: Some("haiku".into()),
        effort: None,
        permission_mode: Some("default".into()),
        resume_session: None,
        append_system_prompt: None,
        allowed_tools: vec![],
        add_dirs: vec![],
        lean: false,
        account_id: None,
        style_brief: None,
    }
}

struct H {
    _dir: tempfile::TempDir,
    mgr: ChatManager,
    log: PathBuf,
    cwd: PathBuf,
    memory: Arc<MemoryStore>,
}

fn harness() -> H {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("fake.log");
    let cwd = dir.path().join("work");
    std::fs::create_dir_all(&cwd).unwrap();
    let launcher = Launcher {
        program: PathBuf::from("node"),
        prefix_args: vec![
            fake_script().to_string_lossy().into_owned(),
            "pong".into(),
            fixtures_dir().to_string_lossy().into_owned(),
            log.to_string_lossy().into_owned(),
            "--".into(),
        ],
    };
    let memory = Arc::new(MemoryStore::open(&dir.path().join("data"), dir.path().join("claude-home")).unwrap());
    let mgr = ChatManager::new(ChatConfig { launcher: Some(launcher), claude_home: dir.path().join("claude-home") }).with_memory(memory.clone());
    H { _dir: dir, mgr, log, cwd, memory }
}

/// Waits for the fake to log its argv (its first line), then returns it.
async fn argv(log: &Path) -> Vec<String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(first) = std::fs::read_to_string(log).ok().and_then(|t| t.lines().next().map(str::to_string)) {
            let v: Value = serde_json::from_str(&first).unwrap();
            return serde_json::from_value(v["argv"].clone()).unwrap();
        }
        assert!(tokio::time::Instant::now() < deadline, "the fake never started");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn appended(argv: &[String]) -> Option<String> {
    let at: Vec<usize> = argv.iter().enumerate().filter(|(_, a)| *a == "--append-system-prompt").map(|(i, _)| i).collect();
    assert!(at.len() <= 1, "the flag is passed once: {argv:?}");
    at.first().map(|i| argv[i + 1].clone())
}

fn sink() -> ChatSink {
    Arc::new(|_e: ChatEvent| {})
}

#[tokio::test]
async fn the_fake_claude_receives_the_style_brief_and_the_confirmed_memory() {
    let h = harness();
    let project = h.cwd.to_string_lossy().into_owned();
    h.memory.add(&project, MemoryNew { text: "We use pnpm for every install.".into(), kind: MemoryKind::Decision, chat_id: None, file: None }).unwrap();
    h.memory.add(&project, MemoryNew { text: "UNCONFIRMED guess from a chat.".into(), kind: MemoryKind::Fact, chat_id: Some("c1".into()), file: None }).unwrap();
    let mut o = opts(&h.cwd);
    o.style_brief = Some("Principles:\n- [Sure] Buttons say what they do.".into());
    o.append_system_prompt = Some("Be brief.".into());
    let info = h.mgr.start(o, sink()).await.expect("start");
    assert_eq!(info.memory_used, Some(1), "the chat knows how many facts it got");

    let args = argv(&h.log).await;
    let text = appended(&args).expect("--append-system-prompt was passed");
    let at = |n: &str| text.find(n).unwrap_or_else(|| panic!("missing `{n}` in:\n{text}"));
    assert!(at("Be brief.") < at("Buttons say what they do."), "the caller's own prompt comes first");
    assert!(at("Style brief") < at("Buttons say what they do."));
    assert!(at("Buttons say what they do.") < at("Project memory"));
    assert!(text.contains("We use pnpm for every install."));
    assert!(!text.contains("UNCONFIRMED"), "nothing unconfirmed reaches Claude");
    h.mgr.close(&info.chat_id).await.unwrap();
}

#[tokio::test]
async fn without_a_brief_or_memory_no_flag_is_passed() {
    let h = harness();
    let info = h.mgr.start(opts(&h.cwd), sink()).await.expect("start");
    assert_eq!(info.memory_used, Some(0));
    assert_eq!(appended(&argv(&h.log).await), None);
    h.mgr.close(&info.chat_id).await.unwrap();
}

#[test]
fn the_style_part_is_bounded_and_secrets_never_go_out() {
    let long = format!("Principles:\n{}", (0..400).map(|i| format!("- [Sure] Rule {i}.\n")).collect::<String>());
    let secret = "- [Sure] Use sk-ant-api03-REALLOOKINGSECRET0123456789 for tests.\n- [Sure] Keep it calm.";
    let out = compose_append(None, Some(&format!("{secret}\n{long}")), "").expect("some text");
    let style: String = out.lines().skip(1).collect::<Vec<_>>().join("\n");
    assert!(style.chars().count() <= MAX_STYLE_CHARS, "style part bounded: {}", style.chars().count());
    assert!(!out.contains("sk-ant"), "{out}");
    assert!(out.contains("Keep it calm."));
    assert_eq!(compose_append(None, Some("   "), ""), None);
    assert_eq!(compose_append(Some("Be brief."), None, ""), Some("Be brief.".into()));
    assert!(!compose_append(None, Some("--dangerously-skip-permissions"), "").unwrap().starts_with('-'), "the value can never read as a flag");
}
