//! P5.1: knob registry, token file round trips and the one dimensional line search.
//!
//! The simulated owner at the bottom is deterministic: a hidden optimum per knob, answers pick the
//! shown position closest to it, and an optional flip rate picks a different shown position instead.
//! Its random numbers come from a seeded generator defined here, never from the clock.

use longhaul_core::{Knob, KnobId, KnobKind};
use longhaul_taste::{
    default_knobs, font_family_knob, grid_values, knob_step, override_css, read_tokens,
    snap_value, write_tokens, Answer, LineSearch,
};

// ---------------------------------------------------------------------------------------------
// Fixtures and helpers
// ---------------------------------------------------------------------------------------------

/// A trimmed copy of the real token file (tokens.css): a comment that
/// contains a declaration, a `var()` reference, a value with a trailing comment, and `--accent`
/// declared twice (dark first, light second).
const TOKENS: &str = r#"/* Design tokens. Dark is the primary theme. */
@import "@fontsource/commit-mono/400.css";

:root, [data-theme="dark"] {
  color-scheme: dark;
  /* --radius-base: 99px; this line is a comment and must not count */
  --accent: oklch(0.83 0.135 88); /* #ecc254 */
  --accent-wash: oklch(0.83 0.135 88 / 0.12);
  --focus-ring: 0 0 0 2px var(--bg-1), 0 0 0 4px var(--accent);
  --space-unit: 4px;
  --control-height: 28px; --row-height: 28px; --border-width: 1px;
  --dur-base: 180ms;
}

[data-theme="light"] {
  --accent: oklch(0.51 0.11 75); /* #8a5b00 */
}
"#;

fn crlf(s: &str) -> String {
    s.replace('\n', "\r\n")
}

fn knob(id: &str) -> Knob {
    default_knobs()
        .into_iter()
        .find(|k| k.id.as_str() == id)
        .unwrap_or_else(|| panic!("no default knob {id}"))
}

fn with_value(id: &str, value: f64) -> Knob {
    let mut k = knob(id);
    k.value = value;
    k
}

/// Seeded xorshift64*, enough for a simulated owner.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.unit() * n as f64) as usize % n.max(1)
    }
}

/// The owner picks the shown position closest to the hidden optimum. With probability `flip` they
/// pick a different shown position instead (a tap on the wrong picture).
struct Owner {
    optimum: f64,
    flip: f64,
    rng: Rng,
}

impl Owner {
    fn pick(&mut self, shown: &[f64]) -> f64 {
        let best = shown
            .iter()
            .copied()
            .min_by(|a, b| (a - self.optimum).abs().total_cmp(&(b - self.optimum).abs()))
            .expect("shown is never empty");
        if shown.len() > 1 && self.rng.unit() < self.flip {
            let others: Vec<f64> = shown.iter().copied().filter(|p| *p != best).collect();
            return others[self.rng.below(others.len())];
        }
        best
    }
}

/// Runs the loop the kernel runs: positions, owner pick, answer. Returns the knob and the number of
/// answers it took to first become settled (None if never).
fn run_owner(
    mut k: Knob,
    optimum: f64,
    flip: f64,
    n: usize,
    rounds: usize,
    seed: u64,
) -> (Knob, Option<usize>) {
    let mut ls = LineSearch::new();
    let mut owner = Owner { optimum, flip, rng: Rng::new(seed) };
    let mut first_settled = None;
    for round in 1..=rounds {
        let shown = ls.positions(&k, n);
        let chosen = owner.pick(&shown);
        ls.answer(&mut k, &shown, chosen);
        if first_settled.is_none() && ls.settled(&k) {
            first_settled = Some(round);
        }
    }
    (k, first_settled)
}

fn span(k: &Knob) -> f64 {
    k.max - k.min
}

/// Optimum placed at a fraction of the knob's own range.
fn optimum_at(k: &Knob, fraction: f64) -> f64 {
    k.min + fraction * span(k)
}

// ---------------------------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------------------------

#[test]
fn default_knobs_are_the_21_real_knobs_in_order() {
    let ids: Vec<String> = default_knobs().iter().map(|k| k.id.to_string()).collect();
    assert_eq!(
        ids,
        [
            "radius_base",
            "radius_ratio",
            "radius_control",
            "space_unit",
            "space_ratio",
            "font_size_base",
            "type_ratio",
            "lh_body",
            "lh_heading",
            "tracking_heading",
            "weight_heading",
            "measure",
            "accent_l",
            "accent_c",
            "accent_h",
            "neutral_chroma",
            "surface_step",
            "control_height",
            "border_width",
            "elevation",
            "motion_duration",
        ]
    );
}

#[test]
fn default_knobs_are_internally_consistent() {
    let knobs = default_knobs();
    for k in &knobs {
        let id = k.id.as_str();
        assert!(k.css_var.starts_with("--"), "{id}: css_var {}", k.css_var);
        assert!(!k.label.is_empty(), "{id}: label");
        assert!(k.label.chars().next().is_some_and(char::is_uppercase), "{id}: sentence case label");
        assert!(!k.label.contains(['-', '—', '–']), "{id}: no dashes in UI copy: {}", k.label);
        assert!(k.min < k.max, "{id}: min < max");
        assert!(k.value >= k.min && k.value <= k.max, "{id}: value in range");
        assert_eq!((k.range_lo, k.range_hi), (k.min, k.max), "{id}: plausible range starts as [min, max]");
        assert_eq!(k.answers, 0, "{id}: no answers yet");
        assert!((0.0..=1.0).contains(&k.importance), "{id}: importance in [0, 1]");
        assert_eq!(snap_value(k, k.value), k.value, "{id}: default is on the grid");
        // A single grid point or one pair must already count as settled for a continuous knob.
        if matches!(k.kind, KnobKind::Continuous) {
            assert!(knob_step(k) / span(k) < 0.02, "{id}: step is finer than the 2 percent settle threshold");
        }
    }
    // Every css variable is unique except the three accent pieces that share the --accent line.
    let mut vars: Vec<&str> = knobs
        .iter()
        .filter(|k| !k.id.as_str().starts_with("accent_"))
        .map(|k| k.css_var.as_str())
        .collect();
    vars.sort_unstable();
    let before = vars.len();
    vars.dedup();
    assert_eq!(vars.len(), before, "css variables are unique");
    for id in ["accent_l", "accent_c", "accent_h"] {
        assert_eq!(knob(id).css_var, "--accent");
    }
}

