//! Self hosting refusal: the kernel never works on the Longhaul source checkout itself, nor on a repository that
//! contains it or sits inside it, unless the owner sets `LONGHAUL_ALLOW_SELF=1`.

use std::path::{Path, PathBuf};

/// The root of the git checkout that holds this crate's source (the folder with `.git` above
/// `CARGO_MANIFEST_DIR`), canonicalized. `None` when the source is not in a checkout (an installed binary).
pub fn longhaul_checkout_root() -> Option<PathBuf> {
    let mut dir = canonical(Path::new(env!("CARGO_MANIFEST_DIR")))?;
    loop {
        if dir.join(".git").exists() {
            return Some(dir);
        }
        dir = dir.parent()?.to_path_buf();
    }
}

fn canonical(p: &Path) -> Option<PathBuf> {
    let c = std::fs::canonicalize(p).ok()?;
    Some(strip_verbatim(&c))
}

/// The canonical form of the nearest existing ancestor of `p`, with the rest of `p` appended.
fn canonical_lenient(p: &Path) -> PathBuf {
    let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf()) };
    let mut rest = Vec::new();
    let mut cur = abs.as_path();
    loop {
        if let Some(c) = canonical(cur) {
            return rest.iter().rev().fold(c, |acc, part| acc.join(part));
        }
        match (cur.parent(), cur.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                cur = parent;
            }
            _ => return abs,
        }
    }
}

fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p.to_path_buf(),
    }
}

fn key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/').to_string();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

fn inside(child: &str, parent: &str) -> bool {
    child == parent || child.starts_with(&format!("{parent}/"))
}

/// Why `repo` may not be used, if it is the Longhaul source checkout, inside it, or contains it. The caller skips this
/// check when self hosting is allowed.
pub fn self_hosting_refusal(repo: &Path) -> Option<String> {
    let own = longhaul_checkout_root()?;
    let target = canonical(repo).unwrap_or_else(|| repo.to_path_buf());
    let (t, o) = (key(&target), key(&own));
    if inside(&t, &o) {
        return Some(format!(
            "{} is the Longhaul source checkout or inside it; Longhaul does not work on its own source (set LONGHAUL_ALLOW_SELF=1 to allow it)",
            target.display()
        ));
    }
    if inside(&o, &t) {
        return Some(format!(
            "{} contains the Longhaul source checkout; Longhaul does not work on its own source (set LONGHAUL_ALLOW_SELF=1 to allow it)",
            target.display()
        ));
    }
    None
}

/// Why `data_dir` may not hold the ledger of a run on the repository rooted at `repo_root`: it is that folder or
/// inside it, where a builder could rewrite the ledger (and an ignored folder is invisible to the guard).
pub(crate) fn data_dir_refusal(data_dir: &Path, repo_root: &Path) -> Option<String> {
    let data = canonical_lenient(data_dir);
    let root = canonical_lenient(repo_root);
    inside(&key(&data), &key(&root)).then(|| {
        format!(
            "The data folder {} is inside the repository {}. Longhaul keeps its ledger outside the repository it works on, so the work cannot change it; pick a data folder outside the repository.",
            data.display(),
            root.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_compares_whole_components() {
        assert!(inside("c:/a/b", "c:/a"));
        assert!(inside("c:/a", "c:/a"));
        assert!(!inside("c:/ab", "c:/a"));
    }

    #[test]
    fn a_data_folder_inside_the_repository_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let repo = d.path().join("repo");
        std::fs::create_dir_all(repo.join(".longhaul")).unwrap();
        assert!(data_dir_refusal(&repo.join(".longhaul"), &repo).is_some());
        assert!(data_dir_refusal(&repo, &repo).is_some());
        // Not created yet: compared by its spelled path.
        assert!(data_dir_refusal(&repo.join("new").join("data"), &repo).is_some());
        assert!(data_dir_refusal(&d.path().join("data"), &repo).is_none());
        assert!(data_dir_refusal(&d.path().join("repo2"), &repo).is_none());
    }

    #[test]
    fn a_temp_folder_is_not_self() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(self_hosting_refusal(d.path()), None);
    }
}
