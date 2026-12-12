//! P5.2: mutation pairs, judge calibration, copy lint, stylometric bands and review cards.
//!
//! The panel's verdicts are input to calibration only. Nothing in this file lets a verdict reach a
//! knob, and one test pins the signatures that make that true.

use longhaul_core::{CardId, CardKind, Knob, KnobId, KnobKind, ReviewCard};
use longhaul_taste::{
    copy_card, default_knobs, font_family_knob, line_search_card, mutation_pairs, rank_cards,
    slop_lint, stylometry, within_bands, Calibration, CopyAttrs, CopyVariant, LintRule,
    MutationPair, PanelVerdict, Person, Side, StyleMetric, TextCase, VOTE_CUTOFF,
};

fn knobs() -> Vec<Knob> {
    default_knobs()
}

fn id(s: &str) -> KnobId {
    KnobId::new(s)
}

fn value_of(values: &[longhaul_taste::KnobValue], knob: &str) -> f64 {
    values.iter().find(|v| v.id.as_str() == knob).map(|v| v.value).unwrap_or(f64::NAN)
}

// ---------------------------------------------------------------------------------------------
// Mutation pairs
// ---------------------------------------------------------------------------------------------

#[test]
fn one_pair_per_step_size_moving_only_the_named_knob_up() {
    let knobs = knobs();
    let pairs = mutation_pairs(&knobs, &id("radius_base"), &[0.1, 0.2, 0.4]);
    assert_eq!(pairs.len(), 3);
    for (pair, step) in pairs.iter().zip([0.1, 0.2, 0.4]) {
        assert_eq!(pair.knob.as_str(), "radius_base");
        assert!((pair.step - step).abs() < 1e-12, "step {}", pair.step);
        assert_eq!(pair.expected_winner, Side::Incumbent, "the incumbent is the one the owner accepted");
        assert_eq!(pair.incumbent.len(), knobs.len());
        assert_eq!(pair.mutated.len(), knobs.len());
        for (a, k) in pair.incumbent.iter().zip(&knobs) {
            assert_eq!((a.id.as_str(), a.value), (k.id.as_str(), k.value), "incumbent is the current knob vector");
        }
        let expected = 8.0 + step * 24.0;
        assert!((value_of(&pair.mutated, "radius_base") - expected).abs() < 1e-9, "radius moved by {step} of its 24 px range");
        for (a, m) in pair.incumbent.iter().zip(&pair.mutated) {
            assert_eq!(a.id, m.id, "same order");
            if a.id.as_str() != "radius_base" {
                assert_eq!(a.value, m.value, "{} must not move", a.id);
            }
        }
    }
}

#[test]
fn the_pair_moves_down_when_up_would_leave_the_range() {
    let mut knobs = knobs();
    if let Some(k) = knobs.iter_mut().find(|k| k.id.as_str() == "radius_base") {
        k.value = 22.0;
    }
    let pairs = mutation_pairs(&knobs, &id("radius_base"), &[0.2]);
    assert_eq!(pairs.len(), 1);
    assert!((value_of(&pairs[0].mutated, "radius_base") - (22.0 - 4.8)).abs() < 1e-9);
}

#[test]
fn a_step_that_fits_neither_way_is_skipped_not_clamped() {
    let mut knobs = knobs();
    if let Some(k) = knobs.iter_mut().find(|k| k.id.as_str() == "radius_base") {
        k.value = 12.0;
    }
    // 60 percent of 24 px is 14.4 px: 12 + 14.4 and 12 - 14.4 both leave [0, 24].
    let pairs = mutation_pairs(&knobs, &id("radius_base"), &[0.6, 0.4]);
    assert_eq!(pairs.len(), 1, "a clamped step would be a smaller step than the one on the curve");
    assert!((pairs[0].step - 0.4).abs() < 1e-12);
}

#[test]
fn bad_input_gives_no_pairs() {
    let knobs = knobs();
    assert!(mutation_pairs(&knobs, &id("no_such_knob"), &[0.1]).is_empty());
    assert!(mutation_pairs(&knobs, &id("radius_base"), &[]).is_empty());
    assert!(mutation_pairs(&knobs, &id("radius_base"), &[0.0, -0.2, f64::NAN, f64::INFINITY]).is_empty());
    assert!(mutation_pairs(&[], &id("radius_base"), &[0.1]).is_empty());
}

