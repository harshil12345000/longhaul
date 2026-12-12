//! Parsers for git's machine readable output. Pure functions, tested without a repository.

use crate::dto::{GitCommit, GitFile, GitStatus};

/// Most files one status call returns. A work tree with more changes than this is not something a person
/// reviews file by file.
pub const MAX_STATUS_FILES: usize = 20_000;

fn letter(c: Option<char>) -> String {
    match c {
        None | Some('.') => " ".to_string(),
        Some(c) => c.to_string(),
    }
}

/// Parse `git status --porcelain=v2 --branch -z`.
///
/// Records are separated by NUL. `1` is a changed file, `2` a rename or copy (its original path follows as
/// the next record), `u` an unmerged file, `?` an untracked file, `!` an ignored one. The `#` headers carry
/// the branch name, the commit, the upstream and the ahead and behind counts.
pub fn parse_status(out: &[u8]) -> GitStatus {
    let text = String::from_utf8_lossy(out);
    let mut status = GitStatus { is_repo: true, branch: None, head: None, ahead: 0, behind: 0, files: Vec::new() };
    let mut records = text.split('\0');
    while let Some(record) = records.next() {
        if record.is_empty() {
            continue;
        }
        if let Some(header) = record.strip_prefix("# ") {
            let mut parts = header.splitn(2, ' ');
            match (parts.next(), parts.next()) {
                (Some("branch.oid"), Some(oid)) if oid != "(initial)" => status.head = Some(oid.to_string()),
                (Some("branch.head"), Some(name)) if name != "(detached)" => status.branch = Some(name.to_string()),
                (Some("branch.ab"), Some(counts)) => {
                    for part in counts.split_whitespace() {
                        if let Some(n) = part.strip_prefix('+') {
                            status.ahead = n.parse().unwrap_or(0);
                        } else if let Some(n) = part.strip_prefix('-') {
                            status.behind = n.parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        if status.files.len() >= MAX_STATUS_FILES {
            continue;
        }
        let file = match record.as_bytes()[0] {
            b'1' => {
                let f: Vec<&str> = record.splitn(9, ' ').collect();
                (f.len() == 9).then(|| (f[1], f[8]))
            }
            b'2' => {
                // The original path is the next record; it is not needed.
                records.next();
                let f: Vec<&str> = record.splitn(10, ' ').collect();
                (f.len() == 10).then(|| (f[1], f[9]))
            }
            b'u' => {
                let f: Vec<&str> = record.splitn(11, ' ').collect();
                (f.len() == 11).then(|| (f[1], f[10]))
            }
            b'?' => record.strip_prefix("? ").map(|path| ("??", path)),
            _ => None,
        };
        if let Some((xy, path)) = file {
            let mut letters = xy.chars();
            let (index, worktree) = if xy == "??" { ("?".to_string(), "?".to_string()) } else { (letter(letters.next()), letter(letters.next())) };
            status.files.push(GitFile { path: path.to_string(), index, worktree });
        }
    }
    status
}

/// The `--format` string for [`parse_log`]: record separator, then hash, short hash, author, unix time and
/// subject, separated by the unit separator.
pub const LOG_FORMAT: &str = "--format=%x1e%H%x1f%h%x1f%an%x1f%ct%x1f%s";

/// Parse the output of `git log` with [`LOG_FORMAT`].
pub fn parse_log(out: &str) -> Vec<GitCommit> {
    out.split('\x1e')
        .filter_map(|record| {
            let mut f = record.trim_matches(['\n', '\r']).splitn(5, '\x1f');
            let hash = f.next().filter(|h| !h.is_empty())?;
            let short = f.next()?;
            let author = f.next()?;
            let time: i64 = f.next()?.trim().parse().ok()?;
            let subject = f.next().unwrap_or("").trim_end_matches(['\n', '\r']);
            Some(GitCommit {
                hash: hash.to_string(),
                short: short.to_string(),
                subject: subject.to_string(),
                author: author.to_string(),
                time_ms: time.saturating_mul(1000),
            })
        })
        .collect()
}

/// Parse `git branch --format=%(refname:short)`: one name per line. The "detached HEAD" pseudo entry that
/// git prints in parentheses is not a branch.
pub fn parse_branches(out: &str) -> Vec<String> {
    out.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('(')).map(str::to_string).collect()
}