#[test]
fn default_knobs_match_the_design_ranges_and_the_real_token_defaults() {
    let radius = knob("radius_base");
    assert_eq!((radius.min, radius.max, radius.value, radius.unit.as_str()), (0.0, 24.0, 8.0, "px"));
    assert_eq!(radius.css_var, "--radius-base");
    let hue = knob("accent_h");
    assert_eq!((hue.min, hue.max), (0.0, 360.0));
    // The --accent line is oklch(0.83 0.135 88).
    assert_eq!((knob("accent_l").value, knob("accent_c").value, knob("accent_h").value), (0.83, 0.135, 88.0));
    assert_eq!(knob("space_unit").value, 4.0);
    assert_eq!(knob("control_height").value, 28.0);
    assert_eq!(knob("border_width").value, 1.0);
    assert_eq!(knob("motion_duration").unit, "ms");
    assert_eq!(knob("measure").unit, "ch");
    assert_eq!(knob("tracking_heading").unit, "em");
    assert_eq!(knob("elevation").kind, KnobKind::Ordinal { steps: 3 });
    assert_eq!(knob("radius_base").kind, KnobKind::Continuous);
}

#[test]
fn font_family_is_a_categorical_knob_over_its_options() {
    let k = font_family_knob(&["\"Instrument Sans Variable\", sans-serif", "\"Geist\", sans-serif", "\"Figtree\", sans-serif"]);
    assert!(matches!(&k.kind, KnobKind::Categorical { options } if options.len() == 3));
    assert_eq!((k.min, k.max, k.value), (0.0, 2.0, 0.0));
    assert_eq!(grid_values(&k), vec![0.0, 1.0, 2.0]);
}

// ---------------------------------------------------------------------------------------------
// Token file
// ---------------------------------------------------------------------------------------------

#[test]
fn read_tokens_skips_comments_and_var_references() {
    let tf = read_tokens(TOKENS);
    assert_eq!(tf.get("--radius-base"), None, "a declaration inside a comment is not a declaration");
    assert_eq!(tf.get("--accent"), Some("oklch(0.83 0.135 88)"), "first declaration wins, trailing comment is not part of the value");
    assert_eq!(tf.get("--focus-ring"), Some("0 0 0 2px var(--bg-1), 0 0 0 4px var(--accent)"));
    assert_eq!(tf.get("--space-unit"), Some("4px"));
    assert_eq!(tf.get("--row-height"), Some("28px"), "several declarations on one line");
    assert_eq!(tf.declarations().iter().filter(|d| d.name == "--accent").count(), 2, "dark and light");
    assert_eq!(tf.get("color-scheme"), None, "only custom properties are read");
}

#[test]
fn read_tokens_handles_odd_input_without_panicking() {
    for css in ["", "   ", "/* unterminated", ":root { --a: 1px", ":root { --a: ; }", "--a: 1px", "{ { } }", ":root { --a: \"unterminated; }", "é :root { --é: 1px; --b: 2px }"] {
        let _ = read_tokens(css);
    }
    assert_eq!(read_tokens(":root { --a: 1px }").get("--a"), Some("1px"), "last declaration may omit the semicolon");
    assert_eq!(read_tokens("--a: 1px;").get("--a"), Some("1px"), "a declaration at the very start");
    assert_eq!(read_tokens(":root { --a: 1px !important; }").get("--a"), Some("1px"), "!important is not part of the value");
    assert_eq!(read_tokens(":root { --u: url(data:image/png;base64,AAAA); --b: 2px }").get("--b"), Some("2px"), "a semicolon inside parentheses does not end the value");
    assert_eq!(read_tokens(":root { --é: 1px; --b: 2px }").get("--b"), Some("2px"));
}

#[test]
fn read_tokens_gives_knob_values_including_oklch_pieces() {
    let tf = read_tokens(TOKENS);
    assert_eq!(tf.knob_value(&knob("accent_l")), Some(0.83));
    assert_eq!(tf.knob_value(&knob("accent_c")), Some(0.135));
    assert_eq!(tf.knob_value(&knob("accent_h")), Some(88.0));
    assert_eq!(tf.knob_value(&knob("space_unit")), Some(4.0));
    assert_eq!(tf.knob_value(&knob("control_height")), Some(28.0));
    assert_eq!(tf.knob_value(&knob("border_width")), Some(1.0));
    assert_eq!(tf.knob_value(&knob("radius_base")), None, "not declared in this file");

    let mut knobs = default_knobs();
    let applied = tf.apply_to_knobs(&mut knobs);
    assert_eq!(applied, 6, "accent l, c, h, space unit, control height and border width");
    let by_id = |id: &str| knobs.iter().find(|k| k.id.as_str() == id).map(|k| k.value);
    assert_eq!(by_id("radius_base"), Some(8.0), "a knob the file does not declare keeps its default");

    // Units must match: 0.5rem is not 0.5px.
    assert_eq!(read_tokens(":root { --space-unit: 0.25rem; }").knob_value(&knob("space_unit")), None);
}

#[test]
fn read_tokens_reads_percent_and_degree_pieces() {
    let tf = read_tokens(":root { --accent: oklch(83% 0.135 88deg / 0.5); }");
    assert_eq!(tf.knob_value(&knob("accent_l")), Some(0.83));
    assert_eq!(tf.knob_value(&knob("accent_h")), Some(88.0));
}

#[test]
fn write_tokens_with_the_values_it_read_is_the_identity() {
    let tf = read_tokens(TOKENS);
    let present: Vec<Knob> = default_knobs()
        .into_iter()
        .map(|mut k| {
            if let Some(v) = tf.knob_value(&k) {
                k.value = v;
            }
            k
        })
        .filter(|k| tf.knob_value(k).is_some())
        .collect();
    assert_eq!(present.len(), 6);
    assert_eq!(write_tokens(TOKENS, &present), TOKENS);
    assert_eq!(write_tokens(&crlf(TOKENS), &present), crlf(TOKENS));
}

