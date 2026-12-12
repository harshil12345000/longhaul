//! Bug: an account showed "not signed in" while chats on it still worked, and two or more accounts could not
//! chat at the same time. Proves, with the fake CLI and temp folders only:
//! - three chats on three accounts (two added ones and the default login) run AT THE SAME TIME, each child on its
//!   own config folder, and `chat_start` reports the account it really applied;
//! - a chat on an added account that its CLI says is not signed in is REFUSED in plain words and no chat process
//!   starts (never a silent fallback to another account);
//! - the sign in check asks the CLI with that account's folder (`claude auth status`), and a CLI that cannot be
//!   asked does not block the chat.

use longhaul_app_lib::accounts::{AccountUsageStore, AccountsCore, CLAUDE_DEFAULT};
use longhaul_app_lib::chat::{ChatConfig, ChatManager, ChatSink};
use longhaul_app_lib::dto::{ChatEvent, ChatStartOpts};
use longhaul_app_lib::settings::SettingsState;
use longhaul_app_lib::system::proc::Launcher;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

const WAIT: Duration = Duration::from_secs(30);

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/longhaul-provider/tests/fixtures/claude")
}

struct World {
    dir: tempfile::TempDir,
    data: PathBuf,
    log: PathBuf,
    claude_home: PathBuf,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = dir.path().join("app-data");
        let claude_home = dir.path().join("default-claude");
        std::fs::create_dir_all(&data).expect("data");
        std::fs::create_dir_all(&claude_home).expect("home");
        let log = dir.path().join("fake.log");
        Self { dir, data, log, claude_home }
    }

    fn launcher(&self) -> Launcher {
        Launcher {
            program: PathBuf::from("node"),
            prefix_args: vec![
                Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/chat_fixtures/fake_accounts_cli.mjs").to_string_lossy().into_owned(),
                "claude".into(),
                fixtures_dir().to_string_lossy().into_owned(),
                self.log.to_string_lossy().into_owned(),
                self.claude_home.to_string_lossy().into_owned(),
                "--".into(),
            ],
        }
    }

    fn core(&self) -> AccountsCore {
        AccountsCore {
            data_dir: self.data.clone(),
            claude: Some(self.launcher()),
            codex: None,
            claude_home: self.claude_home.clone(),
            codex_home: self.dir.path().join("default-codex"),
            status_timeout: Duration::from_secs(20),
            emails: Default::default(),
        }
    }

    /// An EMPTY marker where the CLI keeps its sign in: the fake then answers "signed in" (no real credentials).
    fn sign_in(&self, folder: &Path) {
        std::fs::write(folder.join(".credentials.json"), "{}").expect("marker");
    }

    fn chat_starts(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|v| v["argv"].as_array().is_some_and(|a| a.iter().any(|x| x == "-p")))
            .collect()
    }

    fn status_calls(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|v| v["argv"].as_array().is_some_and(|a| a.first().is_some_and(|x| x == "auth")))
            .collect()
    }
}

fn opts(cwd: &Path, account: Option<&str>) -> ChatStartOpts {
    ChatStartOpts {
        cwd: cwd.to_string_lossy().into_owned(),
        model: Some("haiku".into()),
        effort: Some("low".into()),
        permission_mode: Some("default".into()),
        resume_session: None,
        append_system_prompt: None,
        allowed_tools: vec![],
        add_dirs: vec![],
        lean: false,
        account_id: account.map(String::from),
        style_brief: None,
    }
}

fn collector() -> (ChatSink, mpsc::UnboundedReceiver<ChatEvent>) {
    let (tx, rx) = mpsc::unbounded_channel();
    (
        Arc::new(move |e| {
            let _ = tx.send(e);
        }),
        rx,
    )
}

async fn until_result(rx: &mut mpsc::UnboundedReceiver<ChatEvent>) {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let e = tokio::time::timeout_at(deadline, rx.recv()).await.expect("timed out waiting for the turn result").expect("open");
        if matches!(e, ChatEvent::TurnResult { .. }) {
            return;
        }
    }
}

fn gated_manager(w: &World, core: &AccountsCore, settings: &SettingsState) -> ChatManager {
    ChatManager::new(ChatConfig { launcher: Some(w.launcher()), claude_home: w.claude_home.clone() })
        .with_accounts(core.resolver(settings.clone()), Arc::new(AccountUsageStore::default()))
        .with_sign_in_check(core.sign_in_check())
}

