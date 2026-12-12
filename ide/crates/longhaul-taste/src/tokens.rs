//! Reading and writing the one CSS tokens file that holds the knobs.
//!
//! Public API:
//! - [`read_tokens`] parses the custom property declarations (`--radius-base: 8px;`) of a CSS text.
//!   Comments, strings and `var(--x)` references are not declarations.
//! - [`TokenFile::knob_value`] and [`TokenFile::apply_to_knobs`] read knob values back from the file.
//! - [`write_tokens`] returns the CSS text with the knobs' values written in. It replaces only the
//!   value bytes of the declarations the knobs own, so comments, ordering, other declarations and
//!   the file's line endings (LF or CRLF) are preserved. A variable the file does not declare is
//!   added in one block at the end.
//! - [`override_css`] builds a single `:root{...}` rule for a render override, with no file involved.
//!
//! A knob owns the first declaration of its variable in the file. A later declaration of the same
//! variable (the light theme's own `--accent`, say) is a different value and is left alone.
//! The accent knobs (`accent_l`, `accent_c`, `accent_h`) share `--accent` and write the three
//! pieces of its `oklch(L C H)` value; notation such as `83%` and `88deg` is kept, and so is an
//! alpha part (`/ 0.5`). A piece written `var(--accent-hue, 88)` is read and written through its
//! fallback number, so the reference stays; a `calc()` piece is not readable.

use std::sync::LazyLock;

use longhaul_core::{Knob, KnobKind};
use regex::Regex;

use crate::knobs::{default_knobs, fmt_num, format_css};

/// One custom property declaration found in a CSS text.
#[derive(Clone, Debug, PartialEq)]
pub struct TokenDecl {
    /// The property name, `--radius-base`.
    pub name: String,
    /// The value text without surrounding spaces and without `!important`.
    pub value: String,
    /// Byte range of the value in the source text.
    pub start: usize,
    /// End of the byte range of the value in the source text.
    pub end: usize,
}

/// The declarations of a CSS text, in file order, plus the line ending style the file uses.
#[derive(Clone, Debug, PartialEq)]
pub struct TokenFile {
    decls: Vec<TokenDecl>,
    crlf: bool,
}

impl TokenFile {
    /// Every custom property declaration, in file order.
    pub fn declarations(&self) -> &[TokenDecl] {
        &self.decls
    }

    pub(crate) fn first(&self, name: &str) -> Option<&TokenDecl> {
        self.decls.iter().find(|d| d.name == name)
    }

    /// The value text of the first declaration of `name`.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.first(name).map(|d| d.value.as_str())
    }

    /// The line ending of the file: CRLF if most of its line breaks are CRLF, else LF.
    pub fn newline(&self) -> &'static str {
        if self.crlf { "\r\n" } else { "\n" }
    }

    /// The number the file gives this knob, if it declares the variable with a value of the knob's
    /// unit (`0.5rem` is not `0.5px`), or the option index for a categorical knob.
    pub fn knob_value(&self, knob: &Knob) -> Option<f64> {
        let decl = self.first(&knob.css_var)?;
        read_value(&decl.value, knob)
    }

    /// Sets each knob's value from the file where the file declares it, keeping the plausible range
    /// around it. Returns how many knobs were set.
    pub fn apply_to_knobs(&self, knobs: &mut [Knob]) -> usize {
        let mut applied = 0;
        for knob in knobs.iter_mut() {
            if let Some(v) = self.knob_value(knob) {
                knob.value = v.clamp(knob.min.min(knob.max), knob.max.max(knob.min));
                knob.range_lo = knob.range_lo.min(knob.value);
                knob.range_hi = knob.range_hi.max(knob.value);
                applied += 1;
            }
        }
        applied
    }
}

/// Parses the custom property declarations of `css`. Never fails: text it cannot read yields no
/// declarations.
pub fn read_tokens(css: &str) -> TokenFile {
    let crlf_breaks = css.matches("\r\n").count();
    let breaks = css.matches('\n').count();
    TokenFile { decls: scan(css), crlf: crlf_breaks > 0 && crlf_breaks * 2 >= breaks }
}

