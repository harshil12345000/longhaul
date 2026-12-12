//! Provider accounts: settings validation and round trip, add,
//! rename and remove (deletes only `<app data>/accounts/<id>`), status asked from a fake CLI, the login
//! plan, a chat started on an account, "Continue on <account>" copying the transcript between config
//! folders, usage per account, and the provider test on an account. Everything runs in temp folders with
//! the fake CLI in `tests/chat_fixtures/fake_accounts_cli.mjs`; no real CLI, login or provider is used.

use longhaul_app_lib::accounts::{
    AccountKind, AccountUsageStore, AccountsCore, CLAUDE_DEFAULT, CLAUDE_OVERRIDES, CODEX_DEFAULT, ResolvedAccount, copy_transcript,
    is_account_dir,
};
use longhaul_app_lib::chat::{ChatConfig, ChatManager, ChatSink};
use longhaul_app_lib::dto::{ChatEvent, ChatStartOpts};
use longhaul_app_lib::settings::{SETTINGS_FILE, SettingsState, SettingsStore};
use longhaul_app_lib::system::proc::Launcher;
use longhaul_app_lib::system::provider_test::{ProviderTestSpec, ProviderTester};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/longhaul-provider/tests/fixtures/claude")
}

fn fake_cli() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/chat_fixtures/fake_accounts_cli.mjs")
}

/// A temp app data folder, default homes for both CLIs, fake CLIs and a log of every fake start.
struct World {
    dir: tempfile::TempDir,
    data: PathBuf,
    log: PathBuf,
    claude_home: PathBuf,
    codex_home: PathBuf,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = dir.path().join("app-data");
        let claude_home = dir.path().join("default-claude");
        let codex_home = dir.path().join("default-codex");
        for d in [&data, &claude_home, &codex_home] {
            std::fs::create_dir_all(d).expect("dir");
        }
        let log = dir.path().join("fake.log");
        Self { dir, data, log, claude_home, codex_home }
    }

    fn launcher(&self, which: &str) -> Launcher {
        let home = if which == "codex" { &self.codex_home } else { &self.claude_home };
        Launcher {
            program: PathBuf::from("node"),
            prefix_args: vec![
                fake_cli().to_string_lossy().into_owned(),
                which.to_string(),
                fixtures_dir().to_string_lossy().into_owned(),
                self.log.to_string_lossy().into_owned(),
                home.to_string_lossy().into_owned(),
                "--".to_string(),
            ],
        }
    }

    fn core(&self) -> AccountsCore {
        AccountsCore {
            data_dir: self.data.clone(),
            claude: Some(self.launcher("claude")),
            codex: Some(self.launcher("codex")),
            claude_home: self.claude_home.clone(),
            codex_home: self.codex_home.clone(),
            status_timeout: Duration::from_secs(20),
            emails: Default::default(),
        }
    }

    fn settings(&self) -> SettingsState {
        SettingsState::with_dir(self.data.clone())
    }

    fn logged(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }
}

// ------------------------------------------------------------------------------------------------
// Settings: providers.accounts
// ------------------------------------------------------------------------------------------------

