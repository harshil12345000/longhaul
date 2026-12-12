//! Copy: attributes of a string, the slop lint and the owner's stylometric bands.
//!
//! Public API:
//! - [`CopyAttrs::of`] reads the attribute vector (length, reading grade, person, imperative first,
//!   formality, specificity, hedging, exclamation, case, jargon) from a text. [`CopyVariant`] pairs a
//!   text with its attributes.
//! - [`slop_lint`] flags stock phrases, dash piles, stacked adjectives, three buzzword lists, the
//!   "not just X but Y" shape and piles of hedges. It reports byte offsets into the text.
//! - [`stylometry`] builds [`StyleBands`] from 1 to 30 of the owner's texts and [`within_bands`]
//!   says where a new text leaves them: sentence length, contraction rate, punctuation rates and
//!   function word usage.
//!
//! Everything here is plain pattern counting. It never calls a model and it is deterministic.

use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

// The patterns below are constants that the tests exercise, so compiling them cannot fail.
fn rx(pattern: &str) -> Regex {
    RegexBuilder::new(pattern).case_insensitive(true).build().expect("constant pattern compiles")
}

// ---------------------------------------------------------------------------------------------
// Word lists
// ---------------------------------------------------------------------------------------------

/// Stock phrases that mark text as generated filler. Each is a regex fragment; a space means any
/// run of whitespace and `['’]` accepts both apostrophes.
const SLOP_PHRASES: &[&str] = &[
    r"delv(?:e|es|ed|ing)",
    r"unleash(?:es|ed|ing)?",
    r"seamless(?:ly)?",
    r"elevate\s+your",
    r"in\s+today['’]s\s+(?:fast[- ]paced|digital|ever[- ]changing)",
    r"game[- ]chang(?:er|ers|ing)",
    r"robust\s+solutions?",
    r"cutting[- ]edge",
    r"revolutioni[sz](?:e|es|ed|ing)",
    r"state[- ]of[- ]the[- ]art",
    r"take\s+(?:it|your\s+\w+)\s+to\s+the\s+next\s+level",
    r"unlock\s+(?:the\s+)?(?:full\s+)?(?:power|potential)",
    r"harness(?:es|ed|ing)?\s+the\s+power",
    r"supercharg(?:e|es|ed|ing)",
    r"(?:rich\s+)?tapestry",
    r"testament\s+to",
    r"navigat(?:e|es|ed|ing)\s+the\s+(?:ever[- ]changing\s+)?(?:landscape|complexit(?:y|ies))",
    r"ever[- ]evolving",
    r"in\s+the\s+realm\s+of",
    r"it(?:['’]s|\s+is)\s+(?:important|worth)\s+(?:to\s+note|noting)",
    r"look\s+no\s+further",
    r"at\s+the\s+end\s+of\s+the\s+day",
    r"dive\s+(?:deep\s+)?into",
    r"paradigm\s+shift",
    r"best[- ]in[- ]class",
    r"world[- ]class",
    r"empower(?:s|ed|ing)?\s+(?:you|your|teams?|everyone)",
    r"turnkey",
    r"synerg(?:y|ies|ize)",
];

/// Marketing adjectives: three in a row is a stack.
const MARKETING_ADJECTIVES: &[&str] = &[
    "powerful", "seamless", "intuitive", "robust", "scalable", "innovative", "modern", "sleek", "blazing-fast",
    "lightning-fast", "comprehensive", "effortless", "flexible", "reliable", "secure", "fast", "simple", "beautiful",
    "elegant", "cutting-edge", "next-generation", "smart", "intelligent", "streamlined", "dynamic", "versatile",
    "holistic", "advanced", "optimized", "optimised", "enterprise-grade", "user-friendly", "polished", "delightful",
    "stunning", "amazing", "incredible",
];

/// Abstract benefit nouns that fill the lists of an ad.
const MARKETING_NOUNS: &[&str] = &[
    "speed", "simplicity", "security", "scalability", "flexibility", "performance", "productivity", "efficiency",
    "innovation", "collaboration", "creativity", "reliability", "power", "quality", "convenience", "transparency",
    "agility", "visibility",
];

