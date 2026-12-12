//! The owner led line search: one knob at a time, one question at a time.
//!
//! Public API:
//! - [`LineSearch::positions`]: 5 to 7 values spread over a knob's plausible range, always with the
//!   knob's current value, all on the knob's grid.
//! - [`LineSearch::answer`] / [`LineSearch::answer_at`]: the owner picked one shown value. This is the
//!   only way a knob's value and range change. It takes plain numbers the owner chose; a judge
//!   panel's verdict has no way in.
//! - [`LineSearch::next_query`]: the open knob with the widest remaining range, weighted by importance.
//! - [`LineSearch::settled`], [`LineSearch::proposed_rule`], [`LineSearch::widen`].
//!
//! # How an answer narrows a knob
//!
//! Each knob is a one dimensional problem over a finite set of allowed values (its grid). The search
//! keeps a belief over where the owner's best value lies, rebuilt from the recorded answers each
//! time, so it is deterministic and needs no stored floating point state. An answer says "of the
//! shown values, this one is closest to my best". The model assumes the owner is right with
//! probability `1 - NOISE` and otherwise taps any shown value at random, so one slip lowers the
//! belief in the true place by a bounded factor and later honest answers win it back. The plausible
//! range is the shortest interval holding `COVERAGE` of the belief; the value is its median.
//! Consistent answers therefore narrow quickly, a lone contradicting answer barely moves a well
//! supported range, and the very first answer is never trusted all the way.
//!
//! Categorical knobs use the same belief over option indices with no ordering.

use std::collections::BTreeMap;

use longhaul_core::{Knob, KnobId, KnobKind};
use serde::{Deserialize, Serialize};

use crate::knobs::{display_value, grid_values, knob_step, range_ratio, snap_value, EPS, SETTLED_RATIO};

/// The share of answers the model assumes are slips (a tap on the wrong picture). A little above the
/// 20 percent a careless owner makes, so that a streak of slips does not sound certain.
const NOISE: f64 = 0.3;
/// The plausible range holds this much of the belief.
const COVERAGE: f64 = 0.9;
/// While the previous range still holds at least this much of the belief, the range may only shrink.
const CLIP_MASS: f64 = 0.85;
/// Weight, relative to inside the prior range, of values outside it. Keeps a wrong prior recoverable.
const PRIOR_FLOOR: f64 = 0.02;
/// Importance is never weighted below this, so a knob with importance 0 is asked last, not never.
const IMPORTANCE_FLOOR: f64 = 0.01;
/// A rule is only proposed for a range narrower than this share of the full range.
const RULE_MAX_RATIO: f64 = 0.5;
/// Answers before a rule can be proposed, and how many of the latest must lie inside the range.
const RULE_MIN_ANSWERS: usize = 6;
const RULE_STABLE_LAST: usize = 4;

/// One owner answer on one knob.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// The values the owner was shown.
    pub shown: Vec<f64>,
    /// The value they picked.
    pub chosen: f64,
    /// When. [`LineSearch::answer`] stamps a logical clock, [`LineSearch::answer_at`] takes a time.
    pub at: i64,
}

/// The next question to ask the owner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KnobQuery {
    /// The knob to ask about.
    pub knob: KnobId,
    /// The values to show.
    pub positions: Vec<f64>,
    /// The share of the knob's full range that is still open.
    pub range_ratio: f64,
    /// Open share times importance: the order in which knobs are asked.
    pub priority: f64,
}

/// A stable answer that could become a lint rule. Only a proposal: nothing applies it automatically.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleProposal {
    /// The knob the rule is about.
    pub knob: KnobId,
    /// The CSS variable the rule constrains.
    pub css_var: String,
    /// Lowest value the rule would allow.
    pub lo: f64,
    /// Highest value the rule would allow.
    pub hi: f64,
    /// The owner's current best value.
    pub value: f64,
    /// How many answers support it.
    pub answers: u32,
    /// The proposal in plain words, for the owner to approve or turn down.
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct KnobState {
    /// Where the owner's best value was believed to lie before the answers of this epoch.
    prior_lo: f64,
    prior_hi: f64,
    /// Answers before this index no longer count (the user picked "none of these").
    epoch: usize,
    answers: Vec<Answer>,
}

