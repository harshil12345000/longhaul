//! Content addressed blob store: large values (changesets, command output, screenshots) live here and the
//! ledger refers to them by their sha256.
//!
//! - [`Blobs::put`]: store bytes, return the lowercase sha256 hex. Storing the same bytes twice is free.
//! - [`Blobs::put_text_redacted`]: redact secrets, then store (C-3).
//! - [`Blobs::get`] / [`Blobs::exists`]: read back; `get` checks the bytes still match the hash.
//! - [`Blobs::gc`]: delete every blob not in a keep set.
//!
//! Layout: `<data dir>/blobs/<first two hex chars>/<full hash>`. Writes go to a temp file in the same
//! folder and are renamed into place, so a crash never leaves a half written blob under a real name.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::redact::Redactor;

/// What [`Blobs::gc`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct GcReport {
    /// Blobs still stored.
    pub kept: u64,
    /// Blobs deleted.
    pub removed: u64,
    /// Bytes deleted (blobs and leftover temp files).
    pub bytes_freed: u64,
}

/// Handle to the blob folder. Cheap to clone.
#[derive(Clone, Debug)]
pub struct Blobs {
    dir: PathBuf,
    redactor: Arc<Redactor>,
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Lowercase sha256 hex of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes).as_slice())
}

fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Blobs {
    /// A blob store in `dir` (created if missing) that redacts text with `redactor`.
    pub fn open(dir: &Path, redactor: Arc<Redactor>) -> Result<Blobs> {
        std::fs::create_dir_all(dir)?;
        Ok(Blobs { dir: dir.to_path_buf(), redactor })
    }

    /// The folder blobs live in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path_for(&self, hash: &str) -> Result<PathBuf> {
        if !is_hash(hash) {
            return Err(Error::BadHash(hash.to_string()));
        }
        Ok(self.dir.join(&hash[..2]).join(hash))
    }

    /// Store `bytes` and return their sha256 hex. Already stored bytes are not written again.
    pub fn put(&self, bytes: &[u8]) -> Result<String> {
        let hash = sha256_hex(bytes);
        let path = self.path_for(&hash)?;
        if path.is_file() {
            return Ok(hash);
        }
        let shard = path.parent().unwrap_or(&self.dir);
        std::fs::create_dir_all(shard)?;
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = shard.join(format!(".{hash}.{}.{n}.tmp", std::process::id()));
        let written = (|| -> std::io::Result<()> {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()
        })();
        if let Err(e) = written {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
        if let Err(e) = std::fs::rename(&tmp, &path) {
            let _ = std::fs::remove_file(&tmp);
            // Another writer won the race with the same content; that is success.
            if !path.is_file() {
                return Err(e.into());
            }
        }
        Ok(hash)
    }

    /// Redact `text` with the store's redactor, then store it.
    pub fn put_text_redacted(&self, text: &str) -> Result<String> {
        self.put_text_redacted_with(text, &self.redactor)
    }

    /// Redact `text` with `redactor` (for example a run's own, with its extra patterns), then store it.
    pub fn put_text_redacted_with(&self, text: &str, redactor: &Redactor) -> Result<String> {
        self.put(redactor.apply(text).as_bytes())
    }

    /// The bytes stored under `hash`. Fails if the hash is malformed, missing, or the file was altered.
    pub fn get(&self, hash: &str) -> Result<Vec<u8>> {
        let path = self.path_for(hash)?;
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Error::BlobMissing(hash.to_string())),
            Err(e) => return Err(e.into()),
        };
        if sha256_hex(&bytes) != hash {
            return Err(Error::BlobCorrupt(hash.to_string()));
        }
        Ok(bytes)
    }

    /// True when a blob named `hash` is stored. A malformed hash is never stored.
    pub fn exists(&self, hash: &str) -> bool {
        self.path_for(hash).map(|p| p.is_file()).unwrap_or(false)
    }

    /// Delete every blob whose hash is not in `keep`, and leftover temp files from interrupted writes.
    pub fn gc(&self, keep: &HashSet<String>) -> Result<GcReport> {
        let mut report = GcReport::default();
        for shard in std::fs::read_dir(&self.dir)? {
            let shard = shard?.path();
            if !shard.is_dir() {
                continue;
            }
            for entry in std::fs::read_dir(&shard)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let len = entry.metadata()?.len();
                if is_hash(&name) {
                    if keep.contains(&name) {
                        report.kept += 1;
                        continue;
                    }
                    report.removed += 1;
                } else if !name.ends_with(".tmp") {
                    // Not ours; leave it alone.
                    continue;
                }
                std::fs::remove_file(entry.path())?;
                report.bytes_freed += len;
            }
            // Remove the shard folder when it is empty; a non-empty folder just stays.
            let _ = std::fs::remove_dir(&shard);
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blobs(dir: &Path) -> Blobs {
        Blobs::open(dir, Arc::new(Redactor::new(&[]).unwrap())).unwrap()
    }

    #[test]
    fn corrupt_blob_is_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let b = blobs(tmp.path());
        let h = b.put(b"abc").unwrap();
        std::fs::write(tmp.path().join(&h[..2]).join(&h), b"abd").unwrap();
        assert!(matches!(b.get(&h), Err(Error::BlobCorrupt(_))));
    }

    #[test]
    fn gc_removes_leftover_temp_files_and_keeps_foreign_files() {
        let tmp = tempfile::tempdir().unwrap();
        let b = blobs(tmp.path());
        let h = b.put(b"abc").unwrap();
        let shard = tmp.path().join(&h[..2]);
        std::fs::write(shard.join(".x.1.2.tmp"), b"half").unwrap();
        std::fs::write(shard.join("README"), b"keep me").unwrap();
        let r = b.gc(&[h.clone()].into_iter().collect()).unwrap();
        assert_eq!(r, GcReport { kept: 1, removed: 0, bytes_freed: 4 });
        assert!(shard.join("README").is_file());
        assert!(b.exists(&h));
    }

    #[test]
    fn uppercase_hash_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let b = blobs(tmp.path());
        assert!(matches!(b.get(&"A".repeat(64)), Err(Error::BadHash(_))));
    }
}