const HEDGES: &str = r"\b(?:perhaps|possibly|potentially|arguably|somewhat|probably|maybe|might|seems?|appears?\s+to|kind\s+of|sort\s+of|a\s+bit|in\s+some\s+cases|to\s+some\s+extent|tends?\s+to|generally|typically)\b";

const JARGON: &str = r"\b(?:leverag(?:e|es|ed|ing)|synerg(?:y|ies)|utili[sz](?:e|es|ed|ing)|bandwidth|paradigm|stakeholders?|holistic|ecosystem|orchestrat(?:e|es|ed|ing)|operationali[sz](?:e|es|ed)|going\s+forward|circle\s+back|touch\s+base|deliverables?|ideate)\b";

/// Verbs that start a command in a user interface.
const IMPERATIVES: &[&str] = &[
    "save", "open", "pick", "choose", "run", "try", "add", "create", "delete", "remove", "send", "start", "stop",
    "continue", "retry", "review", "check", "press", "click", "tap", "select", "enter", "type", "use", "set", "turn",
    "sign", "log", "read", "see", "learn", "get", "make", "keep", "go", "close", "cancel", "undo", "restore", "download",
    "upload", "copy", "paste", "share", "install", "update", "connect", "pause", "resume", "accept", "reject", "approve",
    "please",
];

const FORMAL_WORDS: &[&str] =
    &["please", "kindly", "regarding", "therefore", "furthermore", "additionally", "assist", "utilize", "however", "subsequently"];

/// Words whose frequency forms the function word profile of a voice.
const FUNCTION_WORDS: &[&str] = &[
    "the", "of", "and", "to", "a", "in", "that", "is", "for", "it", "with", "as", "on", "be", "this", "you", "we", "or",
    "but", "not", "are", "can", "will", "your", "from", "at", "by", "an", "if", "so", "all", "just", "more", "have", "do",
];

static SLOP: LazyLock<Regex> = LazyLock::new(|| rx(&format!(r"\b(?:{})\b", SLOP_PHRASES.join("|"))));
static HEDGE: LazyLock<Regex> = LazyLock::new(|| rx(HEDGES));
static JARGON_RX: LazyLock<Regex> = LazyLock::new(|| rx(JARGON));
static WORD: LazyLock<Regex> = LazyLock::new(|| rx(r"[a-z]+(?:['’-][a-z]+)*"));
static NOT_JUST_BUT: LazyLock<Regex> = LazyLock::new(|| {
    rx(r"\b(?:not|isn['’]t|aren['’]t|wasn['’]t|weren['’]t)\s+(?:just|only|merely|simply)\b[^.!?\n]{1,120}?(?:,|;|\s)\s*(?:but\b|it['’]s\b|it\s+is\b|they['’]re\b|we['’]re\b)")
});
static TRIPLE: LazyLock<Regex> = LazyLock::new(|| {
    let item = r"[a-z][a-z'’-]*(?:\s+[a-z][a-z'’-]*){0,2}";
    rx(&format!(r"\b({item}),\s+({item}),?\s+(?:and|or|&)\s+({item})"))
});
static SENTENCE: LazyLock<Regex> = LazyLock::new(|| rx(r"[^.!?]+[.!?]*"));
static CONTRACTION: LazyLock<Regex> = LazyLock::new(|| {
    rx(r"\b(?:[a-z]+n['’]t|[a-z]+['’](?:re|ve|ll|d|m)|(?:it|that|there|what|here|let|he|she|who|how|where)['’]s)\b")
});

// ---------------------------------------------------------------------------------------------
// Attributes
// ---------------------------------------------------------------------------------------------

/// Who a text speaks to or as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Person {
    /// Second person: "your changes".
    You,
    /// First person plural: "we'll let you know".
    We,
    /// Neither.
    None,
}

/// The capitalization style of a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextCase {
    /// First word capitalized, the rest as in a sentence.
    Sentence,
    /// Every significant word capitalized.
    Title,
    /// All letters capitals.
    Upper,
    /// No capitals at all.
    Lower,
}

