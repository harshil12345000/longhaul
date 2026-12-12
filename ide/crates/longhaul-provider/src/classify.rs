//! Exit classification (DESIGN 19.1 C-4).
//!
//! Adapters collect [`Signals`] while they parse a stream, then call [`classify`]. Structured events
//! decide first (`rate_limit_event`, `api_retry`, the `result` event, codex `turn.failed`), the exit
//! code and stderr second. Rules:
//!
//! - `Cancelled` and `Timeout` win over everything (the kernel ended the episode).
//! - A rejected rate limit event is `Limit`, even if a result followed.
//! - A successful result is `Clean`. The oracle, not this module, decides whether the work is good.
//! - An error result is `Limit`, `Auth` or `Network` when its text says so; running out of turns or
//!   budget is the episode's own doing and stays `Clean`; anything else is `CliCrash`.
//! - No result: auth text is `Auth`; a last `api_retry` for `rate_limit` is `Limit`; a last `api_retry`
//!   with a 5xx or no status, or network text, is `Network`; otherwise `CliCrash`. A process that ended
//!   with no result after retries gave up, so the last retry counts as exhausted.
//!
//! An infrastructure failure never classifies as `Clean`, and a fast failure with no result is
//! `CliCrash`, never `Clean`.

use std::sync::LazyLock;

use longhaul_core::ExitClass;
use regex::Regex;

/// The final result event of a stream (Claude `result`, Codex `turn.completed` or `turn.failed`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResultSignal {
    pub is_error: bool,
    /// Claude `subtype` (`success`, `error_max_turns`, ...); empty for Codex.
    pub subtype: String,
    /// The result text, or the error message.
    pub text: String,
}

/// The last `system/api_retry` event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RetrySignal {
    pub attempt: u32,
    pub max_retries: u32,
    pub status: Option<u16>,
    /// `rate_limit`, `overloaded`, `server_error`, ...
    pub error: Option<String>,
}

/// Everything classification looks at.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Signals {
    pub result: Option<ResultSignal>,
    /// A `rate_limit_event` with `status == "rejected"` arrived.
    pub limit_rejected: bool,
    /// Epoch seconds, from the most relevant rate limit event.
    pub limit_resets_at: Option<i64>,
    pub last_retry: Option<RetrySignal>,
    /// Structured error strings (assistant `error`, result `errors`, codex `error` messages).
    pub error_texts: Vec<String>,
    pub exit_code: Option<i32>,
    pub stderr: String,
    pub timed_out: bool,
    pub cancelled: bool,
    pub spawn_error: Option<String>,
}

static AUTH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b401\b|not logged in|invalid api key|authentication_error|authentication_failed|please run /login|oauth token (has )?expired|unauthorized|login required|please log ?in",
    )
    .expect("static regex") // a literal pattern, checked by the unit tests
});
static LIMIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)usage ?limit|usagelimitexceeded|limit reached|hit your (usage )?limit|rate_limit|rate limit|\b429\b|quota exceeded|credit balance is too low|out of credits",
    )
    .expect("static regex")
});
static NETWORK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)econnreset|enotfound|etimedout|econnrefused|eai_again|socket hang up|network error|connection error|connection reset|fetch failed|timed out|timeout|overloaded|stream disconnected|error sending request|dns error|\b(500|502|503|504|529)\b",
    )
    .expect("static regex")
});
/// The old Claude limit text carries the reset time: `Claude AI usage limit reached|1797354000`.
static LIMIT_EPOCH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"limit reached\|(\d{9,13})").expect("static regex"));

