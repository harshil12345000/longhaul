//! Calibrating the judge panel against mutation pairs.
//!
//! Public API: [`Calibration::record`] takes a pair and what the panel said about it.
//! [`Calibration::accuracy_at`] is the accuracy curve of one knob at a step size,
//! [`Calibration::vote_counts`] says whether the panel's vote means anything there (accuracy of at
//! least [`VOTE_CUTOFF`]), and [`Calibration::curve`] lists the measured points.
//!
//! The verdicts are input to this module only. It holds numbers about judges and has no access to
//! any [`longhaul_core::Knob`]: a knob's value changes only through the owner's answers
//! ([`crate::LineSearch::answer`]).

use std::collections::BTreeMap;

use longhaul_core::KnobId;
use serde::{Deserialize, Serialize};

use crate::mutation::{MutationPair, Side};

/// A judge's vote counts only where its accuracy on mutation pairs is at least this.
pub const VOTE_CUTOFF: f64 = 0.65;

/// Steps closer than this are the same step.
const STEP_TOLERANCE: f64 = 1e-9;

/// What the panel said about a pair. The panel is unanimous or it is a tie: two families judged
/// in both orders, and any disagreement means it could not tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanelVerdict {
    /// Unanimous for the incumbent.
    Incumbent,
    /// Unanimous for the mutated side.
    Mutated,
    /// The judges disagreed, or each order gave a different answer.
    Tie,
}

/// One measured point of an accuracy curve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CurvePoint {
    /// The step size, as a share of the knob's range.
    pub step: f64,
    /// Share of pairs on which the panel picked the expected side.
    pub accuracy: f64,
    /// How many pairs that is out of.
    pub samples: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Tally {
    step: f64,
    right: u32,
    total: u32,
}

impl Tally {
    fn accuracy(&self) -> f64 {
        if self.total == 0 { 0.0 } else { f64::from(self.right) / f64::from(self.total) }
    }
}

/// The accuracy curve of the panel for every knob it was run on.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Calibration {
    /// Per knob, tallies in ascending step order.
    tallies: BTreeMap<KnobId, Vec<Tally>>,
}

impl Calibration {
    /// An empty calibration: no knob has been measured, so no vote counts.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one panel verdict on one pair. A tie counts as wrong: the panel could not see the
    /// difference, which is exactly what the cutoff is there to catch.
    pub fn record(&mut self, pair: &MutationPair, verdict: PanelVerdict) {
        let right = matches!(
            (verdict, pair.expected_winner),
            (PanelVerdict::Incumbent, Side::Incumbent) | (PanelVerdict::Mutated, Side::Mutated)
        );
        let tallies = self.tallies.entry(pair.knob.clone()).or_default();
        let at = match tallies.iter().position(|t| (t.step - pair.step).abs() <= STEP_TOLERANCE) {
            Some(i) => i,
            None => {
                tallies.push(Tally { step: pair.step, right: 0, total: 0 });
                tallies.sort_by(|a, b| a.step.total_cmp(&b.step));
                tallies.iter().position(|t| (t.step - pair.step).abs() <= STEP_TOLERANCE).unwrap_or(0)
            }
        };
        let tally = &mut tallies[at];
        tally.total = tally.total.saturating_add(1);
        if right {
            tally.right = tally.right.saturating_add(1);
        }
    }

    /// How many pairs were judged at exactly this step.
    pub fn samples_at(&self, knob: &KnobId, step: f64) -> u32 {
        self.tallies
            .get(knob)
            .and_then(|t| t.iter().find(|t| (t.step - step).abs() <= STEP_TOLERANCE))
            .map_or(0, |t| t.total)
    }

    /// The panel's accuracy on this knob at this step size. At a measured step it is the measured
    /// share. Between two measured steps it is interpolated. Above the largest measured step it is
    /// the accuracy there. Below the smallest it shrinks in proportion to the step, because a
    /// smaller change is harder to see. A knob that was never measured has accuracy 0.
    pub fn accuracy_at(&self, knob: &KnobId, step: f64) -> f64 {
        let Some(tallies) = self.tallies.get(knob).filter(|t| !t.is_empty()) else {
            return 0.0;
        };
        if let Some(t) = tallies.iter().find(|t| (t.step - step).abs() <= STEP_TOLERANCE) {
            return t.accuracy();
        }
        let first = &tallies[0];
        let last = &tallies[tallies.len() - 1];
        if step <= first.step {
            return if first.step > 0.0 { first.accuracy() * (step.max(0.0) / first.step) } else { 0.0 };
        }
        if step >= last.step {
            return last.accuracy();
        }
        match tallies.windows(2).find(|w| step > w[0].step && step < w[1].step) {
            Some(w) => {
                let t = (step - w[0].step) / (w[1].step - w[0].step);
                w[0].accuracy() + t * (w[1].accuracy() - w[0].accuracy())
            }
            None => 0.0,
        }
    }

    /// True when the panel's vote means something for this knob at this step: its accuracy there
    /// is at least [`VOTE_CUTOFF`]. Below the cutoff only the owner decides.
    pub fn vote_counts(&self, knob: &KnobId, step: f64) -> bool {
        self.accuracy_at(knob, step) >= VOTE_CUTOFF - 1e-9
    }

    /// The measured points for a knob, smallest step first.
    pub fn curve(&self, knob: &KnobId) -> Vec<CurvePoint> {
        self.tallies
            .get(knob)
            .map(|t| t.iter().map(|t| CurvePoint { step: t.step, accuracy: t.accuracy(), samples: t.total }).collect())
            .unwrap_or_default()
    }
}