/// The attribute vector of a string.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CopyAttrs {
    /// Length in characters.
    pub length: usize,
    /// Flesch Kincaid reading grade, 0 to 18.
    pub reading_grade: f64,
    /// Who it speaks to or as.
    pub person: Person,
    /// Starts with a command verb ("Save your changes").
    pub imperative_first: bool,
    /// 1 (casual) to 5 (formal).
    pub formality: u8,
    /// Contains a number.
    pub specificity: bool,
    /// How many hedging words it uses.
    pub hedging: u8,
    /// Contains an exclamation mark.
    pub exclamation: bool,
    /// Capitalization style.
    pub case: TextCase,
    /// How many business jargon words it uses.
    pub jargon: u8,
}

impl Default for CopyAttrs {
    /// The attributes of no text at all: neutral formality, sentence case, everything else zero.
    fn default() -> Self {
        CopyAttrs {
            length: 0,
            reading_grade: 0.0,
            person: Person::None,
            imperative_first: false,
            formality: 3,
            specificity: false,
            hedging: 0,
            exclamation: false,
            case: TextCase::Sentence,
            jargon: 0,
        }
    }
}

impl CopyAttrs {
    /// Reads the attributes from a text by counting. Empty text gives all zeros and sentence case.
    pub fn of(text: &str) -> Self {
        let words = words_of(text);
        CopyAttrs {
            length: text.chars().count(),
            reading_grade: reading_grade(text, &words),
            person: person_of(&words),
            imperative_first: words.first().is_some_and(|w| IMPERATIVES.contains(&w.as_str())),
            formality: formality(text, &words),
            specificity: text.chars().any(|c| c.is_ascii_digit()),
            hedging: saturating_u8(HEDGE.find_iter(text).count()),
            exclamation: text.contains('!'),
            case: case_of(text),
            jargon: saturating_u8(JARGON_RX.find_iter(text).count()),
        }
    }
}

fn saturating_u8(n: usize) -> u8 {
    u8::try_from(n).unwrap_or(u8::MAX)
}

/// Lowercase words of a text, curly apostrophes folded to straight ones.
fn words_of(text: &str) -> Vec<String> {
    WORD.find_iter(text).map(|m| m.as_str().to_lowercase().replace('’', "'")).collect()
}

fn syllables(word: &str) -> usize {
    let mut count = 0;
    let mut in_vowels = false;
    for c in word.chars() {
        let vowel = matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y');
        if vowel && !in_vowels {
            count += 1;
        }
        in_vowels = vowel;
    }
    if count > 1 && word.ends_with('e') && !word.ends_with("le") {
        count -= 1;
    }
    count.max(1)
}

/// Flesch Kincaid grade, rounded to one decimal and kept in 0 to 18.
fn reading_grade(text: &str, words: &[String]) -> f64 {
    if words.is_empty() {
        return 0.0;
    }
    let sentences = SENTENCE.find_iter(text).filter(|m| WORD.is_match(m.as_str())).count().max(1);
    let syllable_total: usize = words.iter().map(|w| syllables(w)).sum();
    let wps = words.len() as f64 / sentences as f64;
    let spw = syllable_total as f64 / words.len() as f64;
    let grade = 0.39 * wps + 11.8 * spw - 15.59;
    (grade.clamp(0.0, 18.0) * 10.0).round() / 10.0
}

fn person_of(words: &[String]) -> Person {
    let base = |w: &str| w.split('\'').next().unwrap_or("").to_string();
    let is_you = |w: &str| matches!(base(w).as_str(), "you" | "your" | "yours" | "yourself");
    let is_we = |w: &str| matches!(base(w).as_str(), "we" | "our" | "ours" | "us" | "ourselves");
    let you = words.iter().filter(|w| is_you(w)).count();
    let we = words.iter().filter(|w| is_we(w)).count();
    match (you, we) {
        (0, 0) => Person::None,
        (y, w) if y > w => Person::You,
        (y, w) if w > y => Person::We,
        _ => words.iter().find_map(|w| if is_you(w) { Some(Person::You) } else if is_we(w) { Some(Person::We) } else { None }).unwrap_or(Person::None),
    }
}

