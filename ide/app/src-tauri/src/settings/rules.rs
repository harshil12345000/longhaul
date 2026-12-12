//! Clamp ranges and validation rules for [`Settings`](crate::dto::Settings).
//!
//! Numbers are clamped on the JSON form (before typed deserialization) so that an absurd value such as
//! `18446744073709551615` becomes the range maximum instead of a parse error. Enums, URLs and model names
//! are checked on the typed form: [`problems`] lists what is wrong, [`repair`] swaps each broken field for its
//! default (used when loading a file someone edited by hand).

use serde_json::Value;

use super::defaults::default_settings;
use crate::dto::Settings;

/// One numeric field and the range it is clamped to.
struct Range {
    section: &'static str,
    key: &'static str,
    min: f64,
    max: f64,
    integer: bool,
}

const fn int(section: &'static str, key: &'static str, min: f64, max: f64) -> Range {
    Range { section, key, min, max, integer: true }
}

const fn float(section: &'static str, key: &'static str, min: f64, max: f64) -> Range {
    Range { section, key, min, max, integer: false }
}

const RANGES: &[Range] = &[
    float("appearance", "ui_font_size", 11.0, 20.0),
    float("appearance", "code_font_size", 9.0, 28.0),
    float("appearance", "accent_hue", 0.0, 360.0),
    float("appearance", "zoom", 0.5, 2.0),
    int("runs", "max_episodes", 1.0, 10_000.0),
    int("runs", "max_tokens", 10_000.0, 1_000_000_000.0),
    int("runs", "max_wall_minutes", 1.0, 10_080.0),
    int("runs", "attempts_per_obligation", 1.0, 10.0),
    int("runs", "escalations_per_obligation", 0.0, 5.0),
    int("runs", "reopens_per_obligation", 0.0, 10.0),
    int("runs", "steer_fuel", 0.0, 100.0),
    float("terminal", "font_size", 8.0, 32.0),
    int("terminal", "scrollback", 100.0, 100_000.0),
    float("editor", "font_size", 9.0, 32.0),
    int("editor", "tab_size", 1.0, 8.0),
    int("storage", "blob_gc_days", 1.0, 3650.0),
];

/// Clamp every known numeric field of a settings document in place. Fields that are missing or are not
/// numbers are left alone (typed deserialization reports the second case).
pub fn clamp_numbers(doc: &mut Value) {
    for r in RANGES {
        let Some(slot) = doc.get_mut(r.section).and_then(|s| s.get_mut(r.key)) else { continue };
        let Some(n) = slot.as_f64() else { continue };
        let clamped = n.clamp(r.min, r.max);
        *slot = if r.integer {
            Value::from(clamped.round() as u64)
        } else {
            serde_json::Number::from_f64(clamped).map(Value::Number).unwrap_or(Value::Null)
        };
    }
}

/// A broken field: where it is and what is wrong, in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Dotted path such as `appearance.theme`.
    pub path: &'static str,
    /// What is wrong, in plain words.
    pub why: String,
}

struct Rule {
    path: &'static str,
    why: &'static str,
    ok: fn(&Settings) -> bool,
}

fn one_of(value: &str, allowed: &[&str]) -> bool {
    allowed.contains(&value)
}

