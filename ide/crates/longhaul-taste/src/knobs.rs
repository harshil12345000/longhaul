//! The knob registry and the grid every knob lives on.
//!
//! Public API:
//! - [`default_knobs`]: the 21 real knobs.
//! - [`font_family_knob`]: the one categorical knob, built from a short list the owner supplies.
//! - [`knob_step`], [`grid_values`], [`snap_value`]: the allowed values of a knob. A continuous knob
//!   has a step (multiples of the step, plus its two bounds), an ordinal knob has `steps + 1`
//!   levels counted from `min`, a categorical knob has one value per option (the option index).
//! - [`range_ratio`]: how much of its full range a knob's plausible range still covers.
//! - [`format_css`] and [`display_value`]: a value as a CSS token and as words for the owner.
//!
//! Every knob is a one dimensional problem over a finite, ordered set of allowed values (or a finite
//! unordered set for categorical knobs). The line search relies on that.

use longhaul_core::{Knob, KnobId, KnobKind};

/// A knob is settled when its plausible range covers less than this share of its full range.
pub const SETTLED_RATIO: f64 = 0.02;

/// Float noise tolerance when comparing grid values.
pub(crate) const EPS: f64 = 1e-9;

/// Never build a grid with more points than this (a custom knob with a silly step).
const MAX_GRID: f64 = 2000.0;

struct Spec {
    id: &'static str,
    label: &'static str,
    css_var: &'static str,
    unit: &'static str,
    min: f64,
    max: f64,
    default: f64,
    /// Step of a continuous knob. For the ordinal knob this is unused (see `ordinal`).
    step: f64,
    /// `Some(steps)` makes the knob ordinal with that many steps between `min` and `max`.
    ordinal: Option<u32>,
    importance: f64,
}

const fn spec(
    id: &'static str,
    label: &'static str,
    css_var: &'static str,
    unit: &'static str,
    (min, max, default, step): (f64, f64, f64, f64),
    importance: f64,
) -> Spec {
    Spec { id, label, css_var, unit, min, max, default, step, ordinal: None, importance }
}

/// Ranges follow DESIGN.md 17.1. Three deviate so that the real token file (tokens.css) lies inside them:
/// the UI text size is 13 px (design range 14 to 20), the dark accent lightness is 0.83 (design
/// range 0.45 to 0.75) and the compact control height is 24 to 28 px (design range 32 to 48).
/// Every continuous step is finer than 2 percent of its range so that one or two grid points
/// always count as settled.
const SPECS: &[Spec] = &[
    spec("radius_base", "Corner roundness", "--radius-base", "px", (0.0, 24.0, 8.0, 0.25), 0.9),
    spec("radius_ratio", "Corner size growth", "--radius-ratio", "", (1.25, 2.0, 1.5, 0.01), 0.4),
    spec("radius_control", "Button shape from square to pill", "--radius-control", "", (0.0, 1.0, 0.2, 0.01), 0.6),
    spec("space_unit", "Spacing unit", "--space-unit", "px", (2.0, 8.0, 4.0, 0.1), 0.8),
    spec("space_ratio", "Spacing growth", "--space-ratio", "", (1.25, 2.0, 1.5, 0.01), 0.4),
    spec("font_size_base", "Text size", "--font-size-base", "px", (12.0, 20.0, 13.0, 0.1), 0.8),
    spec("type_ratio", "Heading size growth", "--type-ratio", "", (1.067, 1.5, 1.2, 0.005), 0.6),
    spec("lh_body", "Body line height", "--lh-body", "", (1.35, 1.8, 1.4, 0.005), 0.5),
    spec("lh_heading", "Heading line height", "--lh-heading", "", (1.0, 1.3, 1.2, 0.005), 0.3),
    spec("tracking_heading", "Heading letter spacing", "--tracking-heading", "em", (-0.04, 0.02, -0.015, 0.001), 0.3),
    spec("weight_heading", "Heading weight", "--weight-heading", "", (500.0, 800.0, 620.0, 5.0), 0.5),
    spec("measure", "Line length", "--measure", "ch", (50.0, 80.0, 65.0, 0.5), 0.3),
    spec("accent_l", "Accent lightness", "--accent", "", (0.45, 0.9, 0.83, 0.005), 0.7),
    spec("accent_c", "Accent strength", "--accent", "", (0.03, 0.25, 0.135, 0.001), 0.7),
    spec("accent_h", "Accent hue", "--accent", "", (0.0, 360.0, 88.0, 1.0), 0.9),
    spec("neutral_chroma", "Tint of the greys", "--neutral-chroma", "", (0.0, 0.03, 0.006, 0.0005), 0.4),
    spec("surface_step", "Contrast between surfaces", "--surface-step", "", (0.01, 0.06, 0.035, 0.0005), 0.4),
    spec("control_height", "Control height", "--control-height", "px", (24.0, 56.0, 28.0, 0.5), 0.8),
    spec("border_width", "Border width", "--border-width", "px", (0.0, 2.0, 1.0, 0.02), 0.4),
    Spec { ordinal: Some(3), ..spec("elevation", "Depth of raised surfaces", "--elevation", "", (0.0, 3.0, 1.0, 1.0), 0.4) },
    spec("motion_duration", "Animation time", "--motion-duration", "ms", (0.0, 400.0, 180.0, 5.0), 0.3),
];