#[test]
fn write_tokens_leaves_numerically_equal_text_alone() {
    let css = ":root { --space-unit: 4.0px; --border-width: 1.00px; }\n";
    let knobs = [with_value("space_unit", 4.0), with_value("border_width", 1.0)];
    assert_eq!(write_tokens(css, &knobs), css, "4.0px already means 4px, so the bytes stay");
}

#[test]
fn write_tokens_changes_only_the_owned_value_bytes() {
    let knobs = [with_value("space_unit", 5.0), with_value("accent_l", 0.7)];
    let out = write_tokens(TOKENS, &knobs);
    let expected = TOKENS
        .replace("--space-unit: 4px;", "--space-unit: 5px;")
        .replacen("--accent: oklch(0.83 0.135 88); /* #ecc254 */", "--accent: oklch(0.7 0.135 88); /* #ecc254 */", 1);
    assert_eq!(out, expected);
    assert!(out.contains("--accent: oklch(0.51 0.11 75); /* #8a5b00 */"), "the light theme accent is a different declaration and stays");
    assert!(out.contains("--accent-wash: oklch(0.83 0.135 88 / 0.12);"));
    assert!(out.contains("/* --radius-base: 99px; this line is a comment and must not count */"));
}

#[test]
fn write_tokens_keeps_crlf_everywhere() {
    let knobs = [with_value("space_unit", 5.0), with_value("accent_h", 120.0), with_value("radius_base", 10.0)];
    let out = write_tokens(&crlf(TOKENS), &knobs);
    assert!(!out.replace("\r\n", "").contains('\n'), "no bare LF was introduced");
    assert!(out.contains("--space-unit: 5px;\r\n"));
    assert!(out.contains("oklch(0.83 0.135 120)"));
    assert!(out.ends_with("}\r\n"));
    let tail = out.rsplit("/* Longhaul").next().unwrap_or_default();
    assert!(tail.contains(":root {\r\n  --radius-base: 10px;\r\n}\r\n"), "appended block uses the file's line endings: {tail:?}");
}

#[test]
fn write_tokens_keeps_comments_and_important_flags() {
    let css = ":root { --space-unit : 4px /* base */ !important; }";
    let out = write_tokens(css, &[with_value("space_unit", 6.0)]);
    assert_eq!(out, ":root { --space-unit : 6px /* base */ !important; }");
}

#[test]
fn write_tokens_appends_a_block_only_for_missing_variables() {
    let css = ":root {\n  --space-unit: 4px;\n}\n";
    let knobs = [with_value("space_unit", 4.0), with_value("radius_base", 10.0), with_value("measure", 62.0)];
    let out = write_tokens(css, &knobs);
    assert!(out.starts_with(css), "everything that was there stays, byte for byte");
    let added = &out[css.len()..];
    assert!(added.starts_with("\n/* "), "one blank line, then a comment: {added:?}");
    assert!(added.contains(":root {\n  --radius-base: 10px;\n  --measure: 62ch;\n}\n"), "{added:?}");
    assert_eq!(read_tokens(&out).get("--radius-base"), Some("10px"));
    assert_eq!(write_tokens(&out, &knobs), out, "writing twice changes nothing");
}

#[test]
fn write_tokens_adds_a_missing_final_newline_and_handles_empty_input() {
    let out = write_tokens(":root { --space-unit: 4px; }", &[with_value("radius_base", 3.0)]);
    assert!(out.starts_with(":root { --space-unit: 4px; }\n\n/* "), "{out:?}");
    let from_nothing = write_tokens("", &[with_value("radius_base", 3.0)]);
    assert!(from_nothing.starts_with("/* "), "no leading blank line in an empty file: {from_nothing:?}");
    assert!(from_nothing.contains("--radius-base: 3px;"));
    assert_eq!(write_tokens("a { color: red; }\n", &[]), "a { color: red; }\n", "no knobs, no change");
}

#[test]
fn write_tokens_builds_a_whole_accent_when_it_is_missing_or_unreadable() {
    let missing = write_tokens(":root { --space-unit: 4px; }\n", &[with_value("accent_l", 0.7)]);
    assert!(missing.contains("--accent: oklch(0.7 0.135 88);"), "{missing}");
    let both = write_tokens("", &[with_value("accent_l", 0.7), with_value("accent_h", 200.0)]);
    assert_eq!(both.matches("--accent:").count(), 1, "three pieces, one declaration");
    assert!(both.contains("--accent: oklch(0.7 0.135 200);"));
    let relative = write_tokens(":root { --accent: oklch(from var(--brand) l c h); }\n", &[with_value("accent_l", 0.6)]);
    assert!(relative.contains("--accent: oklch(0.6 0.135 88);"), "{relative}");
}

#[test]
fn write_tokens_keeps_percent_and_degree_notation() {
    let css = ":root { --accent: oklch(83% 0.135 88deg / 0.5); }\n";
    let out = write_tokens(css, &[with_value("accent_l", 0.7), with_value("accent_h", 120.0)]);
    assert_eq!(out, ":root { --accent: oklch(70% 0.135 120deg / 0.5); }\n");
}

/// The real token file now takes its hue from a variable with a fallback
/// (`oklch(0.83 0.135 var(--accent-hue, 88))`). The fallback number is the hue piece: it is read, and
/// written in place, so the `var(--accent-hue, ...)` reference survives a write.
#[test]
fn write_tokens_reads_and_writes_a_hue_given_as_a_var_fallback() {
    let css = ":root { --accent: oklch(0.83 0.135 var(--accent-hue, 88)); }\n";
    let tf = read_tokens(css);
    assert_eq!(tf.knob_value(&knob("accent_h")), Some(88.0));
    assert_eq!(tf.knob_value(&knob("accent_l")), Some(0.83));
    assert_eq!(write_tokens(css, &[with_value("accent_l", 0.83), with_value("accent_h", 88.0)]), css, "unchanged values change nothing");
    let out = write_tokens(css, &[with_value("accent_l", 0.7), with_value("accent_h", 120.0)]);
    assert_eq!(out, ":root { --accent: oklch(0.7 0.135 var(--accent-hue, 120)); }\n");
    // A hue computed with calc() cannot be read back, so it is not a knob value.
    assert_eq!(read_tokens(":root { --accent: oklch(0.5 0.1 calc(var(--accent-hue, 88) - 13)); }").knob_value(&knob("accent_h")), None);
}

