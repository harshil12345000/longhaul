//! Library speed at the scale of a full personal setup (191 skills, 61 MCP servers, 16 plugins, 18 agents), on a generated
//! fixture home (no real folder is ever read). Prints the numbers (`--nocapture`) and holds the budgets:
//! a warm answer under 300 ms, a cold one well under the old wait, and no CLI started by the list.
//!
//! "Before" is measured too, as the old code path did it: read every file whole, one after another, then wait for
//! `claude mcp list` (here a fake that takes as long as a real one with 61 servers is set to take).

use longhaul_app_lib::library::{LibraryKind, LibraryState};
use longhaul_app_lib::system::proc::Launcher;
use std::path::Path;
use std::time::{Duration, Instant};

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
    std::fs::write(path, text).expect("write");
}

fn skill_text(name: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: Use when the task is about {name}. Covers the steps, the checks and the rules for it, in plain words.\n---\n\n# {name}\n\n{}",
        "Step text that a real skill would hold, with examples and checks. ".repeat(90)
    )
}

/// 140 user skills, 20 plugins with 3 skills each (200 skills), 18 agents, 20 commands, 40 user MCP servers,
/// 20 plugin MCP servers (60), and a 2 MB `.claude.json` like a long used one.
fn owner_scale(root: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let home = root.join("home").join(".claude");
    let project = root.join("project");
    std::fs::create_dir_all(project.join(".claude/skills")).expect("project");
    for i in 0..140 {
        write(&home.join(format!("skills/skill-{i:03}/SKILL.md")), &skill_text(&format!("skill-{i:03}")));
    }
    for i in 0..18 {
        write(&home.join(format!("agents/agent-{i:02}.md")), &format!("---\nname: agent-{i:02}\ndescription: An office role.\n---\nYou are agent {i}."));
    }
    for i in 0..20 {
        write(&home.join(format!("commands/cmd-{i:02}.md")), "---\ndescription: A command.\n---\nDo it.");
    }
    let mut plugins = serde_json::Map::new();
    let mut enabled = serde_json::Map::new();
    for p in 0..20 {
        let dir = root.join(format!("plugins/p{p:02}"));
        write(&dir.join(".claude-plugin/plugin.json"), &format!(r#"{{"name":"plugin-{p:02}","description":"Plugin {p}."}}"#));
        for s in 0..3 {
            write(&dir.join(format!("skills/ps-{p:02}-{s}/SKILL.md")), &skill_text(&format!("ps-{p:02}-{s}")));
        }
        write(&dir.join(".mcp.json"), &format!(r#"{{"mcpServers":{{"server-{p:02}":{{"command":"npx","env":{{"TOKEN":"secret-{p}"}}}}}}}}"#));
        let key = format!("plugin-{p:02}@market");
        plugins.insert(key.clone(), serde_json::json!([{"installPath": dir.to_string_lossy()}]));
        enabled.insert(key, serde_json::Value::Bool(true));
    }
    write(&home.join("plugins/installed_plugins.json"), &serde_json::json!({"version": 2, "plugins": plugins}).to_string());
    write(&home.join("settings.json"), &serde_json::json!({"enabledPlugins": enabled}).to_string());
    let mut servers = serde_json::Map::new();
    for i in 0..40 {
        servers.insert(format!("mcp-{i:02}"), serde_json::json!({"command": "node", "args": [format!("s{i}.js")], "env": {"KEY": "x"}}));
    }
    let mut projects = serde_json::Map::new();
    for i in 0..400 {
        projects.insert(format!("C:/work/p{i}"), serde_json::json!({"history": ["x".repeat(4000)], "mcpServers": {}}));
    }
    write(&root.join("home").join(".claude.json"), &serde_json::json!({"mcpServers": servers, "projects": projects}).to_string());
    (home, project)
}

/// The old code: every file read whole, serially, then `claude mcp list` awaited.
fn old_serial_scan(home: &Path) -> usize {
    let mut n = 0;
    let mut roots = vec![home.to_path_buf()];
    let installed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(home.join("plugins/installed_plugins.json")).expect("read")).expect("json");
    for v in installed["plugins"].as_object().expect("plugins").values() {
        roots.push(v[0]["installPath"].as_str().expect("path").into());
    }
    for r in roots {
        for folder in ["skills", "commands", "agents"] {
            let Ok(rd) = std::fs::read_dir(r.join(folder)) else { continue };
            for e in rd.flatten() {
                let p = if folder == "skills" { e.path().join("SKILL.md") } else { e.path() };
                if let Ok(t) = std::fs::read_to_string(&p) {
                    n += longhaul_app_lib::library::parse_front_matter(&t).len();
                }
            }
        }
    }
    n
}

fn slow_mcp_list(root: &Path, ms: u64) -> Launcher {
    let script = root.join("slow-claude.cjs");
    let lines: String = (0..61).map(|i| format!("console.log('server-{i}: x - ✔ Connected');")).collect();
    write(&script, &format!("setTimeout(() => {{ {lines} }}, {ms});"));
    Launcher::node_script(&script)
}

#[tokio::test]
async fn library_answers_fast_at_owner_scale() {
    let root = tempfile::tempdir().expect("tempdir");
    let (home, project) = owner_scale(root.path());
    let cwd = Some(project.to_string_lossy().into_owned());
    let cache = root.path().join("app-data");
    // The fake `claude mcp list` with 61 servers: 8 s here (a real one can take longer, up to the old 45 s cap).
    let cli = slow_mcp_list(root.path(), 8_000);

    // Before: serial whole-file read plus the awaited status check.
    let t = Instant::now();
    let fields = old_serial_scan(&home);
    let old_files = t.elapsed();
    let t = Instant::now();
    let out = longhaul_app_lib::system::proc::output_with_timeout(&cli, &["mcp".into(), "list".into()], Duration::from_secs(45), None).await.expect("fake list");
    let old_cli = t.elapsed();
    assert!(fields > 0 && out.stdout.lines().count() == 61);

    // After, cold: a new app start with no disk cache.
    let state = LibraryState::new(home.clone(), Some(cli.clone())).with_cache_dir(cache.clone());
    let t = Instant::now();
    let cold = state.list(cwd.clone(), false).await.expect("cold");
    let cold_ms = t.elapsed();
    let skills = cold.items.iter().filter(|i| i.kind == LibraryKind::Skill).count();
    let servers = cold.items.iter().filter(|i| i.kind == LibraryKind::Connector).count();
    let plugins = cold.items.iter().filter(|i| i.kind == LibraryKind::Plugin).count();
    let agents = cold.items.iter().filter(|i| i.kind == LibraryKind::Agent).count();
    assert_eq!((skills, servers, plugins, agents), (200, 60, 20, 18));
    assert_eq!(cold.cache, "scan");

    // Warm, same run (memory, fingerprint checked).
    let t = Instant::now();
    let warm = state.list(cwd.clone(), false).await.expect("warm");
    let warm_ms = t.elapsed();
    assert_eq!(warm.cache, "memory");

    // Warm, next app start (disk cache).
    let next = LibraryState::new(home.clone(), Some(cli)).with_cache_dir(cache);
    let t = Instant::now();
    let disk = next.list(cwd.clone(), false).await.expect("disk");
    let disk_ms = t.elapsed();
    assert_eq!(disk.cache, "disk");
    assert_eq!(disk.items, cold.items);

    // Warmed at start (what the app does on launch): the first ask is a memory hit.
    let started = LibraryState::new(home.clone(), None);
    started.warm_in_background();
    std::thread::sleep(Duration::from_millis(1500));
    let t = Instant::now();
    let prewarmed = started.list(cwd.clone(), false).await.expect("prewarmed");
    let prewarmed_ms = t.elapsed();

    println!("LIBRARY SPEED (200 skills, 60 MCP servers, 20 plugins, 18 agents, 20 commands, 2 MB .claude.json)");
    println!("  before: serial file read {} ms + `claude mcp list` (61 servers, fake at 8 s) {} ms = {} ms before anything showed", old_files.as_millis(), old_cli.as_millis(), (old_files + old_cli).as_millis());
    println!("  after cold (no cache, parallel, front matter only, no CLI): {} ms", cold_ms.as_millis());
    println!("  after warm, same run (fingerprint check, memory): {} ms", warm_ms.as_millis());
    println!("  after warm, next start (disk cache): {} ms", disk_ms.as_millis());
    println!("  after warmed at start then asked: {} ms ({})", prewarmed_ms.as_millis(), prewarmed.cache);
    println!("  backend took_ms reported: cold {} warm {} disk {}", cold.took_ms, warm.took_ms, disk.took_ms);

    assert!(warm_ms < Duration::from_millis(300), "warm {warm_ms:?}");
    assert!(disk_ms < Duration::from_millis(300), "disk {disk_ms:?}");
    assert!(prewarmed_ms < Duration::from_millis(300), "prewarmed {prewarmed_ms:?}");
    assert!(cold_ms < Duration::from_millis(2000), "cold {cold_ms:?}");
}
