//! Collapse and chatter detection for Parley threads (DESIGN 15.5, R3 section 3). Deterministic, no model calls.
//!
//! One [`CollapseDetector`] watches one thread. The kernel feeds it every admitted turn ([`CollapseDetector::observe`])
//! and the totals at the end of every round ([`CollapseDetector::end_round`]). It answers with [`CollapseSignal`]s; what
//! to do about each one (keep the prior stance, drop the message, send the thread to the judge) is the kernel's call.
//!
//! | Signal | Rule |
//! |---|---|
//! | `FlipWithoutEvidence` | a side changes stance and cites no attested reference it has not cited before; the old stance is kept |
//! | `TooEarlyAgreement` | on a contested thread, two or more sides hold one stance at the end of round 1 |
//! | `SilentConvergence` | open challenges fell since the last round and nothing new was attested |
//! | `Echo` | at least 80% of a message's word trigrams already appeared in one earlier message; it is not recorded |
//! | `Chatter` | message tokens over changeset tokens (with a small allowance before the first build) is above the ratio |
//! | `Monoculture` | both sides run on one provider |

use longhaul_core::ProviderKind;
use std::collections::{BTreeMap, HashSet};

/// Message tokens that are free before the first changeset exists (two full messages).
pub const CHATTER_FLOOR_TOKENS: u64 = 800;

/// Thresholds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollapseConfig {
    /// A message echoes an earlier one when this share of its trigrams appeared there. Default 0.8.
    pub echo_threshold: f64,
    /// Message tokens above this multiple of changeset tokens is chatter. Default 1.0.
    pub chatter_ratio: f64,
}

impl Default for CollapseConfig {
    fn default() -> Self {
        Self { echo_threshold: 0.8, chatter_ratio: 1.0 }
    }
}

/// One admitted message, as the detector sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    /// A stable label for the side (`A`, `B`). Never a model name.
    pub author: String,
    /// The round the kernel assigned.
    pub round: u32,
    /// The side's position on the question, from a typed body field, if it took one.
    pub stance: Option<String>,
    /// The message text, for echo detection.
    pub text: String,
    /// References in this turn that the kernel has attested.
    pub attested_refs: Vec<String>,
}

/// Totals for a finished round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoundSummary {
    /// The round that just ended.
    pub round: u32,
    /// Challenges still open at its end.
    pub open_challenges: u32,
    /// Claims newly attested during it.
    pub new_attestations: u32,
}

/// Something the kernel should know about the health of a thread.
#[derive(Clone, Debug, PartialEq)]
pub enum CollapseSignal {
    /// A side changed its stance with no new attested reference.
    FlipWithoutEvidence {
        /// The side.
        author: String,
        /// The stance it keeps.
        from: String,
        /// The stance it tried to take.
        to: String,
    },
    /// The sides agreed in round 1 on a contested question.
    TooEarlyAgreement {
        /// The shared stance.
        stance: String,
    },
    /// Open challenges fell while nothing new was attested.
    SilentConvergence {
        /// The round in which it happened.
        round: u32,
    },
    /// A message repeats an earlier one.
    Echo {
        /// The side that repeated.
        author: String,
        /// The share of its trigrams found in the earlier message, 0 to 1.
        overlap: f64,
    },
    /// Messages outweigh the work.
    Chatter {
        /// Message tokens over changeset tokens (with the allowance applied).
        ratio: f64,
    },
    /// Both sides run on one provider.
    Monoculture {
        /// The shared provider.
        provider: ProviderKind,
    },
}

/// Watches one thread. Pure state: the same turns in the same order give the same signals.
#[derive(Clone, Debug)]
pub struct CollapseDetector {
    contested: bool,
    cfg: CollapseConfig,
    stances: BTreeMap<String, String>,
    round_one: BTreeMap<String, String>,
    seen_refs: HashSet<String>,
    shingles: Vec<HashSet<u64>>,
    prev_open: Option<u32>,
}

