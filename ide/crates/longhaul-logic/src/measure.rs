//! The termination measure, the fuel and the per obligation budget (DESIGN 19.1 C-4 and C-5).
//!
//! Public API:
//! - [`charge_attempt`], [`escalate`], [`reopen`]: the three legal moves on a [`Budget`]. Each strictly decreases it.
//! - [`spend_episode`], [`spend_steer`]: the two moves on the run level [`Fuel`].
//! - [`tighten`]: caps can only go down while a run is live; any increase is a [`Loosening`].
//! - [`bound`]: the worst case printed before the run starts (the global caps).
//! - [`decreases`] and [`Measure`]: the lexicographic order the property tests (and the kernel) check.
//! - [`classify_charge`]: which budget an episode's exit charges.
//!
//! Order of the measure, most significant first: `steer_fuel`, `episodes_left`, `tokens_left`, `reopens_left`,
//! `escalations_left`, `attempts_left`. Steer fuel sits in front of everything because a navigator `add` creates work
//! (C-5). The wall clock is not part of it: time passes without an event, and the wall cap is checked by
//! [`Measure::fuel_ok`] instead.

use longhaul_core::api::Bound;
use longhaul_core::{Budget, Caps, Charge, ExitClass, Fuel, ProviderKind, RunConfig};
use longhaul_core::Obligation;
use thiserror::Error;

/// A budget or fuel component ran out. The kernel treats it as "this move is not available".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum Exhausted {
    /// `attempts_left` is 0.
    #[error("no attempts left")]
    Attempts,
    /// `escalations_left` is 0.
    #[error("no escalations left")]
    Escalations,
    /// `reopens_left` is 0.
    #[error("no reopens left")]
    Reopens,
    /// `episodes_left` is 0.
    #[error("no episodes left")]
    Episodes,
    /// `tokens_left` is 0.
    #[error("no tokens left")]
    Tokens,
    /// Not enough `steer_fuel` for the request.
    #[error("no steer fuel left")]
    SteerFuel,
}

/// A request to raise a cap while a run is live.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("a live run can only be tightened: {field} would go from {from} to {to}")]
pub struct Loosening {
    /// The name of the [`Caps`] field that would go up.
    pub field: &'static str,
    /// Its current value, as text (`none` for an absent wall clock cap).
    pub from: String,
    /// The requested value.
    pub to: String,
}

/// Which budget an episode's exit charges (see [`classify_charge`]).
///
/// The core [`Charge`] enum cannot say "nothing", and its `Provider` variant needs a provider the exit does not carry,
/// so the classification is this small enum; [`ChargeClass::to_charge`] turns it into a core `Charge` once the caller
/// supplies the provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargeClass {
    /// One of the obligation's attempts.
    Attempt,
    /// The provider's own budget: the obligation is not charged and the provider is paused.
    Provider,
    /// Nothing is charged.
    Nothing,
}

impl ChargeClass {
    /// The ledger charge for this class, or `None` when nothing is charged.
    pub fn to_charge(self, provider: ProviderKind) -> Option<Charge> {
        match self {
            ChargeClass::Attempt => Some(Charge::Attempt),
            ChargeClass::Provider => Some(Charge::Provider { provider }),
            ChargeClass::Nothing => None,
        }
    }
}

/// What to do next with an obligation, from its budget alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Run another attempt on the current rung of the ladder.
    Attempt,
    /// Attempts ran out: move up the ladder ([`escalate`]).
    Escalate,
    /// Nothing left: split or park.
    Exhausted,
}

/// The measure as a comparable key. Field order is significance order, so the derived `Ord` is the lexicographic order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MeasureKey {
    /// Spent by navigator proposals that add work.
    pub steer_fuel: u32,
    /// Run level episode count.
    pub episodes_left: u32,
    /// Run level token count.
    pub tokens_left: u64,
    /// Owner rejections left on this obligation.
    pub reopens_left: u32,
    /// Escalations left on this obligation.
    pub escalations_left: u32,
    /// Attempts left on this rung.
    pub attempts_left: u32,
}

/// Namespace for the methods over an obligation's [`Budget`] and the run's [`Fuel`].
pub struct Measure;

impl Measure {
    /// The comparable key of a budget and fuel pair.
    pub fn key(budget: &Budget, fuel: &Fuel) -> MeasureKey {
        MeasureKey {
            steer_fuel: fuel.steer_fuel,
            episodes_left: fuel.episodes_left,
            tokens_left: fuel.tokens_left,
            reopens_left: budget.reopens_left,
            escalations_left: budget.escalations_left,
            attempts_left: budget.attempts_left,
        }
    }

    /// True when `after` is strictly smaller than `before` in the lexicographic order.
    pub fn decreases(before: &(Budget, Fuel), after: &(Budget, Fuel)) -> bool {
        Self::key(&after.0, &after.1) < Self::key(&before.0, &before.1)
    }

    /// The next move for an obligation: attempt while attempts remain, then escalate while escalations remain.
    pub fn step(budget: &Budget) -> Step {
        if budget.attempts_left > 0 {
            Step::Attempt
        } else if budget.escalations_left > 0 {
            Step::Escalate
        } else {
            Step::Exhausted
        }
    }

    /// True while the run may start another episode: episodes, tokens and (if capped) wall clock all remain.
    pub fn fuel_ok(fuel: &Fuel) -> bool {
        fuel.episodes_left > 0 && fuel.tokens_left > 0 && fuel.wall_ms_left.is_none_or(|ms| ms > 0)
    }
}