#[test]
fn old_settings_without_accounts_load_with_none() {
    let w = World::new();
    std::fs::write(w.data.join(SETTINGS_FILE), r#"{"providers":{"claude_path":"","codex_path":"","default_chat_model":"opus","default_effort":"high","default_permission_mode":"default","fallback_model":""}}"#)
        .expect("write");
    let s = SettingsStore::open(&w.data).get();
    assert!(s.providers.accounts.is_empty());
    assert_eq!(s.providers.default_chat_model, "opus", "the rest of the file is kept");
}

#[test]
fn accounts_round_trip_through_the_settings_file() {
    let w = World::new();
    let dir = w.data.join("accounts").join("claude-aaaa1111");
    let store = SettingsStore::open(&w.data);
    store
        .set(json!({"providers": {"accounts": [{"id": "claude-aaaa1111", "kind": "claude", "label": "  work  ", "config_dir": dir.to_string_lossy()}]}}))
        .expect("valid account is stored");
    let reopened = SettingsStore::open(&w.data).get();
    assert_eq!(reopened.providers.accounts.len(), 1);
    let a = &reopened.providers.accounts[0];
    assert_eq!((a.id.as_str(), a.kind.as_str(), a.label.as_str()), ("claude-aaaa1111", "claude", "work"), "label trimmed and kept");
    assert_eq!(a.config_dir.as_deref().map(PathBuf::from), Some(dir));
    let file: Value = serde_json::from_str(&std::fs::read_to_string(w.data.join(SETTINGS_FILE)).expect("file")).expect("json");
    let text = file["providers"]["accounts"].to_string();
    assert_eq!(file["providers"]["accounts"][0].as_object().map(|o| o.len()), Some(4), "id, kind, label, config_dir and nothing else");
    for secret_word in ["token", "password", "credential", "apiKey"] {
        assert!(!text.contains(secret_word), "the settings file holds paths only, found `{secret_word}`");
    }
}

#[test]
fn the_settings_rules_refuse_bad_accounts_as_a_whole() {
    let w = World::new();
    let store = SettingsStore::open(&w.data);
    let ok_dir = w.data.join("accounts").join("claude-aaaa1111");
    let entry = |id: &str, kind: &str, label: &str, dir: Option<String>| json!({"id": id, "kind": kind, "label": label, "config_dir": dir});
    let good = entry("claude-aaaa1111", "claude", "work", Some(ok_dir.to_string_lossy().into_owned()));
    let cases: Vec<(&str, Value)> = vec![
        ("empty label", json!([entry("claude-b", "claude", "   ", None)])),
        ("label over 40 characters", json!([entry("claude-b", "claude", &"x".repeat(41), None)])),
        ("label Default is the CLI's own login", json!([entry("claude-b", "claude", "default", None)])),
        ("same label twice for one kind", json!([good.clone(), entry("claude-b", "claude", "WORK", None)])),
        ("unknown kind", json!([entry("gemini-b", "gemini", "x", None)])),
        ("folder outside the accounts folder", json!([entry("claude-b", "claude", "x", Some(w.dir.path().join("elsewhere").to_string_lossy().into_owned()))])),
        ("folder of another id", json!([entry("claude-b", "claude", "x", Some(ok_dir.to_string_lossy().into_owned()))])),
        ("folder escaping with ..", json!([entry("claude-b", "claude", "x", Some(w.data.join("accounts").join("..").join("claude-b").to_string_lossy().into_owned()))])),
        ("reserved default id", json!([entry(CLAUDE_DEFAULT, "claude", "x", None)])),
        ("bad id", json!([entry("Claude B", "claude", "x", None)])),
    ];
    for (why, accounts) in cases {
        let err = store.set(json!({"providers": {"accounts": accounts}})).expect_err(why);
        assert!(err.to_string().contains("providers.accounts"), "{why}: {err}");
        assert!(store.get().providers.accounts.is_empty(), "{why}: nothing stored");
    }
    // The same label for different kinds is fine.
    store
        .set(json!({"providers": {"accounts": [good, entry("codex-b", "codex", "work", None)]}}))
        .expect("Claude work and Codex work can both exist");
}

#[test]
fn a_hand_edited_file_keeps_only_the_valid_accounts() {
    let w = World::new();
    let ok_dir = w.data.join("accounts").join("claude-aaaa1111");
    let doc = json!({"providers": {"accounts": [
        {"id": "claude-aaaa1111", "kind": "claude", "label": "work", "config_dir": ok_dir.to_string_lossy()},
        {"id": "claude-evil", "kind": "claude", "label": "evil", "config_dir": "C:/Windows"},
        {"id": "claude-dupe", "kind": "claude", "label": "Work", "config_dir": null}
    ]}});
    std::fs::write(w.data.join(SETTINGS_FILE), doc.to_string()).expect("write");
    let ids: Vec<String> = SettingsStore::open(&w.data).get().providers.accounts.into_iter().map(|a| a.id).collect();
    assert_eq!(ids, vec!["claude-aaaa1111"]);
}

#[test]
fn account_folders_must_be_exactly_root_slash_id() {
    let root = std::env::temp_dir().join("lh-acc-root").join("accounts");
    assert!(is_account_dir(&root, "claude-1", &root.join("claude-1")));
    assert!(!is_account_dir(&root, "claude-1", &root.join("claude-2")));
    assert!(!is_account_dir(&root, "claude-1", &root.join("claude-1").join("deeper")));
    assert!(!is_account_dir(&root, "claude-1", &root));
    assert!(!is_account_dir(&root, "claude-1", &root.join("..").join("claude-1")));
    assert!(!is_account_dir(&root, "claude-1", Path::new("accounts/claude-1")), "relative paths are refused");
    assert!(!is_account_dir(&root, "../x", &root.join("../x")));
}

// ------------------------------------------------------------------------------------------------
// Add, list, rename, remove
// ------------------------------------------------------------------------------------------------

#[test]
fn add_list_rename_and_remove_with_the_folder_only_on_confirm() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings();
    let store = settings.store();

    let list = core.list(store);
    let ids: Vec<&str> = list.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, vec![CLAUDE_DEFAULT, CODEX_DEFAULT], "default logins first, synthesized");
    assert!(list.iter().all(|a| a.label == "Default" && a.config_dir.is_none()));

    let work = core.add(store, "claude", "work").expect("add work");
    let personal = core.add(store, "claude", "personal").expect("add personal");
    assert!(work.id.starts_with("claude-") && work.id != personal.id);
    let work_dir = PathBuf::from(work.config_dir.clone().expect("folder"));
    assert!(work_dir.is_dir(), "the account folder is created");
    assert!(is_account_dir(&w.data.join("accounts"), &work.id, &work_dir), "inside <app data>/accounts/<id>");
    assert_eq!(work.signed_in, Some(false), "a new account is not signed in");
    assert!(core.add(store, "claude", "Work").is_err(), "labels are unique per kind");
    assert!(core.add(store, "claude", "Default").is_err(), "Default is reserved");
    assert!(core.add(store, "gemini", "x").is_err());
    core.add(store, "codex", "work").expect("the same label on another kind is fine");

    let labels: Vec<String> = core.list(store).iter().map(|a| format!("{}:{}", a.kind, a.label)).collect();
    assert_eq!(labels, vec!["claude:Default", "codex:Default", "claude:work", "claude:personal", "codex:work"]);

    let renamed = core.rename(store, &work.id, "  job ").expect("rename");
    assert_eq!(renamed.label, "job");
    assert!(core.rename(store, CLAUDE_DEFAULT, "x").is_err(), "the default login keeps its name");
    assert!(core.rename(store, &work.id, "personal").is_err(), "no duplicate after rename");

    // A file in the folder stands for a login; removing without confirm keeps the folder.
    std::fs::write(work_dir.join("marker.txt"), "x").expect("marker");
    core.remove(store, &work.id, false).expect("remove entry");
    assert!(work_dir.join("marker.txt").is_file(), "no confirm, no delete");
    assert!(core.resolve(store, &work.id).is_err(), "the entry is gone");

    let personal_dir = PathBuf::from(personal.config_dir.clone().expect("folder"));
    std::fs::write(personal_dir.join("marker.txt"), "x").expect("marker");
    let outside = w.dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("outside");
    std::fs::write(outside.join("keep.txt"), "x").expect("keep");
    core.remove(store, &personal.id, true).expect("remove with confirm");
    assert!(!personal_dir.exists(), "confirmed: the account folder is deleted");
    assert!(outside.join("keep.txt").is_file() && w.claude_home.is_dir() && w.data.join("accounts").is_dir(), "nothing else is touched");
    assert!(core.remove(store, CLAUDE_DEFAULT, true).is_err(), "the default login is never removed");
}

