//! A scripted provider for kernel tests and the replay demo. Deterministic: no network, no processes.
//!
//! A [`Script`] is a list of [`Rule`]s. For each request the first rule whose `oid`, `role` and
//! `attempt` match (an unset field matches anything) decides the [`MockOutcome`]. `attempt` counts the
//! requests received for that obligation, starting at 1. An outcome can write files into the request's
//! `cwd` (so guards and oracles see real changes), sleep (virtual time under `tokio::time::pause`),
//! emit progress, and return any exit class, result, usage and quota. Every request is recorded.
//! A request no rule matches ends as `CliCrash` naming the obligation and attempt.

use std::collections::HashMap;
use std::path::{Component, Path};
use std::sync::Mutex;
use std::time::Duration;

use longhaul_core::{EpisodeResult, ExitClass, Oid, ProviderKind, QuotaSample, Role, Usage};

use crate::{BoxFuture, EpisodeOutcome, EpisodeRequest, ProgressEvent, ProgressSink, Provider};

/// What one scripted episode does.
#[derive(Clone, Debug, PartialEq)]
pub struct MockOutcome {
    pub exit: ExitClass,
    pub result: Option<EpisodeResult>,
    pub usage: Usage,
    /// Files to write, `(repository relative path, content)`. Written before the outcome returns.
    pub files: Vec<(String, String)>,
    pub final_text: String,
    /// Slept before returning (virtual under a paused tokio clock).
    pub sleep: Duration,
    pub quota: Vec<QuotaSample>,
    pub session_id: Option<String>,
    /// Progress labels, emitted in order.
    pub progress: Vec<String>,
}

impl MockOutcome {
    /// A clean episode with a summary.
    pub fn clean(summary: impl Into<String>) -> Self {
        let summary = summary.into();
        Self {
            exit: ExitClass::Clean,
            result: Some(EpisodeResult {
                summary: summary.clone(),
                ..EpisodeResult::default()
            }),
            usage: Usage::default(),
            files: Vec::new(),
            final_text: summary,
            sleep: Duration::ZERO,
            quota: Vec::new(),
            session_id: None,
            progress: Vec::new(),
        }
    }

    /// An episode that ends with `exit` and no result.
    pub fn exit(exit: ExitClass) -> Self {
        Self {
            exit,
            result: None,
            ..Self::clean("")
        }
    }

    pub fn with_file(mut self, path: impl Into<String>, content: impl Into<String>) -> Self {
        self.files.push((path.into(), content.into()));
        self
    }

    pub fn with_result(mut self, result: EpisodeResult) -> Self {
        self.result = Some(result);
        self
    }

    pub fn with_usage(mut self, usage: Usage) -> Self {
        self.usage = usage;
        self
    }

    pub fn with_sleep(mut self, d: Duration) -> Self {
        self.sleep = d;
        self
    }

    pub fn with_quota(mut self, q: QuotaSample) -> Self {
        self.quota.push(q);
        self
    }

    pub fn with_session(mut self, id: impl Into<String>) -> Self {
        self.session_id = Some(id.into());
        self
    }

    pub fn with_progress(mut self, label: impl Into<String>) -> Self {
        self.progress.push(label.into());
        self
    }
}

/// One script line. Unset fields match anything.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub oid: Option<Oid>,
    pub role: Option<Role>,
    /// 1 for the first request about the obligation.
    pub attempt: Option<u32>,
    pub outcome: MockOutcome,
}

/// An ordered list of rules; the first match wins.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Script {
    pub rules: Vec<Rule>,
}

impl Script {
    pub fn new() -> Self {
        Self::default()
    }

    /// Any request about `oid` on its `attempt`-th request.
    pub fn on_attempt(mut self, oid: impl Into<Oid>, attempt: u32, outcome: MockOutcome) -> Self {
        self.rules.push(Rule {
            oid: Some(oid.into()),
            role: None,
            attempt: Some(attempt),
            outcome,
        });
        self
    }

