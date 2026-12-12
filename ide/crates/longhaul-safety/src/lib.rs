//! longhaul-safety: everything that touches the owner's repository or runs a command.
//!
//! - [`vcs`]: the confined git wrapper ([`vcs::Git`]) and the tree hash.
//! - [`guard`]: the episode guard ([`guard::Guard`]) and [`guard::restore`].
//! - [`oracle`]: the oracle runner, admission, pins and the command allowlist.
//! - [`proc`]: process trees that die as a whole (Job Object on Windows, process group elsewhere).
//! - [`paths`]: repository relative path rules shared by all of the above.
//!
//! Spec: DESIGN.md 19.1 (C-1, C-3, C-9).

pub mod guard;
pub mod oracle;
pub mod paths;
pub mod proc;
pub mod vcs;

pub use guard::{Guard, GuardReport, restore};
pub use vcs::Git;