// ---------------------------------------------------------------------------------------------
// Scanning
// ---------------------------------------------------------------------------------------------

/// Index just past the string that opens at `m[i]`.
fn skip_string(m: &[u8], i: usize) -> usize {
    let quote = m[i];
    let mut j = i + 1;
    while j < m.len() {
        match m[j] {
            b'\\' => j += 2,
            c if c == quote => return j + 1,
            _ => j += 1,
        }
    }
    m.len()
}

/// The text as bytes with every comment overwritten by spaces, so offsets stay valid.
fn mask_comments(css: &str) -> Vec<u8> {
    let b = css.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => i = skip_string(b, i),
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let end = css[i + 2..].find("*/").map_or(b.len(), |p| i + 2 + p + 2);
                out[i..end].fill(b' ');
                i = end;
            }
            _ => i += 1,
        }
    }
    out
}

fn scan(css: &str) -> Vec<TokenDecl> {
    let m = mask_comments(css);
    let mut decls = Vec::new();
    let mut i = 0;
    // The last significant byte. A declaration may only follow `{`, `;` or the start of the text.
    let mut prev = b';';
    while i < m.len() {
        let c = m[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'"' || c == b'\'' {
            i = skip_string(&m, i);
            prev = c;
        } else if c == b'-' && m.get(i + 1) == Some(&b'-') && (prev == b'{' || prev == b';') {
            if let Some((decl, next)) = parse_decl(css, &m, i) {
                decls.push(decl);
                i = next;
                prev = b';';
            } else {
                prev = c;
                i += 1;
            }
        } else {
            prev = c;
            i += 1;
        }
    }
    decls
}

/// Parses `--name: value` starting at `start`. Returns the declaration and the index of the byte
/// that ends it (`;`, `}` or the end of the text).
fn parse_decl(css: &str, m: &[u8], start: usize) -> Option<(TokenDecl, usize)> {
    let mut j = start;
    while j < m.len() && (m[j].is_ascii_alphanumeric() || m[j] == b'-' || m[j] == b'_') {
        j += 1;
    }
    let name_end = j;
    if name_end - start < 3 {
        return None;
    }
    while j < m.len() && m[j].is_ascii_whitespace() {
        j += 1;
    }
    if m.get(j) != Some(&b':') {
        return None;
    }
    j += 1;
    while j < m.len() && m[j].is_ascii_whitespace() {
        j += 1;
    }
    let value_start = j;
    let mut depth = 0i32;
    while j < m.len() {
        match m[j] {
            b'"' | b'\'' => {
                j = skip_string(m, j);
                continue;
            }
            b'(' => depth += 1,
            b')' => depth = (depth - 1).max(0),
            b';' | b'}' if depth == 0 => break,
            _ => {}
        }
        j += 1;
    }
    let terminator = j;
    let mut value_end = terminator;
    while value_end > value_start && m[value_end - 1].is_ascii_whitespace() {
        value_end -= 1;
    }
    if let Some(bang) = m[value_start..value_end].iter().rposition(|c| *c == b'!')
        && m[value_start + bang + 1..value_end].trim_ascii().eq_ignore_ascii_case(b"important")
    {
        value_end = value_start + bang;
        while value_end > value_start && m[value_end - 1].is_ascii_whitespace() {
            value_end -= 1;
        }
    }
    let decl = TokenDecl {
        name: css[start..name_end].to_string(),
        value: css[value_start..value_end].to_string(),
        start: value_start,
        end: value_end,
    };
    Some((decl, terminator))
}

// ---------------------------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Plain,
    L,
    C,
    H,
}

impl Slot {
    fn of(knob: &Knob) -> Slot {
        match knob.id.as_str() {
            "accent_l" => Slot::L,
            "accent_c" => Slot::C,
            "accent_h" => Slot::H,
            _ => Slot::Plain,
        }
    }

