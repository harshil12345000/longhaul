//! On demand context: MCP servers and skills load only when needed or called.
//!
//! Measured on Claude Code 2.1.334 with Haiku: a chat with a full personal setup starts at
//! 98,576 tokens. MCP tool schemas are already deferred by the CLI's own tool search (`ToolSearch` is in every init
//! event), but the names of 1,373 MCP tools, the servers' instructions and 191 skill descriptions are still sent.
//!
//! - **Smart startup** (the default): `--strict-mcp-config` (no MCP server starts: no tokens, no processes, about
//!   3 s faster) and a skill listing budget of one character (`SLASH_COMMAND_TOOL_CHAR_BUDGET`), so skill
//!   descriptions are not listed. Hooks, CLAUDE.md, plugins, agents and every skill stay loaded: a skill is used
//!   when it is called (Longhaul's `/` menu expands its SKILL.md into the message). Measured: 50,890 tokens.
//! - **Adding an MCP server to one chat**: the chat restarts with `--resume` WITHOUT `--strict-mcp-config`, so the
//!   CLI reads its own MCP config (Longhaul never reads, copies or logs it), and `--disallowedTools mcp__<server>`
//!   holds back every other server by name. Measured with one server (9 tools): +3.7k tokens.
//! - **Load everything**: no flags. **Slim**: unchanged, and it wins.
//!
//! Public API: [`ChatContextOpts`], [`Startup`], [`context_args`], [`context_env`], [`mcp_tool_prefix`],
//! [`held_back`], [`skill_body_from`], [`skill_file_for`], the Tauri command [`chat_skill_body`].

use super::ChatError;
use crate::library::{LibraryItem, LibraryKind, LibraryState};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::OnceLock;
use tauri::State;

/// The skill listing budget in Smart startup, in characters. One character lists no descriptions; every skill
/// still resolves when called by name.
pub const SKILL_LIST_BUDGET: &str = "1";
/// The most characters of a SKILL.md body expanded into one message (about 3k tokens).
pub const SKILL_BODY_CHARS: usize = 12_000;
const MAX_SERVER_NAME: usize = 200;

/// How a chat starts. Chosen per chat by the view (Settings default, the session card overrides it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Startup {
    /// No MCP servers unless added, skills on call. The default.
    Smart,
    /// No user settings, skills, plugins or MCP servers.
    Slim,
    /// The owner's whole setup.
    Full,
}

/// The context part of `chat_start` (sent next to `opts`, so the shared `ChatStartOpts` stays as it is).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatContextOpts {
    /// `smart` (also when absent), `slim` or `full`.
    #[serde(default)]
    pub startup: Option<String>,
    /// MCP servers to load in this chat, by the name `claude mcp list` prints.
    #[serde(default)]
    pub load_mcp: Vec<String>,
    /// Every MCP server the owner has (names only), so the ones not chosen can be held back.
    #[serde(default)]
    pub known_mcp: Vec<String>,
}

impl ChatContextOpts {
    /// The startup mode. `lean` (the R3 Slim switch in `ChatStartOpts`) wins over everything.
    pub fn mode(&self, lean: bool) -> Result<Startup, ChatError> {
        if lean {
            return Ok(Startup::Slim);
        }
        match self.startup.as_deref().map(str::trim) {
            None | Some("") | Some("smart") => Ok(Startup::Smart),
            Some("slim") => Ok(Startup::Slim),
            Some("full") => Ok(Startup::Full),
            Some(other) => Err(ChatError::Invalid(format!("Unknown startup \"{other}\". Use smart, slim or full."))),
        }
    }
}

/// `mcp__<server>`: the CLI's tool name prefix for a server (characters outside `A-Za-z0-9_-` become `_`).
pub fn mcp_tool_prefix(server: &str) -> String {
    let norm: String = server.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    format!("mcp__{norm}")
}