#[tokio::test]
async fn three_chats_on_three_accounts_run_at_the_same_time_each_on_its_own_folder() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings_state();
    let work = core.add(settings.store(), "claude", "work").expect("add work");
    let personal = core.add(settings.store(), "claude", "personal").expect("add personal");
    let work_dir = PathBuf::from(work.config_dir.clone().expect("dir"));
    let personal_dir = PathBuf::from(personal.config_dir.clone().expect("dir"));
    w.sign_in(&work_dir);
    w.sign_in(&personal_dir);
    w.sign_in(&w.claude_home);
    let mgr = gated_manager(&w, &core, &settings);
    let cwd = w.dir.path().join("project");
    std::fs::create_dir_all(&cwd).expect("cwd");

    // All three start at once, in the SAME project folder (the owner's case).
    let (s1, mut r1) = collector();
    let (s2, mut r2) = collector();
    let (s3, mut r3) = collector();
    let (a, b, c) = tokio::join!(
        mgr.start(opts(&cwd, Some(&work.id)), s1),
        mgr.start(opts(&cwd, Some(CLAUDE_DEFAULT)), s2),
        mgr.start(opts(&cwd, Some(&personal.id)), s3),
    );
    let (a, b, c) = (a.expect("work starts"), b.expect("default starts"), c.expect("personal starts"));
    assert_eq!(a.account_id.as_deref(), Some(work.id.as_str()), "chat_start reports the account it applied");
    assert_eq!(b.account_id.as_deref(), Some(CLAUDE_DEFAULT));
    assert_eq!(c.account_id.as_deref(), Some(personal.id.as_str()));

    let (x, y, z) = tokio::join!(mgr.send(&a.chat_id, "one", vec![]), mgr.send(&b.chat_id, "two", vec![]), mgr.send(&c.chat_id, "three", vec![]));
    x.expect("send work");
    y.expect("send default");
    z.expect("send personal");
    tokio::join!(until_result(&mut r1), until_result(&mut r2), until_result(&mut r3));

    let starts = w.chat_starts();
    assert_eq!(starts.len(), 3, "one child per chat: {starts:?}");
    let folders: HashSet<Option<PathBuf>> = starts.iter().map(|v| v["config_dir"].as_str().map(PathBuf::from)).collect();
    let want: HashSet<Option<PathBuf>> = [Some(work_dir), Some(personal_dir), None].into_iter().collect();
    assert_eq!(folders, want, "each chat child got its own account folder (default: none)");
    mgr.close_all();
}

#[tokio::test]
async fn a_chat_on_a_signed_out_account_is_refused_and_nothing_starts() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings_state();
    let personal = core.add(settings.store(), "claude", "personal").expect("add");
    let mgr = gated_manager(&w, &core, &settings);
    let cwd = w.dir.path().join("project");
    std::fs::create_dir_all(&cwd).expect("cwd");

    let (sink, _rx) = collector();
    let err = mgr.start(opts(&cwd, Some(&personal.id)), sink).await.expect_err("a signed out account must not start");
    let msg = err.for_ui();
    assert!(msg.contains("Claude · personal is not signed in"), "{msg}");
    assert!(msg.contains("will not use another account"), "says there is no fallback: {msg}");
    assert!(w.chat_starts().is_empty(), "no chat process started: {:?}", w.chat_starts());
    let asked = w.status_calls();
    assert_eq!(asked.len(), 1, "the CLI was asked once");
    assert_eq!(asked[0]["config_dir"].as_str().map(PathBuf::from), personal.config_dir.as_deref().map(PathBuf::from), "asked with that account's folder");

    // Signed in now (the person used Sign in): the next start goes through, on that account.
    w.sign_in(Path::new(personal.config_dir.as_deref().expect("dir")));
    let (sink, mut rx) = collector();
    let info = mgr.start(opts(&cwd, Some(&personal.id)), sink).await.expect("starts once signed in");
    assert_eq!(info.account_id.as_deref(), Some(personal.id.as_str()));
    mgr.send(&info.chat_id, "hi", vec![]).await.expect("send");
    until_result(&mut rx).await;
    assert_eq!(w.chat_starts().len(), 1);
    mgr.close_all();
}

#[tokio::test]
async fn the_default_login_is_not_gated_and_a_cli_that_cannot_answer_does_not_block() {
    let w = World::new();
    let mut core = w.core();
    let settings = w.settings_state();
    let work = core.add(settings.store(), "claude", "work").expect("add");
    let cwd = w.dir.path().join("project");
    std::fs::create_dir_all(&cwd).expect("cwd");

    // Default login: never asked (it may use an API key from the environment).
    let mgr = gated_manager(&w, &core, &settings);
    let (sink, _rx) = collector();
    let info = mgr.start(opts(&cwd, None), sink).await.expect("default starts");
    assert_eq!(info.account_id.as_deref(), Some(CLAUDE_DEFAULT));
    assert!(w.status_calls().is_empty(), "the default login is not asked");
    mgr.close_all();

    // A status command that cannot run: unknown, so the chat is not blocked (the CLI itself then says what is wrong).
    core.claude = Some(Launcher::new(w.dir.path().join("no-such-cli.exe")));
    let chats = ChatManager::new(ChatConfig { launcher: Some(w.launcher()), claude_home: w.claude_home.clone() })
        .with_accounts(core.resolver(settings.clone()), Arc::new(AccountUsageStore::default()))
        .with_sign_in_check(core.sign_in_check());
    let (sink, _rx) = collector();
    let info = chats.start(opts(&cwd, Some(&work.id)), sink).await.expect("unknown status does not block");
    assert_eq!(info.account_id.as_deref(), Some(work.id.as_str()));
    chats.close_all();
}

impl World {
    fn settings_state(&self) -> SettingsState {
        SettingsState::with_dir(self.data.clone())
    }
}
