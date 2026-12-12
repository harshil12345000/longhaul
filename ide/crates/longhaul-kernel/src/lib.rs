//! longhaul-kernel: the event loop that ties the ledger, the safety layer, the providers and the logic together.
//!
//! Public API:
//! - [`Kernel::open`]`(`[`KernelCfg`]`)`: opens the store and recovers every run whose last status was Running
//!   (open episodes are closed as `Cancelled`, the checkout is restored to the last green commit, the run is Paused
//!   with "Recovered after a restart").
//! - [`Kernel::command`]: every owner [`longhaul_core::api::Command`]. A refused command returns a [`Refusal`] and is
//!   broadcast as `KernelEvent::Refused`. [`Kernel::create_run`] is `CreateRun` that also returns the new run id.
//! - [`Kernel::subscribe`]: `KernelEvent::Record` for every new ledger record, `View` coalesced to at most one per
//!   100 ms per run, and `Providers` when a provider pauses or resumes.
//! - [`Kernel::runs`], [`Kernel::view`], [`Kernel::records`]: projections. [`Kernel::wait_until`] waits (event driven)
//!   for a run's [`Snapshot`] to satisfy a predicate; tests and the command line use it.
//! - [`KernelCfg`] and [`Providers`]: the data folder, one `Arc<dyn Provider>` per provider kind, the clock, the oracle
//!   runner (with the redactor and the toolchain environment allowlist), default caps and routing, leases.
//! - [`Kernel::digest`] / [`digest::digest`]: the morning digest: per obligation proof (admitted red on base, the
//!   landing commit and its passing check output), actuals (episodes, tokens, retires, restores, pauses, observed
//!   quota) and every decision with its reason.
//! - [`Kernel::rewind`]: go back to a checkpoint (a retire commit or the base) with `git revert` on the run branch;
//!   the reverted work is reopened and the run is left Paused. [`digest::Checkpoint`] lists the checkpoints and
//!   [`digest::SAFETY_CLAIMS`] holds the Safety card's exact claims.
//! - [`panel`]: the defect panel's types and routing (built, not wired live in v1).
//!
//! One task per run owns that run's state and waits, with `tokio::select!`, on exactly: owner commands, internal
//! records from its episode tasks, episode completion, the provider unpause timer, and the view flush timer (which
//! exists only while a view is dirty). Each episode task carries its own lease timer. Nothing polls.
//!
//! Rules the kernel enforces (DESIGN 19.1): only the kernel marks an obligation done, by running its admitted oracle
//! on the checkout (C-1); one builder at a time in the real checkout on `longhaul/<run>`, read only roles under the
//! whole tree guard (C-3, C-9); infrastructure failures pause the provider and never charge an attempt (C-4); every
//! budget only falls and global caps stop the run (C-5); a retire is candidate oracle, regression oracles, one commit of
//! exactly the files the guard saw; a failure restores the last green commit. A repository that contains, or is inside,
//! the Longhaul source checkout is refused unless `LONGHAUL_ALLOW_SELF=1`, and so is a data folder inside the repository.
//! A check command a model wrote never runs before the owner's `ApprovePlan`: a planner's drafts wait (shown in a note)
//! and are admitted on approval; mid run a navigator may only reuse check commands the owner already approved. When the
//! ledger cannot be written the run's task stops and every wait on the run ends with [`Error::Fatal`].

mod actor;
mod admission;
mod cards;
mod config;
pub mod digest;
mod episode;
mod error;
mod kernel;
mod kstate;
pub mod panel;
mod plan_check;
mod recovery;
mod relay;
mod selfhost;
mod steering;
mod util;

pub use config::{KernelCfg, Providers, TOOLCHAIN_ENV, default_caps, default_routing, mock_routing};
pub use error::{Error, Refusal, Result};
pub use kernel::{CONTEXT_MAX_CHARS, Kernel, RunExtras, Snapshot};
pub use selfhost::{longhaul_checkout_root, self_hosting_refusal};

/// The provider crate, re-exported so hosts (the command line, the app) can build providers without a dependency
/// of their own.
pub use longhaul_provider as provider;
