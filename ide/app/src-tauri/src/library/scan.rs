//! The file part of the Library: skills, commands, agents and plugins read from folders, and MCP server NAMES read
//! from config files. Nothing here starts a process.
//!
//! Speed: a scan is three phases.
//! 1. [`plan`]: list the folders (read_dir only, no file is read).
//! 2. [`stamp`]: size and modified time of every file the scan would read, in parallel. The stamps hash to a
//!    fingerprint; when it matches the cache, nothing is read.
//! 3. [`read_units`]: read the files, in parallel, only the first [`HEAD_BYTES`] of each (the front matter).

use super::{ConnectorStatus, LibraryItem, LibraryKind};
use crate::system::paths::forward_slashes;
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};

const DESCRIPTION_CHARS: usize = 300;
/// Front matter sits at the top: the scan reads at most this much of each file.
pub const HEAD_BYTES: u64 = 16 * 1024;

/// `key: value` pairs of a `---` front matter block. Handles quotes and `>`/`|` multi line values.
pub fn parse_front_matter(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut lines = text.trim_start_matches('\u{feff}').lines().map(|l| l.trim_end_matches('\r'));
    if lines.next().map(str::trim) != Some("---") {
        return out;
    }
    let body: Vec<&str> = lines.take_while(|l| l.trim() != "---").collect();
    let mut i = 0;
    while i < body.len() {
        let line = body[i];
        i += 1;
        if line.starts_with(char::is_whitespace) || line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        let value = if matches!(value, ">" | "|" | ">-" | "|-" | ">+" | "|+") {
            let mut parts = Vec::new();
            while i < body.len() && (body[i].starts_with(char::is_whitespace) || body[i].trim().is_empty()) {
                if !body[i].trim().is_empty() {
                    parts.push(body[i].trim());
                }
                i += 1;
            }
            parts.join(if value.starts_with('|') { "\n" } else { " " })
        } else {
            unquote(value)
        };
        out.insert(key.trim().to_string(), value);
    }
    out
}

fn unquote(v: &str) -> String {
    let b = v.as_bytes();
    if b.len() >= 2 && ((b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'')) {
        v[1..v.len() - 1].replace("\\\"", "\"").replace("''", "'")
    } else {
        v.to_string()
    }
}

pub(crate) fn short(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= DESCRIPTION_CHARS {
        flat
    } else {
        let mut cut: String = flat.chars().take(DESCRIPTION_CHARS - 1).collect();
        cut.push('…');
        cut
    }
}

pub(crate) fn item(kind: LibraryKind, id: String, name: String, description: Option<String>, scope: &str, path: &Path, source: Option<&str>) -> LibraryItem {
    LibraryItem {
        kind,
        id,
        name,
        description: description.filter(|d| !d.trim().is_empty()).map(|d| short(&d)),
        scope: scope.into(),
        path: Some(forward_slashes(path)),
        status: None,
        source: source.map(String::from),
        enabled: true,
    }
}