fn knob_from(s: &Spec) -> Knob {
    Knob {
        id: KnobId::new(s.id),
        label: s.label.to_string(),
        css_var: s.css_var.to_string(),
        unit: s.unit.to_string(),
        kind: match s.ordinal {
            Some(steps) => KnobKind::Ordinal { steps },
            None => KnobKind::Continuous,
        },
        min: s.min,
        max: s.max,
        value: s.default,
        range_lo: s.min,
        range_hi: s.max,
        answers: 0,
        importance: s.importance,
    }
}

/// The 21 real knobs, each with its CSS variable, unit, range, default (the value the real token file
/// uses) and an initial plausible range equal to `[min, max]`. The three accent knobs share the
/// `--accent` variable and write the L, C and H pieces of its `oklch(...)` value.
pub fn default_knobs() -> Vec<Knob> {
    SPECS.iter().map(knob_from).collect()
}

/// The categorical typeface knob. `options` are complete CSS values for the variable
/// (`"Geist", sans-serif`), the value is an option index. It is not in [`default_knobs`] because the
/// owner supplies the short list of faces worth comparing.
pub fn font_family_knob(options: &[&str]) -> Knob {
    let last = options.len().saturating_sub(1) as f64;
    Knob {
        id: KnobId::new("font_family"),
        label: "Typeface".to_string(),
        css_var: "--font-ui".to_string(),
        unit: String::new(),
        kind: KnobKind::Categorical { options: options.iter().map(|o| (*o).to_string()).collect() },
        min: 0.0,
        max: last,
        value: 0.0,
        range_lo: 0.0,
        range_hi: last,
        answers: 0,
        importance: 0.5,
    }
}

/// Rounds away float noise such as `0.30000000000000004`.
pub(crate) fn clean(v: f64) -> f64 {
    (v * 1e9).round() / 1e9
}

fn span(k: &Knob) -> f64 {
    (k.max - k.min).max(0.0)
}

/// The largest of 1, 2 and 5 times a power of ten that does not exceed `x`.
fn nice_step(x: f64) -> f64 {
    if !(x.is_finite() && x > 0.0) {
        return 1.0;
    }
    let base = 10f64.powf(x.log10().floor());
    let m = x / base;
    let pick = if m >= 5.0 - EPS {
        5.0
    } else if m >= 2.0 - EPS {
        2.0
    } else {
        1.0
    };
    pick * base
}

/// The distance between two neighbouring allowed values. Categorical knobs step by one option. An
/// ordinal knob divides its range into `steps` equal parts. A continuous knob uses the registry
/// step, or a round number near one percent of its range for a knob that is not in the registry.
pub fn knob_step(knob: &Knob) -> f64 {
    let s = span(knob);
    let step = match &knob.kind {
        KnobKind::Categorical { .. } => 1.0,
        KnobKind::Ordinal { steps } => {
            if *steps == 0 || s <= 0.0 {
                1.0
            } else {
                s / f64::from(*steps)
            }
        }
        KnobKind::Continuous => match SPECS.iter().find(|sp| sp.id == knob.id.as_str() && sp.ordinal.is_none()) {
            Some(sp) => sp.step,
            None => nice_step(s / 100.0),
        },
    };
    if s > 0.0 && s / step > MAX_GRID { s / MAX_GRID } else { step }
}

/// Every allowed value of the knob in ascending order. A flat knob (`min >= max`) has one value.
pub fn grid_values(knob: &Knob) -> Vec<f64> {
    match &knob.kind {
        KnobKind::Categorical { options } => (0..options.len().max(1)).map(|i| i as f64).collect(),
        _ if knob.max <= knob.min => vec![knob.min],
        KnobKind::Ordinal { steps } if *steps >= 1 => {
            let step = knob_step(knob);
            (0..=*steps).map(|i| clean(knob.min + f64::from(i) * step)).collect()
        }
        _ => {
            let step = knob_step(knob);
            // Multiples of the step (anchored at zero) strictly inside the bounds, then both bounds.
            let first = ((knob.min + EPS) / step).ceil() as i64;
            let last = ((knob.max - EPS) / step).floor() as i64;
            let mut out = vec![knob.min];
            out.extend((first..=last).map(|k| clean(k as f64 * step)).filter(|v| *v > knob.min + EPS && *v < knob.max - EPS));
            out.push(knob.max);
            out.dedup_by(|a, b| (*a - *b).abs() < EPS);
            out
        }
    }
}