/// Classify an episode. See the module doc for the rules.
pub fn classify(s: &Signals) -> ExitClass {
    if s.cancelled {
        return ExitClass::Cancelled;
    }
    if s.timed_out {
        return ExitClass::Timeout;
    }
    if s.limit_rejected {
        return ExitClass::Limit {
            resets_at: s.limit_resets_at,
        };
    }
    if let Some(e) = &s.spawn_error {
        return ExitClass::CliCrash { detail: e.clone() };
    }
    match &s.result {
        Some(r) if !r.is_error => ExitClass::Clean,
        Some(r) => {
            let text = join(&[&r.subtype, &r.text], &s.error_texts);
            if LIMIT.is_match(&text) {
                ExitClass::Limit {
                    resets_at: resets_from_text(&text).or(s.limit_resets_at),
                }
            } else if AUTH.is_match(&text) {
                ExitClass::Auth
            } else if NETWORK.is_match(&text) {
                ExitClass::Network
            } else if r.subtype == "error_max_turns" || r.subtype == "error_max_budget_usd" {
                ExitClass::Clean
            } else {
                ExitClass::CliCrash {
                    detail: detail(s, &format!("{}: {}", r.subtype, r.text)),
                }
            }
        }
        None => {
            let text = join(&[&s.stderr], &s.error_texts);
            let retry = s.last_retry.as_ref();
            let retry_limit = retry
                .is_some_and(|r| r.error.as_deref() == Some("rate_limit") || r.status == Some(429));
            let retry_network = retry.is_some_and(|r| {
                !retry_limit && r.status.is_none_or(|st| (500..600).contains(&st))
            });
            if AUTH.is_match(&text) {
                ExitClass::Auth
            } else if retry_limit || LIMIT.is_match(&text) {
                ExitClass::Limit {
                    resets_at: resets_from_text(&text).or(s.limit_resets_at),
                }
            } else if retry_network || NETWORK.is_match(&text) {
                ExitClass::Network
            } else {
                let code = match s.exit_code {
                    Some(c) => format!("exit code {c}"),
                    None => "no exit code".to_string(),
                };
                ExitClass::CliCrash {
                    detail: detail(s, &format!("no result, {code}")),
                }
            }
        }
    }
}

fn join(parts: &[&String], extra: &[String]) -> String {
    let mut out = String::new();
    for p in parts.iter().copied().chain(extra.iter()) {
        out.push_str(p);
        out.push('\n');
    }
    out
}

fn resets_from_text(text: &str) -> Option<i64> {
    let n: i64 = LIMIT_EPOCH.captures(text)?.get(1)?.as_str().parse().ok()?;
    Some(normalize_epoch_secs(n))
}

/// Provider reset times are epoch seconds; accept milliseconds too.
pub fn normalize_epoch_secs(n: i64) -> i64 {
    if n > 100_000_000_000 { n / 1000 } else { n }
}

