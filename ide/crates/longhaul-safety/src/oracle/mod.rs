//! Oracles: the commands that decide whether an obligation is discharged (DESIGN 19.1 C-1).
//!
//! Public API:
//! - [`Runner`] with [`RunnerCfg`] runs an oracle command as a process tree ([`crate::proc`]) with
//!   an environment allowlist, a timeout, capped output, and redaction before anything leaves this
//!   module. Returns an [`OracleOutcome`].
//! - [`admit`] admits an [`longhaul_core::ObligationDraft`]'s command oracle only if it is red on the
//!   base commit, gives the same exit code twice, has its pinned files hashed, and leaves the
//!   checkout as it found it. Otherwise a [`Rejection`] says why, in plain words.
//! - [`pins`]: hash pinned files, find changesets that touch them, find pins that changed.
//! - [`allow`]: the build roles' command allowlist and its Claude Code `--allowedTools` form.
//!
//! The kernel passes K1's redactor as the [`Redactor`] closure.

mod admit;
pub mod allow;
pub mod pins;

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use admit::{Admitted, Rejection, admit, admit_with_evidence};

use crate::proc;

/// Turns raw output into output that is safe to store and show.
pub type Redactor = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// Default output cap: 64 KB, half head and half tail.
pub const DEFAULT_OUTPUT_CAP: usize = 64 * 1024;

/// Room left for the "bytes omitted" marker and for redaction making text longer.
const CAP_SLACK: usize = 128;

/// Errors from running an oracle.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Proc(#[from] proc::Error),
}

/// How the runner runs commands.
#[derive(Clone)]
pub struct RunnerCfg {
    /// Output kept per run, in bytes (head and tail).
    pub output_cap_bytes: usize,
    /// Used when a run asks for a zero timeout.
    pub default_timeout: Duration,
    /// Applied to all output before it is returned.
    pub redactor: Redactor,
    /// Environment variable names passed to the command in addition to the base set
    /// ([`proc::base_env`]). Everything else in the kernel's environment is withheld.
    pub env_allow: Vec<String>,
}

impl RunnerCfg {
    /// 64 KB of output, a ten minute default timeout, no extra environment.
    pub fn new(redactor: Redactor) -> Self {
        RunnerCfg { output_cap_bytes: DEFAULT_OUTPUT_CAP, default_timeout: Duration::from_secs(600), redactor, env_allow: Vec::new() }
    }
}

impl fmt::Debug for RunnerCfg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunnerCfg")
            .field("output_cap_bytes", &self.output_cap_bytes)
            .field("default_timeout", &self.default_timeout)
            .field("env_allow", &self.env_allow)
            .finish_non_exhaustive()
    }
}

/// What one oracle run gave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OracleOutcome {
    /// `Some(0)` means the oracle holds. `None` after a timeout.
    pub exit_code: Option<i32>,
    /// stdout and stderr, redacted and capped.
    pub output: String,
    pub duration_ms: u64,
    pub timed_out: bool,
}

impl OracleOutcome {
    /// True only for exit code 0 without a timeout.
    pub fn passed(&self) -> bool {
        self.exit_code == Some(0) && !self.timed_out
    }
}

/// Runs oracle commands.
#[derive(Clone, Debug)]
pub struct Runner {
    cfg: RunnerCfg,
}

impl Runner {
    /// A runner with the given settings.
    pub fn new(cfg: RunnerCfg) -> Self {
        Runner { cfg }
    }

    /// The settings.
    pub fn cfg(&self) -> &RunnerCfg {
        &self.cfg
    }

    /// Runs `cmd` in `cwd`. A zero `timeout` means the default timeout.
    pub async fn run(&self, cmd: &str, cwd: &Path, timeout: Duration) -> Result<OracleOutcome, Error> {
        let timeout = if timeout.is_zero() { self.cfg.default_timeout } else { timeout };
        let env = proc::base_env(&self.cfg.env_allow);
        let raw = proc::run_tree(cmd, cwd, timeout, self.cfg.output_cap_bytes, &env).await?;
        let redacted = (self.cfg.redactor)(&raw.output);
        let output = proc::keep_head(redacted, self.cfg.output_cap_bytes + CAP_SLACK);
        Ok(OracleOutcome { exit_code: raw.exit_code, output, duration_ms: raw.duration_ms, timed_out: raw.timed_out })
    }
}