fn formality(text: &str, words: &[String]) -> u8 {
    let mut score = 3i32;
    if CONTRACTION.is_match(text) {
        score -= 1;
    }
    if text.contains('!') {
        score -= 1;
    }
    if text.trim_start().chars().next().is_some_and(char::is_lowercase) {
        score -= 1;
    }
    if words.iter().any(|w| FORMAL_WORDS.contains(&w.as_str())) {
        score += 1;
    }
    if !words.is_empty() && words.iter().map(|w| w.chars().count()).sum::<usize>() as f64 / words.len() as f64 > 6.0 {
        score += 1;
    }
    u8::try_from(score.clamp(1, 5)).unwrap_or(3)
}

fn case_of(text: &str) -> TextCase {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() >= 2 && letters.iter().all(|c| !c.is_lowercase()) {
        return TextCase::Upper;
    }
    if !letters.is_empty() && letters.iter().all(|c| !c.is_uppercase()) {
        return TextCase::Lower;
    }
    let significant: Vec<&str> = text.split_whitespace().filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 4).collect();
    let starts_upper = |w: &&str| w.chars().find(|c| c.is_alphabetic()).is_some_and(char::is_uppercase);
    if significant.len() >= 2 && significant.iter().all(starts_upper) {
        return TextCase::Title;
    }
    TextCase::Sentence
}

/// One candidate wording of a string, with the attributes it was written for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CopyVariant {
    /// The wording.
    pub text: String,
    /// Its attribute vector.
    pub attrs: CopyAttrs,
}

impl CopyVariant {
    /// A variant whose attributes are read from its text.
    pub fn new(text: &str) -> Self {
        CopyVariant { text: text.to_string(), attrs: CopyAttrs::of(text) }
    }
}

// ---------------------------------------------------------------------------------------------
// Slop lint
// ---------------------------------------------------------------------------------------------

/// What kind of filler a [`LintHit`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LintRule {
    /// A stock phrase such as "delve" or "seamless".
    SlopPhrase,
    /// Two or more em dashes in one text.
    EmDashOveruse,
    /// Three or more marketing adjectives in a row.
    StackedAdjectives,
    /// A list of three that is mostly buzzwords.
    TripleList,
    /// "Not just X but Y".
    NotJustBut,
    /// Two or more hedging words in one sentence.
    HedgePile,
}

/// One finding of [`slop_lint`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LintHit {
    /// Which rule found it.
    pub rule: LintRule,
    /// Byte offset where the finding starts.
    pub start: usize,
    /// Byte offset just past it.
    pub end: usize,
    /// The matched text.
    pub matched: String,
    /// What is wrong, in plain words.
    pub message: String,
}

fn hit(text: &str, rule: LintRule, start: usize, end: usize, message: String) -> LintHit {
    LintHit { rule, start, end, matched: text[start..end].to_string(), message }
}

fn is_marketing(word: &str) -> bool {
    let w = word.to_lowercase();
    MARKETING_ADJECTIVES.contains(&w.as_str()) || MARKETING_NOUNS.contains(&w.as_str())
}

fn stacked_adjectives(text: &str) -> Vec<LintHit> {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| rx(r"[a-z][a-z'’-]*"));
    let mut hits = Vec::new();
    // The current run: byte start and end, and how many adjectives it holds.
    let mut run: Option<(usize, usize, usize)> = None;
    let flush = |run: &mut Option<(usize, usize, usize)>, hits: &mut Vec<LintHit>| {
        if let Some((s, e, n)) = run.take()
            && n >= 3
        {
            hits.push(hit(text, LintRule::StackedAdjectives, s, e, "Too many adjectives in a row. Keep the one that matters.".to_string()));
        }
    };
    let mut prev_end = 0;
    for m in TOKEN.find_iter(text) {
        let gap = text[prev_end..m.start()].trim();
        let joined = run.is_some() && (gap.is_empty() || gap == ",");
        if MARKETING_ADJECTIVES.contains(&m.as_str().to_lowercase().as_str()) {
            run = match run {
                Some((s, _, n)) if joined => Some((s, m.end(), n + 1)),
                _ => {
                    flush(&mut run, &mut hits);
                    Some((m.start(), m.end(), 1))
                }
            };
        } else {
            flush(&mut run, &mut hits);
        }
        prev_end = m.end();
    }
    flush(&mut run, &mut hits);
    hits
}