impl KnobState {
    fn fresh(knob: &Knob) -> Self {
        let (lo, hi) = ordered(knob.range_lo, knob.range_hi);
        KnobState { prior_lo: lo, prior_hi: hi, epoch: 0, answers: Vec::new() }
    }
}

fn ordered(a: f64, b: f64) -> (f64, f64) {
    if a <= b { (a, b) } else { (b, a) }
}

/// The line search state of every knob. Serializable, so the kernel can keep it between runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineSearch {
    noise: f64,
    states: BTreeMap<KnobId, KnobState>,
}

impl Default for LineSearch {
    fn default() -> Self {
        LineSearch { noise: NOISE, states: BTreeMap::new() }
    }
}

/// Belief over the grid of one knob.
struct Belief {
    grid: Vec<f64>,
    mass: Vec<f64>,
}

impl Belief {
    /// The share of the belief that lies in `[lo, hi]`.
    fn mass_in(&self, lo: f64, hi: f64) -> f64 {
        self.grid.iter().zip(&self.mass).filter(|(g, _)| **g >= lo - EPS && **g <= hi + EPS).map(|(_, m)| m).sum()
    }

    /// The same belief with everything outside `[lo, hi]` removed and the rest renormalized.
    fn restricted(&self, lo: f64, hi: f64) -> Belief {
        let mut mass: Vec<f64> =
            self.grid.iter().zip(&self.mass).map(|(g, m)| if *g >= lo - EPS && *g <= hi + EPS { *m } else { 0.0 }).collect();
        let total: f64 = mass.iter().sum();
        if total > 0.0 {
            for m in &mut mass {
                *m /= total;
            }
        }
        Belief { grid: self.grid.clone(), mass }
    }

    fn median_index(&self) -> usize {
        let mut cum = 0.0;
        for (i, m) in self.mass.iter().enumerate() {
            cum += m;
            if cum >= 0.5 - 1e-12 {
                return i;
            }
        }
        self.mass.len().saturating_sub(1)
    }

    /// The shortest interval of grid indices holding `COVERAGE` of the belief; among equally short
    /// ones the interval centered nearest the median.
    fn shortest_interval(&self, median: f64) -> (usize, usize) {
        let g = self.grid.len();
        let mut pre = vec![0.0; g + 1];
        for i in 0..g {
            pre[i + 1] = pre[i] + self.mass[i];
        }
        let mut best: Option<(f64, f64, usize, usize)> = None; // width, center distance, lo, hi
        let mut hi = 0;
        for lo in 0..g {
            hi = hi.max(lo);
            while hi < g && pre[hi + 1] - pre[lo] < COVERAGE - 1e-12 {
                hi += 1;
            }
            if hi >= g {
                break;
            }
            let width = self.grid[hi] - self.grid[lo];
            let center_gap = ((self.grid[hi] + self.grid[lo]) / 2.0 - median).abs();
            let better = match best {
                None => true,
                Some((w, c, _, _)) => width < w - 1e-9 || (width <= w + 1e-9 && center_gap < c - 1e-12),
            };
            if better {
                best = Some((width, center_gap, lo, hi));
            }
        }
        best.map_or((0, g - 1), |(_, _, lo, hi)| (lo, hi))
    }
}

impl LineSearch {
    /// An empty line search.
    pub fn new() -> Self {
        Self::default()
    }

    /// A line search that assumes a different share of slips than the default (clamped to 0.01 to 0.5).
    pub fn with_noise(noise: f64) -> Self {
        LineSearch { noise: noise.clamp(0.01, 0.5), states: BTreeMap::new() }
    }

