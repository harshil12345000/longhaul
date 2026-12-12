//! The defect panel (DESIGN 19.1 C-6): two judges from different families, each in both orders, unanimous, used
//! only to reject defects and large regressions. v1 builds the types and the routing; the kernel does not run a
//! panel live yet (screenshots and judging episodes are not wired), so no panel result is ever produced by the
//! kernel itself. Results recorded by a later integration go into the ledger as `Ext` events of kind
//! [`PANEL_VERDICT`] or [`PANEL_SPLIT`], which `longhaul_logic::triggers` reads.

use longhaul_core::{Event, ModelSpec, Oid, Routing};
use serde::{Deserialize, Serialize};

/// `Ext` kind of a panel's votes: `{"oid": "O3", "votes": [true, false, ...]}`.
pub const PANEL_VERDICT: &str = "panel.verdict";
/// `Ext` kind of a panel that split: `{"oid": "O3"}`.
pub const PANEL_SPLIT: &str = "panel.split";

/// One judge seat: a model and the order it sees the candidates in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seat {
    pub judge: ModelSpec,
    /// `false`: candidate first; `true`: incumbent first.
    pub swapped: bool,
}

/// The four seats of a panel on one obligation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PanelPlan {
    pub oid: Oid,
    pub seats: Vec<Seat>,
}

/// The panel for `oid`: 2 families x 2 orders. `None` when the judge ladder has no two families.
pub fn plan(oid: &Oid, routing: &Routing) -> Option<PanelPlan> {
    let (a, b) = longhaul_logic::judge_pair(routing)?;
    let seats = [(a.clone(), false), (a, true), (b.clone(), false), (b, true)].into_iter().map(|(judge, swapped)| Seat { judge, swapped }).collect();
    Some(PanelPlan { oid: oid.clone(), seats })
}

/// What a panel decided: a defect is rejected only when every seat says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanelOutcome {
    /// Every seat found the defect.
    Reject,
    /// Every seat passed it.
    Pass,
    /// The seats disagreed: no decision, a critic is called.
    Split,
}

/// Fold the seats' votes (`true` = defect found).
pub fn outcome(votes: &[bool]) -> PanelOutcome {
    match (votes.contains(&true), votes.contains(&false)) {
        (true, false) => PanelOutcome::Reject,
        (false, _) => PanelOutcome::Pass,
        (true, true) => PanelOutcome::Split,
    }
}

/// The ledger record of a panel's votes.
pub fn verdict_event(oid: &Oid, votes: &[bool]) -> Event {
    Event::Ext { kind: PANEL_VERDICT.into(), data: serde_json::json!({ "oid": oid.as_str(), "votes": votes }) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use longhaul_core::{ProviderKind, Record};

    fn spec(p: ProviderKind) -> ModelSpec {
        ModelSpec { provider: p, model: "m".into(), effort: None }
    }

    #[test]
    fn a_panel_has_two_families_in_both_orders() {
        let mut r = crate::config::default_routing();
        r.judge = vec![spec(ProviderKind::Claude), spec(ProviderKind::Claude), spec(ProviderKind::Codex)];
        let p = plan(&Oid::new("O1"), &r).unwrap();
        assert_eq!(p.seats.len(), 4);
        assert_eq!(p.seats.iter().filter(|s| s.judge.provider == ProviderKind::Codex).count(), 2);
        assert_eq!(p.seats.iter().filter(|s| s.swapped).count(), 2);
        r.judge = vec![spec(ProviderKind::Claude)];
        assert!(plan(&Oid::new("O1"), &r).is_none());
    }

    #[test]
    fn unanimity() {
        assert_eq!(outcome(&[true; 4]), PanelOutcome::Reject);
        assert_eq!(outcome(&[false; 4]), PanelOutcome::Pass);
        assert_eq!(outcome(&[true, false, true, true]), PanelOutcome::Split);
    }

    #[test]
    fn a_split_verdict_triggers_a_critic() {
        let view = longhaul_store::fold::fold(&longhaul_store::demo::demo_records());
        let oid = view.obligations[0].obligation.id.clone();
        let r = Record { seq: 999, ts: 0, prev: String::new(), event: verdict_event(&oid, &[true, false]), hash: String::new() };
        let t = longhaul_logic::triggers(&view, &r);
        assert_eq!(t, vec![longhaul_core::SteerTrigger::PanelSplit { oid }]);
    }
}