/// Index of the grid value nearest to `v` (the lower one on a tie).
pub(crate) fn nearest_index(grid: &[f64], v: f64) -> usize {
    let at = grid.partition_point(|g| *g < v);
    if at == 0 {
        return 0;
    }
    if at >= grid.len() {
        return grid.len() - 1;
    }
    if (v - grid[at - 1]) <= (grid[at] - v) + EPS { at - 1 } else { at }
}

/// The nearest allowed value. NaN becomes the knob's lower bound.
pub fn snap_value(knob: &Knob, v: f64) -> f64 {
    let grid = grid_values(knob);
    if !v.is_finite() {
        return grid[0];
    }
    grid[nearest_index(&grid, v)]
}

/// The share of the knob's full range that its plausible range still covers, in `[0, 1]`.
pub fn range_ratio(knob: &Knob) -> f64 {
    let s = span(knob);
    if s <= 0.0 {
        return 0.0;
    }
    let lo = knob.range_lo.clamp(knob.min, knob.max);
    let hi = knob.range_hi.clamp(knob.min, knob.max);
    ((hi - lo) / s).clamp(0.0, 1.0)
}

/// Formats a number with at most six decimals and no trailing zeros.
pub(crate) fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    let mut s = format!("{v:.6}");
    if s.contains('.') {
        s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
    }
    if s == "-0" { "0".to_string() } else { s }
}

fn option_text(knob: &Knob, v: f64) -> Option<&str> {
    match &knob.kind {
        KnobKind::Categorical { options } if !options.is_empty() => {
            let i = (v.round().max(0.0) as usize).min(options.len() - 1);
            options.get(i).map(String::as_str)
        }
        _ => None,
    }
}

/// The value as it is written in the token file: `8px`, `1.5`, or the option text of a categorical knob.
pub fn format_css(knob: &Knob, v: f64) -> String {
    match option_text(knob, v) {
        Some(text) => text.to_string(),
        None => format!("{}{}", fmt_num(v), knob.unit),
    }
}

/// The value as the owner reads it: `8 px`, `1.5`, `180 ms`, or the option text.
pub fn display_value(knob: &Knob, v: f64) -> String {
    match option_text(knob, v) {
        Some(text) => text.to_string(),
        None if knob.unit.is_empty() => fmt_num(v),
        None => format!("{} {}", fmt_num(v), knob.unit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_steps_are_one_two_or_five() {
        assert_eq!(nice_step(0.24), 0.2);
        assert_eq!(nice_step(1.0), 1.0);
        assert_eq!(nice_step(0.05), 0.05);
        assert_eq!(nice_step(0.7), 0.5);
        assert_eq!(nice_step(0.003), 0.002);
        assert_eq!(nice_step(f64::NAN), 1.0);
        assert_eq!(nice_step(-3.0), 1.0);
    }

    #[test]
    fn numbers_format_without_noise() {
        assert_eq!(fmt_num(0.1 + 0.2), "0.3");
        assert_eq!(fmt_num(8.0), "8");
        assert_eq!(fmt_num(-0.0), "0");
        assert_eq!(fmt_num(-0.015), "-0.015");
        assert_eq!(fmt_num(1.0 / 3.0), "0.333333");
        assert_eq!(fmt_num(f64::NAN), "0");
    }

    #[test]
    fn grid_includes_both_bounds_even_when_off_step() {
        let k = default_knobs().into_iter().find(|k| k.id.as_str() == "type_ratio").unwrap_or_else(|| unreachable!());
        let g = grid_values(&k);
        assert_eq!(g[0], 1.067);
        assert_eq!(g[g.len() - 1], 1.5);
        assert!(g.contains(&1.2));
        assert!(g.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn custom_knobs_get_a_round_step() {
        let mut k = default_knobs().remove(0);
        k.id = KnobId::new("custom");
        (k.min, k.max) = (0.0, 100.0);
        assert_eq!(knob_step(&k), 1.0);
        assert_eq!(grid_values(&k).len(), 101);
    }

    #[test]
    fn snapping_goes_to_the_nearest_value_and_survives_nan() {
        let k = default_knobs().remove(0);
        assert_eq!(snap_value(&k, 8.1), 8.0);
        assert_eq!(snap_value(&k, 8.13), 8.25);
        assert_eq!(snap_value(&k, -5.0), 0.0);
        assert_eq!(snap_value(&k, 99.0), 24.0);
        assert_eq!(snap_value(&k, f64::NAN), 0.0);
    }
}