#[test]
fn remove_never_deletes_a_folder_outside_the_accounts_folder_even_if_the_file_points_there() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings();
    let store = settings.store();
    let a = core.add(store, "claude", "work").expect("add");
    // A hand edit pointing the account somewhere else is dropped on load, so it can never be deleted.
    let victim = w.dir.path().join("victim");
    std::fs::create_dir_all(&victim).expect("victim");
    let doc = json!({"providers": {"accounts": [{"id": a.id, "kind": "claude", "label": "work", "config_dir": victim.to_string_lossy()}]}});
    std::fs::write(w.data.join(SETTINGS_FILE), doc.to_string()).expect("write");
    let fresh = SettingsStore::open(&w.data);
    assert!(fresh.get().providers.accounts.is_empty(), "the bad entry is not loaded");
    assert!(core.remove(&fresh, &a.id, true).is_err());
    assert!(victim.is_dir(), "the outside folder still exists");
}

// ------------------------------------------------------------------------------------------------
// Status and sign in
// ------------------------------------------------------------------------------------------------

#[tokio::test]
async fn status_asks_the_cli_with_the_account_folder_set() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings();
    let store = settings.store();
    let work = core.add(store, "claude", "work").expect("add");
    let cx = core.add(store, "codex", "second").expect("add codex");

    let s = core.status(store, &work.id).await.expect("status");
    assert!(!s.signed_in, "{s:?}");
    // Signing in writes the credentials file; the test only creates an empty one.
    let dir = PathBuf::from(work.config_dir.clone().expect("dir"));
    std::fs::write(dir.join(".credentials.json"), "").expect("cred");
    let s = core.status(store, &work.id).await.expect("status");
    assert!(s.signed_in, "{s:?}");
    assert_eq!(s.detail, "Signed in.");

    let d = core.status(store, CLAUDE_DEFAULT).await.expect("default status");
    assert!(!d.signed_in, "the default login is checked in its own home, not the account's");

    let c = core.status(store, &cx.id).await.expect("codex status");
    assert!(!c.signed_in);
    std::fs::write(PathBuf::from(cx.config_dir.clone().expect("dir")).join("auth.json"), "").expect("auth");
    assert!(core.status(store, &cx.id).await.expect("codex status").signed_in);

    let starts = w.logged();
    let claude_starts: Vec<&Value> = starts.iter().filter(|v| v["which"] == "claude").collect();
    assert_eq!(claude_starts[0]["argv"], json!(["auth", "status", "--json"]));
    assert_eq!(claude_starts[0]["config_dir"].as_str().map(PathBuf::from), Some(dir.clone()), "CLAUDE_CONFIG_DIR is the account folder");
    assert!(claude_starts[2]["config_dir"].is_null(), "the default login gets no folder variable");
    let codex_start = starts.iter().find(|v| v["which"] == "codex").expect("codex asked");
    assert_eq!(codex_start["argv"], json!(["login", "status"]));
    assert_eq!(codex_start["config_dir"].as_str().map(PathBuf::from), cx.config_dir.as_deref().map(PathBuf::from), "CODEX_HOME is the account folder");
}

