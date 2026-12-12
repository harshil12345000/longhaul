//! longhaul-store: the run ledger and everything derived from it.
//!
//! - [`Store`] (module [`ledger`]): a crash safe, hash chained SQLite ledger (`longhaul.db`, WAL,
//!   `synchronous=FULL`) with a run index; `create_run`, `append`, `append_batch`, `records`, `last_seq`,
//!   `runs`, `verify`, `blobs`. [`verify_records`], [`record_hash`] and [`Chain`] work on records in memory.
//! - [`Blobs`] (module [`blob`]): content addressed files next to the ledger; `put`, `put_text_redacted`,
//!   `get`, `exists`, `gc`.
//! - [`Redactor`] (module [`redact`]): secret redaction applied to every appended event and to redacted
//!   blobs (DESIGN 19.1 C-3).
//! - [`Clock`], [`SystemClock`], [`ManualClock`] (module [`clock`]): injected time.
//! - [`fold`]: `Folder` and `fold()` turn records into a `RunView`.
//! - [`replay`]: `Replayer` seeks to any seq and gives playback timing hints.
//! - [`demo`]: the deterministic "demo-shop" ledger the UI and screenshots show.
//!
//! All calls are synchronous; async callers wrap them in `spawn_blocking`.

pub mod blob;
pub mod clock;
pub mod demo;
pub mod error;
pub mod fold;
pub mod ledger;
pub mod redact;
pub mod replay;

pub use blob::{Blobs, GcReport};
pub use clock::{Clock, ManualClock, SystemClock};
pub use error::{Error, Result};
pub use fold::Folder;
pub use ledger::{Chain, Store, VerifyReport, canonical_json, record_hash, verify_records};
pub use redact::Redactor;
pub use replay::Replayer;
