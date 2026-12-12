//! The crate's error type. Every fallible function in `longhaul-store` returns [`Result`].

/// Everything that can go wrong in the ledger, the blob store or the redactor.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// SQLite refused an operation.
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// A file or folder could not be read or written.
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    /// An event could not be turned into JSON or back.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// A redaction pattern does not compile.
    #[error("bad redaction pattern {pattern:?}: {source}")]
    Pattern {
        pattern: String,
        #[source]
        source: Box<regex::Error>,
    },
    /// An event was appended to a run that was never created.
    #[error("unknown run {0}")]
    UnknownRun(String),
    /// `create_run` was called twice for the same run.
    #[error("run {0} already exists")]
    RunExists(String),
    /// The request itself is wrong (for example a `RunCreated` that names another run).
    #[error("invalid request: {0}")]
    Invalid(String),
    /// A blob reference is not a 64 character lowercase sha256 hex string.
    #[error("not a blob hash: {0:?}")]
    BadHash(String),
    /// No blob with this hash is stored.
    #[error("blob {0} not found")]
    BlobMissing(String),
    /// The stored bytes no longer hash to the blob's name.
    #[error("blob {0} is corrupt")]
    BlobCorrupt(String),
    /// A stored row cannot be read back (out of range number, unreadable event).
    #[error("ledger row is unreadable: {0}")]
    Corrupt(String),
    /// A thread panicked while holding the database lock.
    #[error("the ledger lock was poisoned by a panic")]
    Poisoned,
}

/// `Result` with the crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;