    /// The answers recorded for a knob, oldest first.
    pub fn answers(&self, id: &KnobId) -> &[Answer] {
        self.states.get(id).map_or(&[], |s| s.answers.as_slice())
    }

    fn total_answers(&self) -> i64 {
        self.states.values().map(|s| s.answers.len() as i64).sum()
    }

    /// Records that the owner picked `chosen` out of `shown` for this knob, and narrows the knob.
    /// The answer is stamped with a logical clock: how many answers this line search holds.
    pub fn answer(&mut self, knob: &mut Knob, shown: &[f64], chosen: f64) {
        let at = self.total_answers();
        self.answer_at(knob, shown, chosen, at);
    }

    /// Like [`LineSearch::answer`] with an explicit time (milliseconds since the epoch). Use one of
    /// the two consistently.
    pub fn answer_at(&mut self, knob: &mut Knob, shown: &[f64], chosen: f64, at: i64) {
        let noise = self.noise;
        let state = self.states.entry(knob.id.clone()).or_insert_with(|| KnobState::fresh(knob));
        state.answers.push(Answer { shown: shown.to_vec(), chosen, at });
        knob.answers = knob.answers.saturating_add(1);
        // An answer with nothing to choose between cannot change what is believed.
        if !state.answers.last().is_some_and(|a| informative(knob, a)) {
            return;
        }
        let belief = belief(knob, state, noise);
        let (value, lo, hi) = summarize(knob, &belief);
        knob.value = value;
        knob.range_lo = lo;
        knob.range_hi = hi;
    }

    /// The user picked "none of these". Widens the plausible range around its current place and
    /// forgets the earlier answers, so the next answers start from the wider range.
    pub fn widen(&mut self, knob: &mut Knob) {
        let full = (knob.max - knob.min).max(0.0);
        let (lo, hi) = ordered(knob.range_lo, knob.range_hi);
        let (new_lo, new_hi) = match knob.kind {
            KnobKind::Categorical { .. } => (knob.min, knob.max),
            _ => {
                let pad = ((hi - lo) * 0.5).max(full * 0.1);
                ((lo - pad).max(knob.min), (hi + pad).min(knob.max))
            }
        };
        knob.range_lo = new_lo;
        knob.range_hi = new_hi;
        knob.value = knob.value.clamp(new_lo, new_hi);
        let state = self.states.entry(knob.id.clone()).or_insert_with(|| KnobState::fresh(knob));
        state.prior_lo = new_lo;
        state.prior_hi = new_hi;
        state.epoch = state.answers.len();
    }

    /// 5 to 7 values to show for this knob: spread evenly over its plausible range, on its grid, and
    /// always including its current value. Fewer when the range holds fewer allowed values.
    pub fn positions(&self, knob: &Knob, n: usize) -> Vec<f64> {
        let n = n.max(2);
        if matches!(knob.kind, KnobKind::Categorical { .. }) {
            return self.categorical_positions(knob, n);
        }
        let value = if knob.value.is_finite() { knob.value } else { snap_value(knob, knob.min) };
        let (lo, hi) = ordered(knob.range_lo, knob.range_hi);
        let inside: Vec<f64> = grid_values(knob).into_iter().filter(|g| *g >= lo - EPS && *g <= hi + EPS).collect();
        if inside.is_empty() {
            return vec![value];
        }
        let k = inside.len();
        let mut picks: Vec<f64> = if k <= n {
            inside
        } else {
            (0..n).map(|j| inside[((j * (k - 1)) as f64 / (n - 1) as f64).round() as usize]).collect()
        };
        if !picks.iter().any(|p| (p - value).abs() <= EPS * (1.0 + value.abs())) {
            if picks.len() < n {
                picks.push(value);
            } else {
                // Swap out the nearest value that is not an end of the range.
                let interior = 1..picks.len().saturating_sub(1);
                let nearest = if interior.is_empty() {
                    (0..picks.len()).min_by(|a, b| (picks[*a] - value).abs().total_cmp(&(picks[*b] - value).abs()))
                } else {
                    interior.min_by(|a, b| (picks[*a] - value).abs().total_cmp(&(picks[*b] - value).abs()))
                };
                if let Some(i) = nearest {
                    picks[i] = value;
                }
            }
            picks.sort_by(f64::total_cmp);
            picks.dedup_by(|a, b| (*a - *b).abs() <= EPS);
        }
        picks
    }

