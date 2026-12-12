//! Library: skills, commands, agents and plugins read from the Claude home and the project,
//! MCP server names from config files, all without starting a process; connector states only on demand, under a
//! time budget; the scan cached in memory and on disk under a fingerprint of the files, so a change shows at once.

use longhaul_app_lib::library::{ConnectorStatus, LibraryKind, LibraryState, parse_front_matter, parse_mcp_get, parse_mcp_list, scan_local};
use longhaul_app_lib::system::proc::Launcher;
use std::path::Path;
use std::time::{Duration, Instant};

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
    std::fs::write(path, text).expect("write");
}

#[test]
fn front_matter_reads_plain_quoted_and_folded_values() {
    let fm = parse_front_matter("---\nname: big-builds\ndescription: \"Use for: big builds\"\n---\nbody");
    assert_eq!(fm.get("name").map(String::as_str), Some("big-builds"));
    assert_eq!(fm.get("description").map(String::as_str), Some("Use for: big builds"));
    let folded = parse_front_matter("---\nname: x\ndescription: >\n  first line\n  second line\nother: y\n---\n");
    assert_eq!(folded.get("description").map(String::as_str), Some("first line second line"));
    assert_eq!(folded.get("other").map(String::as_str), Some("y"));
    assert!(parse_front_matter("no front matter").is_empty());
    let crlf = parse_front_matter("---\r\nname: win\r\n---\r\n");
    assert_eq!(crlf.get("name").map(String::as_str), Some("win"));
    let bom = parse_front_matter("\u{feff}---\nname: bom\n---\n");
    assert_eq!(bom.get("name").map(String::as_str), Some("bom"));
}

#[test]
fn mcp_list_output_maps_to_connector_states_without_targets() {
    let out = "Checking MCP server health…\n\n\
        claude.ai Gmail: https://gmail.example/mcp?token=SECRET - ✔ Connected\n\
        claude.ai Stripe: https://stripe.example/mcp - ! Needs authentication\n\
        plugin:github:github: https://api.example/mcp (HTTP) - ✘ Failed to connect — HTTP 400: bad request\n\
        plugin:ops:calendar:  (HTTP) - - Not configured\n\
        local-db: node server.js - ✔ Connected\n";
    let items = parse_mcp_list(out);
    let got: Vec<(&str, Option<ConnectorStatus>)> = items.iter().map(|i| (i.name.as_str(), i.status)).collect();
    assert_eq!(
        got,
        vec![
            ("claude.ai Gmail", Some(ConnectorStatus::Connected)),
            ("claude.ai Stripe", Some(ConnectorStatus::NeedsLogin)),
            ("plugin:github:github", Some(ConnectorStatus::Failed)),
            ("plugin:ops:calendar", Some(ConnectorStatus::NotConfigured)),
            ("local-db", Some(ConnectorStatus::Connected)),
        ]
    );
    assert!(items.iter().all(|i| i.kind == LibraryKind::Connector));
    assert_eq!(items[2].description.as_deref(), Some("HTTP 400: bad request"));
    let shown = serde_json::to_string(&items).expect("json");
    assert!(!shown.contains("SECRET") && !shown.contains("https://"), "connection targets are not returned: {shown}");
}

#[test]
fn mcp_get_keeps_only_the_status_line() {
    let out = "github:\n  Scope: User config\n  Status: ✓ Connected\n  Type: stdio\n  Command: npx\n  Environment:\n    GITHUB_TOKEN=ghp_secret\n";
    assert_eq!(parse_mcp_get(out), Some(ConnectorStatus::Connected));
    assert_eq!(parse_mcp_get("x:\n  Status: ✗ Failed to connect\n"), Some(ConnectorStatus::Failed));
    assert_eq!(parse_mcp_get("x:\n  Status: ⚠ Needs authentication\n"), Some(ConnectorStatus::NeedsLogin));
    assert_eq!(parse_mcp_get("no status here"), None);
}

struct Fx {
    home: std::path::PathBuf,
    project: std::path::PathBuf,
    plugin: std::path::PathBuf,
}

