//! Mutation pairs: the incumbent against itself with one knob moved by a known step.
//!
//! Public API: [`mutation_pairs`] builds one [`MutationPair`] per step size for one knob. The
//! incumbent is the knob vector the owner accepted, so the expected winner is always the incumbent.
//! The panel runs on these pairs (in the kernel) and [`crate::Calibration`] turns the verdicts into
//! an accuracy curve per knob. Nothing here changes a knob.

use longhaul_core::{Knob, KnobId, KnobKind};
use serde::{Deserialize, Serialize};

use crate::knobs::{grid_values, nearest_index, EPS};

/// One knob's value inside a knob vector.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KnobValue {
    /// The knob.
    pub id: KnobId,
    /// Its value.
    pub value: f64,
}

/// Which side of a pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    /// The knob vector the owner accepted.
    Incumbent,
    /// The same vector with one knob moved.
    Mutated,
}

/// Two knob vectors that differ in exactly one knob, with the side a good judge should prefer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MutationPair {
    /// The knob that was moved.
    pub knob: KnobId,
    /// How far it moved, as a share of the knob's full range (the step that was really applied).
    pub step: f64,
    /// Every knob's current value.
    pub incumbent: Vec<KnobValue>,
    /// The same, with `knob` moved by `step`.
    pub mutated: Vec<KnobValue>,
    /// Always [`Side::Incumbent`]: the owner accepted it, and a small step away from an accepted
    /// value is not an improvement a judge should be able to claim.
    pub expected_winner: Side,
}

fn values(knobs: &[Knob]) -> Vec<KnobValue> {
    knobs.iter().map(|k| KnobValue { id: k.id.clone(), value: k.value }).collect()
}

/// The mutated value of `knob` for a step of `step` of its range, and the step really applied.
/// Continuous knobs move exactly `step * range`. Ordinal and categorical knobs move a whole number
/// of levels (at least one), so the applied step can differ from the asked one. The move goes up if
/// it fits inside `[min, max]`, otherwise down, otherwise there is no such pair.
fn moved(knob: &Knob, step: f64) -> Option<(f64, f64)> {
    let span = knob.max - knob.min;
    if !(step.is_finite() && step > 0.0 && span > 0.0) {
        return None;
    }
    match &knob.kind {
        KnobKind::Continuous => {
            let delta = step * span;
            let up = knob.value + delta;
            let down = knob.value - delta;
            if up <= knob.max + EPS {
                Some((up.min(knob.max), step))
            } else if down >= knob.min - EPS {
                Some((down.max(knob.min), step))
            } else {
                None
            }
        }
        KnobKind::Ordinal { .. } | KnobKind::Categorical { .. } => {
            let grid = grid_values(knob);
            if grid.len() < 2 {
                return None;
            }
            let at = nearest_index(&grid, knob.value);
            let levels = ((step * (grid.len() - 1) as f64).round() as usize).max(1);
            let target = if at + levels < grid.len() {
                at + levels
            } else if at >= levels {
                at - levels
            } else {
                return None;
            };
            let applied = (grid[target] - grid[at]).abs() / (grid[grid.len() - 1] - grid[0]);
            Some((grid[target], applied))
        }
    }
}

/// One pair per step size in `steps` (shares of the knob's range, such as `[0.1, 0.2, 0.4]`).
/// Steps that are not positive numbers, or that fit neither up nor down inside the knob's range,
/// give no pair (a clamped step would sit on the curve at the wrong place). An unknown knob gives none.
pub fn mutation_pairs(incumbent: &[Knob], knob: &KnobId, steps: &[f64]) -> Vec<MutationPair> {
    let Some(target) = incumbent.iter().find(|k| &k.id == knob) else {
        return Vec::new();
    };
    let base = values(incumbent);
    steps
        .iter()
        .filter_map(|step| {
            let (value, applied) = moved(target, *step)?;
            let mutated = base
                .iter()
                .map(|v| if &v.id == knob { KnobValue { id: v.id.clone(), value } } else { v.clone() })
                .collect();
            Some(MutationPair {
                knob: knob.clone(),
                step: applied,
                incumbent: base.clone(),
                mutated,
                expected_winner: Side::Incumbent,
            })
        })
        .collect()
}