fn overlaps(a: &LintHit, b: &LintHit) -> bool {
    a.start < b.end && b.start < a.end
}

/// Finds AI filler in a short text. Hits are sorted by position. Plain, specific copy gives none.
///
/// Rules: stock phrases ("delve", "seamless", "game-changer", "in today's fast-paced"...), em dash
/// overuse (two or more), three marketing adjectives in a row, a list of three where at least two
/// items are buzzwords, "not just X but Y", and two or more hedging words in one sentence.
pub fn slop_lint(text: &str) -> Vec<LintHit> {
    let mut hits: Vec<LintHit> = Vec::new();
    for m in SLOP.find_iter(text) {
        let message = format!("\u{201c}{}\u{201d} is a stock phrase. Say it in plain words.", m.as_str());
        hits.push(hit(text, LintRule::SlopPhrase, m.start(), m.end(), message));
    }
    let dashes: Vec<(usize, usize)> = text.match_indices('\u{2014}').map(|(i, d)| (i, i + d.len())).collect();
    if dashes.len() >= 2 {
        for (s, e) in dashes {
            hits.push(hit(text, LintRule::EmDashOveruse, s, e, "Too many dashes. Use a period or a comma.".to_string()));
        }
    }
    for caps in TRIPLE.captures_iter(text) {
        // Byte range of the buzzwords in each item; the hit spans from the first to the last of them.
        let buzzwords: Vec<(usize, usize)> = [caps.get(1), caps.get(2), caps.get(3)]
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let found: Vec<_> = WORD.find_iter(item.as_str()).filter(|w| is_marketing(w.as_str())).collect();
                Some((item.start() + found.first()?.start(), item.start() + found.last()?.end()))
            })
            .collect();
        if buzzwords.len() >= 2
            && let (Some(first), Some(last)) = (buzzwords.first(), buzzwords.last())
        {
            hits.push(hit(text, LintRule::TripleList, first.0, last.1, "A list of three buzzwords. Say one concrete thing.".to_string()));
        }
    }
    let triples: Vec<LintHit> = hits.iter().filter(|h| h.rule == LintRule::TripleList).cloned().collect();
    for stacked in stacked_adjectives(text) {
        if !triples.iter().any(|t| overlaps(t, &stacked)) {
            hits.push(stacked);
        }
    }
    for m in NOT_JUST_BUT.find_iter(text) {
        hits.push(hit(text, LintRule::NotJustBut, m.start(), m.end(), "This \u{201c}not just this but that\u{201d} shape reads like an ad. Say what it is.".to_string()));
    }
    for sentence in SENTENCE.find_iter(text) {
        let hedges: Vec<_> = HEDGE.find_iter(sentence.as_str()).collect();
        if let (Some(first), Some(last)) = (hedges.first(), hedges.last())
            && hedges.len() >= 2
        {
            let (s, e) = (sentence.start() + first.start(), sentence.start() + last.end());
            hits.push(hit(text, LintRule::HedgePile, s, e, "Too many maybes in one sentence. Say it straight.".to_string()));
        }
    }
    hits.sort_by_key(|h| (h.start, h.end));
    hits
}

// ---------------------------------------------------------------------------------------------
// Stylometry
// ---------------------------------------------------------------------------------------------

/// Texts shorter than this many words show no voice, so they are neither measured nor judged.
const MIN_WORDS: usize = 12;
/// Function word usage is only compared for texts of at least this many words.
const MIN_WORDS_FUNCTION: usize = 40;

/// What a [`Band`] measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StyleMetric {
    /// Mean sentence length in words.
    SentenceLength,
    /// Spread (standard deviation) of sentence length in words.
    SentenceSpread,
    /// Contractions per 100 words.
    Contractions,
    /// Commas per 100 words.
    Commas,
    /// Semicolons per 100 words.
    Semicolons,
    /// Colons per 100 words.
    Colons,
    /// Exclamation marks per 100 words.
    Exclamations,
    /// Question marks per 100 words.
    Questions,
    /// Em dashes per 100 words.
    EmDashes,
    /// Distance of the function word profile from the owner's.
    FunctionWords,
}