#[test]
fn ordinal_and_categorical_knobs_move_whole_levels_and_report_the_real_step() {
    let knobs = knobs();
    let pairs = mutation_pairs(&knobs, &id("elevation"), &[0.1, 0.7]);
    // elevation is 1 of 0..3 (three levels apart), 10 percent rounds up to one level (a third of the range).
    assert_eq!(pairs.len(), 2);
    assert!((pairs[0].step - 1.0 / 3.0).abs() < 1e-9, "step is the fraction really applied: {}", pairs[0].step);
    assert_eq!(value_of(&pairs[0].mutated, "elevation"), 2.0);
    assert_eq!(value_of(&pairs[1].mutated, "elevation"), 3.0, "70 percent of 3 levels is 2 levels");
    assert!((pairs[1].step - 2.0 / 3.0).abs() < 1e-9);

    let mut with_font = knobs.clone();
    with_font.push(font_family_knob(&["a", "b", "c", "d", "e", "f"]));
    let pairs = mutation_pairs(&with_font, &id("font_family"), &[0.4]);
    assert_eq!(pairs.len(), 1);
    assert_eq!(value_of(&pairs[0].mutated, "font_family"), 2.0, "40 percent of 5 steps is 2 options away");
}

#[test]
fn every_default_knob_has_pairs_at_the_three_standard_steps_from_its_default() {
    let knobs = knobs();
    for k in &knobs {
        let pairs = mutation_pairs(&knobs, &k.id, &[0.1, 0.2, 0.4]);
        assert!(!pairs.is_empty(), "{}", k.id);
        for p in &pairs {
            assert_ne!(value_of(&p.mutated, k.id.as_str()), value_of(&p.incumbent, k.id.as_str()), "{}: a mutation must change something", k.id);
            let v = value_of(&p.mutated, k.id.as_str());
            assert!(v >= k.min - 1e-9 && v <= k.max + 1e-9, "{}: mutated value {v} is inside the knob range", k.id);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Calibration
// ---------------------------------------------------------------------------------------------

fn pair_at(knob: &str, step: f64) -> MutationPair {
    mutation_pairs(&knobs(), &id(knob), &[step]).into_iter().next().expect("pair")
}

fn record_n(cal: &mut Calibration, pair: &MutationPair, right: usize, wrong: usize, ties: usize) {
    for _ in 0..right {
        cal.record(pair, PanelVerdict::Incumbent);
    }
    for _ in 0..wrong {
        cal.record(pair, PanelVerdict::Mutated);
    }
    for _ in 0..ties {
        cal.record(pair, PanelVerdict::Tie);
    }
}

#[test]
fn accuracy_is_the_share_of_pairs_where_the_panel_picked_the_incumbent() {
    let mut cal = Calibration::new();
    let pair = pair_at("radius_base", 0.1);
    record_n(&mut cal, &pair, 7, 3, 0);
    assert!((cal.accuracy_at(&id("radius_base"), 0.1) - 0.7).abs() < 1e-12);
    assert_eq!(cal.samples_at(&id("radius_base"), 0.1), 10);
}

#[test]
fn votes_count_only_where_accuracy_reaches_the_cutoff() {
    assert_eq!(VOTE_CUTOFF, 0.65);
    let mut cal = Calibration::new();
    let small = pair_at("radius_base", 0.1);
    let large = pair_at("radius_base", 0.4);
    record_n(&mut cal, &small, 12, 8, 0); // 0.60
    record_n(&mut cal, &large, 19, 1, 0); // 0.95
    assert!(!cal.vote_counts(&id("radius_base"), 0.1), "a judge at 60 percent is blind at this step");
    assert!(cal.vote_counts(&id("radius_base"), 0.4));
    // Exactly at the cutoff counts: 13 of 20.
    let mut edge = Calibration::new();
    record_n(&mut edge, &small, 13, 7, 0);
    assert!(edge.vote_counts(&id("radius_base"), 0.1), "0.65 exactly is enough");
    let mut under = Calibration::new();
    record_n(&mut under, &small, 12, 8, 0);
    assert!(!under.vote_counts(&id("radius_base"), 0.1));
}

#[test]
fn a_panel_that_splits_counts_as_wrong_not_as_half_right() {
    let mut cal = Calibration::new();
    let pair = pair_at("radius_base", 0.1);
    record_n(&mut cal, &pair, 3, 0, 7);
    assert!((cal.accuracy_at(&id("radius_base"), 0.1) - 0.3).abs() < 1e-12);
    assert!(!cal.vote_counts(&id("radius_base"), 0.1));
}

#[test]
fn each_knob_has_its_own_curve() {
    let mut cal = Calibration::new();
    record_n(&mut cal, &pair_at("radius_base", 0.2), 10, 0, 0);
    assert_eq!(cal.accuracy_at(&id("space_unit"), 0.2), 0.0);
    assert!(!cal.vote_counts(&id("space_unit"), 0.2));
    assert_eq!(cal.samples_at(&id("space_unit"), 0.2), 0);
}

#[test]
fn nothing_measured_means_blind() {
    let cal = Calibration::new();
    assert_eq!(cal.accuracy_at(&id("radius_base"), 0.2), 0.0);
    assert!(!cal.vote_counts(&id("radius_base"), 0.2), "no measurement, only the owner decides");
}

#[test]
fn a_step_between_two_measured_steps_is_interpolated_and_below_the_smallest_is_cautious() {
    let mut cal = Calibration::new();
    record_n(&mut cal, &pair_at("radius_base", 0.1), 10, 10, 0); // 0.5
    record_n(&mut cal, &pair_at("radius_base", 0.4), 18, 2, 0); // 0.9
    let k = id("radius_base");
    assert!((cal.accuracy_at(&k, 0.25) - 0.7).abs() < 1e-9, "linear between 0.1 and 0.4: {}", cal.accuracy_at(&k, 0.25));
    assert!(cal.vote_counts(&k, 0.25));
    assert!((cal.accuracy_at(&k, 0.05) - 0.25).abs() < 1e-9, "half the smallest measured step, half its accuracy");
    assert!(!cal.vote_counts(&k, 0.05));
    assert!((cal.accuracy_at(&k, 0.8) - 0.9).abs() < 1e-9, "past the largest measured step: its accuracy");
}

#[test]
fn the_curve_lists_measured_steps_in_order() {
    let mut cal = Calibration::new();
    record_n(&mut cal, &pair_at("radius_base", 0.4), 4, 0, 0);
    record_n(&mut cal, &pair_at("radius_base", 0.1), 1, 3, 0);
    record_n(&mut cal, &pair_at("radius_base", 0.2), 2, 2, 0);
    let curve = cal.curve(&id("radius_base"));
    let steps: Vec<f64> = curve.iter().map(|p| p.step).collect();
    assert_eq!(steps, vec![0.1, 0.2, 0.4]);
    let acc: Vec<f64> = curve.iter().map(|p| p.accuracy).collect();
    assert_eq!(acc, vec![0.25, 0.5, 1.0]);
    assert_eq!(curve.iter().map(|p| p.samples).collect::<Vec<_>>(), vec![4, 4, 4]);
    assert!(cal.curve(&id("space_unit")).is_empty());
}

#[test]
fn calibration_state_survives_a_json_round_trip() {
    let mut cal = Calibration::new();
    record_n(&mut cal, &pair_at("radius_base", 0.2), 6, 2, 1);
    let json = serde_json::to_string(&cal).expect("serializes");
    let back: Calibration = serde_json::from_str(&json).expect("deserializes");
    assert_eq!(back.accuracy_at(&id("radius_base"), 0.2), cal.accuracy_at(&id("radius_base"), 0.2));
    assert_eq!(back.samples_at(&id("radius_base"), 0.2), 9);
}

#[test]
fn a_panel_verdict_has_no_way_to_reach_a_knob() {
    // The only inputs of `record` are a pair (values by copy) and a verdict. There is no knob, no
    // line search and no mutable reference anywhere in the signature.
    let _record: fn(&mut Calibration, &MutationPair, PanelVerdict) = Calibration::record;
    // And the other direction: the line search takes owner picks as plain numbers.
    let _answer: fn(&mut longhaul_taste::LineSearch, &mut Knob, &[f64], f64) = longhaul_taste::LineSearch::answer;
    // Recording a thousand verdicts leaves a knob vector untouched.
    let knobs = knobs();
    let before = knobs.clone();
    let mut cal = Calibration::new();
    let pair = pair_at("radius_base", 0.1);
    record_n(&mut cal, &pair, 500, 400, 100);
    assert_eq!(knobs, before);
}

// ---------------------------------------------------------------------------------------------
// Copy attributes
// ---------------------------------------------------------------------------------------------

#[test]
fn copy_attributes_are_read_from_the_text() {
    let a = CopyAttrs::of("Save your changes");
    assert!(a.imperative_first);
    assert_eq!(a.person, Person::You);
    assert!(!a.exclamation);
    assert_eq!(a.case, TextCase::Sentence);
    assert_eq!(a.length, "Save your changes".chars().count());
    assert!(!a.specificity, "no number");
    assert_eq!((a.hedging, a.jargon), (0, 0));

    let b = CopyAttrs::of("We'll get back to you in 2 days!");
    assert_eq!(b.person, Person::We, "first person plural leads");
    assert!(b.exclamation);
    assert!(b.specificity, "a number is specific");
    assert!(!b.imperative_first);
    assert!(b.formality <= a.formality, "an exclamation with a contraction is not more formal");

    assert_eq!(CopyAttrs::of("Save Your Changes").case, TextCase::Title);
    assert_eq!(CopyAttrs::of("SAVE YOUR CHANGES").case, TextCase::Upper);
    assert_eq!(CopyAttrs::of("save your changes").case, TextCase::Lower);
    assert_eq!(CopyAttrs::of("Nothing to review").person, Person::None);
    assert!(CopyAttrs::of("This might possibly work, perhaps.").hedging >= 3);
    assert!(CopyAttrs::of("Leverage the synergy to utilize your bandwidth").jargon >= 3);
}

#[test]
fn a_variant_can_be_built_by_hand_with_neutral_attributes() {
    let attrs = CopyAttrs::default();
    assert_eq!((attrs.length, attrs.person, attrs.case, attrs.formality), (0, Person::None, TextCase::Sentence, 3));
    let by_hand = CopyVariant { text: "Save".to_string(), attrs };
    let card = copy_card("k", &[by_hand, CopyVariant::new("Store")]);
    assert_eq!(card.options.len(), 2);
}

#[test]
fn reading_grade_rises_with_harder_text() {
    let easy = CopyAttrs::of("Save your file. It is safe.");
    let hard = CopyAttrs::of("Notwithstanding unprecedented organizational complexity, the administrator authenticates infrastructure configurations.");
    assert!(easy.reading_grade < hard.reading_grade, "{} vs {}", easy.reading_grade, hard.reading_grade);
    assert!(easy.reading_grade >= 0.0 && hard.reading_grade <= 18.0);
    assert_eq!(CopyAttrs::of("").reading_grade, 0.0);
    assert!(CopyAttrs::of("Please review the documentation").formality > CopyAttrs::of("hey, wanna look?!").formality);
}

// ---------------------------------------------------------------------------------------------
// Slop lint
// ---------------------------------------------------------------------------------------------

fn rules(text: &str) -> Vec<LintRule> {
    slop_lint(text).into_iter().map(|h| h.rule).collect()
}

#[test]
fn stock_phrases_are_found_whatever_the_case() {
    for text in [
        "Delve into the details",
        "delving deeper",
        "Unleash your team's potential",
        "A seamless experience",
        "Works seamlessly with your tools",
        "Elevate your workflow",
        "In today's fast-paced world, speed matters",
        "In today\u{2019}s fast paced world, speed matters",
        "It is a game-changer",
        "Meet the game changer",
        "A robust solution for teams",
        "Cutting-edge tools",
        "cutting edge tools",
        "Revolutionize how you work",
        "We revolutionise reviews",
        "Unlock the power of your data",
        "Take it to the next level",
    ] {
        assert!(rules(text).contains(&LintRule::SlopPhrase), "should flag: {text}");
    }
}

#[test]
fn hits_point_at_the_matched_text() {
    let text = "Start now. It's a Game-Changer, and it will DELVE deep.";
    let hits = slop_lint(text);
    assert_eq!(hits.len(), 2, "{hits:#?}");
    for h in &hits {
        assert_eq!(&text[h.start..h.end], h.matched, "offsets are byte offsets of the match");
        assert!(!h.message.is_empty());
        assert!(!h.message.contains(['—', '–']), "no dashes in UI copy: {}", h.message);
    }
    assert!(hits.windows(2).all(|w| w[0].start <= w[1].start), "sorted by position");
    assert_eq!(hits[0].matched, "Game-Changer");
}

#[test]
fn em_dashes_are_flagged_only_when_overused() {
    assert!(rules("This works — mostly").is_empty(), "one is not overuse");
    let text = "Fast — really fast — and simple";
    let hits = slop_lint(text);
    assert_eq!(hits.iter().filter(|h| h.rule == LintRule::EmDashOveruse).count(), 2, "every dash in the pile is marked");
    assert!(hits.iter().all(|h| &text[h.start..h.end] == "—"));
}

#[test]
fn stacked_adjectives_triple_lists_and_not_just_but_are_found() {
    assert!(rules("A sleek modern intuitive dashboard").contains(&LintRule::StackedAdjectives));
    assert!(rules("Fast, simple, and secure.").contains(&LintRule::TripleList));
    assert!(rules("Speed, simplicity and security for everyone.").contains(&LintRule::TripleList));
    assert!(rules("It's not just a tool, it's a movement.").contains(&LintRule::NotJustBut));
    assert!(rules("Not only fast but also reliable.").contains(&LintRule::NotJustBut));
    assert!(rules("It isn't just a dashboard; it's your command center.").contains(&LintRule::NotJustBut));
    // The list is one finding, not a list and a stack on top of each other.
    let both = rules("We keep it fast, reliable, and secure.");
    assert_eq!(both.iter().filter(|r| **r == LintRule::TripleList).count(), 1);
    assert!(!both.contains(&LintRule::StackedAdjectives), "{both:?}");
}

#[test]
fn a_pile_of_hedges_in_one_sentence_is_found() {
    assert!(rules("This might possibly help, and perhaps it could be somewhat faster.").contains(&LintRule::HedgePile));
    assert!(rules("It seems like it kind of works, probably.").contains(&LintRule::HedgePile));
}

#[test]
fn plain_good_copy_passes() {
    for text in [
        "Save your changes",
        "Open settings",
        "Pick the option you like best.",
        "Your run paused because the quota is used up. It starts again at 3:40 pm.",
        "Files, folders, and links",
        "Open, save, and close",
        "Red, green, and blue",
        "Light, dark, or match your system",
        "We could not save your file. Check your connection and try again.",
        "This might take a minute.",
        "We'll probably email you when it is done. It might be tomorrow.",
        "Delete 3 files? You can restore them from the trash for 30 days.",
        "Run the check again",
        "Review queue",
        "Nothing to review yet. New cards show up here when a run needs you.",
        "A simple, clear message",
        "The build is fast.",
        "Welcome back. Your last run finished with 2 problems.",
        "Press Ctrl+K to open the command palette",
        "Quota resets in 2 hours",
        "Not now",
        "It is not ready yet, but it will be by Friday.",
        "You can undo this. Nothing is lost.",
        "Dark mode, light mode and a high contrast mode",
    ] {
        let hits = slop_lint(text);
        assert!(hits.is_empty(), "false positive on {text:?}: {hits:#?}");
    }
    assert!(slop_lint("").is_empty());
}

#[test]
fn lint_works_on_long_and_non_ascii_text() {
    let long = "Plain sentence. ".repeat(2000);
    assert!(slop_lint(&long).is_empty());
    let text = "Caf\u{e9} \u{2014} voil\u{e0} \u{2014} seamless";
    let hits = slop_lint(text);
    assert!(hits.iter().all(|h| text.is_char_boundary(h.start) && text.is_char_boundary(h.end)));
    assert!(hits.iter().any(|h| h.rule == LintRule::SlopPhrase));
    assert_eq!(hits.iter().filter(|h| h.rule == LintRule::EmDashOveruse).count(), 2);
}

// ---------------------------------------------------------------------------------------------
// Stylometry
// ---------------------------------------------------------------------------------------------

const VOICE_1: &str = "I don't like long setup screens. You pick a folder, and we're done. It's quick. If something breaks, we'll tell you what happened and what to do next. That's it. No tour, no pop ups. Just start working. You can always change things later in settings.";
const VOICE_2: &str = "Let's keep this simple. Your run is paused because the quota ran out. It'll start again at 3:40 pm. You don't need to do anything. If you'd rather stop it, press Pause. We won't lose your work. Everything's saved, and you can pick it up whenever you like.";
const VOICE_3: &str = "Here's what changed. The build passed, and the review didn't find anything. We merged it for you. Want to see the diff? It's one click. If you don't like it, you can undo it. Nothing's lost. We'll keep the notes so you can read them later.";

const SAME_VOICE: &str = "Your changes are saved. We'll check them again tonight, so you don't need to wait. If a check fails, we'll tell you why. It's usually a quick fix. You can open the notes whenever you like. That's all there is to it.";

const OTHER_VOICE: &str = "The aforementioned procedure necessitates that the operator, having duly considered the implications of the configuration; shall proceed, in accordance with the established guidelines, to initiate the verification sequence, which, notwithstanding its apparent complexity, is considered to be of fundamental importance; furthermore, the results shall be documented thoroughly and submitted for subsequent review by the appropriate authority.";

#[test]
fn bands_come_from_the_samples_and_cover_them() {
    let bands = stylometry(&[VOICE_1, VOICE_2, VOICE_3]);
    assert_eq!(bands.samples, 3);
    assert!(!bands.bands.is_empty());
    for metric in [StyleMetric::SentenceLength, StyleMetric::Contractions, StyleMetric::Commas, StyleMetric::Semicolons] {
        assert!(bands.bands.iter().any(|b| b.metric == metric), "{metric:?} has a band");
    }
    for b in &bands.bands {
        assert!(b.lo <= b.mean && b.mean <= b.hi, "{:?}: {} <= {} <= {}", b.metric, b.lo, b.mean, b.hi);
        assert!(b.lo >= 0.0);
    }
    // The samples themselves are inside their own bands.
    for sample in [VOICE_1, VOICE_2, VOICE_3] {
        let misses = within_bands(sample, &bands);
        assert!(misses.is_empty(), "a sample must pass its own bands: {misses:#?}");
    }
}

#[test]
fn text_in_the_same_voice_stays_inside_the_bands() {
    let bands = stylometry(&[VOICE_1, VOICE_2, VOICE_3]);
    let misses = within_bands(SAME_VOICE, &bands);
    assert!(misses.is_empty(), "{misses:#?}");
}

#[test]
fn a_different_voice_misses_the_bands_and_says_which() {
    let bands = stylometry(&[VOICE_1, VOICE_2, VOICE_3]);
    let misses = within_bands(OTHER_VOICE, &bands);
    let metrics: Vec<StyleMetric> = misses.iter().map(|m| m.metric).collect();
    assert!(metrics.contains(&StyleMetric::SentenceLength), "{metrics:?}");
    assert!(metrics.contains(&StyleMetric::Contractions), "{metrics:?}");
    assert!(metrics.contains(&StyleMetric::Semicolons), "{metrics:?}");
    for m in &misses {
        assert!(m.value < m.lo || m.value > m.hi, "{m:?}");
        assert!(!m.message.is_empty() && !m.message.contains(['—', '–']), "{}", m.message);
    }
}

#[test]
fn too_short_text_is_not_judged_and_no_samples_means_no_bands() {
    let bands = stylometry(&[VOICE_1, VOICE_2, VOICE_3]);
    assert!(within_bands("Save", &bands).is_empty());
    assert!(within_bands("The aforementioned procedure", &bands).is_empty(), "five words cannot show a voice");
    assert!(within_bands("", &bands).is_empty());
    let none = stylometry(&[]);
    assert!(none.bands.is_empty());
    assert!(within_bands(OTHER_VOICE, &none).is_empty(), "no profile, no complaints");
    let blank = stylometry(&["", "   ", "Hi."]);
    assert!(within_bands(OTHER_VOICE, &blank).is_empty(), "samples too short to count are ignored");
}

#[test]
fn a_single_sample_still_gives_usable_bands() {
    let bands = stylometry(&[VOICE_1]);
    assert_eq!(bands.samples, 1);
    assert!(within_bands(VOICE_1, &bands).is_empty());
    assert!(!within_bands(OTHER_VOICE, &bands).is_empty());
}

#[test]
fn bands_survive_a_json_round_trip() {
    let bands = stylometry(&[VOICE_1, VOICE_2, VOICE_3]);
    let json = serde_json::to_string(&bands).expect("serializes");
    let back: longhaul_taste::StyleBands = serde_json::from_str(&json).expect("deserializes");
    // serde_json without its `float_roundtrip` feature may differ from the original by one unit in
    // the last place, so numbers are compared with a tolerance far below anything that matters.
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * (1.0 + a.abs());
    assert_eq!(back.samples, bands.samples);
    assert_eq!(back.bands.len(), bands.bands.len());
    for (a, b) in back.bands.iter().zip(&bands.bands) {
        assert_eq!(a.metric, b.metric);
        assert!(close(a.lo, b.lo) && close(a.hi, b.hi) && close(a.mean, b.mean), "{a:?} vs {b:?}");
    }
    let (fa, fb) = (back.function_words.as_ref().expect("function band"), bands.function_words.as_ref().expect("function band"));
    assert!(close(fa.max_distance, fb.max_distance));
    assert!(fa.centroid.iter().zip(&fb.centroid).all(|(a, b)| close(*a, *b)));
    assert_eq!(within_bands(OTHER_VOICE, &back).len(), within_bands(OTHER_VOICE, &bands).len());
}

// ---------------------------------------------------------------------------------------------
// Cards
// ---------------------------------------------------------------------------------------------

fn card_with(priority: f64, tag: &str) -> ReviewCard {
    ReviewCard {
        id: CardId::new(tag),
        kind: CardKind::Question { oid: None },
        title: tag.to_string(),
        detail: String::new(),
        options: vec![],
        priority,
        created: 0,
    }
}

#[test]
fn a_line_search_card_carries_one_option_per_position() {
    let k = default_knobs().into_iter().find(|k| k.id.as_str() == "radius_base").expect("knob");
    let positions = [0.0, 4.0, 8.0, 12.0, 16.0, 20.0, 24.0];
    let images: Vec<String> = (0..7).map(|i| format!("blob{i}")).collect();
    let card = line_search_card(&k, &positions, &images);
    assert_eq!(card.kind, CardKind::TasteLine { knob: k.id.clone() });
    assert_eq!(card.options.len(), 7);
    for (i, o) in card.options.iter().enumerate() {
        assert_eq!(o.value, Some(positions[i]));
        assert_eq!(o.images, vec![images[i].clone()]);
        assert!(!o.label.is_empty());
    }
    assert_eq!(card.options[2].label, "8 px");
    let mut ids: Vec<&str> = card.options.iter().map(|o| o.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 7, "option ids are unique");
    assert!(!card.title.is_empty() && !card.detail.is_empty());
    assert!(card.title.to_lowercase().contains("corner roundness"), "{}", card.title);
    assert!(!card.title.contains(['—', '–']) && !card.detail.contains(['—', '–']));
    assert_eq!(card.created, 0, "the kernel stamps the time");
}

#[test]
fn line_search_priority_is_the_range_width_over_eight_seconds() {
    let mut k = default_knobs().into_iter().find(|k| k.id.as_str() == "radius_base").expect("knob");
    let wide = line_search_card(&k, &[0.0, 24.0], &[]);
    assert!((wide.priority - 1.0 / 8.0).abs() < 1e-12, "{}", wide.priority);
    (k.range_lo, k.range_hi) = (6.0, 12.0);
    let narrow = line_search_card(&k, &[6.0, 9.0, 12.0], &[]);
    assert!((narrow.priority - (6.0 / 24.0) / 8.0).abs() < 1e-12, "{}", narrow.priority);
    (k.range_lo, k.range_hi) = (8.0, 8.0);
    assert_eq!(line_search_card(&k, &[8.0], &[]).priority, 0.0, "a settled knob has nothing to ask");
}

#[test]
fn line_search_card_copes_with_missing_images_and_idempotent_ids() {
    let k = default_knobs().into_iter().find(|k| k.id.as_str() == "space_unit").expect("knob");
    let positions = [2.0, 4.0, 6.0];
    let none = line_search_card(&k, &positions, &[]);
    assert!(none.options.iter().all(|o| o.images.is_empty()));
    let some = line_search_card(&k, &positions, &["only-one".to_string()]);
    assert_eq!(some.options[0].images, vec!["only-one".to_string()]);
    assert!(some.options[1].images.is_empty() && some.options[2].images.is_empty());
    assert_eq!(none.id, line_search_card(&k, &positions, &[]).id, "same question, same card id, so the kernel can dedupe");
    let mut answered = k.clone();
    answered.answers = 1;
    assert_ne!(none.id, line_search_card(&answered, &positions, &[]).id, "a new round is a new card");
}

#[test]
fn a_categorical_card_labels_options_with_their_names() {
    let k = font_family_knob(&["Instrument Sans", "Geist", "Figtree"]);
    let card = line_search_card(&k, &[0.0, 1.0, 2.0], &[]);
    let labels: Vec<&str> = card.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Instrument Sans", "Geist", "Figtree"]);
    assert!(matches!(k.kind, KnobKind::Categorical { .. }));
}

#[test]
fn a_copy_card_offers_the_variants_and_says_how_they_differ() {
    let variants = vec![
        CopyVariant::new("Save"),
        CopyVariant::new("Save your changes now"),
        CopyVariant::new("We'll save your changes"),
    ];
    let card = copy_card("editor.save_button", &variants);
    assert_eq!(card.kind, CardKind::CopyPick { key: "editor.save_button".to_string() });
    assert_eq!(card.options.len(), 3);
    assert_eq!(card.options[1].label, "Save your changes now");
    assert!(card.options.iter().all(|o| o.value.is_none() && o.images.is_empty()));
    let mut ids: Vec<&str> = card.options.iter().map(|o| o.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 3);
    assert!(card.detail.contains("length"), "{}", card.detail);
    assert!(card.detail.contains("editor.save_button"), "the owner can tell which text this is: {}", card.detail);
    assert!(card.priority > 0.0);
    assert_eq!(card.id, copy_card("editor.save_button", &variants).id);
}

#[test]
fn a_copy_card_with_nothing_to_choose_has_no_priority() {
    assert_eq!(copy_card("k", &[CopyVariant::new("Only one")]).priority, 0.0);
    assert_eq!(copy_card("k", &[]).priority, 0.0);
    assert!(copy_card("k", &[]).options.is_empty());
}

#[test]
fn more_variants_are_worth_more_of_the_owners_time_but_reading_costs_time() {
    let two = copy_card("k", &[CopyVariant::new("Save"), CopyVariant::new("Store")]);
    let four = copy_card("k", &[CopyVariant::new("Save"), CopyVariant::new("Store"), CopyVariant::new("Keep"), CopyVariant::new("Stash")]);
    assert!(four.priority > two.priority, "{} vs {}", four.priority, two.priority);
    let long_text = "Save everything you changed in this document so that you can come back to it later today or tomorrow";
    let wordy = copy_card("k", &[CopyVariant::new(long_text), CopyVariant::new(&format!("{long_text} please"))]);
    assert!(wordy.priority < two.priority, "long text takes longer to read: {} vs {}", wordy.priority, two.priority);
}

#[test]
fn rank_cards_sorts_by_priority_descending_and_keeps_ties_in_order() {
    let ranked = rank_cards(vec![
        card_with(0.1, "low"),
        card_with(0.5, "tie-first"),
        card_with(0.9, "high"),
        card_with(0.5, "tie-second"),
        card_with(f64::NAN, "nan"),
        card_with(0.5, "tie-third"),
    ]);
    let order: Vec<&str> = ranked.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(order, ["high", "tie-first", "tie-second", "tie-third", "low", "nan"]);
    assert!(rank_cards(vec![]).is_empty());
}
