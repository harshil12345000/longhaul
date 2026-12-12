//! Pinned files: the files an oracle depends on, hashed at admission (DESIGN 19.1 C-1 rule 3).
//!
//! - [`hash_pins`] hashes the named files.
//! - [`touches_pinned`] lists the changeset paths that touch a pin. Touching counts even when the
//!   bytes end up identical, and a path that cannot be read as repository relative counts too.
//! - [`changed_pins`] lists pins whose bytes on disk no longer match.

use std::fs;
use std::path::Path;

use longhaul_core::PinnedFile;

use crate::paths::{PathError, normalize_rel, path_key, same_path};
use crate::vcs::{hash_file, strip_verbatim};

/// The pin rule, in the words the planner prompt and every refusal use.
pub const PIN_RULE: &str = "a check may pin only files that already exist and that no task changes";

/// Why pins could not be hashed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PinError {
    #[error(transparent)]
    Path(#[from] PathError),
    #[error("the pinned file {0} does not exist on the base commit: {rule}", rule = PIN_RULE)]
    Missing(String),
    #[error("the pinned path {0} is not a file")]
    NotAFile(String),
    #[error("the pinned path {0} resolves outside the repository")]
    Escapes(String),
    #[error("could not read {path}: {message}")]
    Io { path: String, message: String },
}

/// Hashes each path (sha256 of its bytes). Paths are normalized, duplicates are dropped, and the
/// result keeps the input order.
pub fn hash_pins(repo: &Path, paths: &[String]) -> Result<Vec<PinnedFile>, PinError> {
    let io = |path: &str, e: std::io::Error| PinError::Io { path: path.to_string(), message: e.to_string() };
    let root = fs::canonicalize(repo).map(|p| strip_verbatim(&p)).map_err(|e| io(&repo.display().to_string(), e))?;
    let mut out: Vec<PinnedFile> = Vec::new();
    for raw in paths {
        let rel = normalize_rel(raw)?;
        if out.iter().any(|p| same_path(&p.path, &rel)) {
            continue;
        }
        let full = root.join(&rel);
        let real = match fs::canonicalize(&full) {
            Ok(r) => strip_verbatim(&r),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(PinError::Missing(rel)),
            Err(e) => return Err(io(&rel, e)),
        };
        if !real.starts_with(&root) {
            return Err(PinError::Escapes(rel));
        }
        if !real.is_file() {
            return Err(PinError::NotAFile(rel));
        }
        let sha256 = hash_file(&real).map_err(|e| io(&rel, e))?;
        out.push(PinnedFile { path: rel, sha256 });
    }
    Ok(out)
}

/// The changeset paths that touch a pinned file, in the pin's spelling. A changed folder that
/// contains a pin touches it. A path that is not a valid repository relative path is returned as
/// given: it can never be shown not to touch a pin.
pub fn touches_pinned(changed: &[String], pins: &[PinnedFile]) -> Vec<String> {
    let mut hits: Vec<String> = Vec::new();
    for c in changed {
        let hit = match normalize_rel(c) {
            Ok(rel) => {
                let dir = format!("{}/", path_key(&rel));
                pins.iter().find(|p| same_path(&p.path, &rel) || path_key(&p.path).starts_with(&dir)).map(|p| p.path.clone())
            }
            Err(_) => Some(c.clone()),
        };
        if let Some(h) = hit
            && !hits.contains(&h)
        {
            hits.push(h);
        }
    }
    hits
}

/// Pins whose file is gone, is no longer a file, or has different bytes.
pub fn changed_pins(repo: &Path, pins: &[PinnedFile]) -> Result<Vec<String>, PinError> {
    let mut out = Vec::new();
    for pin in pins {
        let rel = normalize_rel(&pin.path)?;
        let full = repo.join(&rel);
        match fs::symlink_metadata(&full) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => out.push(pin.path.clone()),
            Err(e) => return Err(PinError::Io { path: rel, message: e.to_string() }),
            Ok(_) if !full.is_file() => out.push(pin.path.clone()),
            Ok(_) => {
                let now = hash_file(&full).map_err(|e| PinError::Io { path: rel.clone(), message: e.to_string() })?;
                if now != pin.sha256 {
                    out.push(pin.path.clone());
                }
            }
        }
    }
    Ok(out)
}
