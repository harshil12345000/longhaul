//! Smart startup (on demand context). The argument list per startup mode, the environment the chat
//! process gets, MCP servers added to one chat by name, and a skill's SKILL.md expanded into a message (bounded,
//! never with a secret in it).

use longhaul_app_lib::chat::args::{SessionArg, build_chat_args};
use longhaul_app_lib::chat::ondemand::{
    ChatContextOpts, SKILL_BODY_CHARS, SKILL_LIST_BUDGET, Startup, context_env, held_back, mcp_tool_prefix, skill_body_from, skill_file_for,
};
use longhaul_app_lib::dto::ChatStartOpts;
use longhaul_app_lib::library::{LibraryItem, LibraryKind};

fn opts(lean: bool) -> ChatStartOpts {
    ChatStartOpts {
        cwd: "C:/work".into(),
        model: Some("sonnet".into()),
        effort: None,
        permission_mode: Some("default".into()),
        resume_session: None,
        append_system_prompt: None,
        allowed_tools: vec![],
        add_dirs: vec![],
        lean,
        account_id: None,
        style_brief: None,
    }
}

fn ctx(startup: &str, load: &[&str], known: &[&str]) -> ChatContextOpts {
    ChatContextOpts {
        startup: Some(startup.into()),
        load_mcp: load.iter().map(|s| s.to_string()).collect(),
        known_mcp: known.iter().map(|s| s.to_string()).collect(),
    }
}

fn session() -> SessionArg {
    SessionArg::Resume("4b0e7a52-6c1d-4f3e-9a8b-2d5c7e1f0a93".into())
}

fn value_after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(String::as_str)
}

const KNOWN: [&str; 4] = ["pencil", "claude.ai Vercel", "plugin:engineering:google calendar", "rea"];

#[test]
fn smart_startup_with_nothing_added_starts_without_any_mcp_server_but_keeps_hooks_skills_and_plugins() {
    let args = build_chat_args(&opts(false), &session(), &ctx("smart", &[], &KNOWN)).expect("args");
    assert!(args.contains(&"--strict-mcp-config".to_string()), "{args:?}");
    // The owner's user settings stay: hooks (the safety guard), CLAUDE.md, plugins, skills and agents.
    assert!(!args.contains(&"--setting-sources".to_string()), "{args:?}");
    assert!(!args.contains(&"--disallowedTools".to_string()), "{args:?}");
    // The session is kept, so adding a server later resumes the same conversation.
    assert_eq!(value_after(&args, "--resume"), Some("4b0e7a52-6c1d-4f3e-9a8b-2d5c7e1f0a93"));
}

#[test]
fn smart_startup_with_a_server_added_lets_the_cli_read_its_own_config_and_holds_back_every_other_server() {
    let args = build_chat_args(&opts(false), &session(), &ctx("smart", &["pencil"], &KNOWN)).expect("args");
    assert!(!args.contains(&"--strict-mcp-config".to_string()), "the CLI must read its own MCP config: {args:?}");
    assert!(!args.contains(&"--mcp-config".to_string()), "no config is copied or written: {args:?}");
    let deny = value_after(&args, "--disallowedTools").expect("a deny list");
    let parts: Vec<&str> = deny.split(',').collect();
    assert_eq!(parts, vec!["mcp__claude_ai_Vercel", "mcp__plugin_engineering_google_calendar", "mcp__rea"]);
    assert!(!deny.contains("pencil"));
}

#[test]
fn smart_startup_refuses_to_add_a_server_when_the_list_of_servers_is_unknown() {
    // Without the full list nothing could be held back, so every server would load: refuse instead.
    let err = build_chat_args(&opts(false), &session(), &ctx("smart", &["pencil"], &[])).unwrap_err();
    assert!(err.to_string().to_lowercase().contains("server"), "{err}");
}

#[test]
fn server_names_that_could_become_flags_are_refused() {
    for bad in ["-x", "--mcp-config", "a\nb", ""] {
        let r = build_chat_args(&opts(false), &session(), &ctx("smart", &[bad], &["pencil", bad]));
        assert!(r.is_err(), "{bad:?} must be refused");
    }
}

#[test]
fn slim_startup_is_unchanged_and_wins_over_smart() {
    for c in [ctx("slim", &[], &KNOWN), ctx("smart", &["pencil"], &KNOWN)] {
        let lean = c.startup.as_deref() == Some("smart");
        let args = build_chat_args(&opts(lean), &session(), &c).expect("args");
        assert!(args.contains(&"--strict-mcp-config".to_string()), "{args:?}");
        assert_eq!(value_after(&args, "--setting-sources"), Some("project"));
        assert!(!args.contains(&"--disallowedTools".to_string()), "{args:?}");
    }
}

