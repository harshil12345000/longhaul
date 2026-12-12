//! Crash recovery (DESIGN 7.3 and 19.1 C-9), run when a run's task loads.
//!
//! For a run that was Running (or that has episodes without an end): every episode with `EpisodePlanned` but no
//! `EpisodeEnded` is closed as `Cancelled` (nothing is charged), active obligations go back to Open, and the checkout
//! is compared with the last green commit. If HEAD moved (an unrecorded commit) or the tree is dirty, it is restored
//! with `guard::restore`, deleting only files that were not untracked before the interrupted builder episode began
//! (the `kernel.guard` record). A `Note` says what happened, and a running run is Paused with "Recovered after a
//! restart" for the owner to resume. Every step is a ledger record, so the view after recovery is the fold of the
//! records before the crash plus these.

use std::collections::BTreeSet;

use longhaul_core::api::RunStatus;
use longhaul_core::*;
use longhaul_safety::guard::restore;
use longhaul_safety::vcs::Git;

use crate::actor::RunTask;
use crate::util::{blocking, short};

/// The reason a recovered run is paused with.
pub const RECOVERED: &str = "Recovered after a restart";

enum Checkout {
    Clean,
    Restored { from: String, leftovers: bool },
    OffBranch(String),
    Failed(String),
}

impl RunTask {
    pub(crate) async fn recover(&mut self) {
        let status = self.status();
        let open: Vec<Eid> = self.ks.open.iter().cloned().collect();
        let owns_checkout = status == RunStatus::Running || (status == RunStatus::Paused && !open.is_empty());
        if status != RunStatus::Running && open.is_empty() {
            return;
        }
        let mut events: Vec<Event> =
            open.iter().map(|eid| Event::EpisodeEnded { eid: eid.clone(), exit: ExitClass::Cancelled, result: None, usage: Usage::default() }).collect();
        for o in self.obligations() {
            if o.status == ObStatus::Active {
                events.push(Event::Status { oid: o.id, status: ObStatus::Open });
            }
        }
        self.emit(events).await;

        let mut text = format!("Recovered after a restart: closed {} open episode(s) without charging them.", open.len());
        if owns_checkout {
            let expected = self.head();
            let branch = self.config().branch;
            let repo = self.repo();
            let unsettled = self.ks.unsettled_builder.clone();
            let before: Option<BTreeSet<String>> = unsettled.as_ref().and_then(|(e, _)| self.ks.guard_untracked.get(e)).map(|v| v.iter().cloned().collect());
            let exp = expected.clone();
            let outcome = blocking(move || -> Checkout {
                let git = match Git::new(&repo) {
                    Ok(g) => g,
                    Err(e) => return Checkout::Failed(format!("the repository cannot be opened: {e}")),
                };
                match git.branch() {
                    Ok(b) if b == branch => {}
                    Ok(b) => return Checkout::OffBranch(b),
                    Err(_) => return Checkout::OffBranch("a detached HEAD".into()),
                }
                let head = match git.head() {
                    Ok(h) => h,
                    Err(e) => return Checkout::Failed(e.to_string()),
                };
                let clean = git.is_clean().unwrap_or(false);
                if head == exp && clean {
                    return Checkout::Clean;
                }
                let created: Vec<String> = match (&before, git.untracked()) {
                    (Some(b), Ok(now)) => now.into_iter().filter(|p| !b.contains(p)).collect(),
                    _ => Vec::new(),
                };
                if let Err(e) = restore(&git, &exp, &created) {
                    return Checkout::Failed(format!("could not restore the checkout: {e}"));
                }
                Checkout::Restored { from: head, leftovers: !git.is_clean().unwrap_or(false) }
            })
            .await
            .unwrap_or_else(|e| Checkout::Failed(e.to_string()));
            match outcome {
                Checkout::Clean => text.push_str(&format!(" The checkout was already at the last green commit {}.", short(&expected))),
                Checkout::Restored { from, leftovers } => {
                    text.push_str(&format!(" The checkout was at {} and was restored to the last green commit {}.", short(&from), short(&expected)));
                    if leftovers {
                        text.push_str(" Some files of unknown origin were left in place; the run resumes only on a clean tree.");
                    }
                    if let Some((eid, oid)) = unsettled {
                        self.emit(vec![Event::RetireRestore { oid, eid, to_commit: expected.clone(), reason: RECOVERED.into() }]).await;
                    }
                }
                Checkout::OffBranch(b) => text.push_str(&format!(" The checkout is on {b}, not on the run branch, so it was left alone.")),
                Checkout::Failed(e) => text.push_str(&format!(" The checkout could not be checked: {e}.")),
            }
        }
        let mut events = vec![Event::Note { text }];
        if status == RunStatus::Running {
            events.push(Event::RunPaused { reason: RECOVERED.into() });
        }
        self.emit(events).await;
    }
}
