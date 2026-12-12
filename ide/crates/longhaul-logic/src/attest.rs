//! Attestation: the only way a claim becomes a fact (DESIGN 15.1 and 19.1 C-2).
//!
//! Public API:
//! - [`attest`] and [`attest_detailed`]: check one [`Claim`] against the repository and the obligation table. The verifier
//!   set is closed by type: `FileHashEquals`, `TextInFile`, `ObligationCheck`, `NamedTest`, `Opinion`. A message can
//!   never carry a command, so nothing here runs a process.
//! - [`safe_join`]: the one function that turns a claimed relative path into a path under the repository. It refuses
//!   absolute paths, `..`, drive letters, UNC paths, alternate streams, device names and links that leave the repository.
//! - [`ObligationLookup`]: how the attestation reads obligation statuses (implemented for `RunView`, `Vec<Obligation>`
//!   and `HashMap<Oid, ObStatus>`).
//!
//! Outcome rules: a claim that is false is `Refuted` (a missing file, a different hash, text not found, an obligation
//! that is not discharged); a claim that cannot be checked is `Unverifiable` (an unsafe path, a directory, a file over
//! 16 MiB, an empty needle, a provisional or unknown obligation, an opinion).

use longhaul_core::api::RunView;
use longhaul_core::{Attestation, Claim, ObStatus, Obligation, Oid, Verifier};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Files larger than this are never read for attestation.
pub const MAX_ATTEST_BYTES: u64 = 16 * 1024 * 1024;

/// Why a claimed path was refused.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum PathError {
    /// The path is empty or only `.`.
    #[error("the path is empty")]
    Empty,
    /// The path starts at a root.
    #[error("the path is absolute")]
    Absolute,
    /// The path is a UNC or device path (`\\server\share`, `\\?\`).
    #[error("the path is a network or device path")]
    Unc,
    /// The path names a drive (`C:`).
    #[error("the path names a drive")]
    DriveLetter,
    /// The path contains `..`.
    #[error("the path goes up a folder")]
    ParentComponent,
    /// The path has a control character, a colon (alternate stream), a wildcard or a trailing dot or space.
    #[error("the path has a character that is not allowed")]
    InvalidCharacter,
    /// The path names a Windows device such as `NUL` or `COM1`.
    #[error("the path names a device")]
    ReservedName,
    /// After following links the path leaves the repository.
    #[error("the path leaves the repository")]
    EscapesRepository,
    /// The repository or a link could not be resolved.
    #[error("the path could not be resolved: {0}")]
    Unresolvable(String),
}

/// How an attestation reads the status of an obligation.
pub trait ObligationLookup {
    /// The status of `oid`, or `None` when the obligation is not known.
    fn status(&self, oid: &Oid) -> Option<ObStatus>;
}

impl ObligationLookup for HashMap<Oid, ObStatus> {
    fn status(&self, oid: &Oid) -> Option<ObStatus> {
        self.get(oid).copied()
    }
}

impl ObligationLookup for Vec<Obligation> {
    fn status(&self, oid: &Oid) -> Option<ObStatus> {
        self.iter().find(|o| &o.id == oid).map(|o| o.status)
    }
}

impl ObligationLookup for RunView {
    fn status(&self, oid: &Oid) -> Option<ObStatus> {
        self.obligations.iter().find(|o| &o.obligation.id == oid).map(|o| o.obligation.status)
    }
}

/// The outcome of an attestation and a plain sentence that says why (for the ledger's `Attested` record).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttestResult {
    /// What the kernel concluded.
    pub outcome: Attestation,
    /// One plain sentence naming the evidence. Never contains file contents.
    pub evidence: String,
}

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5",
    "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Check a relative path without touching the disk and return its components. Backslashes count as separators on every
/// platform, so a Windows style escape is refused on Linux too.
fn components_of(rel: &str) -> Result<Vec<String>, PathError> {
    if rel.chars().any(char::is_control) {
        return Err(PathError::InvalidCharacter);
    }
    let s = rel.replace('\\', "/");
    if s.starts_with("//") {
        return Err(PathError::Unc);
    }
    if s.starts_with('/') {
        return Err(PathError::Absolute);
    }
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return Err(PathError::DriveLetter);
    }
    let mut out = Vec::new();
    for comp in s.split('/') {
        match comp {
            "" | "." => continue,
            ".." => return Err(PathError::ParentComponent),
            _ => {}
        }
        if comp.chars().any(|c| matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*')) || comp.ends_with('.') || comp.ends_with(' ') {
            return Err(PathError::InvalidCharacter);
        }
        let stem = comp.split('.').next().unwrap_or(comp).to_ascii_uppercase();
        if RESERVED.contains(&stem.as_str()) {
            return Err(PathError::ReservedName);
        }
        out.push(comp.to_string());
    }
    if out.is_empty() {
        return Err(PathError::Empty);
    }
    Ok(out)
}

/// A relative path checked without touching the disk, as forward slash components joined (`a/b/c.rs`). The same rules as
/// [`safe_join`] apart from the link check: no absolute, UNC, drive, `..`, alternate stream or device names.
pub fn normalize_rel(rel: &str) -> Result<String, PathError> {
    components_of(rel).map(|c| c.join("/"))
}

/// True when `path` is `root` or below it. Case insensitive on Windows, where the file system is.
fn is_inside(path: &Path, root: &Path) -> bool {
    if cfg!(windows) {
        let lower = |p: &Path| p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect::<Vec<_>>();
        let (a, b) = (lower(path), lower(root));
        a.len() >= b.len() && a[..b.len()] == b[..]
    } else {
        path.starts_with(root)
    }
}