#[test]
fn load_everything_adds_no_context_flags() {
    let args = build_chat_args(&opts(false), &session(), &ctx("full", &[], &KNOWN)).expect("args");
    for flag in ["--strict-mcp-config", "--setting-sources", "--disallowedTools", "--mcp-config"] {
        assert!(!args.contains(&flag.to_string()), "{flag} in {args:?}");
    }
}

#[test]
fn an_unknown_startup_mode_is_refused_and_none_means_smart() {
    assert!(build_chat_args(&opts(false), &session(), &ctx("huge", &[], &[])).is_err());
    let none = ChatContextOpts::default();
    assert_eq!(none.mode(false).expect("mode"), Startup::Smart);
    assert_eq!(none.mode(true).expect("mode"), Startup::Slim);
}

#[test]
fn the_environment_trims_the_skill_listing_in_smart_mode_and_never_overrides_the_owners_own_choice() {
    let nothing_set = |_: &str| false;
    let smart = context_env(Startup::Smart, nothing_set);
    assert!(smart.contains(&("SLASH_COMMAND_TOOL_CHAR_BUDGET".to_string(), SKILL_LIST_BUDGET.to_string())), "{smart:?}");
    // Tool search stays on after a server is added to a chat that started without one.
    assert!(smart.contains(&("ENABLE_TOOL_SEARCH".to_string(), "true".to_string())), "{smart:?}");
    let full = context_env(Startup::Full, nothing_set);
    assert_eq!(full, vec![("ENABLE_TOOL_SEARCH".to_string(), "true".to_string())]);
    assert!(context_env(Startup::Slim, nothing_set).is_empty());
    let owner_set = |k: &str| k == "ENABLE_TOOL_SEARCH" || k == "SLASH_COMMAND_TOOL_CHAR_BUDGET";
    assert!(context_env(Startup::Smart, owner_set).is_empty());
}

#[test]
fn mcp_tool_prefixes_follow_the_cli_normalization() {
    assert_eq!(mcp_tool_prefix("claude.ai Vercel"), "mcp__claude_ai_Vercel");
    assert_eq!(mcp_tool_prefix("plugin:engineering:google calendar"), "mcp__plugin_engineering_google_calendar");
    assert_eq!(mcp_tool_prefix("rea"), "mcp__rea");
    assert_eq!(held_back(&["rea".into()], &["rea".into(), "pencil".into(), "pencil".into()]), vec!["mcp__pencil".to_string()]);
}

#[test]
fn a_skill_body_drops_the_front_matter_names_its_folder_and_is_bounded() {
    let text = format!("---\nname: big-builds\ndescription: Use for builds\n---\n# Big builds\n\nStep one.\n{}", "x".repeat(SKILL_BODY_CHARS * 2));
    let b = skill_body_from("big-builds", &text, "C:/Users/me/.claude/skills/big-builds");
    assert_eq!(b.name, "big-builds");
    assert!(!b.body.contains("description: Use for builds"), "front matter kept");
    assert!(b.body.contains("# Big builds"));
    assert!(b.body.contains("C:/Users/me/.claude/skills/big-builds"), "the folder is named so relative files resolve");
    assert!(b.truncated);
    assert!(b.body.chars().count() <= SKILL_BODY_CHARS + 400, "{}", b.body.chars().count());
    let short = skill_body_from("tiny", "Just do it.", "C:/s/tiny");
    assert!(!short.truncated);
}

#[test]
fn a_skill_body_never_carries_a_secret() {
    let text = "Use the key sk-ant\x2dapi03-AbCdEfGhIjKlMnOpQrStUvWxYz012345 to call.\nAPI_KEY=supersecretvalue123\ntoken: ghp\x5fabcdefghijklmnopqrstuvwxyz0123456789\naws \x41KIAABCDEFGHIJKLMNOP\n\x2d----\x42EGIN RSA PRIVATE KEY-----\nMIIEow\n-----END RSA PRIVATE KEY-----\nPlain words stay.";
    let b = skill_body_from("s", text, "C:/s");
    for secret in ["sk-ant\x2dapi03", "supersecretvalue123", "ghp\x5fabcdef", "\x41KIAABCDEFGHIJKLMNOP", "MIIEow"] {
        assert!(!b.body.contains(secret), "{secret} leaked: {}", b.body);
    }
    assert!(b.body.contains("Plain words stay."));
    assert!(b.redacted > 0);
}

fn skill(name: &str, path: &str) -> LibraryItem {
    LibraryItem {
        kind: LibraryKind::Skill,
        id: name.into(),
        name: name.into(),
        description: None,
        scope: "user".into(),
        path: Some(path.into()),
        status: None,
        source: None,
        enabled: true,
    }
}

