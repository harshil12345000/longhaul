//! Project context for a chat: the caller's own extra prompt, the project's Style brief and the
//! "Project memory" block, joined into the one value of Claude Code's `--append-system-prompt <prompt>` flag
//! ("Add text to the end of the default system prompt", checked with `claude --help` on 2.1.334).
//!
//! The Style part is bounded to [`MAX_STYLE_CHARS`] whole lines, and a line that looks like it holds a secret
//! is dropped; the memory block is already bounded by `memory::MemoryStore::for_prompt`.

use crate::memory::redactor;

/// The most of the Style brief a chat gets (the same bound the Style page renders to).
pub const MAX_STYLE_CHARS: usize = crate::memory::style::MAX_BRIEF_CHARS;

/// The heading above the Style brief.
pub const STYLE_HEADING: &str = "Style brief (the owner's taste for this project, from Longhaul's Style page):";

/// The Style brief cut to whole lines within [`MAX_STYLE_CHARS`], without any line that holds a secret.
pub fn bound_style(brief: &str) -> String {
    let red = redactor();
    let mut out = String::new();
    for line in brief.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()) {
        if red.contains_secret(line) {
            continue;
        }
        let extra = usize::from(!out.is_empty());
        if out.chars().count() + extra + line.chars().count() > MAX_STYLE_CHARS {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    red.apply(&out)
}

/// The full `--append-system-prompt` value: `base`, then the Style brief under [`STYLE_HEADING`], then the
/// memory block. None when all three are empty. The value never starts with `-`, so it cannot read as a flag.
pub fn compose_append(base: Option<&str>, style_brief: Option<&str>, memory_block: &str) -> Option<String> {
    let mut parts: Vec<String> = vec![];
    if let Some(b) = base.map(str::trim).filter(|b| !b.is_empty()) {
        parts.push(b.to_string());
    }
    let style = style_brief.map(bound_style).unwrap_or_default();
    if !style.trim().is_empty() {
        parts.push(format!("{STYLE_HEADING}\n{style}"));
    }
    if !memory_block.trim().is_empty() {
        parts.push(memory_block.trim().to_string());
    }
    if parts.is_empty() {
        return None;
    }
    let mut text = parts.join("\n\n");
    if text.starts_with('-') {
        text.insert_str(0, "Note: ");
    }
    Some(text)
}
