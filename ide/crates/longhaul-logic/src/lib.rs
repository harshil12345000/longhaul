//! longhaul-logic: the pure logic of the kernel. No processes, no network.
//!
//! Everything here is a plain function or a small value type over the shared model in `longhaul-core`. The only file
//! access is the attestation reads in [`attest`], through the one path function [`safe_join`].
//!
//! # Measure, fuel, ladder (`measure`, `ladder`) - DESIGN 19.1 C-4, C-5, C-7
//!
//! - [`charge_attempt`], [`escalate`], [`reopen`] move a [`longhaul_core::Budget`]; [`spend_episode`], [`spend_steer`] move the
//!   run's [`longhaul_core::Fuel`]. Each returns `Err(`[`Exhausted`]`)` instead of going below zero.
//! - [`Measure::step`] says what to do next with a budget (attempt, escalate, exhausted); [`Measure::fuel_ok`] says whether
//!   the run may start another episode; [`decreases`] is the lexicographic order (steer fuel, episodes, tokens, reopens,
//!   escalations, attempts) that every legal move must decrease.
//! - [`classify_charge`]`(exit, oracle_passed)` returns a [`ChargeClass`]: `Provider` for auth, network, limit and crash,
//!   `Attempt` for timeout, violation and a clean episode whose oracle failed, `Nothing` otherwise.
//!   [`ChargeClass::to_charge`] turns it into the ledger's `Charge` once the provider is known.
//! - [`tighten`]`(old, new)` refuses any increase of a cap ([`Loosening`] names the field). [`bound`] is the global caps.
//! - [`pick`]`(role, attempt, escalations_used, routing)` is the static ladder; [`judge_pair`] gives two judges from
//!   different families; [`next_ready`] lists open obligations whose dependencies are done, heaviest first, then by id.
//!
//! # Context compiler (`compiler`, `mail`) - DESIGN 5 and C-10
//!
//! - [`compile`]`(obligation, view, mail, role, project)` returns a [`Closure`]: the text, its sha256 and the eight
//!   [`LAYER_NAMES`] (role, project, goal, dependencies, history, notes, mail, ask). Same inputs, same hash. Held out
//!   oracles never appear. [`ProjectFrame`] carries charter, repo map and style rules; [`failure_hash`] fingerprints failures.
//! - [`MailItem`] is what Parley hands the compiler (layer 5b); [`deliverable_mail`] builds the list.
//!
//! # Parley (`parley`, `attest`, `collapse`) - DESIGN 15, C-2
//!
//! - [`validate`]`(envelope, &`[`ThreadCtx`]`)` applies the topology allow list and the bounds; [`Refusal`] says why not.
//!   [`admit`] also demotes a challenge that has no target claim and no non opinion verifier ([`demote_challenge`]).
//! - [`attest`]`(claim, repo, lookup)` checks a claim against the closed verifier set only; [`attest_detailed`] adds a
//!   plain sentence for the ledger. [`ObligationLookup`] is implemented for `RunView`, `Vec<Obligation>` and a hash map.
//! - [`safe_join`]`(repo, rel)` refuses absolute, UNC, drive, `..`, alternate stream, device and escaping link paths.
//! - [`deliverable_mail`]`(threads, to, cap_chars)`: newest first, capped, no opinions, authors anonymised to a role,
//!   attested claims as facts, others as unverified.
//! - [`CollapseDetector`]: flip without evidence, too early agreement, silent convergence, echo, chatter, monoculture.
//!
//! # Steering (`steer`) - DESIGN 16 and C-8
//!
//! - [`triggers`]`(view, last_record)` returns the [`longhaul_core::SteerTrigger`]s the record causes (module docs list the
//!   rule for each). Edge triggered, and skipped once the same trigger is in `view.steering`.
//! - [`validate_proposal`]`(proposal, view, fuel, &`[`FrozenSet`]`)` returns the legal ops or a [`Rejection`];
//!   [`validate_ops`] returns the legal ops and every refusal ([`RejectReason`]) together.
//!
//! # Conventions the kernel must follow
//!
//! - Ledger `Ext` records of kind `panel.split` (`{"oid": "O3"}`) or `panel.verdict` (`{"oid": "O3", "votes": [true, false]}`)
//!   tell [`triggers`] about a defect panel result.
//! - A thread's round cap is `ThreadView.rounds_max`; [`ThreadCtx`] defaults to 3 rounds and 12 messages.
//! - New obligations from a split or an add get `rank = parent.rank - 1`; the validator has already checked it is not 0.

pub mod attest;
pub mod collapse;
pub mod compiler;
pub mod ladder;
pub mod mail;
pub mod measure;
pub mod parley;
pub mod steer;

pub use attest::{attest, attest_detailed, normalize_rel, safe_join, AttestResult, ObligationLookup, PathError, MAX_ATTEST_BYTES};
pub use collapse::{CollapseConfig, CollapseDetector, CollapseSignal, RoundSummary, Turn};
pub use compiler::{compile, failure_hash, role_frame, Closure, LayerInfo, ProjectFrame, LAYER_NAMES, PLANNER_FORMAT};
pub use ladder::{judge_pair, next_ready, pick};
pub use mail::{deliverable_mail, kind_label, role_label, MailItem};
pub use measure::{
    bound, charge_attempt, classify_charge, decreases, escalate, reopen, spend_episode, spend_steer, tighten, ChargeClass, Exhausted, Loosening,
    Measure, MeasureKey, Step,
};
pub use parley::{admit, demote_challenge, validate, Admitted, Refusal, ThreadCtx};
pub use steer::{triggers, validate_ops, validate_proposal, FrozenSet, OpRejection, RejectReason, Rejection, Validation};
