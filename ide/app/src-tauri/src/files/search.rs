//! `fs_search`: text search under a folder, the way a person expects it inside a repository.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

use ignore::WalkBuilder;
use regex::RegexBuilder;

use super::ops::{READ_CAP, SNIFF_BYTES};
use super::paths::{self, relative};
use super::FsError;
use crate::dto::SearchHit;

/// A search returns at most this many hits.
pub const MAX_HITS: usize = 500;
/// A hit's `text` is the start of its line, cut to this many characters.
pub const MAX_LINE_CHARS: usize = 300;
/// A search stops after this long and returns what it has.
const TIME_BUDGET: Duration = Duration::from_secs(10);
/// Largest compiled regex, so a pattern cannot eat memory.
const REGEX_SIZE_LIMIT: usize = 4 * 1024 * 1024;

/// Folders that are never searched, whatever the ignore files say.
fn always_skipped(name: &str) -> bool {
    paths::is_git_name(name) || name == "node_modules"
}

/// Search every text file under `root` for `query`.
///
/// - The walk follows `.gitignore`, `.git/info/exclude` and the global ignore file (inside a repository),
///   includes hidden files, and skips `.git` and `node_modules`.
/// - Binary files (a NUL in the first 8 KB, or not UTF-8) and files over 2 MB are skipped.
/// - `regex = false` searches for the text as typed. `case_sensitive = false` ignores letter case.
/// - Hits come in path order, then line order. `path` is relative to `root` with forward slashes, `line` and
///   `column` count from 1, the column in characters. At most 500 hits; an empty query finds nothing.
pub fn search(root: &str, query: &str, regex: bool, case_sensitive: bool) -> Result<Vec<SearchHit>, FsError> {
    let root_path = paths::check(root)?;
    if !root_path.is_dir() {
        return Err(FsError::NotADirectory(paths::display(&root_path)));
    }
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let pattern = if regex { query.to_string() } else { regex::escape(query) };
    let matcher = RegexBuilder::new(&pattern)
        .case_insensitive(!case_sensitive)
        .size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| FsError::BadQuery(first_line(&e.to_string())))?;

    let started = Instant::now();
    let mut hits = Vec::new();
    let walk = WalkBuilder::new(&root_path)
        .hidden(false)
        .parents(true)
        .ignore(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(true)
        .follow_links(false)
        .sort_by_file_path(|a, b| a.cmp(b))
        .filter_entry(|entry| entry.depth() == 0 || !always_skipped(&entry.file_name().to_string_lossy()))
        .build();

    for entry in walk.filter_map(Result::ok) {
        if started.elapsed() > TIME_BUDGET {
            break;
        }
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Some(rel) = relative(&root_path, entry.path()) else { continue };
        let Some(text) = read_text(entry.path()) else { continue };
        for (index, line) in text.lines().enumerate() {
            for m in matcher.find_iter(line) {
                let column = line[..m.start()].chars().count() + 1;
                hits.push(SearchHit {
                    path: rel.clone(),
                    line: u32::try_from(index + 1).unwrap_or(u32::MAX),
                    column: u32::try_from(column).unwrap_or(u32::MAX),
                    text: line.chars().take(MAX_LINE_CHARS).collect(),
                });
                if hits.len() >= MAX_HITS {
                    return Ok(hits);
                }
            }
        }
    }
    Ok(hits)
}

fn first_line(text: &str) -> String {
    text.lines().find(|l| !l.trim().is_empty() && !l.starts_with("regex parse error")).unwrap_or(text).trim().to_string()
}

/// The text of a file, or `None` for binary files, files that are not UTF-8 and files over 2 MB.
fn read_text(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > READ_CAP as u64 {
        return None;
    }
    let mut buf = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    fs::File::open(path).ok()?.take(READ_CAP as u64 + 1).read_to_end(&mut buf).ok()?;
    if buf.len() > READ_CAP || buf[..buf.len().min(SNIFF_BYTES)].contains(&0) {
        return None;
    }
    String::from_utf8(buf).ok()
}
