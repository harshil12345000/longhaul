//! Errors and refusals.
//!
//! - [`Refusal`]: an owner command the kernel will not carry out, with a plain reason for the screen.
//! - [`Error`]: something underneath failed (the ledger, git, a task).

use serde::{Deserialize, Serialize};

/// A command the kernel refused. `reason` is plain words for the owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{command} refused: {reason}")]
pub struct Refusal {
    /// The command's name, for example `start`.
    pub command: String,
    /// Why, in plain words.
    pub reason: String,
}

impl Refusal {
    /// A refusal of `command` because of `reason`.
    pub fn new(command: impl Into<String>, reason: impl Into<String>) -> Self {
        Refusal { command: command.into(), reason: reason.into() }
    }
}

/// Failures below the kernel.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The ledger or the blob store failed.
    #[error("ledger: {0}")]
    Store(#[from] longhaul_store::Error),
    /// Git failed or refused.
    #[error("git: {0}")]
    Git(#[from] longhaul_safety::vcs::Error),
    /// A blocking task panicked or was cancelled.
    #[error("background task failed: {0}")]
    Task(String),
    /// The run's task is gone (the kernel is shutting down).
    #[error("the run's task has stopped")]
    Closed,
    /// No such run.
    #[error("unknown run {0}")]
    UnknownRun(String),
    /// The run's ledger could not be written, so its task stopped (reopening the kernel recovers the run).
    #[error("The run's ledger cannot be written: {0}")]
    Fatal(String),
}

/// `Result` with the kernel's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;
