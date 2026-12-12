//! The `claude -p` argument list for one chat. Pure, so it is tested without a process.
//!
//! Every value from the UI is validated: the permission mode comes from a closed set (never
//! `bypassPermissions`), effort from the CLI's levels, and model, tool and folder values may not start
//! with `-`, so nothing the UI sends can turn into a flag.

use super::ChatError;
use crate::dto::ChatStartOpts;

/// Permission modes the chat may use. `bypassPermissions` is deliberately absent.
pub const PERMISSION_MODES: [&str; 5] = ["default", "acceptEdits", "plan", "auto", "dontAsk"];
/// Effort levels the CLI accepts.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// How the session id reaches the CLI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionArg {
    /// A new session with an id Longhaul chose (`--session-id`).
    New(String),
    /// Continue an existing session (`--resume`).
    Resume(String),
}

impl SessionArg {
    /// The session id either way.
    pub fn id(&self) -> &str {
        match self {
            SessionArg::New(id) | SessionArg::Resume(id) => id,
        }
    }
}

/// [`build_args`] plus the startup's context flags (`ondemand.rs`): Smart startup adds
/// `--strict-mcp-config` or, with servers added to this chat, `--disallowedTools` for every other server; Slim
/// (`lean`, or `startup: "slim"`) keeps the flags; Load everything adds none.
pub fn build_chat_args(opts: &ChatStartOpts, session: &SessionArg, ctx: &super::ondemand::ChatContextOpts) -> Result<Vec<String>, ChatError> {
    let startup = ctx.mode(opts.lean)?;
    let mut with_lean = opts.clone();
    with_lean.lean = startup == super::ondemand::Startup::Slim;
    let mut args = build_args(&with_lean, session)?;
    args.extend(super::ondemand::context_args(ctx, startup)?);
    Ok(args)
}

/// Builds the full argument list (after the program and any launcher prefix).
pub fn build_args(opts: &ChatStartOpts, session: &SessionArg) -> Result<Vec<String>, ChatError> {
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    match session {
        SessionArg::New(id) => push(&mut args, "--session-id", plain("session id", id)?),
        SessionArg::Resume(id) => push(&mut args, "--resume", plain("session id", id)?),
    }
    if let Some(model) = non_empty(&opts.model) {
        push(&mut args, "--model", plain("model", model)?);
    }
    if let Some(effort) = non_empty(&opts.effort) {
        if !EFFORTS.contains(&effort) {
            return Err(ChatError::Invalid(format!("Unknown effort \"{effort}\". Use one of {}.", EFFORTS.join(", "))));
        }
        push(&mut args, "--effort", effort);
    }
    let mode = match &opts.permission_mode {
        None => "default",
        Some(m) if PERMISSION_MODES.contains(&m.as_str()) => m.as_str(),
        Some(m) => {
            return Err(ChatError::Invalid(format!(
                "Permission mode \"{m}\" is not allowed. Use one of {}.",
                PERMISSION_MODES.join(", ")
            )));
        }
    };
    push(&mut args, "--permission-mode", mode);
    // Verified on Claude Code 2.1.334: tool approvals arrive as `can_use_tool`
    // control requests on stdout and are answered with `control_response` lines on stdin.
    push(&mut args, "--permission-prompt-tool", "stdio");

    for dir in &opts.add_dirs {
        push(&mut args, "--add-dir", plain("folder", dir)?);
    }
    if let Some(prompt) = non_empty(&opts.append_system_prompt) {
        args.push("--append-system-prompt".into());
        args.push(prompt.to_string());
    }
    let tools: Vec<&str> = opts.allowed_tools.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect();
    if !tools.is_empty() {
        for t in &tools {
            plain("tool", t)?;
        }
        args.push("--allowedTools".into());
        args.push(tools.join(","));
    }
    if opts.lean {
        // DESIGN C-12 without the episode-only parts: a chat keeps its session (history, resume) and
        // asks for permissions instead of running in dontAsk with a fixed tool list.
        // `--disable-slash-commands` is left out on purpose: `/compact` and `/context` must reach the CLI.
        args.extend(["--strict-mcp-config", "--setting-sources", "project"].map(String::from));
    }
    Ok(args)
}

fn push(args: &mut Vec<String>, flag: &str, value: &str) {
    args.push(flag.to_string());
    args.push(value.to_string());
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

/// A value that must not be empty or look like a flag.
fn plain<'a>(what: &str, value: &'a str) -> Result<&'a str, ChatError> {
    let v = value.trim();
    if v.is_empty() || v.starts_with('-') || v.contains(['\n', '\r', '\0']) {
        return Err(ChatError::Invalid(format!("That {what} is not valid.")));
    }
    Ok(v)
}