impl StyleMetric {
    fn label(self) -> &'static str {
        match self {
            StyleMetric::SentenceLength => "Sentence length in words",
            StyleMetric::SentenceSpread => "Spread of sentence length",
            StyleMetric::Contractions => "Contractions per 100 words",
            StyleMetric::Commas => "Commas per 100 words",
            StyleMetric::Semicolons => "Semicolons per 100 words",
            StyleMetric::Colons => "Colons per 100 words",
            StyleMetric::Exclamations => "Exclamation marks per 100 words",
            StyleMetric::Questions => "Question marks per 100 words",
            StyleMetric::EmDashes => "Em dashes per 100 words",
            StyleMetric::FunctionWords => "Everyday word choice",
        }
    }

    /// The smallest half width a band gets, so three similar samples do not make a razor thin band.
    fn floor(self) -> f64 {
        match self {
            StyleMetric::SentenceLength | StyleMetric::SentenceSpread => 2.5,
            StyleMetric::Contractions | StyleMetric::Commas => 1.5,
            StyleMetric::Colons | StyleMetric::Exclamations | StyleMetric::Questions => 0.7,
            StyleMetric::Semicolons | StyleMetric::EmDashes => 0.5,
            StyleMetric::FunctionWords => 0.0,
        }
    }
}

/// The range one metric stays in across the owner's samples, with a margin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Band {
    /// What is measured.
    pub metric: StyleMetric,
    /// Lowest value that still counts as the owner's voice.
    pub lo: f64,
    /// Highest such value.
    pub hi: f64,
    /// Average over the samples.
    pub mean: f64,
}

/// The owner's function word profile and how far a text may sit from it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FunctionBand {
    /// Mean frequency of each of the function words, in the order of the built in list.
    pub centroid: Vec<f64>,
    /// The largest distance (sum of absolute differences) that still counts as the owner's voice.
    pub max_distance: f64,
}

/// The stylometric profile of an owner's voice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleBands {
    /// How many of the samples were long enough to measure.
    pub samples: usize,
    /// One band per metric.
    pub bands: Vec<Band>,
    /// The function word profile, when there were at least two samples.
    pub function_words: Option<FunctionBand>,
}

/// Where a text leaves the owner's bands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BandMiss {
    /// The metric.
    pub metric: StyleMetric,
    /// The text's value.
    pub value: f64,
    /// Lower end of the band.
    pub lo: f64,
    /// Upper end of the band.
    pub hi: f64,
    /// What is off, in plain words.
    pub message: String,
}

struct Measures {
    words: usize,
    singles: [(StyleMetric, f64); 9],
    function: Vec<f64>,
}

fn per_100(count: usize, words: usize) -> f64 {
    count as f64 * 100.0 / words as f64
}

fn measure(text: &str) -> Option<Measures> {
    let words = words_of(text);
    if words.len() < MIN_WORDS {
        return None;
    }
    let lengths: Vec<f64> = SENTENCE
        .find_iter(text)
        .map(|s| WORD.find_iter(s.as_str()).count() as f64)
        .filter(|n| *n > 0.0)
        .collect();
    let count = lengths.len().max(1) as f64;
    let mean = lengths.iter().sum::<f64>() / count;
    let sd = (lengths.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / count).sqrt();
    let n = words.len();
    let chars = |c: char| text.matches(c).count();
    let function = FUNCTION_WORDS
        .iter()
        .map(|f| words.iter().filter(|w| w.as_str() == *f).count() as f64 / n as f64)
        .collect();
    Some(Measures {
        words: n,
        singles: [
            (StyleMetric::SentenceLength, mean),
            (StyleMetric::SentenceSpread, sd),
            (StyleMetric::Contractions, per_100(CONTRACTION.find_iter(text).count(), n)),
            (StyleMetric::Commas, per_100(chars(','), n)),
            (StyleMetric::Semicolons, per_100(chars(';'), n)),
            (StyleMetric::Colons, per_100(chars(':'), n)),
            (StyleMetric::Exclamations, per_100(chars('!'), n)),
            (StyleMetric::Questions, per_100(chars('?'), n)),
            (StyleMetric::EmDashes, per_100(chars('\u{2014}'), n)),
        ],
        function,
    })
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum()
}