/// The first [`HEAD_BYTES`] of a file as text (lossy at a cut character).
fn read_head(path: &Path) -> Option<String> {
    let f = std::fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(4096);
    f.take(HEAD_BYTES).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

// ------------------------------------------------------------------------------------------------ plan

/// One file the scan reads.
#[derive(Clone, Debug)]
pub(crate) enum What {
    /// `<dir>/SKILL.md`; the folder name is the fallback name.
    Skill { file: PathBuf, folder: String },
    Command(PathBuf),
    Agent(PathBuf),
    /// A plugin's `.claude-plugin/plugin.json`.
    Manifest { dir: PathBuf, key: String },
    /// A config file whose stamp counts but which the planner already read (settings.json, installed_plugins.json).
    Stamp(PathBuf),
}

#[derive(Clone, Debug)]
pub(crate) struct Unit {
    pub what: What,
    pub scope: &'static str,
    /// The plugin key (`name@marketplace`) of the folder, if it is a plugin's.
    pub plugin: Option<String>,
}

impl Unit {
    fn file(&self) -> PathBuf {
        match &self.what {
            What::Skill { file, .. } | What::Command(file) | What::Agent(file) | What::Stamp(file) => file.clone(),
            What::Manifest { dir, .. } => dir.join(".claude-plugin/plugin.json"),
        }
    }
}

fn is_dir_entry(e: &std::fs::DirEntry) -> bool {
    match e.file_type() {
        Ok(t) if t.is_dir() => true,
        Ok(t) if t.is_symlink() => e.path().is_dir(),
        _ => false,
    }
}

/// The units of one `.claude`-like folder (read_dir only).
fn plan_folder(root: &Path, scope: &'static str, plugin: Option<&str>, out: &mut Vec<Unit>) {
    let unit = |what| Unit { what, scope, plugin: plugin.map(String::from) };
    if let Ok(rd) = std::fs::read_dir(root.join("skills")) {
        let mut dirs: Vec<std::fs::DirEntry> = rd.filter_map(Result::ok).filter(is_dir_entry).collect();
        dirs.sort_by_key(|e| e.file_name());
        for e in dirs {
            let folder = e.file_name().to_string_lossy().into_owned();
            out.push(unit(What::Skill { file: e.path().join("SKILL.md"), folder }));
        }
    }
    for folder in ["commands", "agents"] {
        let Ok(rd) = std::fs::read_dir(root.join(folder)) else { continue };
        let mut files: Vec<PathBuf> = rd
            .filter_map(Result::ok)
            .filter(|e| e.file_type().map(|t| !t.is_dir()).unwrap_or(false))
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
            .filter(|p| !p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase().starts_with("readme")).unwrap_or(true))
            .collect();
        files.sort();
        for f in files {
            out.push(unit(if folder == "commands" { What::Command(f) } else { What::Agent(f) }));
        }
    }
}

fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

/// The enabled installed plugins: (key, install folder).
pub(crate) fn enabled_plugins(claude_home: &Path) -> Vec<(String, PathBuf)> {
    let enabled: HashMap<String, bool> = read_json(&claude_home.join("settings.json"))
        .get("enabledPlugins")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let installed = read_json(&claude_home.join("plugins/installed_plugins.json"));
    let mut out = Vec::new();
    if let Some(plugins) = installed.get("plugins").and_then(Value::as_object) {
        let mut keys: Vec<&String> = plugins.keys().collect();
        keys.sort();
        for key in keys {
            if enabled.get(key.as_str()) == Some(&false) {
                continue;
            }
            let Some(entry) = plugins[key].as_array().and_then(|a| a.first()) else { continue };
            let Some(dir) = entry.get("installPath").and_then(Value::as_str).map(PathBuf::from) else { continue };
            if dir.is_dir() {
                out.push((key.clone(), dir));
            }
        }
    }
    out
}

/// The home part: the owner's own folder and every enabled plugin.
pub(crate) fn plan_home(claude_home: &Path) -> Vec<Unit> {
    let mut out = vec![
        Unit { what: What::Stamp(claude_home.join("settings.json")), scope: "user", plugin: None },
        Unit { what: What::Stamp(claude_home.join("plugins/installed_plugins.json")), scope: "user", plugin: None },
    ];
    plan_folder(claude_home, "user", None, &mut out);
    for (key, dir) in enabled_plugins(claude_home) {
        out.push(Unit { what: What::Manifest { dir: dir.clone(), key: key.clone() }, scope: "plugin", plugin: Some(key.clone()) });
        plan_folder(&dir, "plugin", Some(&key), &mut out);
    }
    out
}

/// The project part: `<project>/.claude`.
pub(crate) fn plan_project(project: &Path) -> Vec<Unit> {
    let mut out = Vec::new();
    plan_folder(&project.join(".claude"), "project", None, &mut out);
    out
}

// ------------------------------------------------------------------------------------------------ parallel

/// `f` over `items` on up to 8 threads, results in the input order.
pub(crate) fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
    if items.len() < 16 || threads <= 1 {
        return items.iter().map(&f).collect();
    }
    let chunk = items.len().div_ceil(threads);
    let f = &f;
    std::thread::scope(|s| {
        let handles: Vec<_> = items.chunks(chunk).map(|c| s.spawn(move || c.iter().map(f).collect::<Vec<R>>())).collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    })
}

// ------------------------------------------------------------------------------------------------ stamp

fn mtime_nanos(m: &std::fs::Metadata) -> u128 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0)
}

