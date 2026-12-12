//! Checks on paths that come from the UI. They are untrusted: refuse anything that is not a plain absolute
//! path, anything that climbs with `..`, and anything inside a `.git` folder.

use std::path::{Component, Path, PathBuf};

use super::FsError;

/// Check a path from the UI and return it as a [`PathBuf`].
///
/// Refused: empty paths, NUL characters, relative paths, any `..` component, a `:` inside a name on
/// Windows (alternate data streams such as `a.txt:secret`), and any component named `.git`.
pub fn check(path: &str) -> Result<PathBuf, FsError> {
    if path.trim().is_empty() {
        return Err(FsError::BadPath("the path is empty".into()));
    }
    if path.contains('\0') {
        return Err(FsError::BadPath("the path has a NUL character".into()));
    }
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err(FsError::BadPath(format!("{path} is not an absolute path")));
    }
    for component in p.components() {
        match component {
            Component::ParentDir => return Err(FsError::BadPath("paths with .. are not allowed".into())),
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                if is_git_name(&name) {
                    return Err(FsError::BadPath("the .git folder is off limits".into()));
                }
                if cfg!(windows) && name.contains(':') {
                    return Err(FsError::BadPath("a name with a colon is not allowed".into()));
                }
            }
            _ => {}
        }
    }
    Ok(p.to_path_buf())
}

/// True for a folder named `.git` (any letter case on Windows, where file names are not case sensitive).
pub fn is_git_name(name: &str) -> bool {
    if cfg!(windows) { name.eq_ignore_ascii_case(".git") } else { name == ".git" }
}

/// A path as the UI wants it: forward slashes, and without the `\\?\` prefix Windows sometimes adds.
pub fn display(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.replace('\\', "/")
}

/// The part of `path` below `root`, with forward slashes. `None` when `path` is not under `root`.
pub fn relative(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root).ok().map(display)
}
