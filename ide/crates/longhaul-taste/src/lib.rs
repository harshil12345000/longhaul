//! longhaul-taste: the taste engine. Pure logic plus file I/O on one CSS tokens file. No model calls.
//!
//! Style is a small typed space of knobs, each a CSS custom property. Structure is code written by
//! episodes; style costs no model tokens, because the app is rendered with an override. The owner
//! answers one question at a time ("which position along this knob is best?") and each answer
//! narrows that knob's plausible range. Each knob is a one dimensional problem: there is no joint
//! preference model. The judge panel never enters the owner's model; mutation pairs only tell us
//! at which step sizes the panel can see a difference.
//!
//! # Modules
//!
//! | Module | What it holds |
//! |---|---|
//! | [`knobs`] | the 21 default knobs, the grid of allowed values of a knob |
//! | [`tokens`] | read and write the CSS tokens file without disturbing other bytes |
//! | [`line_search`] | owner answers, narrowing, the next question, rule proposals |
//! | [`mutation`] | mutation pairs: the incumbent against one knob moved by a known step |
//! | [`calibration`] | the panel's accuracy per knob and step, and the 0.65 cutoff |
//! | [`copy`] | copy attributes, the slop lint and stylometric bands |
//! | [`cards`] | review cards for line search and copy picks, and their ranking |
//!
//! # Panel verdicts and knobs
//!
//! A knob's value and range change only through [`LineSearch::answer`], which takes numbers the
//! owner chose. [`Calibration::record`] takes a pair and a verdict and has no access to any knob.
//! The types keep the two apart, and a test pins both signatures.
#![deny(missing_docs)]

pub mod calibration;
pub mod cards;
pub mod copy;
pub mod knobs;
pub mod line_search;
pub mod mutation;
pub mod tokens;

pub use calibration::{Calibration, CurvePoint, PanelVerdict, VOTE_CUTOFF};
pub use cards::{copy_card, line_search_card, rank_cards};
pub use copy::{
    slop_lint, stylometry, within_bands, Band, BandMiss, CopyAttrs, CopyVariant, FunctionBand, LintHit,
    LintRule, Person, StyleBands, StyleMetric, TextCase,
};
pub use knobs::{
    default_knobs, display_value, font_family_knob, format_css, grid_values, knob_step, range_ratio,
    snap_value, SETTLED_RATIO,
};
pub use line_search::{Answer, KnobQuery, LineSearch, RuleProposal};
pub use mutation::{mutation_pairs, KnobValue, MutationPair, Side};
pub use tokens::{override_css, read_tokens, write_tokens, TokenDecl, TokenFile};