fn fixture(root: &Path) -> Fx {
    let home = root.join("claude-home");
    let project = root.join("project");
    write(&home.join("skills/big-builds/SKILL.md"), "---\nname: big-builds\ndescription: Build it properly.\n---\n# Big builds\n");
    write(&home.join("skills/broken/SKILL.md"), "no front matter here");
    write(&home.join("skills/not-a-skill.txt"), "x");
    write(&home.join("agents/planner.md"), "---\nname: planner\ndescription: Plans the work.\n---\n");
    write(&home.join("agents/README.md"), "# not an agent");
    write(&home.join("commands/ship.md"), "---\ndescription: Ship a PR.\n---\nbody");
    write(&project.join(".claude/skills/local/SKILL.md"), "---\nname: local-skill\ndescription: Project only.\n---\n");
    write(&project.join(".claude/agents/reviewer.md"), "---\nname: reviewer\ndescription: Reviews.\n---\n");
    let plugin = root.join("plugins-cache/pstack");
    write(&plugin.join(".claude-plugin/plugin.json"), r#"{"name":"pstack","description":"Poteto's stack."}"#);
    write(&plugin.join("skills/arena/SKILL.md"), "---\nname: arena\ndescription: Spawn runners.\n---\n");
    write(&plugin.join("commands/bro.md"), "---\ndescription: Restate.\n---\n");
    write(&plugin.join(".mcp.json"), r#"{"mcpServers":{"figma":{"command":"npx","env":{"FIGMA_TOKEN":"figd_SECRET_VALUE"}}}}"#);
    let installed = serde_json::json!({
        "version": 2,
        "plugins": {
            "pstack@pstack-claude": [{"scope": "user", "installPath": plugin.to_string_lossy(), "version": "0.9.155"}],
            "disabled@x": [{"scope": "user", "installPath": root.join("nowhere").to_string_lossy(), "version": "1.0.0"}]
        }
    });
    write(&home.join("plugins/installed_plugins.json"), &installed.to_string());
    write(&home.join("settings.json"), r#"{"enabledPlugins":{"pstack@pstack-claude":true,"disabled@x":false}}"#);
    // `.claude.json` sits beside the home folder only when it is called `.claude`; here it is inside (a config dir).
    let proj_key = project.to_string_lossy().replace('\\', "/");
    let cj = serde_json::json!({
        "oauthAccount": {"emailAddress": "owner@example.com"},
        "mcpServers": {"github": {"type": "http", "url": "https://api.example/mcp", "headers": {"Authorization": "Bearer SECRET_TOKEN"}}, "local-db": {"command": "node", "args": ["db.js"]}},
        "projects": {proj_key: {"mcpServers": {"proj-only": {"command": "x"}}}}
    });
    write(&home.join(".claude.json"), &cj.to_string());
    write(&project.join(".mcp.json"), r#"{"mcpServers":{"shared-db":{"command":"psql","env":{"PGPASSWORD":"hunter2hunter2"}}}}"#);
    Fx { home, project, plugin }
}

/// A fake `claude` that counts its runs, prints an `mcp list` answer (after `delay_ms`) and answers `mcp get`.
fn fake_cli(root: &Path, delay_ms: u64) -> (Launcher, std::path::PathBuf) {
    let counter = root.join("calls.txt");
    let script = root.join("fake-claude.cjs");
    write(
        &script,
        &format!(
            r#"const fs = require('fs'); fs.appendFileSync({counter:?}, process.argv.slice(2).join(' ') + '\n');
const a = process.argv.slice(2);
setTimeout(() => {{
  if (a[0] === 'mcp' && a[1] === 'list') {{
    console.log('Checking MCP server health…'); console.log('');
    console.log('github: https://api.example/mcp?token=SECRET - ✔ Connected');
    console.log('claude.ai Vercel: https://mcp.vercel.example - ! Needs authentication');
    console.log('local-db: node db.js - ✘ Failed to connect');
  }} else if (a[0] === 'mcp' && a[1] === 'get') {{
    console.log(a[2] + ':'); console.log('  Status: ✓ Connected'); console.log('  Environment:'); console.log('    TOKEN=ghp_secret');
  }}
}}, {delay_ms});"#,
            counter = counter.to_string_lossy()
        ),
    );
    (Launcher::node_script(&script), counter)
}

fn calls(counter: &Path) -> Vec<String> {
    std::fs::read_to_string(counter).unwrap_or_default().lines().map(String::from).collect()
}

#[test]
fn local_scan_finds_user_project_and_plugin_items() {
    let root = tempfile::tempdir().expect("tempdir");
    let fx = fixture(root.path());
    let items = scan_local(&fx.home, Some(&fx.project));
    let find = |kind: LibraryKind, name: &str| items.iter().find(|i| i.kind == kind && i.name == name).cloned();

    let skill = find(LibraryKind::Skill, "big-builds").expect("user skill");
    assert_eq!(skill.description.as_deref(), Some("Build it properly."));
    assert_eq!(skill.scope, "user");
    assert!(skill.path.as_deref().is_some_and(|p| p.ends_with("skills/big-builds/SKILL.md")), "{:?}", skill.path);
    assert_eq!(find(LibraryKind::Skill, "broken").expect("folder name fallback").description, None);
    assert_eq!(find(LibraryKind::Skill, "local-skill").expect("project skill").scope, "project");
    assert_eq!(find(LibraryKind::Agent, "planner").expect("agent").description.as_deref(), Some("Plans the work."));
    assert!(find(LibraryKind::Agent, "README").is_none(), "a README is not an agent");
    assert_eq!(find(LibraryKind::Agent, "reviewer").expect("project agent").scope, "project");
    assert_eq!(find(LibraryKind::Command, "ship").expect("command").description.as_deref(), Some("Ship a PR."));

    let plugin = find(LibraryKind::Plugin, "pstack").expect("plugin");
    assert_eq!(plugin.description.as_deref(), Some("Poteto's stack."));
    assert_eq!(plugin.id, "pstack@pstack-claude", "a plugin's id is its enabledPlugins key");
    let arena = find(LibraryKind::Skill, "arena").expect("plugin skill");
    assert_eq!((arena.scope.as_str(), arena.source.as_deref()), ("plugin", Some("pstack")));
    assert_eq!(find(LibraryKind::Command, "bro").expect("plugin command").source.as_deref(), Some("pstack"));
    assert!(find(LibraryKind::Plugin, "disabled").is_none(), "disabled plugins are left out");

    assert!(scan_local(&root.path().join("missing"), None).is_empty(), "a missing home is empty, not an error");
}

#[tokio::test]
async fn list_never_starts_a_process_and_shows_server_names_from_config() {
    let root = tempfile::tempdir().expect("tempdir");
    let fx = fixture(root.path());
    let (cli, counter) = fake_cli(root.path(), 0);
    let state = LibraryState::new(fx.home.clone(), Some(cli));
    let lib = state.list(Some(fx.project.to_string_lossy().into_owned()), false).await.expect("list");
    assert!(calls(&counter).is_empty(), "the list started the CLI: {:?}", calls(&counter));
    assert!(!lib.connectors_checked && !lib.connectors_known);
    let servers: Vec<(&str, &str, Option<ConnectorStatus>)> =
        lib.items.iter().filter(|i| i.kind == LibraryKind::Connector).map(|i| (i.name.as_str(), i.scope.as_str(), i.status)).collect();
    for want in [("github", "user"), ("local-db", "user"), ("proj-only", "project"), ("shared-db", "project"), ("plugin:pstack:figma", "plugin")] {
        assert!(servers.iter().any(|(n, s, st)| (*n, *s) == want && *st == Some(ConnectorStatus::Unknown)), "{want:?} missing or checked: {servers:?}");
    }
    let json = serde_json::to_string(&lib).expect("json");
    for secret in ["SECRET_TOKEN", "figd_SECRET", "hunter2", "https://api.example", "owner@example.com", "db.js"] {
        assert!(!json.contains(secret), "{secret} left the backend");
    }
    assert!(lib.items.iter().any(|i| i.name == "local-skill"));
    assert_eq!(lib.root.as_deref(), Some(fx.project.to_string_lossy().replace('\\', "/").as_str()));
    assert!(lib.settings_path.as_deref().is_some_and(|p| p.ends_with("/.claude/settings.local.json")));
    let no_project = state.list(None, false).await.expect("no project");
    assert!(!no_project.items.iter().any(|i| i.name == "local-skill" || i.name == "proj-only"), "no project, no project items");
}

#[tokio::test]
async fn a_change_on_disk_shows_without_refresh_and_an_unchanged_setup_is_served_from_the_cache() {
    let root = tempfile::tempdir().expect("tempdir");
    let fx = fixture(root.path());
    let cache = root.path().join("app-data");
    let cwd = Some(fx.project.to_string_lossy().into_owned());
    let state = LibraryState::new(fx.home.clone(), None).with_cache_dir(cache.clone());

    let first = state.list(cwd.clone(), false).await.expect("list");
    assert_eq!(first.cache, "scan");
    assert!(cache.join("library-cache.json").is_file(), "the scan is kept on disk");
    let again = state.list(cwd.clone(), false).await.expect("again");
    assert_eq!(again.cache, "memory");
    assert_eq!(again.items, first.items);

    write(&fx.home.join("skills/new-one/SKILL.md"), "---\nname: new-one\ndescription: Fresh.\n---\n");
    let added = state.list(cwd.clone(), false).await.expect("added");
    assert!(added.items.iter().any(|i| i.name == "new-one"), "a new skill shows without refresh");
    assert_eq!(added.cache, "scan");

    std::thread::sleep(Duration::from_millis(20));
    write(&fx.plugin.join("skills/arena/SKILL.md"), "---\nname: arena\ndescription: Changed words, longer.\n---\n");
    let changed = state.list(cwd.clone(), false).await.expect("changed");
    assert_eq!(changed.items.iter().find(|i| i.name == "arena").and_then(|i| i.description.as_deref()), Some("Changed words, longer."));

    std::fs::remove_dir_all(fx.project.join(".claude/skills/local")).expect("remove");
    let removed = state.list(cwd.clone(), false).await.expect("removed");
    assert!(!removed.items.iter().any(|i| i.name == "local-skill"), "a removed project skill goes away");

    // A new start of the app reads the disk cache instead of the files.
    let next_start = LibraryState::new(fx.home.clone(), None).with_cache_dir(cache.clone());
    let warm = next_start.list(cwd.clone(), false).await.expect("warm");
    assert_eq!(warm.cache, "disk");
    assert_eq!(warm.items, removed.items);
    // Refresh always reads again.
    assert_eq!(next_start.list(cwd, true).await.expect("refresh").cache, "scan");
}

#[tokio::test]
async fn connector_states_come_on_demand_once_and_are_remembered() {
    let root = tempfile::tempdir().expect("tempdir");
    let fx = fixture(root.path());
    let cache = root.path().join("app-data");
    let (cli, counter) = fake_cli(root.path(), 300);
    let state = LibraryState::new(fx.home.clone(), Some(cli.clone())).with_cache_dir(cache.clone());
    let cwd = Some(fx.project.to_string_lossy().into_owned());

    // Two callers at once: one CLI run.
    let (a, b) = tokio::join!(state.check_connectors(cwd.clone()), state.check_connectors(cwd.clone()));
    let (a, b) = (a.expect("a"), b.expect("b"));
    assert_eq!(calls(&counter).iter().filter(|c| c.as_str() == "mcp list").count(), 1, "{:?}", calls(&counter));
    // A third ask within the minute (the Tools popover after the Library page) reuses it.
    state.check_connectors(cwd.clone()).await.expect("again");
    assert_eq!(calls(&counter).iter().filter(|c| c.as_str() == "mcp list").count(), 1, "a check younger than a minute is reused");
    assert!(a.connectors_checked && a.connectors_known && b.connectors_checked);
    let status = |lib: &longhaul_app_lib::library::Library, n: &str| lib.items.iter().find(|i| i.kind == LibraryKind::Connector && i.name == n).and_then(|i| i.status);
    assert_eq!(status(&a, "github"), Some(ConnectorStatus::Connected));
    assert_eq!(status(&a, "local-db"), Some(ConnectorStatus::Failed));
    assert_eq!(status(&a, "claude.ai Vercel"), Some(ConnectorStatus::NeedsLogin), "a connector only the CLI knows is added");
    assert_eq!(status(&a, "shared-db"), Some(ConnectorStatus::Unknown), "not in the CLI answer: still not checked");
    let saved = std::fs::read_to_string(cache.join("library-connectors.json")).expect("remembered");
    assert!(!saved.contains("SECRET") && !saved.contains("https://"), "{saved}");

    // The next start knows the names (so others can be held back) but says the states are from before.
    let next = LibraryState::new(fx.home.clone(), Some(cli)).with_cache_dir(cache);
    let lib = next.list(cwd.clone(), false).await.expect("list");
    assert!(lib.connectors_known && !lib.connectors_checked);
    assert_eq!(status(&lib, "claude.ai Vercel"), Some(ConnectorStatus::NeedsLogin));
    assert!(lib.connectors_checked_ms.is_some());

    // One server on its own.
    let one = next.check_connector(cwd, "shared-db".into()).await.expect("one");
    assert_eq!(one.status, Some(ConnectorStatus::Connected));
    assert!(one.description.is_none(), "nothing of `mcp get` but the state is kept");
    assert!(calls(&counter).iter().any(|c| c == "mcp get shared-db"));
}

#[tokio::test]
async fn a_slow_status_check_is_stopped_at_its_budget_and_the_names_stay() {
    let root = tempfile::tempdir().expect("tempdir");
    let fx = fixture(root.path());
    let (cli, _) = fake_cli(root.path(), 20_000);
    let state = LibraryState::new(fx.home.clone(), Some(cli));
    let started = Instant::now();
    let lib = state.check_connectors_within(Some(fx.project.to_string_lossy().into_owned()), Duration::from_secs(1)).await.expect("lib");
    assert!(started.elapsed() < Duration::from_secs(8), "took {:?}", started.elapsed());
    assert!(!lib.connectors_checked);
    assert!(lib.notes.iter().any(|n| n.contains("longer than 1 seconds")), "{:?}", lib.notes);
    assert!(lib.items.iter().any(|i| i.kind == LibraryKind::Connector && i.name == "github"), "names from config still shown");
}

#[tokio::test]
async fn a_missing_cli_still_lists_everything_and_says_why_states_are_unknown() {
    let root = tempfile::tempdir().expect("tempdir");
    let fx = fixture(root.path());
    let state = LibraryState::new(fx.home, Some(Launcher::new(root.path().join("no-claude.exe"))));
    let lib = state.check_connectors(Some(fx.project.to_string_lossy().into_owned())).await.expect("list");
    assert!(!lib.connectors_checked);
    assert!(lib.notes.iter().any(|n| n.contains("connectors")), "{:?}", lib.notes);
    assert!(lib.items.iter().any(|i| i.name == "big-builds"));
}

#[tokio::test]
async fn toggles_write_one_rule_in_the_project_settings_and_new_skills_are_listed() {
    let root = tempfile::tempdir().expect("tempdir");
    let fx = fixture(root.path());
    write(&fx.project.join(".claude/settings.local.json"), r#"{"model":"sonnet","permissions":{"allow":["Bash(pnpm test)"]}}"#);
    let state = LibraryState::new(fx.home.clone(), None);
    let cwd = Some(fx.project.to_string_lossy().into_owned());

    let off = state.set_enabled(cwd.clone(), LibraryKind::Skill, "big-builds".into(), false).await.expect("off");
    assert!(!off.enabled);
    let settings: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(fx.project.join(".claude/settings.local.json")).expect("read")).expect("json");
    assert_eq!(settings["model"], "sonnet");
    assert_eq!(settings["permissions"]["allow"][0], "Bash(pnpm test)");
    assert_eq!(settings["permissions"]["deny"], serde_json::json!(["Skill(skill:big-builds)"]));
    let on = state.set_enabled(cwd.clone(), LibraryKind::Skill, "big-builds".into(), true).await.expect("on");
    assert!(on.enabled);
    let settings: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(fx.project.join(".claude/settings.local.json")).expect("read")).expect("json");
    assert!(settings["permissions"].get("deny").is_none(), "{settings}");

    let p = state.set_enabled(cwd.clone(), LibraryKind::Plugin, "pstack@pstack-claude".into(), false).await.expect("plugin");
    assert!(!p.enabled);
    assert!(state.set_enabled(cwd.clone(), LibraryKind::Skill, "not-installed".into(), false).await.is_err());
    assert!(state.set_enabled(None, LibraryKind::Skill, "big-builds".into(), false).await.is_err(), "needs a project");

    let made = state.new_skill(cwd.clone(), "project".into(), "review-copy".into(), "Use when: checking copy".into(), "# Review\n".into()).await.expect("new");
    assert_eq!((made.name.as_str(), made.scope.as_str(), made.description.as_deref()), ("review-copy", "project", Some("Use when: checking copy")));
    assert!(state.new_skill(cwd.clone(), "project".into(), "review-copy".into(), "again".into(), "x".into()).await.is_err(), "never over an existing skill");
    assert!(state.new_skill(cwd, "project".into(), "Bad Name".into(), "x".into(), "x".into()).await.is_err());
}