/// A short crash detail: the reason plus the last stderr line, at most 300 characters.
fn detail(s: &Signals, head: &str) -> String {
    let last = s
        .stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let mut d = if last.is_empty() {
        head.to_string()
    } else {
        format!("{head}; {last}")
    };
    if d.chars().count() > 300 {
        d = d.chars().take(300).collect::<String>() + "...";
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn ok_result() -> Option<ResultSignal> {
        Some(ResultSignal {
            is_error: false,
            subtype: "success".into(),
            text: "done".into(),
        })
    }
    fn err_result(subtype: &str, text: &str) -> Option<ResultSignal> {
        Some(ResultSignal {
            is_error: true,
            subtype: subtype.into(),
            text: text.into(),
        })
    }

    #[test]
    fn statics_compile() {
        assert!(AUTH.is_match("Invalid API key"));
        assert!(LIMIT.is_match("usage limit"));
        assert!(NETWORK.is_match("ECONNRESET"));
        assert!(LIMIT_EPOCH.is_match("limit reached|1797354000"));
    }

    #[test]
    fn clean_result_is_clean() {
        assert_eq!(
            classify(&Signals {
                result: ok_result(),
                ..Default::default()
            }),
            ExitClass::Clean
        );
    }

    #[test]
    fn clean_result_with_nonzero_exit_is_still_clean() {
        let s = Signals {
            result: ok_result(),
            exit_code: Some(1),
            ..Default::default()
        };
        assert_eq!(classify(&s), ExitClass::Clean);
    }

    #[test]
    fn rejected_limit_beats_a_result() {
        let s = Signals {
            result: ok_result(),
            limit_rejected: true,
            limit_resets_at: Some(1_797_354_000),
            ..Default::default()
        };
        assert_eq!(
            classify(&s),
            ExitClass::Limit {
                resets_at: Some(1_797_354_000)
            }
        );
    }

    #[test]
    fn error_results_by_text() {
        let auth = Signals {
            result: err_result("success", "Invalid API key · Please run /login"),
            ..Default::default()
        };
        assert_eq!(classify(&auth), ExitClass::Auth);
        let lim = Signals {
            result: err_result("success", "Claude AI usage limit reached|1797354000"),
            ..Default::default()
        };
        assert_eq!(
            classify(&lim),
            ExitClass::Limit {
                resets_at: Some(1_797_354_000)
            }
        );
        let net = Signals {
            result: err_result("error_during_execution", "API Error: 529 overloaded"),
            ..Default::default()
        };
        assert_eq!(classify(&net), ExitClass::Network);
    }

    #[test]
    fn running_out_of_turns_or_budget_is_the_episodes_own_failure() {
        for sub in ["error_max_turns", "error_max_budget_usd"] {
            let s = Signals {
                result: err_result(sub, ""),
                ..Default::default()
            };
            assert_eq!(classify(&s), ExitClass::Clean, "{sub}");
        }
    }

    #[test]
    fn unknown_error_result_is_a_crash() {
        let s = Signals {
            result: err_result("error_during_execution", "something odd"),
            ..Default::default()
        };
        assert!(matches!(classify(&s), ExitClass::CliCrash { .. }));
    }

    #[test]
    fn no_result_cases() {
        let retry = |error: &str, status: Option<u16>| Signals {
            last_retry: Some(RetrySignal {
                attempt: 10,
                max_retries: 10,
                status,
                error: Some(error.into()),
            }),
            exit_code: Some(1),
            ..Default::default()
        };
        assert!(matches!(
            classify(&retry("rate_limit", Some(429))),
            ExitClass::Limit { .. }
        ));
        assert_eq!(
            classify(&retry("server_error", Some(503))),
            ExitClass::Network
        );
        assert_eq!(classify(&retry("connection", None)), ExitClass::Network);
        let auth = Signals {
            stderr: "Error: Not logged in".into(),
            exit_code: Some(1),
            ..Default::default()
        };
        assert_eq!(classify(&auth), ExitClass::Auth);
        let net = Signals {
            stderr: "getaddrinfo ENOTFOUND api.anthropic.com".into(),
            exit_code: Some(1),
            ..Default::default()
        };
        assert_eq!(classify(&net), ExitClass::Network);
        let crash = Signals {
            stderr: "thread main panicked".into(),
            exit_code: Some(101),
            ..Default::default()
        };
        assert!(
            matches!(classify(&crash), ExitClass::CliCrash { detail } if detail.contains("101") && detail.contains("panicked"))
        );
        let silent = Signals {
            exit_code: Some(0),
            ..Default::default()
        };
        assert!(matches!(classify(&silent), ExitClass::CliCrash { .. }));
    }

    #[test]
    fn cancel_and_timeout_win() {
        let s = Signals {
            result: ok_result(),
            timed_out: true,
            ..Default::default()
        };
        assert_eq!(classify(&s), ExitClass::Timeout);
        let s = Signals {
            result: ok_result(),
            timed_out: true,
            cancelled: true,
            ..Default::default()
        };
        assert_eq!(classify(&s), ExitClass::Cancelled);
    }

    #[test]
    fn epoch_millis_are_normalized() {
        assert_eq!(normalize_epoch_secs(1_797_354_000_000), 1_797_354_000);
        assert_eq!(normalize_epoch_secs(1_797_354_000), 1_797_354_000);
    }

    proptest! {
        /// Whatever else is in the signals, an infrastructure marker never yields Clean.
        #[test]
        fn infrastructure_failures_are_never_clean(
            timed_out: bool, cancelled: bool, rejected: bool, spawn_fail: bool,
            has_result: bool, is_error: bool, code in proptest::option::of(-1i32..300),
            stderr in "[a-zA-Z0-9 :]{0,40}",
        ) {
            let s = Signals {
                result: has_result.then(|| ResultSignal { is_error, subtype: "success".into(), text: String::new() }),
                limit_rejected: rejected,
                exit_code: code,
                stderr,
                timed_out,
                cancelled,
                spawn_error: spawn_fail.then(|| "missing".to_string()),
                ..Default::default()
            };
            let infra = timed_out || cancelled || rejected || spawn_fail || !has_result;
            if infra {
                prop_assert_ne!(classify(&s), ExitClass::Clean);
            }
        }
    }
}