#[test]
fn write_tokens_writes_categorical_options_verbatim() {
    let options = ["\"Instrument Sans Variable\", sans-serif", "\"Geist\", sans-serif"];
    let mut k = font_family_knob(&options);
    k.css_var = "--font-ui".to_string();
    let css = ":root { --font-ui: \"Instrument Sans Variable\", sans-serif; }\n";
    assert_eq!(read_tokens(css).knob_value(&k), Some(0.0));
    k.value = 1.0;
    let out = write_tokens(css, std::slice::from_ref(&k));
    assert_eq!(out, ":root { --font-ui: \"Geist\", sans-serif; }\n");
    assert_eq!(read_tokens(&out).knob_value(&k), Some(1.0));
}

#[test]
fn write_tokens_ignores_values_that_are_not_numbers() {
    let mut k = knob("radius_base");
    k.value = f64::NAN;
    let css = ":root { --radius-base: 8px; }\n";
    assert_eq!(write_tokens(css, &[k]), css);
}

#[test]
fn override_css_is_one_root_rule_with_one_accent() {
    let knobs = [with_value("radius_base", 10.0), with_value("accent_l", 0.7), with_value("accent_h", 200.0), with_value("motion_duration", 120.0)];
    let css = override_css(&knobs);
    assert_eq!(css, ":root{--radius-base:10px;--accent:oklch(0.7 0.135 200);--motion-duration:120ms;}");
    assert_eq!(override_css(&[]), "");
}

#[test]
fn the_real_token_file_round_trips_if_it_is_there() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/lib/ui/tokens.css");
    let Ok(css) = std::fs::read_to_string(&path) else {
        eprintln!("tokens.css not found at {}, skipping", path.display());
        return;
    };
    let tf = read_tokens(&css);
    let mut knobs = default_knobs();
    let applied = tf.apply_to_knobs(&mut knobs);
    assert!(applied >= 3, "the real file declares at least the accent pieces, got {applied}");
    let out = write_tokens(&css, &knobs);
    assert!(out.starts_with(&css), "the real file is preserved byte for byte, knob block appended after it");
    let reread = read_tokens(&out);
    for k in &knobs {
        let v = reread.knob_value(k).unwrap_or_else(|| panic!("{} missing after write", k.css_var));
        assert!((v - k.value).abs() < 1e-9, "{}: {v} vs {}", k.id, k.value);
    }
    assert_eq!(write_tokens(&out, &knobs), out);
}

// ---------------------------------------------------------------------------------------------
// Positions
// ---------------------------------------------------------------------------------------------

fn assert_strictly_ascending(p: &[f64], what: &str) {
    assert!(p.windows(2).all(|w| w[0] < w[1]), "{what}: not strictly ascending: {p:?}");
}

#[test]
fn positions_have_the_right_shape_for_every_default_knob() {
    let ls = LineSearch::new();
    for k in default_knobs() {
        let id = k.id.to_string();
        let grid = grid_values(&k);
        for n in 5..=7usize {
            let p = ls.positions(&k, n);
            let expected = n.min(grid.len());
            assert_eq!(p.len(), expected, "{id} n={n}: {p:?}");
            assert_strictly_ascending(&p, &id);
            assert!(p.iter().all(|v| *v >= k.range_lo - 1e-9 && *v <= k.range_hi + 1e-9), "{id}: within range: {p:?}");
            assert!(p.iter().any(|v| (v - k.value).abs() < 1e-9), "{id} n={n}: includes the current value {}: {p:?}", k.value);
            assert!(p.iter().all(|v| snap_value(&k, *v) == *v), "{id}: snapped: {p:?}");
            assert_eq!(p[0], k.min, "{id}: first position is the low end");
            assert_eq!(p[p.len() - 1], k.max, "{id}: last position is the high end");
            if p.len() == n {
                // Spread: no gap is much bigger or much smaller than an even split.
                let even = span(&k) / (n - 1) as f64;
                let gaps: Vec<f64> = p.windows(2).map(|w| w[1] - w[0]).collect();
                let max_gap = gaps.iter().copied().fold(0.0, f64::max);
                let min_gap = gaps.iter().copied().fold(f64::INFINITY, f64::min);
                assert!(max_gap <= 2.0 * even + 1e-9, "{id}: max gap {max_gap} vs even {even}: {p:?}");
                assert!(min_gap >= even / 4.0 - 1e-9, "{id}: min gap {min_gap} vs even {even}: {p:?}");
            }
        }
    }
}

#[test]
fn positions_use_the_current_plausible_range() {
    let mut k = knob("radius_base");
    k.range_lo = 6.0;
    k.range_hi = 10.0;
    k.value = 8.0;
    let p = LineSearch::new().positions(&k, 7);
    assert_eq!(p.len(), 7);
    assert_eq!((p[0], p[6]), (6.0, 10.0));
    assert!(p.contains(&8.0));
    assert!(p.iter().all(|v| snap_value(&k, *v) == *v));
}

#[test]
fn positions_never_invent_grid_points_when_the_range_is_tiny() {
    let mut k = knob("radius_base");
    (k.range_lo, k.range_hi, k.value) = (8.0, 8.5, 8.25);
    let p = LineSearch::new().positions(&k, 7);
    assert_eq!(p, vec![8.0, 8.25, 8.5], "every allowed value in range, and no more");
    (k.range_lo, k.range_hi, k.value) = (8.1, 8.2, 8.25);
    assert_eq!(LineSearch::new().positions(&k, 5), vec![8.25], "range between two grid points: just the value");
}