fn centroid(profiles: &[&Vec<f64>]) -> Vec<f64> {
    (0..FUNCTION_WORDS.len()).map(|i| profiles.iter().map(|p| p[i]).sum::<f64>() / profiles.len() as f64).collect()
}

/// Builds the owner's bands from their texts (10 to 30 is the aim, one works). Texts under 12
/// words are ignored. Each band runs from the lowest to the highest value among the samples, widened
/// by half the spread, a fifth of the mean, or a per metric floor, whichever is largest.
pub fn stylometry(samples: &[&str]) -> StyleBands {
    let measures: Vec<Measures> = samples.iter().filter_map(|s| measure(s)).collect();
    if measures.is_empty() {
        return StyleBands { samples: 0, bands: Vec::new(), function_words: None };
    }
    let bands = (0..measures[0].singles.len())
        .map(|i| {
            let metric = measures[0].singles[i].0;
            let values: Vec<f64> = measures.iter().map(|m| m.singles[i].1).collect();
            let (lo, hi) = values.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            let mean = values.iter().sum::<f64>() / values.len() as f64;
            let pad = (0.5 * (hi - lo)).max(0.2 * mean.abs()).max(metric.floor());
            Band { metric, lo: (lo - pad).max(0.0).min(mean), hi: (hi + pad).max(mean), mean }
        })
        .collect();
    // Only samples long enough for a stable profile feed the function word band.
    let long: Vec<&Vec<f64>> = measures.iter().filter(|m| m.words >= MIN_WORDS_FUNCTION).map(|m| &m.function).collect();
    let function_words = (long.len() >= 2).then(|| {
        // Leave one out: how far is each sample from the others?
        let worst = (0..long.len())
            .map(|i| {
                let rest: Vec<&Vec<f64>> = long.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, p)| *p).collect();
                distance(long[i], &centroid(&rest))
            })
            .fold(0.0, f64::max);
        FunctionBand { centroid: centroid(&long), max_distance: worst * 1.25 + 0.05 }
    });
    StyleBands { samples: measures.len(), bands, function_words }
}

fn shown(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map_or(s.clone(), str::to_string)
}

/// Where `text` leaves the bands. Empty when the text is inside them, when it is too short to show
/// a voice, or when there are no bands.
pub fn within_bands(text: &str, bands: &StyleBands) -> Vec<BandMiss> {
    let Some(m) = measure(text) else { return Vec::new() };
    let mut misses = Vec::new();
    for band in &bands.bands {
        let Some((_, value)) = m.singles.iter().find(|(metric, _)| *metric == band.metric) else { continue };
        if *value < band.lo - 1e-9 || *value > band.hi + 1e-9 {
            let message = format!("{}: {} here, your usual is {} to {}.", band.metric.label(), shown(*value), shown(band.lo), shown(band.hi));
            misses.push(BandMiss { metric: band.metric, value: *value, lo: band.lo, hi: band.hi, message });
        }
    }
    if let Some(f) = &bands.function_words
        && m.words >= MIN_WORDS_FUNCTION
    {
        let d = distance(&m.function, &f.centroid);
        if d > f.max_distance + 1e-9 {
            let message = format!("{}: {} away from your usual, at most {} is normal.", StyleMetric::FunctionWords.label(), shown(d), shown(f.max_distance));
            misses.push(BandMiss { metric: StyleMetric::FunctionWords, value: d, lo: 0.0, hi: f.max_distance, message });
        }
    }
    misses
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_compiles() {
        let _ = (&*SLOP, &*HEDGE, &*JARGON_RX, &*WORD, &*NOT_JUST_BUT, &*TRIPLE, &*SENTENCE, &*CONTRACTION);
    }

    #[test]
    fn syllables_follow_the_usual_rules() {
        assert_eq!(syllables("save"), 1);
        assert_eq!(syllables("table"), 2);
        assert_eq!(syllables("documentation"), 5);
        assert_eq!(syllables("by"), 1);
        assert_eq!(syllables("rhythm"), 1);
    }

    #[test]
    fn contraction_pattern_counts_real_contractions_only() {
        assert_eq!(CONTRACTION.find_iter("don't we'll it's that\u{2019}s John's dog").count(), 4);
    }
}