    fn index(self) -> usize {
        match self {
            Slot::Plain | Slot::L => 0,
            Slot::C => 1,
            Slot::H => 2,
        }
    }
}

// The pattern is a constant that the unit tests exercise, so compiling it cannot fail.
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?)([A-Za-z%]*)$").expect("valid number pattern")
});

/// A number followed by `unit` (case does not matter; an empty unit means a bare number).
fn parse_with_unit(text: &str, unit: &str) -> Option<f64> {
    let caps = NUMBER.captures(text.trim())?;
    if !caps[2].eq_ignore_ascii_case(unit) {
        return None;
    }
    caps[1].parse().ok()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * (1.0 + b.abs())
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn option_of(knob: &Knob, v: f64) -> Option<&str> {
    match &knob.kind {
        KnobKind::Categorical { options } if !options.is_empty() => {
            options.get((v.round().max(0.0) as usize).min(options.len() - 1)).map(String::as_str)
        }
        _ => None,
    }
}

fn read_value(value: &str, knob: &Knob) -> Option<f64> {
    if let KnobKind::Categorical { options } = &knob.kind {
        let want = normalize(value);
        return options.iter().position(|o| normalize(o) == want).map(|i| i as f64);
    }
    match Slot::of(knob) {
        Slot::Plain => parse_with_unit(value, &knob.unit),
        slot => {
            let spans = oklch_spans(value)?;
            let (s, e) = spans[slot.index()];
            parse_piece(slot, &value[s..e])
        }
    }
}

/// Byte spans, inside `value`, of the L, C and H tokens of an `oklch(L C H [/ A])` value.
fn oklch_spans(value: &str) -> Option<[(usize, usize); 3]> {
    let b = value.as_bytes();
    let lead = b.iter().take_while(|c| c.is_ascii_whitespace()).count();
    let end = value.trim_end().len();
    if end < lead + 7 || !b[lead..lead + 6].eq_ignore_ascii_case(b"oklch(") || b[end - 1] != b')' {
        return None;
    }
    let inner_end = end - 1;
    let mut i = lead + 6;
    let mut spans = Vec::with_capacity(3);
    while spans.len() < 3 {
        while i < inner_end && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let s = i;
        let mut piece = None;
        while i < inner_end && !b[i].is_ascii_whitespace() && b[i] != b'/' {
            if b[i] == b'(' {
                // `var(--name, N)`: the fallback number is the piece. calc() and friends are not readable.
                if !value[s..i].eq_ignore_ascii_case("var") {
                    return None;
                }
                let (span, close) = var_fallback(value, i, inner_end)?;
                piece = Some(span);
                i = close + 1;
                if i < inner_end && !b[i].is_ascii_whitespace() && b[i] != b'/' {
                    return None;
                }
                break;
            }
            i += 1;
        }
        if s == i || (spans.is_empty() && value[s..i].eq_ignore_ascii_case("from")) {
            return None;
        }
        spans.push(piece.unwrap_or((s, i)));
    }
    Some([spans[0], spans[1], spans[2]])
}

/// For `var(--name, N)` whose `(` is at `open`: the byte span of the fallback `N` and the index of the closing
/// `)`. `None` without a fallback, or when the fallback is not one plain token (a nested `var()` or `calc()`).
fn var_fallback(value: &str, open: usize, limit: usize) -> Option<((usize, usize), usize)> {
    let b = value.as_bytes();
    let close = open + 1 + value[open + 1..limit].find(')')?;
    let inner = &value[open + 1..close];
    if inner.contains('(') {
        return None;
    }
    let comma = inner.find(',')?;
    let fallback = &inner[comma + 1..];
    let lead = fallback.len() - fallback.trim_start().len();
    let start = open + 1 + comma + 1 + lead;
    let end = start + fallback.trim().len();
    if start == end || b[start..end].iter().any(|c| c.is_ascii_whitespace() || *c == b',') {
        return None;
    }
    Some(((start, end), close))
}

fn parse_piece(slot: Slot, token: &str) -> Option<f64> {
    match slot {
        Slot::L => match token.strip_suffix('%') {
            Some(n) => parse_with_unit(n, "").map(|v| v / 100.0),
            None => parse_with_unit(token, ""),
        },
        Slot::C => match token.strip_suffix('%') {
            Some(n) => parse_with_unit(n, "").map(|v| v / 100.0 * 0.4),
            None => parse_with_unit(token, ""),
        },
        Slot::H => parse_with_unit(token, "").or_else(|| parse_with_unit(token, "deg")),
        Slot::Plain => None,
    }
}

/// The new text of one piece, in the notation of the old one.
fn piece_text(slot: Slot, v: f64, old: Option<&str>) -> String {
    let old = old.unwrap_or("");
    match slot {
        Slot::L if old.ends_with('%') => format!("{}%", fmt_num(v * 100.0)),
        Slot::C if old.ends_with('%') => format!("{}%", fmt_num(v / 0.4 * 100.0)),
        Slot::H if old.to_ascii_lowercase().ends_with("deg") => format!("{}deg", fmt_num(v)),
        _ => fmt_num(v),
    }
}

/// A whole `oklch(L C H)` from the pieces the group provides and the default accent for the rest.
fn build_oklch(group: &[&Knob]) -> String {
    let defaults = default_knobs();
    let piece = |id: &str, slot: Slot| -> f64 {
        group
            .iter()
            .rev()
            .find(|k| Slot::of(k) == slot)
            .map(|k| k.value)
            .or_else(|| defaults.iter().find(|k| k.id.as_str() == id).map(|k| k.value))
            .unwrap_or(0.0)
    };
    format!(
        "oklch({} {} {})",
        fmt_num(piece("accent_l", Slot::L)),
        fmt_num(piece("accent_c", Slot::C)),
        fmt_num(piece("accent_h", Slot::H))
    )
}

fn is_oklch_group(group: &[&Knob]) -> bool {
    group.iter().any(|k| Slot::of(k) != Slot::Plain)
}

/// The value text for a variable that is not in the file yet.
fn fresh_value(group: &[&Knob]) -> String {
    if is_oklch_group(group) {
        return build_oklch(group);
    }
    group.first().map(|k| format_css(k, k.value)).unwrap_or_default()
}

/// The new value text for an existing declaration, or `None` if it already says the same thing.
fn rewrite(old: &str, group: &[&Knob]) -> Option<String> {
    if is_oklch_group(group) {
        let Some(spans) = oklch_spans(old) else {
            return Some(build_oklch(group));
        };
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        for slot in [Slot::L, Slot::C, Slot::H] {
            let Some(knob) = group.iter().rev().find(|k| Slot::of(k) == slot) else { continue };
            let (s, e) = spans[slot.index()];
            let token = &old[s..e];
            if parse_piece(slot, token).is_some_and(|v| close(v, knob.value)) {
                continue;
            }
            edits.push((s, e, piece_text(slot, knob.value, Some(token))));
        }
        if edits.is_empty() {
            return None;
        }
        let mut new = old.to_string();
        for (s, e, text) in edits.into_iter().rev() {
            new.replace_range(s..e, &text);
        }
        return Some(new);
    }
    let knob = group.first()?;
    let unchanged = match option_of(knob, knob.value) {
        Some(option) => normalize(old) == normalize(option),
        None => parse_with_unit(old, &knob.unit).is_some_and(|v| close(v, knob.value)),
    };
    if unchanged { None } else { Some(format_css(knob, knob.value)) }
}

/// Knobs that share a variable, in the order the variables first appear in `knobs`. Knobs with a
/// value that is not a number are left out.
fn group_by_var(knobs: &[Knob]) -> Vec<(&str, Vec<&Knob>)> {
    let mut groups: Vec<(&str, Vec<&Knob>)> = Vec::new();
    for knob in knobs {
        if !knob.value.is_finite() {
            tracing::warn!(knob = %knob.id, "skipping a knob whose value is not a number");
            continue;
        }
        match groups.iter_mut().find(|(var, _)| *var == knob.css_var) {
            Some((_, group)) => group.push(knob),
            None => groups.push((knob.css_var.as_str(), vec![knob])),
        }
    }
    groups
}

/// Returns `css` with the knobs' values written in.
///
/// Only the value bytes of the first declaration of each knob's variable change, and only when the
/// number really differs (`4.0px` stays when the knob says 4). Everything else is kept byte for
/// byte. Variables the file does not declare are added in one `:root` block at the end, in the
/// file's own line ending style. Writing the result again changes nothing.
pub fn write_tokens(css: &str, knobs: &[Knob]) -> String {
    let tf = read_tokens(css);
    let nl = tf.newline();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut missing: Vec<(&str, String)> = Vec::new();
    for (var, group) in group_by_var(knobs) {
        match tf.first(var) {
            Some(decl) => {
                if let Some(new) = rewrite(&decl.value, &group) {
                    edits.push((decl.start, decl.end, new));
                }
            }
            None => missing.push((var, fresh_value(&group))),
        }
    }
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = css.to_string();
    for (start, end, text) in edits {
        out.replace_range(start..end, &text);
    }
    if !missing.is_empty() {
        if !out.is_empty() {
            if !out.ends_with('\n') {
                out.push_str(nl);
            }
            out.push_str(nl);
        }
        out.push_str("/* Longhaul taste knobs, added because the token file did not declare them. */");
        out.push_str(nl);
        out.push_str(":root {");
        out.push_str(nl);
        for (var, value) in missing {
            out.push_str(&format!("  {var}: {value};{nl}"));
        }
        out.push('}');
        out.push_str(nl);
    }
    out
}

/// One `:root{--a:1px;--accent:oklch(0.8 0.1 90);}` rule with every knob's value, for rendering a
/// candidate without touching the token file. Empty when there are no knobs.
pub fn override_css(knobs: &[Knob]) -> String {
    let groups = group_by_var(knobs);
    if groups.is_empty() {
        return String::new();
    }
    let mut out = String::from(":root{");
    for (var, group) in groups {
        out.push_str(&format!("{var}:{};", fresh_value(&group)));
    }
    out.push('}');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_pattern_reads_signed_decimals_and_units() {
        assert_eq!(parse_with_unit("-0.015em", "em"), Some(-0.015));
        assert_eq!(parse_with_unit(" 8PX ", "px"), Some(8.0));
        assert_eq!(parse_with_unit(".5", ""), Some(0.5));
        assert_eq!(parse_with_unit("1e2", ""), Some(100.0));
        assert_eq!(parse_with_unit("8px", ""), None);
        assert_eq!(parse_with_unit("calc(1px + 2px)", "px"), None);
        assert_eq!(parse_with_unit("", ""), None);
    }

    #[test]
    fn oklch_spans_find_the_three_tokens() {
        let v = " oklch( 0.83  0.135 88deg / 0.5) ";
        let spans = oklch_spans(v).expect("spans");
        let toks: Vec<&str> = spans.iter().map(|(s, e)| &v[*s..*e]).collect();
        assert_eq!(toks, ["0.83", "0.135", "88deg"]);
        assert!(oklch_spans("oklch(from var(--x) l c h)").is_none());
        assert!(oklch_spans("oklch(var(--l) 0.1 20)").is_none());
        assert!(oklch_spans("oklch(0.1 0.2)").is_none());
        assert!(oklch_spans("rgb(1 2 3)").is_none());
        assert!(oklch_spans("oklch(0.1 / 0.2 3)").is_none(), "alpha before the three pieces");
    }

    #[test]
    fn comments_are_masked_but_offsets_stay_put() {
        let css = "a /* x */ b";
        let m = mask_comments(css);
        assert_eq!(m.len(), css.len());
        assert_eq!(&m[..], b"a         b");
        assert_eq!(mask_comments("\"/* no */\" /* yes */").iter().filter(|c| **c == b'*').count(), 2);
    }
}