/// A fingerprint of every file the units read: path, size, modified time. Missing files count too.
pub(crate) fn stamp(units: &[Unit]) -> String {
    let parts = par_map(units, |u| {
        let f = u.file();
        match std::fs::metadata(&f) {
            Ok(m) => format!("{}|{}|{}", f.display(), m.len(), mtime_nanos(&m)),
            Err(_) => format!("{}|-", f.display()),
        }
    });
    let mut h = std::collections::hash_map::DefaultHasher::new();
    parts.len().hash(&mut h);
    for p in &parts {
        p.hash(&mut h);
    }
    format!("{:016x}-{}", h.finish(), parts.len())
}

/// The stamp of one file, for config files read on their own.
pub(crate) fn file_stamp(path: &Path) -> String {
    match std::fs::metadata(path) {
        Ok(m) => format!("{}|{}", m.len(), mtime_nanos(&m)),
        Err(_) => "-".into(),
    }
}

// ------------------------------------------------------------------------------------------------ read

/// Reads the units into items, in parallel. Plugin items carry their manifest's name; their skills, commands and
/// agents name that plugin as their source.
pub(crate) fn read_units(units: &[Unit]) -> Vec<LibraryItem> {
    let read = par_map(units, |u| -> Option<LibraryItem> {
        match &u.what {
            What::Stamp(_) => None,
            What::Skill { file, folder } => {
                let text = read_head(file)?;
                let fm = parse_front_matter(&text);
                let name = fm.get("name").cloned().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| folder.clone());
                Some(item(LibraryKind::Skill, name.clone(), name, fm.get("description").cloned(), u.scope, file, u.plugin.as_deref()))
            }
            What::Command(file) | What::Agent(file) => {
                let kind = if matches!(u.what, What::Agent(_)) { LibraryKind::Agent } else { LibraryKind::Command };
                let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let fm = read_head(file).map(|t| parse_front_matter(&t)).unwrap_or_default();
                // A command is invoked by its file name; an agent by its declared name.
                let name = if kind == LibraryKind::Agent { fm.get("name").cloned().unwrap_or(stem) } else { stem };
                Some(item(kind, name.clone(), name, fm.get("description").cloned(), u.scope, file, u.plugin.as_deref()))
            }
            What::Manifest { dir, key } => {
                let manifest = read_json(&dir.join(".claude-plugin/plugin.json"));
                let name = manifest
                    .get("name")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .unwrap_or_else(|| key.split('@').next().unwrap_or(key).to_string());
                let description = manifest.get("description").and_then(Value::as_str).map(String::from);
                let mut it = item(LibraryKind::Plugin, key.clone(), name, description, "plugin", dir, None);
                it.source = None;
                Some(it)
            }
        }
    });
    let mut items: Vec<LibraryItem> = read.into_iter().flatten().collect();
    // The source of a plugin's items is the plugin's NAME (from its manifest), not its key.
    let names: HashMap<String, String> = items.iter().filter(|i| i.kind == LibraryKind::Plugin).map(|i| (i.id.clone(), i.name.clone())).collect();
    for it in items.iter_mut().filter(|i| i.kind != LibraryKind::Plugin) {
        if let Some(src) = it.source.take() {
            it.source = Some(names.get(&src).cloned().unwrap_or_else(|| src.split('@').next().unwrap_or(&src).to_string()));
        }
    }
    items
}

/// Everything that can be read from files: user, project and enabled plugin items (no connectors).
pub fn scan_local(claude_home: &Path, project: Option<&Path>) -> Vec<LibraryItem> {
    let home = read_units(&plan_home(claude_home));
    let project = project.map(|p| read_units(&plan_project(p))).unwrap_or_default();
    order(home, project)
}

/// User items, then the project's, then the plugins'.
pub(crate) fn order(home: Vec<LibraryItem>, project: Vec<LibraryItem>) -> Vec<LibraryItem> {
    let (user, plugin): (Vec<_>, Vec<_>) = home.into_iter().partition(|i| i.scope == "user");
    user.into_iter().chain(project).chain(plugin).collect()
}

// ------------------------------------------------------------------------------------------------ MCP names

#[derive(Deserialize, Default)]
struct ClaudeJson {
    #[serde(default, rename = "mcpServers")]
    mcp_servers: BTreeMap<String, IgnoredAny>,
    #[serde(default)]
    projects: BTreeMap<String, ProjectJson>,
}

