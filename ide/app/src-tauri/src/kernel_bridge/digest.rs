//! The morning digest of a run for the UI (`kernel_digest`, live run 1 D4), as ts-rs types.
//!
//! The kernel's [`longhaul_kernel::digest::Digest`] carries no TypeScript bindings (the kernel crate does not depend
//! on ts-rs), so these mirror it field for field, with names that cannot clash with other generated types. A replay
//! run is digested from the records played so far; a live run from its whole ledger.

use longhaul_core::{Eid, Ms, Oid, ProviderKind, QuotaSample};
use longhaul_kernel::digest as kd;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Evidence that one task is done: red on the base commit, green on the commit that landed it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DigestProof {
    pub oid: Oid,
    pub title: String,
    /// The commit the check was admitted on (where it failed).
    pub base_sha: String,
    pub red_on_base: bool,
    /// The check's failing run on the base commit, recorded at admission ("Fails now, as it should").
    pub base_exit: Option<i32>,
    pub base_output: Option<String>,
    /// The commit that landed the work, if it was kept and not undone since.
    pub head_sha: Option<String>,
    /// The check run that let it land.
    pub head_exit: Option<i32>,
    pub head_output: Option<String>,
    pub retired_by: Option<Eid>,
}

/// What one provider spent in a run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DigestProviderActuals {
    pub provider: ProviderKind,
    pub episodes: u32,
    pub tokens: u64,
}

/// A wait for a provider's usage window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DigestUsageWait {
    pub provider: ProviderKind,
    pub start: Ms,
    pub end: Option<Ms>,
    pub until: Option<Ms>,
    pub reason: String,
}

/// What a run spent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DigestActuals {
    pub episodes: u32,
    pub tokens: u64,
    /// The sum of what the episodes reported they cost, in US dollars; `null` when none reported a cost (show
    /// "cost not reported", never $0).
    pub cost_usd: Option<f64>,
    pub retires: u32,
    pub restores: u32,
    pub provider_pauses: u32,
    pub quota: Vec<QuotaSample>,
    pub wall_ms: i64,
    pub per_provider: Vec<DigestProviderActuals>,
    pub waits: Vec<DigestUsageWait>,
}

/// One kept commit on the run branch, a place Rewind can go back to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DigestCheckpoint {
    pub seq: u64,
    pub ts: Ms,
    pub oid: Oid,
    pub eid: Eid,
    pub commit: String,
    pub files: Vec<String>,
    /// False once the commit has been undone (an owner reject or a rewind).
    pub live: bool,
}

/// One decision with its reason, for "Why?".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DigestWhy {
    pub seq: u64,
    pub ts: Ms,
    pub oid: Option<Oid>,
    pub what: String,
    pub reason: String,
}

/// The morning digest of one run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RunDigest {
    pub proofs: Vec<DigestProof>,
    pub actuals: DigestActuals,
    pub why: Vec<DigestWhy>,
    pub checkpoints: Vec<DigestCheckpoint>,
    /// The Safety card's claims, word for word (each enforced by the kernel and tested).
    pub safety_claims: Vec<String>,
}

impl From<kd::Digest> for RunDigest {
    fn from(d: kd::Digest) -> Self {
        let a = d.actuals;
        RunDigest {
            proofs: d
                .proofs
                .into_iter()
                .map(|p| DigestProof {
                    oid: p.oid,
                    title: p.title,
                    base_sha: p.base_sha,
                    red_on_base: p.red_on_base,
                    base_exit: p.base_exit,
                    base_output: p.base_output,
                    head_sha: p.head_sha,
                    head_exit: p.head_exit,
                    head_output: p.head_output,
                    retired_by: p.retired_by,
                })
                .collect(),
            actuals: DigestActuals {
                episodes: a.episodes,
                tokens: a.tokens,
                cost_usd: a.cost_usd,
                retires: a.retires,
                restores: a.restores,
                provider_pauses: a.provider_pauses,
                quota: a.quota,
                wall_ms: a.wall_ms,
                per_provider: a.per_provider.into_iter().map(|p| DigestProviderActuals { provider: p.provider, episodes: p.episodes, tokens: p.tokens }).collect(),
                waits: a.waits.into_iter().map(|w| DigestUsageWait { provider: w.provider, start: w.start, end: w.end, until: w.until, reason: w.reason }).collect(),
            },
            why: d.why.into_iter().map(|w| DigestWhy { seq: w.seq, ts: w.ts, oid: w.oid, what: w.what, reason: w.reason }).collect(),
            checkpoints: d
                .checkpoints
                .into_iter()
                .map(|c| DigestCheckpoint { seq: c.seq, ts: c.ts, oid: c.oid, eid: c.eid, commit: c.commit, files: c.files, live: c.live })
                .collect(),
            safety_claims: kd::SAFETY_CLAIMS.iter().map(|s| s.to_string()).collect(),
        }
    }
}

/// The digest of a run's records (the kernel's own pure read of the ledger).
pub fn digest_of(records: &[longhaul_core::Record]) -> RunDigest {
    kd::digest(records).into()
}