    fn categorical_positions(&self, knob: &Knob, n: usize) -> Vec<f64> {
        let KnobKind::Categorical { options } = &knob.kind else { return vec![knob.value] };
        let m = options.len();
        if m == 0 {
            return vec![0.0];
        }
        let current = (knob.value.round().max(0.0) as usize).min(m - 1);
        let state = self.states.get(&knob.id);
        let mass: Vec<f64> = match state {
            Some(st) if st.answers[st.epoch..].iter().any(|a| informative(knob, a)) => belief(knob, st, self.noise).mass,
            _ => vec![1.0 / m as f64; m],
        };
        let top = mass.iter().copied().fold(0.0, f64::max);
        let mut shown_count = vec![0u32; m];
        if let Some(st) = state {
            for a in &st.answers {
                for p in &a.shown {
                    let i = p.round();
                    if i >= 0.0 && (i as usize) < m {
                        shown_count[i as usize] += 1;
                    }
                }
            }
        }
        let mut candidates: Vec<usize> = (0..m).filter(|i| *i == current || mass[*i] >= 0.02 * top).collect();
        if candidates.len() > n {
            // The current option stays; the rest are the options least often shown, then the likeliest.
            candidates.retain(|i| *i != current);
            candidates.sort_by(|a, b| shown_count[*a].cmp(&shown_count[*b]).then(mass[*b].total_cmp(&mass[*a])).then(a.cmp(b)));
            candidates.truncate(n - 1);
            candidates.push(current);
            candidates.sort_unstable();
        }
        candidates.into_iter().map(|i| i as f64).collect()
    }

    /// The knob to ask about next: the one with the widest remaining range relative to its full
    /// range, weighted by importance. Ties go to the knob with the fewest answers, then to the
    /// earlier one in `knobs`. `None` when every knob is settled.
    pub fn next_query(&self, knobs: &[Knob]) -> Option<KnobQuery> {
        let mut best: Option<(f64, u32, usize)> = None;
        for (i, knob) in knobs.iter().enumerate() {
            if self.settled(knob) {
                continue;
            }
            let score = range_ratio(knob) * knob.importance.clamp(0.0, 1.0).max(IMPORTANCE_FLOOR);
            let better = match best {
                None => true,
                Some((s, answers, _)) => score > s + 1e-12 || (score >= s - 1e-12 && knob.answers < answers),
            };
            if better {
                best = Some((score, knob.answers, i));
            }
        }
        let (priority, _, i) = best?;
        let knob = &knobs[i];
        let ratio = range_ratio(knob);
        let n = if ratio > 0.5 { 7 } else { 5 };
        Some(KnobQuery { knob: knob.id.clone(), positions: self.positions(knob, n), range_ratio: ratio, priority })
    }

    /// True when the knob's plausible range is narrower than 2 percent of its full range.
    pub fn settled(&self, knob: &Knob) -> bool {
        range_ratio(knob) + 1e-12 < SETTLED_RATIO
    }