#[test]
fn positions_with_a_value_off_the_grid_still_include_it() {
    let mut k = knob("radius_base");
    k.value = 8.1; // a hand edited token file
    let p = LineSearch::new().positions(&k, 7);
    assert!(p.contains(&8.1), "{p:?}");
    assert_eq!(p.len(), 7);
    assert_strictly_ascending(&p, "off grid value");
}

#[test]
fn positions_for_an_ordinal_knob_are_its_levels() {
    let k = knob("elevation");
    let ls = LineSearch::new();
    assert_eq!(ls.positions(&k, 5), vec![0.0, 1.0, 2.0, 3.0]);
    assert_eq!(ls.positions(&k, 7), vec![0.0, 1.0, 2.0, 3.0]);
    let mut narrowed = k.clone();
    (narrowed.range_lo, narrowed.range_hi, narrowed.value) = (1.0, 2.0, 1.0);
    assert_eq!(ls.positions(&narrowed, 5), vec![1.0, 2.0]);
}

#[test]
fn positions_for_a_categorical_knob_are_its_options_and_rotate_when_there_are_many() {
    let few = font_family_knob(&["a", "b", "c", "d"]);
    let ls = LineSearch::new();
    assert_eq!(ls.positions(&few, 7), vec![0.0, 1.0, 2.0, 3.0]);

    let mut many = font_family_knob(&["a", "b", "c", "d", "e", "f", "g", "h", "i"]);
    let mut ls = LineSearch::new();
    let first = ls.positions(&many, 5);
    assert_eq!(first.len(), 5);
    assert!(first.contains(&many.value), "current option is always shown");
    ls.answer(&mut many, &first, first[0]);
    let second = ls.positions(&many, 5);
    let unseen_in_second = second.iter().filter(|p| !first.contains(p)).count();
    assert!(unseen_in_second >= 3, "options that were never shown come first: {first:?} then {second:?}");
}

#[test]
fn positions_tolerates_degenerate_requests() {
    let k = knob("radius_base");
    let ls = LineSearch::new();
    for n in [0usize, 1] {
        let p = ls.positions(&k, n);
        assert!(p.contains(&k.value) && !p.is_empty(), "n={n}: {p:?}");
    }
    let mut flat = k.clone();
    (flat.min, flat.max, flat.range_lo, flat.range_hi, flat.value) = (5.0, 5.0, 5.0, 5.0, 5.0);
    assert_eq!(ls.positions(&flat, 7), vec![5.0]);
    assert!(ls.settled(&flat));
}

// ---------------------------------------------------------------------------------------------
// Answers and narrowing
// ---------------------------------------------------------------------------------------------

#[test]
fn one_answer_narrows_the_range_around_the_choice_but_not_all_the_way() {
    let mut k = knob("radius_base");
    let mut ls = LineSearch::new();
    let shown = ls.positions(&k, 7);
    assert_eq!(shown, vec![0.0, 4.0, 8.0, 12.0, 16.0, 20.0, 24.0]);
    ls.answer(&mut k, &shown, 12.0);
    assert_eq!(k.answers, 1);
    assert!(k.range_lo <= 12.0 && 12.0 <= k.range_hi, "range holds the choice: [{}, {}]", k.range_lo, k.range_hi);
    let ratio = (k.range_hi - k.range_lo) / 24.0;
    assert!(ratio < 0.7, "one answer must narrow: {ratio}");
    assert!(ratio > 0.1, "one answer cannot be trusted that far: {ratio}");
    assert!((k.value - 12.0).abs() <= 2.0, "value follows the choice: {}", k.value);
    assert!(k.range_lo <= k.value && k.value <= k.range_hi);
    assert_eq!(snap_value(&k, k.value), k.value, "value stays on the grid");
    assert_eq!(ls.answers(&k.id).len(), 1);
    let a: &Answer = &ls.answers(&k.id)[0];
    assert_eq!((a.shown.as_slice(), a.chosen), (shown.as_slice(), 12.0));
}

#[test]
fn consistent_answers_narrow_every_time_until_settled() {
    let mut k = knob("radius_base");
    let mut ls = LineSearch::new();
    let mut last_width = f64::INFINITY;
    for round in 1..=8 {
        let shown = ls.positions(&k, 7);
        let chosen = shown.iter().copied().min_by(|a, b| (a - 10.0).abs().total_cmp(&(b - 10.0).abs())).unwrap_or(10.0);
        ls.answer(&mut k, &shown, chosen);
        let width = k.range_hi - k.range_lo;
        assert!(width <= last_width + 1e-9, "round {round}: range grew from {last_width} to {width}");
        last_width = width;
    }
    assert!(ls.settled(&k), "range {}..{}", k.range_lo, k.range_hi);
    assert!((k.value - 10.0).abs() <= 0.5, "value {}", k.value);
    assert_eq!(k.answers, 8);
}

#[test]
fn answer_logical_clock_and_explicit_time() {
    let mut k = knob("radius_base");
    let mut ls = LineSearch::new();
    let shown = ls.positions(&k, 5);
    ls.answer(&mut k, &shown, shown[1]);
    ls.answer(&mut k, &shown, shown[1]);
    let at: Vec<i64> = ls.answers(&k.id).iter().map(|a| a.at).collect();
    assert_eq!(at, vec![0, 1], "answer() stamps a logical clock: the number of answers already recorded");
    ls.answer_at(&mut k, &shown, shown[1], 1_700_000_000_000);
    assert_eq!(ls.answers(&k.id)[2].at, 1_700_000_000_000);
}