#[tokio::test]
async fn status_without_the_cli_falls_back_to_the_credentials_file_existing() {
    let w = World::new();
    let mut core = w.core();
    core.claude = Some(Launcher::new(w.dir.path().join("no-such-claude.exe")));
    let settings = w.settings();
    let store = settings.store();
    let work = core.add(store, "claude", "work").expect("add");
    let s = core.status(store, &work.id).await.expect("status");
    assert!(!s.signed_in && s.detail.contains("Not signed in"), "{s:?}");
}

// ---- The signed in email (read from the CLI's own status answer, never from a credentials file) ----

#[test]
fn the_email_is_parsed_from_the_status_answer() {
    use longhaul_app_lib::accounts::parse_claude_email as p;
    assert_eq!(p(r#"{"loggedIn":true,"email":"jane@example.com"}"#).as_deref(), Some("jane@example.com"));
    // Extra fields are ignored; padding is trimmed.
    assert_eq!(p("{\n \"loggedIn\": true, \"orgName\": \"Acme\", \"subscriptionType\": \"max\", \"email\": \"  a@example.com \"\n}\n").as_deref(), Some("a@example.com"));
    // Missing, empty, wrong type, not an address, garbage, empty output: nothing.
    assert_eq!(p(r#"{"loggedIn":true}"#), None);
    assert_eq!(p(r#"{"loggedIn":true,"email":""}"#), None);
    assert_eq!(p(r#"{"loggedIn":true,"email":42}"#), None);
    assert_eq!(p(r#"{"loggedIn":true,"email":"not an address"}"#), None);
    assert_eq!(p(r#"{"loggedIn":true,"email":"a b@example.com"}"#), None);
    assert_eq!(p("Logged in as jane@example.com"), None, "only the JSON field counts, never a scan of text");
    assert_eq!(p("<<garbage"), None);
    assert_eq!(p(""), None);
}

#[tokio::test]
async fn status_reports_the_email_and_the_list_shows_it_after_a_status_check() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings();
    let store = settings.store();
    let work = core.add(store, "claude", "work").expect("add");
    assert_eq!(work.email, None, "nothing is known before the CLI was asked");
    let s = core.status(store, &work.id).await.expect("status");
    assert!(!s.signed_in);
    assert_eq!(s.email, None, "signed out: no email");
    let dir = PathBuf::from(work.config_dir.clone().expect("dir"));
    std::fs::write(dir.join(".credentials.json"), "").expect("cred");
    let s = core.status(store, &work.id).await.expect("status");
    assert_eq!(s.email.as_deref(), Some(format!("{}@example.com", work.id).as_str()), "{s:?}");
    // Read once, kept in memory for the session: the list now carries it, the settings file never does.
    let listed = core.list(store).into_iter().find(|a| a.id == work.id).expect("listed");
    assert_eq!(listed.email, s.email);
    let file = std::fs::read_to_string(w.data.join(SETTINGS_FILE)).unwrap_or_default();
    assert!(!file.contains("@example.com"), "the email is never stored in settings");
    // Signing out drops it again.
    std::fs::remove_file(dir.join(".credentials.json")).expect("remove");
    assert_eq!(core.status(store, &work.id).await.expect("status").email, None);
    assert_eq!(core.list(store).into_iter().find(|a| a.id == work.id).expect("listed").email, None);
}

#[tokio::test]
async fn codex_never_gets_an_email_and_a_failing_cli_gives_none() {
    let w = World::new();
    let mut core = w.core();
    let settings = w.settings();
    let store = settings.store();
    let cx = core.add(store, "codex", "second").expect("add codex");
    std::fs::write(PathBuf::from(cx.config_dir.clone().expect("dir")).join("auth.json"), "").expect("auth");
    let s = core.status(store, &cx.id).await.expect("codex status");
    assert!(s.signed_in);
    assert_eq!(s.email, None, "`codex login status` prints no address and auth.json is never opened");
    // The CLI cannot be started at all: no email, and the signed in fallback still works.
    core.claude = Some(Launcher::new(w.dir.path().join("no-such-claude.exe")));
    let work = core.add(store, "claude", "work").expect("add");
    std::fs::write(PathBuf::from(work.config_dir.clone().expect("dir")).join(".credentials.json"), "").expect("cred");
    let s = core.status(store, &work.id).await.expect("status");
    assert!(s.signed_in);
    assert_eq!(s.email, None);
}

#[test]
fn the_login_plan_sets_only_the_account_folder_and_types_the_cli_login() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings();
    let store = settings.store();
    let work = core.add(store, "claude", "work").expect("add");
    let (opts, command) = core.login_plan(store, &work.id, 100, 30).expect("plan");
    assert_eq!(command, "claude auth login");
    assert_eq!(opts.env, vec![("CLAUDE_CONFIG_DIR".to_string(), work.config_dir.clone().expect("dir").replace('/', std::path::MAIN_SEPARATOR_STR))]);
    assert_eq!((opts.cols, opts.rows), (100, 30));
    let (opts, command) = core.login_plan(store, CODEX_DEFAULT, 80, 24).expect("default plan");
    assert_eq!(command, "codex login");
    assert!(opts.env.is_empty(), "the default login runs with the normal environment");
    assert!(core.login_plan(store, "claude-gone", 80, 24).is_err());
}

#[test]
fn a_non_default_claude_account_drops_the_variables_that_would_override_its_login() {
    let a = ResolvedAccount { id: "claude-x".into(), kind: AccountKind::Claude, label: "work".into(), config_dir: Some(PathBuf::from("C:/data/accounts/claude-x")) };
    assert_eq!(a.removes(), CLAUDE_OVERRIDES.to_vec());
    assert_eq!(a.env(), vec![("CLAUDE_CONFIG_DIR".into(), "C:/data/accounts/claude-x".into())]);
    let d = ResolvedAccount::default_of(AccountKind::Claude);
    assert!(d.removes().is_empty() && d.env().is_empty(), "the default login keeps the owner's environment as it is");
    assert_eq!(a.display(), "Claude · work");
}

// ------------------------------------------------------------------------------------------------
// Chats on accounts, Continue on, usage per account
// ------------------------------------------------------------------------------------------------

const WAIT: Duration = Duration::from_secs(25);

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

async fn until(rx: &mut mpsc::UnboundedReceiver<ChatEvent>, pred: impl Fn(&ChatEvent) -> bool) -> ChatEvent {
    let deadline = tokio::time::Instant::now() + WAIT;
    let mut seen = Vec::new();
    loop {
        let e = tokio::time::timeout_at(deadline, rx.recv()).await.unwrap_or_else(|_| panic!("timed out; saw {seen:?}")).expect("open");
        seen.push(format!("{e:?}").chars().take(80).collect::<String>());
        if pred(&e) {
            return e;
        }
    }
}

fn manager(w: &World, core: &AccountsCore, settings: &SettingsState, usage: Arc<AccountUsageStore>) -> ChatManager {
    ChatManager::new(ChatConfig { launcher: Some(w.launcher("claude")), claude_home: w.claude_home.clone() }).with_accounts(core.resolver(settings.clone()), usage)
}

#[tokio::test]
async fn a_chat_runs_on_its_account_and_records_usage_for_that_account() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings();
    let work = core.add(settings.store(), "claude", "work").expect("add");
    let cx = core.add(settings.store(), "codex", "c").expect("add codex");
    let usage = Arc::new(AccountUsageStore::default());
    let mgr = manager(&w, &core, &settings, usage.clone());
    let cwd = w.dir.path().join("project");
    std::fs::create_dir_all(&cwd).expect("cwd");

    let (sink, mut rx) = collector();
    let info = mgr.start(opts(&cwd, Some(&work.id)), sink).await.expect("start on work");
    mgr.send(&info.chat_id, "ping", vec![]).await.expect("send");
    until(&mut rx, |e| matches!(e, ChatEvent::TurnResult { .. })).await;
    mgr.close(&info.chat_id).await.expect("close");

    let first = w.logged().into_iter().find(|v| v["argv"].as_array().is_some_and(|a| a.iter().any(|x| x == "-p"))).expect("chat start logged");
    assert_eq!(first["config_dir"].as_str().map(PathBuf::from), work.config_dir.as_deref().map(PathBuf::from), "the chat child has CLAUDE_CONFIG_DIR");
    let samples = usage.snapshot();
    assert!(!samples.is_empty() && samples.iter().all(|s| s.account_id == work.id), "usage is recorded for the chat's account: {samples:?}");
    assert_eq!(samples[0].window, "seven_day");

    // Default login: no folder variable.
    let (sink, mut rx) = collector();
    let info = mgr.start(opts(&cwd, None), sink).await.expect("start default");
    until(&mut rx, |e| matches!(e, ChatEvent::Started { .. })).await;
    mgr.close(&info.chat_id).await.expect("close");
    let last = w.logged().into_iter().rev().find(|v| v["argv"].as_array().is_some_and(|a| a.iter().any(|x| x == "-p"))).expect("logged");
    assert!(last["config_dir"].is_null());

    let (sink, _rx) = collector();
    let err = mgr.start(opts(&cwd, Some(&cx.id)), sink.clone()).await.expect_err("a Codex account cannot run a Claude chat");
    assert!(err.to_string().contains("Codex"), "{err}");
    let err = mgr.start(opts(&cwd, Some("claude-gone")), sink).await.expect_err("unknown account");
    assert!(err.to_string().contains("no longer set up"), "{err}");
}

#[tokio::test]
async fn continue_on_copies_the_transcript_and_resumes_it_on_the_other_account() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings();
    let work = core.add(settings.store(), "claude", "work").expect("add");
    let cx = core.add(settings.store(), "codex", "c").expect("add codex");
    let mgr = manager(&w, &core, &settings, Arc::default());
    let cwd = w.dir.path().join("project");
    std::fs::create_dir_all(&cwd).expect("cwd");

    // A conversation on the default login; its transcript as Claude Code would have written it.
    let (sink, mut rx) = collector();
    let info = mgr.start(opts(&cwd, None), sink).await.expect("start");
    until(&mut rx, |e| matches!(e, ChatEvent::Started { .. })).await;
    let session = info.session_id.clone().expect("session");
    let project = w.claude_home.join("projects").join("C--some-project");
    std::fs::create_dir_all(project.join(&session).join("subagents")).expect("side");
    let transcript = project.join(format!("{session}.jsonl"));
    let body = "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"hello\"}}\n";
    std::fs::write(&transcript, body).expect("transcript");
    std::fs::write(project.join(&session).join("subagents").join("a.jsonl"), "{}\n").expect("side file");

    // The fake refuses `--resume` when the transcript is not in the account's folder (like the real CLI),
    // so a Started event proves the copy landed where the other account looks.
    let (sink2, mut rx2) = collector();
    let next = mgr.continue_on(&info.chat_id, &work.id, sink2).await.expect("continue on work");
    until(&mut rx2, |e| matches!(e, ChatEvent::Started { .. })).await;
    assert_ne!(next.chat_id, info.chat_id, "a new chat");
    assert_eq!(next.session_id.as_deref(), Some(session.as_str()), "the same conversation");
    let copied = PathBuf::from(work.config_dir.clone().expect("dir")).join("projects").join("C--some-project").join(format!("{session}.jsonl"));
    assert_eq!(std::fs::read_to_string(&copied).expect("copied"), body);
    assert!(copied.with_extension("").join("subagents").join("a.jsonl").is_file(), "the side folder comes along");
    assert_eq!(std::fs::read_to_string(&transcript).expect("original"), body, "the original is untouched");
    let resumed = w.logged().into_iter().rev().find(|v| v["argv"].as_array().is_some_and(|a| a.iter().any(|x| x == "--resume"))).expect("resume logged");
    assert_eq!(resumed["config_dir"].as_str().map(PathBuf::from), work.config_dir.as_deref().map(PathBuf::from));
    assert!(mgr.send(&info.chat_id, "still here", vec![]).await.is_ok(), "the original chat stays alive");

    // Same account, another provider, a closed chat: plain refusals.
    let (s, _r) = collector();
    assert!(mgr.continue_on(&next.chat_id, &work.id, s.clone()).await.expect_err("same account").to_string().contains("already runs"));
    assert!(mgr.continue_on(&info.chat_id, &cx.id, s.clone()).await.expect_err("codex").to_string().contains("Start a new chat on Codex"));
    mgr.close(&info.chat_id).await.expect("close");
    assert!(mgr.continue_on(&info.chat_id, &work.id, s).await.is_err(), "a closed chat cannot move");
    mgr.close_all();
}

#[tokio::test]
async fn continue_on_says_so_when_the_transcript_is_missing() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings();
    let work = core.add(settings.store(), "claude", "work").expect("add");
    let mgr = manager(&w, &core, &settings, Arc::default());
    let cwd = w.dir.path().join("project");
    std::fs::create_dir_all(&cwd).expect("cwd");
    let (sink, mut rx) = collector();
    let info = mgr.start(opts(&cwd, None), sink).await.expect("start");
    until(&mut rx, |e| matches!(e, ChatEvent::Started { .. })).await;
    let (s, _r) = collector();
    let err = mgr.continue_on(&info.chat_id, &work.id, s).await.expect_err("nothing to copy").to_string();
    assert!(err.contains("Could not move this conversation to Claude · work") && err.contains("fresh chat"), "{err}");
    mgr.close_all();
}

#[test]
fn copy_transcript_refuses_bad_ids_and_overwrites_an_older_copy() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::create_dir_all(a.join("projects/p")).expect("a");
    std::fs::write(a.join("projects/p/s-1.jsonl"), "new\n").expect("src");
    std::fs::create_dir_all(b.join("projects/p")).expect("b");
    std::fs::write(b.join("projects/p/s-1.jsonl"), "old\n").expect("old");
    let dest = copy_transcript(&a, &b, "s-1").expect("copy");
    assert_eq!(std::fs::read_to_string(dest).expect("read"), "new\n");
    assert!(copy_transcript(&a, &b, "../s-1").is_err());
    assert!(copy_transcript(&a, &b, "missing").is_err());
    assert!(!b.join("projects/p/s-1.jsonl.longhaul-copy").exists(), "no temp file left");
}

#[tokio::test]
async fn sessions_and_history_read_the_account_folder() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings();
    let work = core.add(settings.store(), "claude", "work").expect("add");
    let mgr = manager(&w, &core, &settings, Arc::default());
    let line = |text: &str| format!("{{\"type\":\"user\",\"uuid\":\"u1\",\"timestamp\":\"2026-12-10T09:00:00.000Z\",\"cwd\":\"C:/p\",\"message\":{{\"role\":\"user\",\"content\":\"{text}\"}}}}\n");
    let wp = PathBuf::from(work.config_dir.clone().expect("dir")).join("projects/C--p");
    std::fs::create_dir_all(&wp).expect("dir");
    std::fs::write(wp.join("aaaa-1.jsonl"), line("from work")).expect("write");
    let dp = w.claude_home.join("projects/C--p");
    std::fs::create_dir_all(&dp).expect("dir");
    std::fs::write(dp.join("bbbb-2.jsonl"), line("from default")).expect("write");

    let on_work = mgr.sessions_on(None, Some(work.id.clone())).await.expect("work sessions");
    assert_eq!(on_work.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), vec!["from work"]);
    let on_default = mgr.sessions_on(None, None).await.expect("default sessions");
    assert_eq!(on_default.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), vec!["from default"]);
    assert!(!mgr.history_on("aaaa-1".into(), Some(work.id.clone())).await.expect("history").is_empty());
    assert!(mgr.history_on("aaaa-1".into(), None).await.is_err(), "not in the default folder");
}

// ------------------------------------------------------------------------------------------------
// Provider test on an account
// ------------------------------------------------------------------------------------------------

#[tokio::test]
async fn provider_test_runs_with_the_account_folder() {
    let w = World::new();
    let core = w.core();
    let settings = w.settings();
    let work = core.add(settings.store(), "claude", "work").expect("add");
    let cx = core.add(settings.store(), "codex", "c").expect("add codex");
    let tester = ProviderTester { claude: Some(w.launcher("claude")), accounts: Some(core.resolver(settings.clone())), ..ProviderTester::default() };
    let spec = |id: Option<&str>| ProviderTestSpec { kind: "claude".into(), name: "Claude".into(), account_id: id.map(String::from), ..ProviderTestSpec::default() };

    let r = tester.test(&spec(Some(&work.id))).await;
    let started = w.logged().into_iter().rev().find(|v| v["which"] == "claude").expect("fake started");
    assert_eq!(started["config_dir"].as_str().map(PathBuf::from), work.config_dir.as_deref().map(PathBuf::from), "result: {r:?}");

    let wrong = tester.test(&spec(Some(&cx.id))).await;
    assert!(!wrong.ok && wrong.error.as_deref().unwrap_or_default().contains("not a Claude Code account"), "{wrong:?}");
    let gone = tester.test(&spec(Some("claude-gone"))).await;
    assert!(!gone.ok && gone.error.as_deref().unwrap_or_default().contains("no longer set up"), "{gone:?}");
}