    /// A rule that could be made from this knob's answers: at least six answers, the last four of
    /// them inside the final range, and a range under half of the full one. A proposal only; the
    /// owner approves it and nothing here applies it. Categorical knobs have no range rule.
    pub fn proposed_rule(&self, knob: &Knob) -> Option<RuleProposal> {
        if matches!(knob.kind, KnobKind::Categorical { .. }) {
            return None;
        }
        let answers = &self.states.get(&knob.id)?.answers;
        if answers.len() < RULE_MIN_ANSWERS || range_ratio(knob) > RULE_MAX_RATIO {
            return None;
        }
        // A settled range is under 2 percent wide, so picks within that distance of it agree with it.
        let slack = (SETTLED_RATIO * (knob.max - knob.min)).max(knob_step(knob)) + EPS;
        let stable = answers[answers.len() - RULE_STABLE_LAST..]
            .iter()
            .all(|a| a.chosen >= knob.range_lo - slack && a.chosen <= knob.range_hi + slack);
        if !stable {
            return None;
        }
        let summary = format!(
            "Keep {} between {} and {}. Your last answers settled around {}.",
            knob.label.to_lowercase(),
            display_value(knob, knob.range_lo),
            display_value(knob, knob.range_hi),
            display_value(knob, knob.value)
        );
        Some(RuleProposal {
            knob: knob.id.clone(),
            css_var: knob.css_var.clone(),
            lo: knob.range_lo,
            hi: knob.range_hi,
            value: knob.value,
            answers: u32::try_from(answers.len()).unwrap_or(u32::MAX),
            summary,
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Belief
// ---------------------------------------------------------------------------------------------

/// Slack for deciding that a shown value is the chosen one.
fn same(knob: &Knob, a: f64, b: f64) -> bool {
    (a - b).abs() <= knob_step(knob) * 0.01 + EPS
}

/// The values of an answer: what was shown, plus the choice if it was not among them.
fn candidates(knob: &Knob, a: &Answer) -> Vec<f64> {
    let mut shown: Vec<f64> = a.shown.iter().copied().filter(|v| v.is_finite()).collect();
    if a.chosen.is_finite() && !shown.iter().any(|v| same(knob, *v, a.chosen)) {
        shown.push(a.chosen);
    }
    shown
}

/// An answer carries information only with a finite choice and at least two values to choose from.
fn informative(knob: &Knob, a: &Answer) -> bool {
    a.chosen.is_finite() && candidates(knob, a).len() >= 2
}

fn belief(knob: &Knob, state: &KnobState, noise: f64) -> Belief {
    let grid = grid_values(knob);
    let categorical = matches!(knob.kind, KnobKind::Categorical { .. });
    let floor = PRIOR_FLOOR.ln();
    let mut logw: Vec<f64> = grid
        .iter()
        .map(|g| if categorical || (*g >= state.prior_lo - EPS && *g <= state.prior_hi + EPS) { 0.0 } else { floor })
        .collect();
    for a in &state.answers[state.epoch..] {
        if !informative(knob, a) {
            continue;
        }
        let shown = candidates(knob, a);
        let n = shown.len() as f64;
        for (x, lw) in grid.iter().zip(logw.iter_mut()) {
            let p = if categorical {
                let x_shown = shown.iter().any(|s| (s - x).abs() < 0.5);
                match (x_shown, (a.chosen - x).abs() < 0.5) {
                    (true, true) => 1.0 - noise + noise / n,
                    (true, false) => noise / n,
                    (false, _) => 1.0 / n,
                }
            } else {
                let dist = |p: f64| (p - x).abs();
                let nearest = shown.iter().copied().map(dist).fold(f64::INFINITY, f64::min);
                let closest = shown.iter().filter(|p| dist(**p) <= nearest + 1e-9).count();
                let chose_closest = dist(a.chosen) <= nearest + 1e-9;
                noise / n + if chose_closest { (1.0 - noise) / closest as f64 } else { 0.0 }
            };
            *lw += p.ln();
        }
    }
    let top = logw.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut mass: Vec<f64> = logw.iter().map(|l| (l - top).exp()).collect();
    let total: f64 = mass.iter().sum();
    for m in &mut mass {
        *m /= total;
    }
    Belief { grid, mass }
}

/// The knob's new `(value, range_lo, range_hi)` from its belief.
fn summarize(knob: &Knob, belief: &Belief) -> (f64, f64, f64) {
    if matches!(knob.kind, KnobKind::Categorical { .. }) {
        let mut order: Vec<usize> = (0..belief.grid.len()).collect();
        let current = (knob.value.round().max(0.0) as usize).min(belief.grid.len() - 1);
        // Likeliest first; between equally likely options the current one wins, then the lower index.
        order.sort_by(|a, b| {
            belief.mass[*b]
                .total_cmp(&belief.mass[*a])
                .then((*b == current).cmp(&(*a == current)))
                .then(a.cmp(b))
        });
        let mut cum = 0.0;
        let mut lo = usize::MAX;
        let mut hi = 0;
        for i in &order {
            cum += belief.mass[*i];
            lo = lo.min(*i);
            hi = hi.max(*i);
            if cum >= COVERAGE - 1e-12 {
                break;
            }
        }
        return (belief.grid[order[0]], belief.grid[lo], belief.grid[hi]);
    }
    // Hysteresis: the range grows only when the answers move a real share of the belief out of it.
    let (old_lo, old_hi) = ordered(knob.range_lo, knob.range_hi);
    let clipped;
    let belief = if old_lo < old_hi && belief.mass_in(old_lo, old_hi) >= CLIP_MASS {
        clipped = belief.restricted(old_lo, old_hi);
        &clipped
    } else {
        belief
    };
    let median = belief.grid[belief.median_index()];
    let (lo_i, hi_i) = belief.shortest_interval(median);
    let (lo, hi) = (belief.grid[lo_i], belief.grid[hi_i]);
    (median, lo.min(median), hi.max(median))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knobs::default_knobs;

    fn radius() -> Knob {
        default_knobs().remove(0)
    }

    #[test]
    fn belief_after_a_clean_answer_peaks_around_the_choice() {
        let k = radius();
        let mut st = KnobState::fresh(&k);
        st.answers.push(Answer { shown: vec![0.0, 6.0, 12.0, 18.0, 24.0], chosen: 12.0, at: 0 });
        let b = belief(&k, &st, NOISE);
        let at = |v: f64| b.mass[b.grid.iter().position(|g| (*g - v).abs() < 1e-9).unwrap_or(0)];
        assert!(at(12.0) > at(6.0) * 5.0);
        assert!(at(9.5) > at(8.0) * 5.0, "the Voronoi cell of 12 is 9 to 15");
        assert!((b.mass.iter().sum::<f64>() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn ties_between_equally_close_positions_split_the_credit() {
        let k = radius();
        let mut st = KnobState::fresh(&k);
        st.answers.push(Answer { shown: vec![0.0, 10.0, 20.0], chosen: 10.0, at: 0 });
        let b = belief(&k, &st, NOISE);
        let idx = |v: f64| b.grid.iter().position(|g| (*g - v).abs() < 1e-9).unwrap_or(0);
        // 5 is as close to 0 as to 10, so choosing 10 is explained half as well as at 8.
        assert!(b.mass[idx(5.0)] < b.mass[idx(8.0)]);
        assert!(b.mass[idx(5.0)] > b.mass[idx(3.0)]);
    }

    #[test]
    fn an_uninformative_answer_changes_nothing() {
        let mut k = radius();
        let before = k.clone();
        let mut ls = LineSearch::new();
        ls.answer(&mut k, &[], 3.0);
        assert_eq!((k.value, k.range_lo, k.range_hi), (before.value, before.range_lo, before.range_hi));
        ls.answer(&mut k, &[1.0, 2.0], f64::NAN);
        assert_eq!((k.value, k.range_lo, k.range_hi), (before.value, before.range_lo, before.range_hi));
        assert_eq!(k.answers, 2);
    }
}