#[test]
fn one_wrong_answer_after_consensus_does_not_move_the_range_to_the_wrong_place() {
    let optimum = 8.0;
    let mut k = knob("radius_base");
    let mut ls = LineSearch::new();
    let mut owner = Owner { optimum, flip: 0.0, rng: Rng::new(1) };
    for _ in 0..3 {
        let shown = ls.positions(&k, 7);
        let chosen = owner.pick(&shown);
        ls.answer(&mut k, &shown, chosen);
    }
    assert!(k.range_lo <= optimum && optimum <= k.range_hi, "consensus range holds the optimum: [{}, {}]", k.range_lo, k.range_hi);
    // A slip of the finger: the owner taps the far end.
    let shown = ls.positions(&k, 7);
    let wrong = shown[shown.len() - 1];
    ls.answer(&mut k, &shown, wrong);
    assert!(k.range_lo <= optimum + 1e-9 && optimum <= k.range_hi + 1e-9, "the optimum is still in range after one wrong answer: [{}, {}]", k.range_lo, k.range_hi);
    assert!((k.value - optimum).abs() <= 0.1 * 24.0, "value {} stayed near {optimum}", k.value);
    // Three honest answers recover.
    for _ in 0..3 {
        let shown = ls.positions(&k, 7);
        let chosen = owner.pick(&shown);
        ls.answer(&mut k, &shown, chosen);
    }
    assert!((k.value - optimum).abs() <= 0.04 * 24.0, "recovered value {}", k.value);
    assert!(ls.settled(&k));
}

#[test]
fn a_first_wrong_answer_keeps_the_range_wide_enough_to_recover() {
    let mut k = knob("radius_base");
    let mut ls = LineSearch::new();
    let shown = ls.positions(&k, 7);
    ls.answer(&mut k, &shown, 24.0); // wrong: the optimum is 2
    let mut owner = Owner { optimum: 2.0, flip: 0.0, rng: Rng::new(2) };
    for _ in 0..6 {
        let shown = ls.positions(&k, 7);
        let chosen = owner.pick(&shown);
        ls.answer(&mut k, &shown, chosen);
    }
    assert!((k.value - 2.0).abs() <= 0.06 * 24.0, "value {} after recovery", k.value);
}

#[test]
fn answers_from_a_restored_knob_do_not_widen_its_range() {
    // The kernel folds knobs from the ledger, so after a restart the line search has no history.
    let mut k = knob("radius_base");
    (k.range_lo, k.range_hi, k.value, k.answers) = (7.0, 9.0, 8.0, 5);
    let mut ls = LineSearch::new();
    let shown = ls.positions(&k, 7);
    ls.answer(&mut k, &shown, 8.0);
    assert!(k.range_lo >= 7.0 - 1e-9 && k.range_hi <= 9.0 + 1e-9, "[{}, {}]", k.range_lo, k.range_hi);
    assert_eq!(k.answers, 6);
}

#[test]
fn a_choice_that_was_not_shown_is_still_recorded_sensibly() {
    let mut k = knob("radius_base");
    let mut ls = LineSearch::new();
    ls.answer(&mut k, &[0.0, 12.0, 24.0], 6.0);
    assert!(k.range_lo <= 6.0 && 6.0 <= k.range_hi, "[{}, {}]", k.range_lo, k.range_hi);
    // Fewer than two options carries no information, but it is still an answer.
    let before = (k.range_lo, k.range_hi);
    ls.answer(&mut k, &[8.0], 8.0);
    assert_eq!((k.range_lo, k.range_hi), before);
    assert_eq!(k.answers, 2);
}

#[test]
fn categorical_answers_settle_on_one_option() {
    let mut k = font_family_knob(&["a", "b", "c", "d", "e"]);
    let mut ls = LineSearch::new();
    assert!(!ls.settled(&k));
    let shown = ls.positions(&k, 7);
    ls.answer(&mut k, &shown, 3.0);
    assert_eq!(k.value, 3.0);
    assert!(!ls.settled(&k), "one answer is not enough");
    let shown = ls.positions(&k, 7);
    ls.answer(&mut k, &shown, 3.0);
    assert_eq!(k.value, 3.0);
    assert!(ls.settled(&k), "two agreeing answers settle a pick among five: [{}, {}]", k.range_lo, k.range_hi);
}

#[test]
fn none_of_these_widens_the_range_and_forgets_the_old_narrowing() {
    let mut k = knob("radius_base");
    let mut ls = LineSearch::new();
    for _ in 0..3 {
        let shown = ls.positions(&k, 7);
        let chosen = shown.iter().copied().min_by(|a, b| (a - 8.0).abs().total_cmp(&(b - 8.0).abs())).unwrap_or(8.0);
        ls.answer(&mut k, &shown, chosen);
    }
    let narrow = k.range_hi - k.range_lo;
    ls.widen(&mut k);
    let wide = k.range_hi - k.range_lo;
    assert!(wide > narrow * 1.5 || wide >= 24.0, "widened from {narrow} to {wide}");
    assert!(k.range_lo >= k.min && k.range_hi <= k.max);
    assert!(k.range_lo <= k.value && k.value <= k.range_hi);
    // New answers start from the widened range and do not collapse back to the old one at once.
    let shown = ls.positions(&k, 7);
    ls.answer(&mut k, &shown, shown[shown.len() - 1]);
    assert!(k.range_hi - k.range_lo > narrow, "one answer after widening must not undo it");
}

#[test]
fn the_line_search_state_survives_a_json_round_trip() {
    let mut k = knob("radius_base");
    let mut ls = LineSearch::new();
    for chosen in [12.0, 8.0, 8.0] {
        let shown = ls.positions(&k, 5);
        let chosen = shown.iter().copied().min_by(|a, b| (a - chosen).abs().total_cmp(&(b - chosen).abs())).unwrap_or(chosen);
        ls.answer(&mut k, &shown, chosen);
    }
    let json = serde_json::to_string(&ls).expect("serializes");
    let back: LineSearch = serde_json::from_str(&json).expect("deserializes");
    assert_eq!(back.answers(&k.id), ls.answers(&k.id));
    let mut k1 = k.clone();
    let mut k2 = k.clone();
    let mut ls1 = ls;
    let mut back = back;
    let shown = ls1.positions(&k1, 5);
    ls1.answer(&mut k1, &shown, shown[2]);
    back.answer(&mut k2, &shown, shown[2]);
    assert_eq!(k1, k2, "same state, same next answer");
}

// ---------------------------------------------------------------------------------------------
// next_query, settled, proposed_rule
// ---------------------------------------------------------------------------------------------