/// Free function form of [`Measure::decreases`].
pub fn decreases(before: &(Budget, Fuel), after: &(Budget, Fuel)) -> bool {
    Measure::decreases(before, after)
}

/// Charge one attempt. Only for a clean episode whose oracle failed (see [`classify_charge`]).
pub fn charge_attempt(b: Budget) -> Result<Budget, Exhausted> {
    if b.attempts_left == 0 {
        return Err(Exhausted::Attempts);
    }
    Ok(Budget { attempts_left: b.attempts_left - 1, ..b })
}

/// Spend an escalation: attempts reset to 1 on the next rung, escalations fall by one.
pub fn escalate(b: Budget) -> Result<Budget, Exhausted> {
    if b.escalations_left == 0 {
        return Err(Exhausted::Escalations);
    }
    Ok(Budget { escalations_left: b.escalations_left - 1, attempts_left: 1, ..b })
}

/// Spend a reopen (the owner rejected the work, or it went stale): reopens fall by one and the other components
/// reset from the caps. The reset goes up, but reopens is the most significant component, so the measure still falls.
pub fn reopen(b: Budget, caps: &Caps) -> Result<Budget, Exhausted> {
    if b.reopens_left == 0 {
        return Err(Exhausted::Reopens);
    }
    Ok(Budget {
        reopens_left: b.reopens_left - 1,
        escalations_left: caps.escalations_per_obligation,
        attempts_left: caps.attempts_per_obligation,
    })
}

/// Record one finished episode and the tokens it used.
///
/// Refuses when no episode or no token is left (such an episode should not have started). Tokens never go below zero:
/// an episode that overshot the budget is recorded as zero left, so the next dispatch is refused.
pub fn spend_episode(f: Fuel, tokens: u64) -> Result<Fuel, Exhausted> {
    if f.episodes_left == 0 {
        return Err(Exhausted::Episodes);
    }
    if f.tokens_left == 0 {
        return Err(Exhausted::Tokens);
    }
    Ok(Fuel { episodes_left: f.episodes_left - 1, tokens_left: f.tokens_left.saturating_sub(tokens), ..f })
}

/// Spend `n` steer fuel (each navigator `add` costs one). Refuses an overdraft.
pub fn spend_steer(f: Fuel, n: u32) -> Result<Fuel, Exhausted> {
    if n > f.steer_fuel {
        return Err(Exhausted::SteerFuel);
    }
    Ok(Fuel { steer_fuel: f.steer_fuel - n, ..f })
}

fn wall_text(w: Option<u32>) -> String {
    w.map_or_else(|| "none".to_string(), |m| m.to_string())
}

/// Accept `new` only if no cap goes up. An absent wall clock cap is the loosest value, so removing one is a loosening
/// and adding one is a tightening. Returns the first offending field.
pub fn tighten(old: &Caps, new: &Caps) -> Result<Caps, Loosening> {
    fn check<T: PartialOrd + ToString>(field: &'static str, old: T, new: T) -> Result<(), Loosening> {
        if new > old {
            return Err(Loosening { field, from: old.to_string(), to: new.to_string() });
        }
        Ok(())
    }
    check("max_episodes", old.max_episodes, new.max_episodes)?;
    check("max_tokens", old.max_tokens, new.max_tokens)?;
    match (old.max_wall_minutes, new.max_wall_minutes) {
        (None, _) => {}
        (Some(o), None) => return Err(Loosening { field: "max_wall_minutes", from: wall_text(Some(o)), to: wall_text(None) }),
        (Some(o), Some(n)) => check("max_wall_minutes", o, n)?,
    }
    check("max_steer_fuel", old.max_steer_fuel, new.max_steer_fuel)?;
    check("attempts_per_obligation", old.attempts_per_obligation, new.attempts_per_obligation)?;
    check("escalations_per_obligation", old.escalations_per_obligation, new.escalations_per_obligation)?;
    check("reopens_per_obligation", old.reopens_per_obligation, new.reopens_per_obligation)?;
    Ok(new.clone())
}

/// The worst case the run can cost, printed before the owner approves the plan.
///
/// By C-5 this is the global caps and nothing else: per obligation arithmetic leaves out review, judging, navigators,
/// critics and relay turns, and was wrong by a factor of 3 to 6 the one time it was tried. The obligations are accepted
/// so the call site does not change if a tighter bound is ever proven.
pub fn bound(config: &RunConfig, _obligations: &[Obligation]) -> Bound {
    Bound { episodes: config.caps.max_episodes, tokens: config.caps.max_tokens, wall_minutes: config.caps.max_wall_minutes }
}

/// Which budget an episode's exit charges (DESIGN 19.1 C-4).
///
/// - Auth, network, limit and CLI crash charge the provider, never the obligation.
/// - Timeout and violation charge an attempt whatever the oracle said.
/// - A clean episode charges an attempt only when its oracle ran and failed (`Some(false)`); a pass, or an oracle that
///   has not run yet (`None`), charges nothing.
/// - A cancelled episode charges nothing.
pub fn classify_charge(exit: &ExitClass, oracle_passed: Option<bool>) -> ChargeClass {
    match exit {
        ExitClass::Auth | ExitClass::Network | ExitClass::Limit { .. } | ExitClass::CliCrash { .. } => ChargeClass::Provider,
        ExitClass::Timeout | ExitClass::Violation { .. } => ChargeClass::Attempt,
        ExitClass::Clean if oracle_passed == Some(false) => ChargeClass::Attempt,
        ExitClass::Clean | ExitClass::Cancelled => ChargeClass::Nothing,
    }
}