/// A short single line: no control characters, at most `max` characters.
fn clean_line(value: &str, max: usize) -> bool {
    value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn model_name(value: &str) -> bool {
    !value.trim().is_empty() && clean_line(value, 100)
}

fn http_url(value: &str) -> bool {
    match tauri::Url::parse(value) {
        Ok(url) => matches!(url.scheme(), "http" | "https") && url.host_str().is_some() && value.len() <= 2048,
        Err(_) => false,
    }
}

fn search_template(value: &str) -> bool {
    (value.contains("{query}") || value.contains("%s"))
        // The template is not a valid URL until the placeholder is filled in, so test it with one.
        && http_url(&value.replace("{query}", "x").replace("%s", "x"))
}

/// The phone ping address: empty (off), or a short http or https address with no spaces in it.
fn webhook_address(value: &str) -> bool {
    value.is_empty()
        || (value.chars().count() <= WEBHOOK_MAX_LEN
            && !value.chars().any(|c| c.is_whitespace() || c.is_control())
            // `https:///x` is read by browsers as `https://x`: refuse the odd spelling instead of guessing.
            && value.split_once("://").is_some_and(|(_, rest)| !rest.starts_with('/'))
            && http_url(value))
}

/// Longest `notifications.webhook_url`, in characters.
pub const WEBHOOK_MAX_LEN: usize = 2048;

const RULES: &[Rule] = &[
    Rule { path: "appearance.theme", why: "must be dark, light or system", ok: |s| one_of(&s.appearance.theme, &["dark", "light", "system"]) },
    Rule { path: "appearance.density", why: "must be comfortable or compact", ok: |s| one_of(&s.appearance.density, &["comfortable", "compact"]) },
    Rule {
        path: "providers.default_effort",
        why: "must be empty, low, medium, high, xhigh or max",
        ok: |s| one_of(&s.providers.default_effort, &["", "low", "medium", "high", "xhigh", "max"]),
    },
    Rule {
        path: "providers.default_permission_mode",
        why: "must be default, acceptEdits, plan, auto or dontAsk",
        ok: |s| one_of(&s.providers.default_permission_mode, &["default", "acceptEdits", "plan", "auto", "dontAsk"]),
    },
    Rule { path: "providers.default_chat_model", why: "must be a model name", ok: |s| model_name(&s.providers.default_chat_model) },
    Rule {
        path: "providers.fallback_model",
        why: "must be empty or a model name",
        ok: |s| s.providers.fallback_model.is_empty() || model_name(&s.providers.fallback_model),
    },
    Rule { path: "providers.claude_path", why: "must be a single line path", ok: |s| clean_line(&s.providers.claude_path, 1024) },
    Rule { path: "providers.codex_path", why: "must be a single line path", ok: |s| clean_line(&s.providers.codex_path, 1024) },
    Rule { path: "runs.planner_model", why: "must be a model name", ok: |s| model_name(&s.runs.planner_model) },
    Rule { path: "runs.builder_model", why: "must be a model name", ok: |s| model_name(&s.runs.builder_model) },
    Rule { path: "runs.reviewer_model", why: "must be a model name", ok: |s| model_name(&s.runs.reviewer_model) },
    Rule {
        path: "runs.judge_models",
        why: "needs between 1 and 8 model names",
        ok: |s| (1..=8).contains(&s.runs.judge_models.len()) && s.runs.judge_models.iter().all(|m| model_name(m)),
    },
    Rule {
        path: "runs.allowed_commands",
        why: "needs short single line patterns, at most 200",
        ok: |s| s.runs.allowed_commands.len() <= 200 && s.runs.allowed_commands.iter().all(|c| !c.trim().is_empty() && clean_line(c, 200)),
    },
    Rule { path: "terminal.shell", why: "must be a single line path", ok: |s| clean_line(&s.terminal.shell, 1024) },
    Rule { path: "terminal.font_family", why: "must be a single line", ok: |s| clean_line(&s.terminal.font_family, 300) },
    Rule { path: "browser.home_url", why: "must be a web address starting with http or https", ok: |s| http_url(&s.browser.home_url) },
    Rule {
        path: "browser.search_url",
        why: "must be an http or https address containing {query}",
        ok: |s| search_template(&s.browser.search_url),
    },
    Rule {
        path: "notifications.webhook_url",
        why: "must be empty (off) or an http or https web address of at most 2048 characters, without spaces",
        ok: |s| webhook_address(&s.notifications.webhook_url),
    },
    Rule { path: "storage.data_dir", why: "must be a single line path", ok: |s| clean_line(&s.storage.data_dir, 1024) },
    Rule {
        path: "storage.log_level",
        why: "must be error, warn, info, debug or trace",
        ok: |s| one_of(&s.storage.log_level, &["error", "warn", "info", "debug", "trace"]),
    },
];

/// Everything wrong with `s`, empty when it is fine. Keybinding rows are checked in [`merge_keybindings`].
pub fn problems(s: &Settings) -> Vec<Problem> {
    RULES.iter().filter(|r| !(r.ok)(s)).map(|r| Problem { path: r.path, why: r.why.to_string() }).collect()
}

/// Trim and tidy what can be tidied without changing the meaning: surrounding spaces on strings that are
/// names or patterns, blank and repeated command patterns.
pub fn normalize(s: &mut Settings) {
    for m in [
        &mut s.providers.default_chat_model,
        &mut s.providers.fallback_model,
        &mut s.runs.planner_model,
        &mut s.runs.builder_model,
        &mut s.runs.reviewer_model,
        &mut s.providers.claude_path,
        &mut s.providers.codex_path,
        &mut s.terminal.shell,
        &mut s.browser.home_url,
        &mut s.browser.search_url,
        &mut s.notifications.webhook_url,
        &mut s.storage.data_dir,
    ] {
        let trimmed = m.trim();
        if trimmed.len() != m.len() {
            *m = trimmed.to_string();
        }
    }
    for m in &mut s.runs.judge_models {
        *m = m.trim().to_string();
    }
    for a in &mut s.providers.accounts {
        a.label = a.label.trim().to_string();
    }
    let mut seen = std::collections::HashSet::new();
    s.runs.allowed_commands = s
        .runs
        .allowed_commands
        .iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty() && seen.insert(c.clone()))
        .collect();
}

/// Replace every broken field of `s` with its default. Used for files edited by hand.
pub fn repair(s: &mut Settings) {
    let bad = problems(s);
    if bad.is_empty() {
        return;
    }
    let defaults = serde_json::to_value(default_settings()).unwrap_or(Value::Null);
    let Ok(mut doc) = serde_json::to_value(&*s) else { return };
    for p in &bad {
        let pointer = format!("/{}", p.path.replace('.', "/"));
        if let (Some(slot), Some(good)) = (doc.pointer_mut(&pointer), defaults.pointer(&pointer)) {
            *slot = good.clone();
        }
    }
    if let Ok(fixed) = serde_json::from_value::<Settings>(doc) {
        *s = fixed;
    }
}

/// Problems with `providers.accounts` (see [`crate::accounts::entries_problems`]). `root` is
/// `<data folder>/accounts`; account folders must be exactly `<root>/<id>`.
pub fn account_problems(s: &Settings, root: Option<&std::path::Path>) -> Vec<Problem> {
    crate::accounts::entries_problems(&s.providers.accounts, root)
        .into_iter()
        .map(|why| Problem { path: "providers.accounts", why: format!(": {why}") })
        .collect()
}

/// Keeps only the valid account entries (a hand edited file), and trims labels.
pub fn repair_accounts(s: &mut Settings, root: Option<&std::path::Path>) {
    for a in &mut s.providers.accounts {
        a.label = a.label.trim().to_string();
    }
    s.providers.accounts = crate::accounts::keep_valid(&s.providers.accounts, root);
}

/// The error text for a failed strict check: one sentence per broken field.
pub fn describe(problems: &[Problem]) -> String {
    problems.iter().map(|p| format!("{} {}", p.path, p.why)).collect::<Vec<_>>().join("; ")
}