/// Join a claimed relative path to the repository, or say why not.
///
/// Refused: empty, absolute, UNC and device paths, drive letters, any `..`, control characters, colons (alternate data
/// streams), wildcards, trailing dots and spaces, Windows device names, and any path that, after following links (symlinks
/// and junctions) on the part that exists, leaves the repository. The path need not exist. The result is
/// `repo.join(components)`: it is not canonicalised, so it can be shown to a person.
pub fn safe_join(repo: &Path, rel: &str) -> Result<PathBuf, PathError> {
    let comps = components_of(rel)?;
    let canon_repo = repo.canonicalize().map_err(|e| PathError::Unresolvable(format!("repository: {e}")))?;
    let mut joined = repo.to_path_buf();
    for c in &comps {
        joined.push(c);
    }
    // The deepest part that exists decides where the path really lives. A dangling link counts as existing.
    let mut probe = joined.clone();
    while fs::symlink_metadata(&probe).is_err() {
        if !probe.pop() {
            return Err(PathError::Unresolvable("no part of the path exists".to_string()));
        }
    }
    let canon = probe.canonicalize().map_err(|e| PathError::Unresolvable(e.to_string()))?;
    if !is_inside(&canon, &canon_repo) {
        return Err(PathError::EscapesRepository);
    }
    Ok(joined)
}

enum Fetched {
    Bytes(Vec<u8>),
    Missing,
    CannotRead(String),
}

fn read_file(path: &Path) -> Fetched {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Fetched::Missing,
        Err(e) => return Fetched::CannotRead(e.to_string()),
    };
    if !meta.is_file() {
        return Fetched::CannotRead("it is not a file".to_string());
    }
    if meta.len() > MAX_ATTEST_BYTES {
        return Fetched::CannotRead("it is too large to read".to_string());
    }
    match fs::read(path) {
        Ok(b) => Fetched::Bytes(b),
        Err(e) if e.kind() == ErrorKind::NotFound => Fetched::Missing,
        Err(e) => Fetched::CannotRead(e.to_string()),
    }
}

fn result(outcome: Attestation, evidence: String) -> AttestResult {
    AttestResult { outcome, evidence }
}

fn short(hash: &str) -> &str {
    hash.get(..12).unwrap_or(hash)
}

fn file_for(repo: &Path, path: &str) -> Result<PathBuf, AttestResult> {
    safe_join(repo, path).map_err(|e| result(Attestation::Unverifiable, format!("The path {path:?} cannot be checked: {e}.")))
}

fn attest_hash(repo: &Path, path: &str, sha256: &str) -> AttestResult {
    let file = match file_for(repo, path) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match read_file(&file) {
        Fetched::Missing => result(Attestation::Refuted, format!("{path} does not exist.")),
        Fetched::CannotRead(why) => result(Attestation::Unverifiable, format!("{path} cannot be read: {why}.")),
        Fetched::Bytes(bytes) => {
            let actual = hex::encode(Sha256::digest(&bytes));
            let claimed = sha256.trim().to_ascii_lowercase();
            if actual == claimed {
                result(Attestation::Verified, format!("{path} has sha256 {}.", short(&actual)))
            } else {
                result(Attestation::Refuted, format!("{path} has sha256 {}, the claim said {}.", short(&actual), short(&claimed)))
            }
        }
    }
}

fn attest_text(repo: &Path, path: &str, needle: &str) -> AttestResult {
    if needle.trim().is_empty() {
        return result(Attestation::Unverifiable, "An empty text is in every file, so it proves nothing.".to_string());
    }
    let file = match file_for(repo, path) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match read_file(&file) {
        Fetched::Missing => result(Attestation::Refuted, format!("{path} does not exist.")),
        Fetched::CannotRead(why) => result(Attestation::Unverifiable, format!("{path} cannot be read: {why}.")),
        Fetched::Bytes(bytes) => {
            // Line endings differ between checkouts; models write `\n`.
            let hay = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            if hay.contains(&needle.replace("\r\n", "\n")) {
                result(Attestation::Verified, format!("The text is in {path}."))
            } else {
                result(Attestation::Refuted, format!("The text is not in {path}."))
            }
        }
    }
}

fn attest_obligation(oid: &Oid, obligations: &dyn ObligationLookup) -> AttestResult {
    match obligations.status(oid) {
        None => result(Attestation::Unverifiable, format!("Obligation {oid} is not known.")),
        Some(ObStatus::Discharged | ObStatus::Accepted) => result(Attestation::Verified, format!("Obligation {oid} is done and its check passed.")),
        // Soft work waits for the owner: neither true nor false yet.
        Some(ObStatus::Provisional) => result(Attestation::Unverifiable, format!("Obligation {oid} is provisional and waits for the owner.")),
        Some(other) => {
            let state = format!("{other:?}").to_lowercase();
            result(Attestation::Refuted, format!("Obligation {oid} is {state} and its check has not passed."))
        }
    }
}

/// Check a claim and explain the outcome in one sentence.
pub fn attest_detailed(claim: &Claim, repo: &Path, obligations: &dyn ObligationLookup) -> AttestResult {
    match &claim.verifier {
        Verifier::FileHashEquals { path, sha256 } => attest_hash(repo, path, sha256),
        Verifier::TextInFile { path, needle } => attest_text(repo, path, needle),
        Verifier::ObligationCheck { oid } | Verifier::NamedTest { oid } => attest_obligation(oid, obligations),
        Verifier::Opinion => result(Attestation::Unverifiable, "An opinion is recorded and shown, and never attested.".to_string()),
    }
}

/// Check a claim. See the module docs for the outcome rules.
pub fn attest(claim: &Claim, repo: &Path, obligations: &dyn ObligationLookup) -> Attestation {
    attest_detailed(claim, repo, obligations).outcome
}