#[derive(Deserialize, Default)]
struct ProjectJson {
    #[serde(default, rename = "mcpServers")]
    mcp_servers: BTreeMap<String, IgnoredAny>,
}

#[derive(Deserialize, Default)]
struct McpJson {
    #[serde(default, rename = "mcpServers")]
    mcp_servers: BTreeMap<String, IgnoredAny>,
}

/// Where Claude Code keeps `.claude.json`: beside the `.claude` folder, or inside a custom config folder.
pub fn claude_json_path(claude_home: &Path) -> PathBuf {
    if claude_home.file_name().and_then(|n| n.to_str()) == Some(".claude")
        && let Some(parent) = claude_home.parent()
    {
        return parent.join(".claude.json");
    }
    claude_home.join(".claude.json")
}

fn norm_path_key(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// MCP server names from config files, as `claude mcp list` prints them: the owner's (`~/.claude.json`), this
/// project's (`.claude.json` project entry and `<project>/.mcp.json`) and each enabled plugin's
/// (`plugin:<plugin>:<server>`). Only the NAMES are read: no command, URL, header or environment value ever leaves
/// this function. `claude.ai` connectors live in the account, not in a file: they come from the last status check.
pub fn mcp_names_from_config(claude_home: &Path, project: Option<&Path>, plugins: &[(String, String, PathBuf)]) -> Vec<(String, &'static str)> {
    names_for(&read_claude_json(claude_home), project, plugins)
}

/// The server names in `.claude.json` (it can be megabytes: parsed once per change, values skipped unread).
#[derive(Clone, Default)]
pub(crate) struct ConfigNames {
    user: Vec<String>,
    projects: Vec<(String, Vec<String>)>,
}

pub(crate) fn read_claude_json(claude_home: &Path) -> ConfigNames {
    let cj: ClaudeJson = std::fs::read(claude_json_path(claude_home)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    ConfigNames {
        user: cj.mcp_servers.into_keys().collect(),
        projects: cj
            .projects
            .into_iter()
            .filter(|(_, v)| !v.mcp_servers.is_empty())
            .map(|(k, v)| (norm_path_key(&k), v.mcp_servers.into_keys().collect()))
            .collect(),
    }
}

pub(crate) fn names_for(cfg: &ConfigNames, project: Option<&Path>, plugins: &[(String, String, PathBuf)]) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = Vec::new();
    let mut push = |name: String, scope: &'static str| {
        if !name.trim().is_empty() && !out.iter().any(|(n, _)| *n == name) {
            out.push((name, scope));
        }
    };
    for name in &cfg.user {
        push(name.clone(), "user");
    }
    if let Some(p) = project {
        let want = norm_path_key(&p.to_string_lossy());
        for (k, names) in &cfg.projects {
            if *k == want {
                for name in names {
                    push(name.clone(), "project");
                }
            }
        }
        let mj: McpJson = std::fs::read(p.join(".mcp.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for name in mj.mcp_servers.keys() {
            push(name.clone(), "project");
        }
    }
    for (_key, plugin_name, dir) in plugins {
        let mut names: Vec<String> = Vec::new();
        let file = read_json(&dir.join(".mcp.json"));
        let map = file.get("mcpServers").unwrap_or(&file);
        if let Some(m) = map.as_object() {
            names.extend(m.keys().cloned());
        }
        if let Some(m) = read_json(&dir.join(".claude-plugin/plugin.json")).get("mcpServers").and_then(Value::as_object) {
            names.extend(m.keys().cloned());
        }
        for n in names {
            push(format!("plugin:{plugin_name}:{n}"), "plugin");
        }
    }
    out
}

/// A connector row: a name and a status (never the target).
pub(crate) fn connector(name: &str, scope: &str, status: ConnectorStatus, description: Option<String>) -> LibraryItem {
    LibraryItem {
        kind: LibraryKind::Connector,
        id: name.to_string(),
        name: name.to_string(),
        description,
        scope: scope.into(),
        path: None,
        status: Some(status),
        source: name.strip_prefix("plugin:").and_then(|r| r.split(':').next()).map(String::from),
        enabled: true,
    }
}