    /// Any request about `oid`.
    pub fn on_oid(mut self, oid: impl Into<Oid>, outcome: MockOutcome) -> Self {
        self.rules.push(Rule {
            oid: Some(oid.into()),
            role: None,
            attempt: None,
            outcome,
        });
        self
    }

    /// Any request for `role`.
    pub fn on_role(mut self, role: Role, outcome: MockOutcome) -> Self {
        self.rules.push(Rule {
            oid: None,
            role: Some(role),
            attempt: None,
            outcome,
        });
        self
    }

    /// Every request.
    pub fn otherwise(mut self, outcome: MockOutcome) -> Self {
        self.rules.push(Rule {
            oid: None,
            role: None,
            attempt: None,
            outcome,
        });
        self
    }

    fn pick(&self, req: &EpisodeRequest, attempt: u32) -> Option<&MockOutcome> {
        self.rules
            .iter()
            .find(|r| {
                r.oid.as_ref().is_none_or(|o| *o == req.oid)
                    && r.role.is_none_or(|ro| ro == req.role)
                    && r.attempt.is_none_or(|a| a == attempt)
            })
            .map(|r| &r.outcome)
    }
}

#[derive(Default)]
struct State {
    requests: Vec<EpisodeRequest>,
    attempts: HashMap<Oid, u32>,
}

/// The scripted provider.
pub struct MockProvider {
    script: Script,
    state: Mutex<State>,
}

impl MockProvider {
    pub fn new(script: Script) -> Self {
        Self {
            script,
            state: Mutex::new(State::default()),
        }
    }

    /// Every request received, in order.
    pub fn requests(&self) -> Vec<EpisodeRequest> {
        self.state
            .lock()
            .map(|s| s.requests.clone())
            .unwrap_or_default()
    }

    fn record(&self, req: &EpisodeRequest) -> u32 {
        let Ok(mut s) = self.state.lock() else {
            return 0;
        };
        s.requests.push(req.clone());
        let n = s.attempts.entry(req.oid.clone()).or_insert(0);
        *n += 1;
        *n
    }
}

/// A repository relative path that stays inside the folder.
fn safe_relative(p: &str) -> bool {
    let path = Path::new(p);
    !p.is_empty()
        && !p.contains(':')
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

impl Provider for MockProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Mock
    }

    fn run(&self, req: EpisodeRequest, sink: ProgressSink) -> BoxFuture<'_, EpisodeOutcome> {
        Box::pin(async move {
            let attempt = self.record(&req);
            let Some(o) = self.script.pick(&req, attempt).cloned() else {
                return EpisodeOutcome::failed(ExitClass::CliCrash {
                    detail: format!("mock: no rule for {} attempt {attempt}", req.oid),
                });
            };
            for label in &o.progress {
                sink(ProgressEvent::new(label.clone()));
            }
            if !o.sleep.is_zero() {
                tokio::time::sleep(o.sleep).await;
            }
            for (rel, content) in &o.files {
                if !safe_relative(rel) {
                    return EpisodeOutcome::failed(ExitClass::CliCrash {
                        detail: format!("mock: refused to write outside the folder: {rel}"),
                    });
                }
                let path = req.cwd.join(rel);
                if let Some(parent) = path.parent()
                    && let Err(e) = tokio::fs::create_dir_all(parent).await
                {
                    return EpisodeOutcome::failed(ExitClass::CliCrash {
                        detail: format!("mock: {e}"),
                    });
                }
                if let Err(e) = tokio::fs::write(&path, content).await {
                    return EpisodeOutcome::failed(ExitClass::CliCrash {
                        detail: format!("mock: {e}"),
                    });
                }
            }
            EpisodeOutcome {
                exit: o.exit,
                result: o.result,
                usage: o.usage,
                session_id: o.session_id.or(req.session),
                final_text: o.final_text,
                quota: o.quota,
                log_blob: None,
            }
        })
    }

    fn version(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async { Some("mock".to_string()) })
    }
}
