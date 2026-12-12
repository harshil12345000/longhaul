//! Repository relative paths. Every path that enters this crate from outside (a changeset, a pin,
//! a file to delete) goes through [`normalize_rel`] first.
//!
//! - [`normalize_rel`]: forward slashes, no `..`, not absolute, not inside `.git`.
//! - [`same_path`]: compares two normalized paths, case insensitively on Windows.
//! - [`path_key`]: the comparison key used by [`same_path`], for sets and maps.

/// Why a path was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("a path is empty")]
    Empty,
    #[error("the path {0:?} is absolute; paths must be relative to the repository")]
    Absolute(String),
    #[error("the path {0:?} leaves the repository with `..`")]
    ParentComponent(String),
    #[error("the path {0:?} points inside .git")]
    GitDir(String),
    #[error("the path {0:?} has a character that is not allowed")]
    BadChar(String),
}

/// Normalizes a repository relative path: forward slashes, no `.` or empty components.
///
/// Refuses empty paths, absolute paths (`/x`, `C:/x`, `//server/x`), any `..` component, any
/// component named `.git` (case insensitive), NUL bytes, and on Windows a `:` anywhere (drive
/// letters and alternate data streams). On Windows a backslash is read as a separator; elsewhere
/// it is a legal file name character.
pub fn normalize_rel(path: &str) -> Result<String, PathError> {
    if path.contains('\0') {
        return Err(PathError::BadChar(path.to_string()));
    }
    let unified: String = if cfg!(windows) { path.replace('\\', "/") } else { path.to_string() };
    if unified.is_empty() {
        return Err(PathError::Empty);
    }
    if unified.starts_with('/') || has_drive_prefix(&unified) {
        return Err(PathError::Absolute(path.to_string()));
    }
    if cfg!(windows) && unified.contains(':') {
        return Err(PathError::BadChar(path.to_string()));
    }
    let mut parts: Vec<&str> = Vec::new();
    for comp in unified.split('/') {
        match comp {
            "" | "." => continue,
            ".." => return Err(PathError::ParentComponent(path.to_string())),
            c if c.eq_ignore_ascii_case(".git") => return Err(PathError::GitDir(path.to_string())),
            c => parts.push(c),
        }
    }
    if parts.is_empty() {
        return Err(PathError::Empty);
    }
    Ok(parts.join("/"))
}

/// Like [`normalize_rel`], but `""` and `"."` mean the repository root and give `""`.
pub fn normalize_rel_or_root(path: &str) -> Result<String, PathError> {
    let trimmed = path.trim_matches(|c| c == '/' || (cfg!(windows) && c == '\\'));
    if trimmed.is_empty() || trimmed == "." {
        if path.starts_with('/') {
            return Err(PathError::Absolute(path.to_string()));
        }
        return Ok(String::new());
    }
    normalize_rel(path)
}

fn has_drive_prefix(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// The key two paths are compared by: lowercase on Windows, unchanged elsewhere.
pub fn path_key(path: &str) -> String {
    if cfg!(windows) { path.to_lowercase() } else { path.to_string() }
}

/// True when two normalized paths name the same file (case insensitive on Windows).
pub fn same_path(a: &str, b: &str) -> bool {
    path_key(a) == path_key(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_refuses() {
        assert_eq!(normalize_rel("a/./b//c").unwrap(), "a/b/c");
        assert_eq!(normalize_rel("./a").unwrap(), "a");
        assert!(matches!(normalize_rel(""), Err(PathError::Empty)));
        assert!(matches!(normalize_rel("./"), Err(PathError::Empty)));
        assert!(matches!(normalize_rel("/etc"), Err(PathError::Absolute(_))));
        assert!(matches!(normalize_rel("C:/x"), Err(PathError::Absolute(_))));
        assert!(matches!(normalize_rel("a/../b"), Err(PathError::ParentComponent(_))));
        assert!(matches!(normalize_rel(".GIT/config"), Err(PathError::GitDir(_))));
        assert!(matches!(normalize_rel("a/.git"), Err(PathError::GitDir(_))));
        assert!(normalize_rel("a\0b").is_err());
        assert_eq!(normalize_rel(".gitignore").unwrap(), ".gitignore");
    }

    #[cfg(windows)]
    #[test]
    fn windows_rules() {
        assert_eq!(normalize_rel("a\\b").unwrap(), "a/b");
        assert!(normalize_rel("..\\x").is_err());
        assert!(normalize_rel("\\\\server\\share").is_err());
        assert!(normalize_rel("file.txt:stream").is_err());
        assert!(same_path("Src/A.rs", "src/a.rs"));
    }

    #[test]
    fn root_forms() {
        assert_eq!(normalize_rel_or_root("").unwrap(), "");
        assert_eq!(normalize_rel_or_root(".").unwrap(), "");
        assert_eq!(normalize_rel_or_root("sub/").unwrap(), "sub");
        assert!(normalize_rel_or_root("/").is_err());
        assert!(normalize_rel_or_root("..").is_err());
    }
}
