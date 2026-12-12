//! The two writes the Library page makes, each one file:
//! - turning an item off or on for ONE project: one rule in `<project>/.claude/settings.local.json` (personal, kept
//!   out of git). Skills `Skill(skill:<name>)`, agents `Agent(<name>)`, connectors `mcp__<name>` in
//!   `permissions.deny`; plugins `enabledPlugins["name@marketplace"]`. Every other key is kept.
//! - New skill: `<project>/.claude/skills/<name>/SKILL.md` or `<claude home>/skills/<name>/SKILL.md`, never over an
//!   existing folder.

use super::{LibraryItem, LibraryKind};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// The project's personal settings file.
pub fn settings_local(project: &Path) -> PathBuf {
    project.join(".claude").join("settings.local.json")
}

/// The deny rule that turns an item off (None for plugins and commands).
pub fn deny_rule(kind: LibraryKind, id: &str) -> Option<String> {
    match kind {
        LibraryKind::Connector => Some(format!("mcp__{id}")),
        LibraryKind::Skill => Some(format!("Skill(skill:{id})")),
        LibraryKind::Agent => Some(format!("Agent({id})")),
        LibraryKind::Plugin | LibraryKind::Command => None,
    }
}

/// What the project's settings say: deny rules and plugin switches.
#[derive(Default)]
pub struct ProjectSwitches {
    deny: Vec<String>,
    plugins: Map<String, Value>,
}

impl ProjectSwitches {
    pub fn read(project: Option<&Path>) -> Self {
        let Some(p) = project else { return Self::default() };
        let v: Value = std::fs::read_to_string(settings_local(p)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let deny = v
            .pointer("/permissions/deny")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
        let plugins = v.get("enabledPlugins").and_then(Value::as_object).cloned().unwrap_or_default();
        Self { deny, plugins }
    }

    pub fn enabled(&self, it: &LibraryItem) -> bool {
        if it.kind == LibraryKind::Plugin {
            return self.plugins.get(&it.id).and_then(Value::as_bool) != Some(false);
        }
        deny_rule(it.kind, &it.id).is_none_or(|r| !self.deny.contains(&r))
    }
}

/// The settings after turning `id` on or off. Pure: the caller writes it.
pub fn apply_toggle(settings: &Value, kind: LibraryKind, id: &str, on: bool) -> Result<Value, String> {
    let mut next = settings.as_object().cloned().unwrap_or_default();
    if kind == LibraryKind::Plugin {
        let mut ep = next.get("enabledPlugins").and_then(Value::as_object).cloned().unwrap_or_default();
        ep.insert(id.to_string(), Value::Bool(on));
        next.insert("enabledPlugins".into(), Value::Object(ep));
        return Ok(Value::Object(next));
    }
    let rule = deny_rule(kind, id).ok_or("Commands cannot be turned off here.")?;
    let mut perms = next.get("permissions").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut deny: Vec<Value> = perms.get("deny").and_then(Value::as_array).cloned().unwrap_or_default();
    deny.retain(|r| r.as_str() != Some(rule.as_str()));
    if !on {
        deny.push(Value::String(rule));
    }
    if deny.is_empty() {
        perms.remove("deny");
    } else {
        perms.insert("deny".into(), Value::Array(deny));
    }
    if perms.is_empty() {
        next.remove("permissions");
    } else {
        next.insert("permissions".into(), Value::Object(perms));
    }
    Ok(Value::Object(next))
}

/// Writes the toggle into the project's settings file.
pub fn write_toggle(project: &Path, kind: LibraryKind, id: &str, on: bool) -> Result<(), String> {
    let file = settings_local(project);
    let current: Value = match std::fs::read_to_string(&file) {
        Ok(t) => serde_json::from_str(&t).map_err(|_| "The project's .claude/settings.local.json is not valid JSON, so it was left as it is.".to_string())?,
        Err(_) => json!({}),
    };
    let next = apply_toggle(&current, kind, id, on)?;
    std::fs::create_dir_all(file.parent().unwrap_or(project)).map_err(|e| format!("Could not create the .claude folder: {e}"))?;
    let text = serde_json::to_string_pretty(&next).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&file, text).map_err(|e| format!("Could not save .claude/settings.local.json: {e}"))
}

/// A skill name as Claude Code expects it: lowercase letters, digits and single hyphens, up to 64 characters.
pub fn skill_name_error(name: &str) -> Option<&'static str> {
    let ok_chars = name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if name.is_empty() {
        Some("Give it a name.")
    } else if name.len() > 64 {
        Some("Keep it under 64 characters.")
    } else if !ok_chars || !name.starts_with(|c: char| c.is_ascii_lowercase()) {
        Some("Use lowercase letters, numbers and hyphens, starting with a letter.")
    } else if name.contains("--") || name.ends_with('-') {
        Some("No double or trailing hyphens.")
    } else {
        None
    }
}

/// Creates `<base>/skills/<name>/SKILL.md`. Refuses an existing folder.
pub fn write_skill(base: &Path, name: &str, description: &str, body: &str) -> Result<PathBuf, String> {
    if let Some(e) = skill_name_error(name) {
        return Err(e.into());
    }
    let dir = base.join("skills").join(name);
    if dir.exists() {
        return Err(format!("A skill named {name} already exists here."));
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create the skill folder: {e}"))?;
    let desc = description.split_whitespace().collect::<Vec<_>>().join(" ");
    // A JSON string is a valid YAML double quoted string.
    let text = format!("---\nname: {name}\ndescription: {}\n---\n\n{}\n", Value::String(desc), body.replace("\r\n", "\n").trim_end());
    let file = dir.join("SKILL.md");
    std::fs::write(&file, text).map_err(|e| format!("Could not write SKILL.md: {e}"))?;
    Ok(file)
}
