//! Secret redaction (DESIGN 19.1 C-3): nothing that looks like a credential reaches the ledger, the blob
//! store or the screen.
//!
//! - [`Redactor::new`]: the built in patterns plus a run's own regexes (`RunConfig.redact`).
//! - [`Redactor::apply`]: replace every match with `[redacted]`. Idempotent.
//! - [`Redactor::contains_secret`]: would `apply` change this text?
//! - [`Redactor::apply_json`]: redact every string inside a JSON value, and every string value whose key
//!   names a secret (`password`, `api_key`, `client_secret`, ...).
//!
//! Built in patterns: private key blocks, `Authorization:` headers, `KEY=VALUE` lines whose upper case key
//! names a secret, `password=` / `token=` / `secret=` / `api_key=` pairs, `Bearer` tokens, `sk-` API keys,
//! GitHub tokens (`ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`, `github_pat_`) and AWS access key ids.

use regex::{NoExpand, Regex};
use serde_json::Value;

use crate::error::{Error, Result};

/// What a secret is replaced with.
pub const REDACTED: &str = "[redacted]";

/// Built in rules: pattern and replacement. Order matters: whole-line rules run before token rules so a
/// header line is replaced as a unit.
const BUILTIN: &[(&str, &str)] = &[
    // PEM private key blocks, also when the END line is missing (a truncated paste).
    (r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)", REDACTED),
    // HTTP authorization headers: keep the header name, drop the rest of the line.
    (r"(?i)\b((?:proxy-)?authorization)[ \t]*:[ \t]*[^\r\n]+", "${1}: [redacted]"),
    // Environment style lines: `export STRIPE_SECRET_KEY=...`, `DATABASE_PASSWORD = ...`.
    (
        r"(?m)^([ \t]*(?:export[ \t]+)?[A-Z0-9_]*(?:SECRET|TOKEN|PASSWORD|PASSWD|API_?KEY|PRIVATE_?KEY|ACCESS_?KEY|CREDENTIALS?)[A-Z0-9_]*)[ \t]*=[ \t]*[^\r\n]+",
        "${1}=[redacted]",
    ),
    // Query string and CLI pairs: `password=...`, `access_token=...`, `api_key="..."`.
    (
        r#"(?i)\b([a-z0-9_\-]*(?:password|passwd|token|secret|api[_\-]?key))=("[^"]*"|'[^']*'|[^\s&,;"']+)"#,
        "${1}=[redacted]",
    ),
    (r"(?i)\b(bearer)[ \t]+[A-Za-z0-9\-._~+/]{8,}=*", "${1} [redacted]"),
    (r"\bsk-[A-Za-z0-9_\-]{16,}", REDACTED),
    (r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}", REDACTED),
    (r"\bgithub_pat_[A-Za-z0-9_]{20,}", REDACTED),
    (r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", REDACTED),
];

/// JSON keys whose string values are always secrets, whatever they look like.
const SECRET_KEY: &str = r"(?i)^(?:[a-z0-9]+[_\-])*(?:password|passwd|secret|token|api[_\-]?key|apikey|access[_\-]?key|private[_\-]?key|authorization|credentials?)$";

#[derive(Clone, Debug)]
struct Rule {
    re: Regex,
    replacement: String,
    /// The replacement names capture groups (`${1}`); custom patterns never do.
    expand: bool,
}

/// Replaces secrets in text. Cheap to clone; compile once per run and reuse.
#[derive(Clone, Debug)]
pub struct Redactor {
    rules: Vec<Rule>,
    secret_key: Regex,
}

fn compile(pattern: &str) -> Result<Regex> {
    Regex::new(pattern).map_err(|e| Error::Pattern { pattern: pattern.to_string(), source: Box::new(e) })
}

impl Redactor {
    /// The built in patterns plus `extra_regexes` (each match becomes `[redacted]`).
    /// Fails on a pattern that does not compile, naming it.
    pub fn new(extra_regexes: &[String]) -> Result<Redactor> {
        let mut rules = Vec::with_capacity(BUILTIN.len() + extra_regexes.len());
        for (pattern, replacement) in BUILTIN {
            rules.push(Rule { re: compile(pattern)?, replacement: (*replacement).to_string(), expand: true });
        }
        for pattern in extra_regexes {
            rules.push(Rule { re: compile(pattern)?, replacement: REDACTED.to_string(), expand: false });
        }
        Ok(Redactor { rules, secret_key: compile(SECRET_KEY)? })
    }

    /// `text` with every secret replaced. Applying it twice gives the same result as once.
    pub fn apply(&self, text: &str) -> String {
        let mut out = text.to_string();
        for rule in &self.rules {
            let replaced = if rule.expand {
                rule.re.replace_all(&out, rule.replacement.as_str())
            } else {
                rule.re.replace_all(&out, NoExpand(&rule.replacement))
            };
            if let std::borrow::Cow::Owned(s) = replaced {
                out = s;
            }
        }
        out
    }

    /// True when `text` holds something [`apply`](Self::apply) would replace.
    pub fn contains_secret(&self, text: &str) -> bool {
        self.apply(text) != text
    }

    /// Redact every string in `value` in place. A string under a key that names a secret
    /// (`"password": "..."`) is replaced whole.
    pub fn apply_json(&self, value: &mut Value) {
        match value {
            Value::String(s) => {
                let red = self.apply(s);
                if red != *s {
                    *s = red;
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|v| self.apply_json(v)),
            Value::Object(map) => {
                for (key, v) in map.iter_mut() {
                    match v {
                        Value::String(s) if self.secret_key.is_match(key) && s != REDACTED => {
                            *s = REDACTED.to_string();
                        }
                        _ => self.apply_json(v),
                    }
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_walk_redacts_nested_strings_and_secret_keys() {
        let r = Redactor::new(&[]).unwrap();
        let mut v = json!({
            "a": [{ "b": "key sk-abcdefghijklmnopqrstu" }],
            "client_secret": "plain",
            "max_tokens": 5,
            "note": "fine",
        });
        r.apply_json(&mut v);
        assert_eq!(v["a"][0]["b"], "key [redacted]");
        assert_eq!(v["client_secret"], REDACTED);
        assert_eq!(v["max_tokens"], 5);
        assert_eq!(v["note"], "fine");
    }

    #[test]
    fn custom_patterns_are_literal_replacements() {
        let r = Redactor::new(&["(acme)-\\d+".to_string()]).unwrap();
        assert_eq!(r.apply("x acme-1 y"), "x [redacted] y");
    }

    #[test]
    fn bad_patterns_are_named() {
        let err = Redactor::new(&["(".to_string()]).unwrap_err();
        assert!(err.to_string().contains("\"(\""), "{err}");
    }

    #[test]
    fn crlf_lines_keep_their_ending() {
        let r = Redactor::new(&[]).unwrap();
        assert_eq!(r.apply("API_TOKEN=abc\r\nNEXT=1"), "API_TOKEN=[redacted]\r\nNEXT=1");
    }
}