fn narrowed(id: &str, ratio: f64, importance: f64, answers: u32) -> Knob {
    let mut k = knob(id);
    let half = span(&k) * ratio / 2.0;
    let mid = (k.min + k.max) / 2.0;
    k.range_lo = mid - half;
    k.range_hi = mid + half;
    k.value = snap_value(&k, mid);
    k.importance = importance;
    k.answers = answers;
    k
}

#[test]
fn next_query_picks_the_widest_remaining_range_weighted_by_importance() {
    let knobs = vec![
        narrowed("radius_base", 0.5, 1.0, 2),   // score 0.50
        narrowed("space_unit", 1.0, 0.4, 0),    // score 0.40
        narrowed("measure", 0.8, 0.5, 1),       // score 0.40
        narrowed("lh_body", 0.01, 1.0, 9),      // settled
    ];
    let ls = LineSearch::new();
    let q = ls.next_query(&knobs).expect("something to ask");
    assert_eq!(q.knob.as_str(), "radius_base");
    let target = &knobs[0];
    assert_eq!(q.positions, ls.positions(target, q.positions.len()));
    assert!((5..=7).contains(&q.positions.len()), "{:?}", q.positions);
    assert!(q.positions.iter().any(|p| (p - target.value).abs() < 1e-9));
    assert!(q.priority > 0.0);
}

#[test]
fn next_query_breaks_ties_by_fewest_answers() {
    let knobs = vec![
        narrowed("radius_base", 0.6, 0.5, 3),
        narrowed("space_unit", 0.6, 0.5, 1),
        narrowed("measure", 0.6, 0.5, 2),
    ];
    let q = LineSearch::new().next_query(&knobs).expect("a query");
    assert_eq!(q.knob.as_str(), "space_unit");
    // A full tie on answers keeps the registry order.
    let tied = vec![narrowed("measure", 0.6, 0.5, 1), narrowed("radius_base", 0.6, 0.5, 1)];
    assert_eq!(LineSearch::new().next_query(&tied).expect("a query").knob.as_str(), "measure");
}

#[test]
fn next_query_is_none_when_every_knob_is_settled() {
    let ls = LineSearch::new();
    let settled: Vec<Knob> = ["radius_base", "space_unit", "measure"].iter().map(|id| narrowed(id, 0.019, 0.9, 6)).collect();
    assert!(settled.iter().all(|k| ls.settled(k)));
    assert_eq!(ls.next_query(&settled), None);
    assert_eq!(ls.next_query(&[]), None);
    // The default knobs are all open.
    assert!(ls.next_query(&default_knobs()).is_some());
}

#[test]
fn an_importance_of_zero_is_asked_last_not_never() {
    let mut a = narrowed("radius_base", 0.9, 0.0, 0);
    a.importance = 0.0;
    let b = narrowed("space_unit", 0.1, 0.2, 0);
    let ls = LineSearch::new();
    assert_eq!(ls.next_query(&[a.clone(), b.clone()]).expect("query").knob.as_str(), "space_unit");
    assert_eq!(ls.next_query(&[a]).expect("a lone zero importance knob is still asked").knob.as_str(), "radius_base");
}

#[test]
fn settled_means_narrower_than_two_percent_of_the_full_range() {
    let ls = LineSearch::new();
    assert!(!ls.settled(&knob("radius_base")));
    assert!(ls.settled(&narrowed("radius_base", 0.0199, 0.5, 0)));
    assert!(!ls.settled(&narrowed("radius_base", 0.0201, 0.5, 0)));
    let mut level = knob("elevation");
    (level.range_lo, level.range_hi) = (2.0, 2.0);
    assert!(ls.settled(&level), "a single level is settled");
    (level.range_lo, level.range_hi) = (1.0, 2.0);
    assert!(!ls.settled(&level), "two levels are a real question");
}

/// Feeds `chosen` values through the real `answer` path, always showing the fresh positions and
/// picking the one closest to the wanted value.
fn feed(ls: &mut LineSearch, k: &mut Knob, wanted: &[f64]) {
    for w in wanted {
        let shown = ls.positions(k, 7);
        let chosen = shown.iter().copied().min_by(|a, b| (a - w).abs().total_cmp(&(b - w).abs())).unwrap_or(*w);
        ls.answer(k, &shown, chosen);
    }
}

#[test]
fn a_rule_is_proposed_only_after_six_stable_answers() {
    let mut k = knob("radius_base");
    let mut ls = LineSearch::new();
    feed(&mut ls, &mut k, &[8.0; 5]);
    assert_eq!(ls.proposed_rule(&k), None, "five answers are not enough");
    feed(&mut ls, &mut k, &[8.0]);
    let before = k.clone();
    let rule = ls.proposed_rule(&k).expect("six consistent answers");
    assert_eq!(k, before, "proposing never changes the knob");
    assert_eq!(rule.knob.as_str(), "radius_base");
    assert_eq!(rule.css_var, "--radius-base");
    assert!(rule.lo <= 8.0 && 8.0 <= rule.hi, "[{}, {}]", rule.lo, rule.hi);
    assert_eq!((rule.lo, rule.hi), (k.range_lo, k.range_hi));
    assert_eq!(rule.answers, 6);
    assert!(rule.summary.contains("8"), "{}", rule.summary);
    assert!(!rule.summary.contains(['—', '–']), "no dashes in UI copy: {}", rule.summary);
}

#[test]
fn no_rule_when_the_owner_keeps_changing_their_mind() {
    // The same seven pictures every time, and the owner alternates between the two ends.
    let mut k = knob("radius_base");
    let mut ls = LineSearch::new();
    let shown = ls.positions(&k, 7);
    for round in 0..8 {
        let chosen = if round % 2 == 0 { shown[0] } else { shown[6] };
        ls.answer(&mut k, &shown, chosen);
    }
    assert_eq!(k.answers, 8);
    assert!(!ls.settled(&k), "[{}, {}]", k.range_lo, k.range_hi);
    assert_eq!(ls.proposed_rule(&k), None, "[{}, {}] is not a stable range", k.range_lo, k.range_hi);
}