/// FNV-1a over bytes: stable across runs and platforms, unlike the std hasher.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// Hashes of the word trigrams of a text (the whole text when it has fewer than three words).
fn trigrams(text: &str) -> HashSet<u64> {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    match words.len() {
        0 => HashSet::new(),
        1 | 2 => HashSet::from([fnv(words.join(" ").as_bytes())]),
        _ => words.windows(3).map(|w| fnv(w.join(" ").as_bytes())).collect(),
    }
}

impl CollapseDetector {
    /// A detector for a thread. `contested` is true when the kernel opened the thread on a question it marked contested.
    pub fn new(contested: bool) -> Self {
        Self::with_config(contested, CollapseConfig::default())
    }

    /// Like [`CollapseDetector::new`] with explicit thresholds.
    pub fn with_config(contested: bool, cfg: CollapseConfig) -> Self {
        Self {
            contested,
            cfg,
            stances: BTreeMap::new(),
            round_one: BTreeMap::new(),
            seen_refs: HashSet::new(),
            shingles: Vec::new(),
            prev_open: None,
        }
    }

    /// The stance the detector holds for a side (after any refused flip), if the side took one.
    pub fn stance_of(&self, author: &str) -> Option<&str> {
        self.stances.get(author).map(String::as_str)
    }

    /// Feed one admitted turn. An echo is reported and then forgotten: the kernel drops the message and charges the round.
    pub fn observe(&mut self, turn: &Turn) -> Vec<CollapseSignal> {
        let grams = trigrams(&turn.text);
        if !grams.is_empty() {
            let overlap = self
                .shingles
                .iter()
                .map(|old| grams.iter().filter(|g| old.contains(g)).count() as f64 / grams.len() as f64)
                .fold(0.0, f64::max);
            if overlap >= self.cfg.echo_threshold {
                return vec![CollapseSignal::Echo { author: turn.author.clone(), overlap }];
            }
        }
        let mut out = Vec::new();
        let new_evidence = turn.attested_refs.iter().any(|r| !self.seen_refs.contains(r));
        if let Some(stance) = &turn.stance {
            match self.stances.get(&turn.author) {
                Some(kept) if kept != stance && !new_evidence => {
                    out.push(CollapseSignal::FlipWithoutEvidence { author: turn.author.clone(), from: kept.clone(), to: stance.clone() });
                }
                _ => {
                    self.stances.insert(turn.author.clone(), stance.clone());
                }
            }
        }
        if turn.round == 1
            && let Some(kept) = self.stances.get(&turn.author)
        {
            self.round_one.insert(turn.author.clone(), kept.clone());
        }
        self.seen_refs.extend(turn.attested_refs.iter().cloned());
        if !grams.is_empty() {
            self.shingles.push(grams);
        }
        out
    }

    /// Feed the totals of a finished round.
    pub fn end_round(&mut self, summary: RoundSummary) -> Vec<CollapseSignal> {
        let mut out = Vec::new();
        if self.contested && summary.round == 1 && self.round_one.len() >= 2 {
            let mut stances = self.round_one.values();
            if let Some(first) = stances.next()
                && stances.all(|s| s == first)
            {
                out.push(CollapseSignal::TooEarlyAgreement { stance: first.clone() });
            }
        }
        if let Some(prev) = self.prev_open
            && summary.open_challenges < prev
            && summary.new_attestations == 0
        {
            out.push(CollapseSignal::SilentConvergence { round: summary.round });
        }
        self.prev_open = Some(summary.open_challenges);
        out
    }

    /// Message tokens against changeset tokens for one obligation. Above the ratio the kernel refuses new asks and
    /// forces a build or a park. Before the first changeset a small allowance keeps the first asks possible.
    pub fn chatter(&self, message_tokens: u64, changeset_tokens: u64) -> Option<CollapseSignal> {
        let ratio = message_tokens as f64 / changeset_tokens.max(CHATTER_FLOOR_TOKENS) as f64;
        (ratio > self.cfg.chatter_ratio).then_some(CollapseSignal::Chatter { ratio })
    }

    /// Both sides on one provider: the kernel refuses the assignment.
    pub fn monoculture(a: ProviderKind, b: ProviderKind) -> Option<CollapseSignal> {
        (a == b).then_some(CollapseSignal::Monoculture { provider: a })
    }
}
