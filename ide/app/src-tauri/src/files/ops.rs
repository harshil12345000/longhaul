//! `fs_list`, `fs_read` and `fs_write`: the blocking work behind the commands.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::UNIX_EPOCH;

use ignore::WalkBuilder;

use super::atomic::write_atomic;
use super::paths::{self, display};
use super::FsError;
use crate::dto::{FileContent, FsEntry};

/// `fs_read` returns at most this many bytes of a file.
pub const READ_CAP: usize = 2 * 1024 * 1024;
/// A file counts as binary when a NUL byte shows up in its first 8 KB.
pub const SNIFF_BYTES: usize = 8 * 1024;
/// `fs_write` refuses text larger than this.
pub const WRITE_CAP: usize = 64 * 1024 * 1024;

fn modified_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// The names in `dir` that git would not ignore, found with the same rules `git status` uses (`.gitignore`
/// files up to the repository root, `.git/info/exclude`, the global ignore file). Outside a repository
/// nothing is ignored.
fn visible_names(dir: &Path) -> HashSet<OsString> {
    WalkBuilder::new(dir)
        .max_depth(Some(1))
        .hidden(false)
        .parents(true)
        .ignore(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(true)
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.depth() == 1)
        .map(|e| e.file_name().to_os_string())
        .collect()
}

/// One directory level: folders first, then files, each sorted case insensitively. Ignored entries are
/// listed and marked `ignored`; `.git` is not listed.
pub fn list(path: &str) -> Result<Vec<FsEntry>, FsError> {
    let dir = paths::check(path)?;
    let meta = fs::metadata(&dir).map_err(|e| FsError::io(&dir, e))?;
    if !meta.is_dir() {
        return Err(FsError::NotADirectory(display(&dir)));
    }
    let visible = visible_names(&dir);
    let mut entries = Vec::new();
    for item in fs::read_dir(&dir).map_err(|e| FsError::io(&dir, e))? {
        let Ok(item) = item else { continue };
        let name = item.file_name();
        let name_text = name.to_string_lossy().into_owned();
        if paths::is_git_name(&name_text) {
            continue;
        }
        // Follow links so a link to a folder behaves like a folder; a broken link is listed as a file.
        let full = item.path();
        let meta = fs::metadata(&full).or_else(|_| item.metadata());
        let (is_dir, size, modified) = match &meta {
            Ok(m) => (m.is_dir(), if m.is_dir() { 0 } else { m.len() }, modified_ms(m)),
            Err(_) => (false, 0, 0),
        };
        entries.push(FsEntry { ignored: !visible.contains(&name), name: name_text, path: display(&full), is_dir, size, modified_ms: modified });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

/// The editor language id for a file name, from its extension (or a well known file name).
pub fn language_for(file_name: &str) -> Option<&'static str> {
    let lower = file_name.to_ascii_lowercase();
    match lower.as_str() {
        "dockerfile" => return Some("dockerfile"),
        "makefile" => return Some("makefile"),
        "cargo.lock" | "pnpm-lock.yaml" => return Some(if lower.ends_with(".yaml") { "yaml" } else { "toml" }),
        _ => {}
    }
    let ext = lower.rsplit_once('.').map(|(_, e)| e)?;
    Some(match ext {
        "rs" => "rust",
        "ts" | "mts" | "cts" | "tsx" => "typescript",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "svelte" => "svelte",
        "json" | "jsonc" | "json5" => "json",
        "md" | "markdown" => "markdown",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" | "sass" => "scss",
        "py" => "python",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "cpp",
        "cs" => "csharp",
        "sh" | "bash" | "zsh" => "shell",
        "ps1" | "psm1" => "powershell",
        "bat" | "cmd" => "batch",
        "sql" => "sql",
        "xml" | "svg" => "xml",
        "txt" | "log" => "plaintext",
        _ => return None,
    })
}

/// Cut `bytes` back to the last complete UTF-8 character. Only the end may be cut: `None` when the bytes are
/// not UTF-8 anywhere else.
fn utf8_prefix(bytes: &[u8]) -> Option<&str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text),
        // `error_len() == None` means the input just ended in the middle of a character.
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&bytes[..e.valid_up_to()]).ok(),
        Err(_) => None,
    }
}

/// Read the first 2 MB of a file. A file with a NUL byte in its first 8 KB, or with bytes that are not
/// UTF-8, comes back as `binary` with no text (so the editor can never save a lossy copy over it).
pub fn read(path: &str) -> Result<FileContent, FsError> {
    let file_path = paths::check(path)?;
    let meta = fs::metadata(&file_path).map_err(|e| FsError::io(&file_path, e))?;
    if meta.is_dir() {
        return Err(FsError::NotAFile(display(&file_path)));
    }
    let mut buf = Vec::new();
    fs::File::open(&file_path)
        .and_then(|f| f.take(READ_CAP as u64 + 1).read_to_end(&mut buf))
        .map_err(|e| FsError::io(&file_path, e))?;
    let truncated = buf.len() > READ_CAP;
    buf.truncate(READ_CAP);
    let name = file_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let language = language_for(&name).map(str::to_string);

    let binary_by_nul = buf[..buf.len().min(SNIFF_BYTES)].contains(&0);
    let text = if binary_by_nul {
        None
    } else if truncated {
        // The 2 MB cut may fall inside a multi byte character.
        utf8_prefix(&buf).map(str::to_string)
    } else {
        std::str::from_utf8(&buf).ok().map(str::to_string)
    };
    Ok(FileContent { path: display(&file_path), binary: text.is_none(), text, size: meta.len(), truncated, language })
}

/// Replace a file's content with `text`, atomically: a temp file in the same folder, then a rename. The
/// folder must exist; nothing inside `.git` can be written.
pub fn write(path: &str, text: &str) -> Result<(), FsError> {
    let target = paths::check(path)?;
    if text.len() > WRITE_CAP {
        return Err(FsError::TooBig);
    }
    let parent = target.parent().ok_or_else(|| FsError::BadPath("the path has no folder".into()))?;
    if !parent.is_dir() {
        return Err(FsError::NoSuchFolder(display(parent)));
    }
    if fs::metadata(&target).is_ok_and(|m| m.is_dir()) {
        return Err(FsError::NotAFile(display(&target)));
    }
    // Writing through a link must change the file it points to, not replace the link.
    let real = match fs::symlink_metadata(&target) {
        Ok(m) if m.file_type().is_symlink() => fs::canonicalize(&target).map_err(|e| FsError::io(&target, e))?,
        _ => target.clone(),
    };
    let real_text = display(&real);
    if real != target {
        // The link's destination gets the same checks as a path from the UI.
        paths::check(&real_text)?;
    }
    write_atomic(&real, text.as_bytes()).map_err(|e| FsError::io(&real, e))
}