#[test]
fn no_rule_when_the_last_four_choices_fall_outside_the_final_range() {
    // Built by hand: the range says 8 but the owner's last four picks were elsewhere.
    let mut k = knob("radius_base");
    let mut ls = LineSearch::new();
    feed(&mut ls, &mut k, &[8.0; 6]);
    (k.range_lo, k.range_hi, k.value) = (20.0, 21.0, 20.5);
    assert_eq!(ls.proposed_rule(&k), None);
}

#[test]
fn no_rule_without_history_even_if_the_knob_says_it_was_answered() {
    let mut k = knob("radius_base");
    (k.range_lo, k.range_hi, k.value, k.answers) = (7.5, 8.5, 8.0, 12);
    assert_eq!(LineSearch::new().proposed_rule(&k), None);
}

// ---------------------------------------------------------------------------------------------
// The simulated owner
// ---------------------------------------------------------------------------------------------

const FRACTIONS: [f64; 8] = [0.0, 0.05, 0.2, 0.37, 0.5, 0.71, 0.93, 1.0];

#[test]
fn a_clean_owner_settles_every_default_knob_within_eight_answers() {
    for k in default_knobs() {
        for n in [5usize, 6, 7] {
            for (i, f) in FRACTIONS.iter().enumerate() {
                let optimum = optimum_at(&k, *f);
                let (end, first) = run_owner(k.clone(), optimum, 0.0, n, 8, i as u64);
                let id = k.id.as_str();
                assert!(
                    first.is_some_and(|r| r <= 8),
                    "{id} n={n} optimum {optimum}: never settled in 8 answers, range [{}, {}]",
                    end.range_lo, end.range_hi
                );
                // Settled means within the knob's own resolution of the optimum, at worst 3 percent of the range.
                let tolerance = (0.03 * span(&k)).max(knob_step(&k));
                assert!(
                    (end.value - optimum).abs() <= tolerance,
                    "{id} n={n} optimum {optimum}: value {} is off by more than {tolerance}",
                    end.value
                );
                assert!(end.range_lo <= end.value && end.value <= end.range_hi);
            }
        }
    }
}

#[test]
fn a_clean_owner_settles_a_categorical_knob_quickly() {
    for target in 0..6usize {
        let k = font_family_knob(&["a", "b", "c", "d", "e", "f"]);
        let (end, first) = run_owner(k, target as f64, 0.0, 7, 8, target as u64);
        assert!(first.is_some_and(|r| r <= 3), "target {target}: settled after {first:?}");
        assert_eq!(end.value, target as f64);
    }
}

/// Counts runs out of `seeds` that settle within `rounds` answers near the optimum.
fn noisy_successes(ids: &[&str], flip: f64, n: usize, rounds: usize, seeds: u64) -> (usize, usize, Vec<String>) {
    let mut good = 0;
    let mut total = 0;
    let mut failures = Vec::new();
    for id in ids {
        let k = knob(id);
        for (fi, f) in [0.1, 0.37, 0.5, 0.8].iter().enumerate() {
            for seed in 0..seeds {
                let optimum = optimum_at(&k, *f);
                let (end, first) = run_owner(k.clone(), optimum, flip, n, rounds, seed * 7 + fi as u64);
                total += 1;
                let tolerance = (0.05 * span(&k)).max(knob_step(&k));
                let near = (end.value - optimum).abs() <= tolerance;
                if first.is_some_and(|r| r <= rounds) && ls_settled(&end) && near {
                    good += 1;
                } else {
                    failures.push(format!("{id} f={f} seed={seed}: value {} range [{}, {}] first={first:?}", end.value, end.range_lo, end.range_hi));
                }
            }
        }
    }
    (good, total, failures)
}

fn ls_settled(k: &Knob) -> bool {
    LineSearch::new().settled(k)
}

#[test]
fn an_owner_who_flips_one_answer_in_five_converges_within_twelve_answers() {
    let ids = ["radius_base", "space_unit", "accent_h", "font_size_base", "weight_heading", "motion_duration"];
    for n in [5usize, 7] {
        let (good, total, failures) = noisy_successes(&ids, 0.2, n, 12, 25);
        eprintln!("noisy owner, 20 percent flips, n={n}: {good} of {total} runs settled near the optimum within 12 answers");
        // With a flip rate of 20 percent a few unlucky streaks are expected; the engine must still
        // land in the right place nearly always.
        assert!(
            good as f64 >= 0.95 * total as f64,
            "n={n}: {good} of {total} runs converged in 12 answers. First failures: {:#?}",
            &failures[..failures.len().min(8)]
        );
    }
}

#[test]
fn a_flip_after_settling_keeps_the_knob_settled_and_close() {
    let k = knob("radius_base");
    let mut ls = LineSearch::new();
    let mut k2 = k.clone();
    let mut owner = Owner { optimum: 10.0, flip: 0.0, rng: Rng::new(5) };
    for _ in 0..6 {
        let shown = ls.positions(&k2, 7);
        let chosen = owner.pick(&shown);
        ls.answer(&mut k2, &shown, chosen);
    }
    assert!(ls.settled(&k2));
    let shown = ls.positions(&k2, 7);
    let wrong = shown[0];
    ls.answer(&mut k2, &shown, wrong);
    assert!((k2.value - 10.0).abs() <= 0.04 * 24.0, "value {}", k2.value);
}

#[test]
fn the_simulation_is_deterministic() {
    let k = knob("accent_h");
    let a = run_owner(k.clone(), 200.0, 0.2, 7, 12, 99);
    let b = run_owner(k, 200.0, 0.2, 7, 12, 99);
    assert_eq!(a, b);
}

// ---------------------------------------------------------------------------------------------
// Types only: owner answers are the only thing that moves a knob
// ---------------------------------------------------------------------------------------------

#[test]
fn only_owner_answers_can_change_a_knob() {
    // `answer` takes numbers the owner chose and nothing else: there is no way to hand it a panel
    // verdict. Pinning the signature here makes a change of it a compile error in this test.
    let _answer: fn(&mut LineSearch, &mut Knob, &[f64], f64) = LineSearch::answer;
    let _id: KnobId = KnobId::new("x");
}
