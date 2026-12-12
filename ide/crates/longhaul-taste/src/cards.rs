//! Review cards for the taste loop.
//!
//! Public API:
//! - [`line_search_card`]: one question about one knob, one option per shown position, with the
//!   rendered image of each. Priority is the share of the knob's range still open per second of the
//!   owner's time.
//! - [`copy_card`]: pick the best wording among variants of one string.
//! - [`rank_cards`]: most valuable question first, stable among equals.
//!
//! The cards are built from plain values and carry no clock: `created` is 0 and the kernel stamps
//! it. A card id is derived from what the card asks, so asking the same question twice gives the
//! same id and the kernel can drop the duplicate.

use longhaul_core::{CardId, CardKind, CardOption, Knob, ReviewCard};

use crate::copy::{CopyAttrs, CopyVariant};
use crate::knobs::{display_value, range_ratio};

/// What one line search question costs the owner, in seconds (an assumption, not a measurement).
const SECONDS_PER_QUESTION: f64 = 8.0;
/// Fixed time to open a copy card and settle in, in seconds.
const COPY_BASE_SECONDS: f64 = 3.0;
/// Reading speed for copy variants, in words per second (about 200 words a minute).
const READING_WORDS_PER_SECOND: f64 = 3.3;
/// A line search card shows up to this many options, the yardstick for how much a copy card asks.
const FULL_QUESTION_OPTIONS: f64 = 7.0;

/// A line search question: which position along `knob` do you like best?
///
/// `images[i]` is the blob hash of the render for `positions[i]`; missing images leave the option
/// without one. Priority is the share of the knob's range that is still open, over eight seconds.
pub fn line_search_card(knob: &Knob, positions: &[f64], images: &[String]) -> ReviewCard {
    let options = positions
        .iter()
        .enumerate()
        .map(|(i, p)| CardOption {
            id: format!("p{i}"),
            label: display_value(knob, *p),
            images: images.get(i).map(|hash| vec![hash.clone()]).unwrap_or_default(),
            value: Some(*p),
        })
        .collect();
    ReviewCard {
        id: CardId::new(format!("taste:{}:{}", knob.id, knob.answers)),
        kind: CardKind::TasteLine { knob: knob.id.clone() },
        title: format!("Which {} do you prefer?", knob.label.to_lowercase()),
        detail: "Each option shows the same screen with one setting changed. Pick the one you like best. If none of them looks right, say so and you will see a wider choice next time.".to_string(),
        options,
        priority: range_ratio(knob) / SECONDS_PER_QUESTION,
        created: 0,
    }
}

fn joined(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The attributes in which the variants differ, in plain words.
fn differences(variants: &[CopyVariant]) -> Vec<&'static str> {
    fn varies<T: PartialEq>(variants: &[CopyVariant], get: impl Fn(&CopyAttrs) -> T) -> bool {
        variants.windows(2).any(|w| get(&w[0].attrs) != get(&w[1].attrs))
    }
    let lengths = variants.iter().map(|v| v.attrs.length);
    let (min_len, max_len) = (lengths.clone().min().unwrap_or(0), lengths.max().unwrap_or(0));
    let grades = variants.iter().map(|v| v.attrs.reading_grade);
    let (min_grade, max_grade) = grades.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), g| (lo.min(g), hi.max(g)));
    [
        (max_len - min_len >= 3, "length"),
        (max_grade - min_grade >= 1.0, "reading level"),
        (varies(variants, |a| a.person), "who is speaking"),
        (varies(variants, |a| a.imperative_first), "command or statement"),
        (varies(variants, |a| a.formality), "formality"),
        (varies(variants, |a| a.specificity), "numbers"),
        (varies(variants, |a| a.hedging), "hedging"),
        (varies(variants, |a| a.exclamation), "exclamation marks"),
        (varies(variants, |a| a.case), "capital letters"),
        (varies(variants, |a| a.jargon), "jargon"),
    ]
    .into_iter()
    .filter_map(|(differs, label)| differs.then_some(label))
    .collect()
}

/// A copy question: which wording of the string `key` do you prefer?
///
/// Priority is how much one pick tells us (a share of a full seven option question, by the
/// information in choosing one of `k` variants) per second of reading and choosing. A card with
/// fewer than two variants asks nothing and has priority 0.
pub fn copy_card(key: &str, variants: &[CopyVariant]) -> ReviewCard {
    let options = variants
        .iter()
        .enumerate()
        .map(|(i, v)| CardOption { id: format!("v{i}"), label: v.text.clone(), images: Vec::new(), value: None })
        .collect();
    let differ = differences(variants);
    let detail = if differ.is_empty() {
        format!("Where it appears: {key}. Pick the wording you like best.")
    } else {
        format!("Where it appears: {key}. The options differ in {}. Pick the wording you like best.", joined(&differ))
    };
    let priority = if variants.len() < 2 {
        0.0
    } else {
        let words: usize = variants.iter().map(|v| v.text.split_whitespace().count()).sum();
        let seconds = COPY_BASE_SECONDS + words as f64 / READING_WORDS_PER_SECOND;
        (variants.len() as f64).log2() / FULL_QUESTION_OPTIONS.log2() / seconds
    };
    ReviewCard {
        id: CardId::new(format!("copy:{key}")),
        kind: CardKind::CopyPick { key: key.to_string() },
        title: "Which wording do you prefer?".to_string(),
        detail,
        options,
        priority,
        created: 0,
    }
}

/// Cards sorted by priority, highest first. Cards with equal priority keep their order, and a card
/// whose priority is not a number goes last.
pub fn rank_cards(mut cards: Vec<ReviewCard>) -> Vec<ReviewCard> {
    let key = |c: &ReviewCard| if c.priority.is_nan() { f64::NEG_INFINITY } else { c.priority };
    cards.sort_by(|a, b| key(b).total_cmp(&key(a)));
    cards
}