#[test]
fn only_a_skill_the_library_listed_can_be_read_and_only_its_skill_md() {
    let items = vec![
        skill("big-builds", "C:/Users/me/.claude/skills/big-builds/SKILL.md"),
        LibraryItem { kind: LibraryKind::Agent, ..skill("planner", "C:/Users/me/.claude/agents/planner.md") },
        skill("odd", "C:/Users/me/.claude/settings.json"),
    ];
    assert_eq!(skill_file_for(&items, "big-builds").expect("found").to_string_lossy().replace('\\', "/"), "C:/Users/me/.claude/skills/big-builds/SKILL.md");
    assert!(skill_file_for(&items, "planner").is_err(), "agents are not read as skills");
    assert!(skill_file_for(&items, "odd").is_err(), "only a SKILL.md file is read");
    assert!(skill_file_for(&items, "missing").is_err());
}

#[test]
fn smart_startup_is_on_for_new_and_old_settings_files() {
    use longhaul_app_lib::dto::ProviderSettings;
    let old = r#"{"claude_path":"","codex_path":"","default_chat_model":"sonnet","default_effort":"high","default_permission_mode":"default","fallback_model":"","slim_startup":false}"#;
    let p: ProviderSettings = serde_json::from_str(old).expect("old file loads");
    assert!(p.smart_startup);
    let off: ProviderSettings = serde_json::from_str(&old.replace("\"slim_startup\":false", "\"slim_startup\":false,\"smart_startup\":false")).expect("loads");
    assert!(!off.smart_startup);
}

/// Choosing a skill from `/` really loads it, for a user, a project and a plugin skill, from the cached
/// library (no CLI is started: the launcher here does not exist), bounded and without secrets.
#[tokio::test]
async fn skill_bodies_load_for_user_project_and_plugin_skills_without_starting_the_cli() {
    use longhaul_app_lib::chat::ondemand::skill_body;
    use longhaul_app_lib::library::LibraryState;
    use longhaul_app_lib::system::proc::Launcher;
    let root = tempfile::tempdir().expect("tempdir");
    let home = root.path().join("claude-home");
    let project = root.path().join("project");
    let plugin = root.path().join("plugins/pstack");
    let w = |p: std::path::PathBuf, t: &str| {
        std::fs::create_dir_all(p.parent().expect("parent")).expect("dirs");
        std::fs::write(p, t).expect("write");
    };
    w(home.join("skills/big-builds/SKILL.md"), &format!("---\nname: big-builds\ndescription: Big builds.\n---\n# Big builds\nAPI_KEY=supersecretvalue123\n{}", "z".repeat(SKILL_BODY_CHARS * 2)));
    w(project.join(".claude/skills/local/SKILL.md"), "---\nname: local-skill\ndescription: Project only.\n---\nProject rules here.");
    w(plugin.join(".claude-plugin/plugin.json"), r#"{"name":"pstack"}"#);
    w(plugin.join("skills/arena/SKILL.md"), "---\nname: arena\n---\nSpawn runners. token: ghp\x5fabcdefghijklmnopqrstuvwxyz0123");
    let installed = serde_json::json!({"plugins": {"pstack@x": [{"installPath": plugin.to_string_lossy()}]}});
    w(home.join("plugins/installed_plugins.json"), &installed.to_string());
    let state = LibraryState::new(home.clone(), Some(Launcher::new(root.path().join("no-claude.exe"))));
    let cwd = Some(project.to_string_lossy().into_owned());

    let user = skill_body(&state, cwd.clone(), "big-builds".into()).await.expect("user skill");
    assert!(user.body.starts_with("Base directory for this skill: ") && user.body.contains("# Big builds"));
    assert!(user.truncated && user.body.chars().count() < SKILL_BODY_CHARS + 400, "bounded: {}", user.body.len());
    assert!(!user.body.contains("supersecretvalue123") && !user.body.contains("description: Big builds"), "no secret, no front matter");
    let proj = skill_body(&state, cwd.clone(), "local-skill".into()).await.expect("project skill");
    assert!(proj.body.contains("Project rules here.") && proj.body.contains("/project/.claude/skills/local"), "{}", proj.body);
    let plug = skill_body(&state, cwd.clone(), "arena".into()).await.expect("plugin skill");
    assert!(plug.body.contains("Spawn runners.") && !plug.body.contains("ghp\x5fabcdefghij"), "{}", plug.body);
    assert!(skill_body(&state, cwd.clone(), "compact".into()).await.is_err(), "a built in command is not a skill");
    assert!(skill_body(&state, None, "local-skill".into()).await.is_err(), "a project skill needs its project");
}