/// The tool prefixes of every known server that is not loaded, in the order known, without repeats.
pub fn held_back(load: &[String], known: &[String]) -> Vec<String> {
    let loaded: Vec<String> = load.iter().map(|s| mcp_tool_prefix(s.trim())).collect();
    let mut out: Vec<String> = Vec::new();
    for name in known {
        let p = mcp_tool_prefix(name.trim());
        if !loaded.contains(&p) && !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

fn server_name(value: &str) -> Result<&str, ChatError> {
    let v = value.trim();
    if v.is_empty() || v.starts_with('-') || v.chars().any(char::is_control) || v.chars().count() > MAX_SERVER_NAME {
        return Err(ChatError::Invalid("That MCP server name is not valid.".into()));
    }
    Ok(v)
}

/// The flags this startup adds after the base list. Slim's flags come from `build_args` (`lean`).
pub fn context_args(ctx: &ChatContextOpts, startup: Startup) -> Result<Vec<String>, ChatError> {
    for name in ctx.load_mcp.iter().chain(&ctx.known_mcp) {
        server_name(name)?;
    }
    match startup {
        Startup::Slim | Startup::Full => Ok(Vec::new()),
        Startup::Smart if ctx.load_mcp.is_empty() => Ok(vec!["--strict-mcp-config".into()]),
        Startup::Smart => {
            if ctx.known_mcp.is_empty() {
                return Err(ChatError::Invalid(
                    "Your list of MCP servers is not loaded yet, so the others cannot be held back. Open Tools and try again.".into(),
                ));
            }
            let deny = held_back(&ctx.load_mcp, &ctx.known_mcp);
            Ok(if deny.is_empty() { Vec::new() } else { vec!["--disallowedTools".into(), deny.join(",")] })
        }
    }
}

/// Environment for the chat process. A variable the owner already set is never overridden (`has`).
/// `ENABLE_TOOL_SEARCH=true` keeps MCP tools deferred after a server is added to a chat that ran without any
/// (the CLI otherwise holds tool search off for that conversation; its own message says this value overrides it).
pub fn context_env(startup: Startup, has: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    let wanted: &[(&str, &str)] = match startup {
        Startup::Slim => &[],
        Startup::Full => &[("ENABLE_TOOL_SEARCH", "true")],
        Startup::Smart => &[("SLASH_COMMAND_TOOL_CHAR_BUDGET", SKILL_LIST_BUDGET), ("ENABLE_TOOL_SEARCH", "true")],
    };
    wanted.iter().filter(|(k, _)| !has(k)).map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// A skill expanded into a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillBody {
    pub name: String,
    /// The SKILL.md body without front matter, with its folder named first, bounded and with secrets hidden.
    pub body: String,
    pub truncated: bool,
    /// How many secret looking values were hidden.
    pub redacted: u32,
}

fn secret_patterns() -> &'static [Regex] {
    static P: OnceLock<Vec<Regex>> = OnceLock::new();
    P.get_or_init(|| {
        [
            r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?-----END [A-Z ]*PRIVATE KEY-----",
            r"\bsk-[A-Za-z0-9_-]{16,}",
            r"\b(?:ghp|gho|ghu|ghs|ghr|github_pat)_[A-Za-z0-9_]{20,}",
            r"\bxox[abprs]-[A-Za-z0-9-]{10,}",
            r"\bAKIA[0-9A-Z]{16}\b",
            r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
            r"(?i)\b([A-Z0-9_]*(?:api[_-]?key|secret|token|password|passwd)[A-Z0-9_]*)(\s*[:=]\s*)[^\s'\x22]{8,}",
        ]
        .iter()
        .map(|p| Regex::new(p).expect("valid pattern"))
        .collect()
    })
}

/// Hides secret looking values. Returns the text and how many were hidden.
pub fn redact(text: &str) -> (String, u32) {
    let mut out = text.to_string();
    let mut n = 0u32;
    for (i, re) in secret_patterns().iter().enumerate() {
        let count = re.find_iter(&out).count() as u32;
        if count == 0 {
            continue;
        }
        n += count;
        out = if i == secret_patterns().len() - 1 { re.replace_all(&out, "$1$2[hidden]").into_owned() } else { re.replace_all(&out, "[hidden]").into_owned() };
    }
    (out, n)
}

fn strip_front_matter(text: &str) -> &str {
    let t = text.trim_start_matches('\u{feff}');
    let mut lines = t.split_inclusive('\n');
    if lines.next().map(str::trim) != Some("---") {
        return t;
    }
    let mut offset = t.split_inclusive('\n').next().map(str::len).unwrap_or(0);
    for line in lines {
        offset += line.len();
        if line.trim() == "---" {
            return &t[offset..];
        }
    }
    t
}

/// The message part for skill `name` from its SKILL.md text: front matter dropped, folder named, secrets hidden,
/// at most [`SKILL_BODY_CHARS`] characters of the body.
pub fn skill_body_from(name: &str, file_text: &str, base_dir: &str) -> SkillBody {
    let (clean, redacted) = redact(strip_front_matter(file_text).trim());
    let truncated = clean.chars().count() > SKILL_BODY_CHARS;
    let mut body: String = clean.chars().take(SKILL_BODY_CHARS).collect();
    if truncated {
        body.push_str("\n\n[The rest of this skill was cut to keep the message small. Read SKILL.md in the folder above for the rest.]");
    }
    SkillBody { name: name.to_string(), body: format!("Base directory for this skill: {base_dir}\n\n{body}"), truncated, redacted }
}

/// The SKILL.md of a skill the library listed, by name. Only a file named `SKILL.md` of a skill item is returned,
/// so the view can never make this read any other file.
pub fn skill_file_for(items: &[LibraryItem], name: &str) -> Result<PathBuf, ChatError> {
    let item = items
        .iter()
        .find(|i| i.kind == LibraryKind::Skill && i.name == name.trim())
        .ok_or_else(|| ChatError::NotFound(format!("No skill called \"{}\" is installed here.", name.trim())))?;
    let path = PathBuf::from(item.path.as_deref().unwrap_or_default());
    if path.file_name().and_then(|f| f.to_str()) != Some("SKILL.md") {
        return Err(ChatError::Invalid("That skill has no SKILL.md file.".into()));
    }
    Ok(path)
}

/// `chat_skill_body(cwd, name)`: the bounded, secret free body of an installed skill for the composer's skill chip.
/// The library scan it reads is cached and never starts a process (it used to wait for `claude mcp list`,
/// up to 45 s with many servers, before the first skill of a chat could load).
#[tauri::command]
pub async fn chat_skill_body(library: State<'_, LibraryState>, cwd: Option<String>, name: String) -> Result<SkillBody, String> {
    skill_body(&library, cwd, name).await
}

/// [`chat_skill_body`] without Tauri: a user, project or plugin skill the library lists, by name.
pub async fn skill_body(library: &LibraryState, cwd: Option<String>, name: String) -> Result<SkillBody, String> {
    let lib = library.list(cwd, false).await?;
    let path = skill_file_for(&lib.items, &name).map_err(|e| e.for_ui())?;
    let text = tokio::fs::read_to_string(&path).await.map_err(|_| "That skill's SKILL.md could not be read.".to_string())?;
    let base = path.parent().map(crate::system::paths::forward_slashes).unwrap_or_default();
    Ok(skill_body_from(name.trim(), &text, &base))
}
