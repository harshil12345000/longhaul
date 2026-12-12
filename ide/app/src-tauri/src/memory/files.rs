//! The project's own memory files, read only: `CLAUDE.md` and `AGENTS.md` at the project root, and
//! `~/.claude/CLAUDE.md` (only its headings are shown: the rest of a personal file stays out of view). Each is
//! summarized by its headings and identified by the sha256 of its content.

use sha2::{Digest, Sha256};
use std::path::{Component, Path};

/// Files bigger than this are not read.
pub const MAX_FILE_BYTES: u64 = 1_000_000;
/// The longest summary shown for one file.
pub const MAX_SUMMARY_CHARS: usize = 400;

/// One memory file as found now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryFile {
    /// `CLAUDE.md`, `AGENTS.md` or `~/.claude/CLAUDE.md`.
    pub label: String,
    pub hash: String,
    /// "Headings: Rules · Testing", or the first line when there are no headings.
    pub summary: String,
    /// Last change, epoch milliseconds (0 when unknown).
    pub modified: u64,
}

/// sha256 (hex) of a file's content, or None when it cannot be read or is too big.
pub fn hash_of(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some(hex::encode(Sha256::digest(&bytes)))
}

/// A path relative to the project that stays inside it (no `..`, no root, no drive), with forward slashes.
pub fn inside_project(rel: &str) -> Option<String> {
    let p = Path::new(rel);
    if rel.trim().is_empty() || p.is_absolute() {
        return None;
    }
    let mut parts = vec![];
    for c in p.components() {
        match c {
            Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Markdown headings of `text`, in order, without the `#` marks.
pub fn headings(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut fenced = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced || !t.starts_with('#') {
            continue;
        }
        let h = t.trim_start_matches('#');
        if h.starts_with(' ') {
            let h = h.trim();
            if !h.is_empty() {
                out.push(h.to_string());
            }
        }
    }
    out
}

fn summarize(text: &str, headings_only: bool) -> String {
    let hs = headings(text);
    let mut s = if !hs.is_empty() {
        format!("Headings: {}", hs.join(" · "))
    } else if headings_only {
        "No headings".to_string()
    } else {
        text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Empty file").to_string()
    };
    if s.chars().count() > MAX_SUMMARY_CHARS {
        s = s.chars().take(MAX_SUMMARY_CHARS - 1).collect::<String>() + "…";
    }
    s
}

fn read(path: &Path, label: &str, headings_only: bool) -> Option<MemoryFile> {
    let hash = hash_of(path)?;
    let text = String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned();
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    Some(MemoryFile { label: label.to_string(), hash, summary: summarize(&text, headings_only), modified })
}

/// The memory files that exist now, in a fixed order.
pub fn memory_files(project: &Path, claude_home: &Path) -> Vec<MemoryFile> {
    let mut out = vec![];
    if project.is_dir() {
        for name in ["CLAUDE.md", "AGENTS.md"] {
            out.extend(read(&project.join(name), name, false));
        }
    }
    out.extend(read(&claude_home.join("CLAUDE.md"), "~/.claude/CLAUDE.md", true));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_skip_code_fences_and_hashtags() {
        let t = "# One\ntext\n```\n# not a heading\n```\n## Two\n#hashtag\n";
        assert_eq!(headings(t), vec!["One", "Two"]);
    }

    #[test]
    fn inside_project_refuses_escapes() {
        assert_eq!(inside_project("src/a.ts").as_deref(), Some("src/a.ts"));
        assert_eq!(inside_project("./src/../x").as_deref(), None);
        assert_eq!(inside_project("../x"), None);
        assert_eq!(inside_project("/etc/passwd"), None);
        assert_eq!(inside_project(""), None);
    }
}
