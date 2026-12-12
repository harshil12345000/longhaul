//! Kernel configuration: [`KernelCfg`] and the provider table [`Providers`].

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use longhaul_core::{Caps, Effort, ModelSpec, ProviderKind, Routing};
use longhaul_logic::ProjectFrame;
use longhaul_provider::Provider;
use longhaul_safety::oracle::{Runner, RunnerCfg};
use longhaul_store::{Clock, Redactor, SystemClock};

/// One provider per kind. Cheap to clone.
#[derive(Clone, Default)]
pub struct Providers {
    map: HashMap<ProviderKind, Arc<dyn Provider>>,
}

impl std::fmt::Debug for Providers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.map.keys()).finish()
    }
}

impl Providers {
    /// No providers.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add (or replace) the provider of `p.kind()`.
    pub fn with(mut self, p: Arc<dyn Provider>) -> Self {
        self.map.insert(p.kind(), p);
        self
    }

    /// The provider of `kind`, if configured.
    pub fn get(&self, kind: ProviderKind) -> Option<Arc<dyn Provider>> {
        self.map.get(&kind).cloned()
    }

    /// The configured kinds, in a fixed order.
    pub fn kinds(&self) -> Vec<ProviderKind> {
        let mut k: Vec<ProviderKind> = self.map.keys().copied().collect();
        k.sort_by_key(|k| format!("{k:?}"));
        k
    }
}

/// Toolchain variables oracles and episodes may see in addition to the base set (DESIGN 19.1 C-3: nothing else of
/// the kernel's environment is inherited).
pub const TOOLCHAIN_ENV: &[&str] = &[
    "NODE_OPTIONS",
    "NODE_PATH",
    "NVM_HOME",
    "NVM_SYMLINK",
    "PNPM_HOME",
    "npm_config_cache",
    "RUSTFLAGS",
    "CARGO_TARGET_DIR",
    "GOPATH",
    "GOROOT",
    "JAVA_HOME",
    "PYTHONPATH",
    "VIRTUAL_ENV",
    "HOME",
];

/// Everything the kernel needs. Build it with [`KernelCfg::new`] and change the fields you need.
#[derive(Clone)]
pub struct KernelCfg {
    /// The ledger and blobs live here (`longhaul.db`, `blobs/`). Never inside the repository being worked on.
    pub data_dir: PathBuf,
    pub providers: Providers,
    /// Stamps ledger records and provider pause deadlines.
    pub clock: Arc<dyn Clock>,
    /// Runs oracle commands. Its redactor and `env_allow` apply to every check.
    pub runner: Runner,
    /// The built in redactor (the store adds each run's own patterns on top).
    pub redactor: Arc<Redactor>,
    /// Caps for `CreateRun` without caps.
    pub default_caps: Caps,
    /// Routing for `CreateRun` without routing.
    pub default_routing: Routing,
    /// Bash patterns builders may run, besides the plan's own oracle commands.
    pub allowed_commands: Vec<String>,
    /// Charter, repository map and style rules given to every closure.
    pub project: ProjectFrame,
    /// How long one episode may run before its process tree is killed.
    pub lease: Duration,
    /// How long a provider is paused after an infrastructure failure when it gave no reset time.
    pub provider_backoff: Duration,
    /// Infrastructure failures a provider may have in one run before the run stops.
    pub provider_failures_max: u32,
    /// Refinement depth of a root obligation.
    pub root_rank: u8,
    /// Characters of mail (layer 5b) in a closure.
    pub mail_cap_chars: usize,
    /// Allow a repository that contains or is inside the Longhaul source checkout. Defaults to
    /// `LONGHAUL_ALLOW_SELF=1` in the environment.
    pub allow_self: bool,
}

impl std::fmt::Debug for KernelCfg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KernelCfg").field("data_dir", &self.data_dir).field("providers", &self.providers).finish_non_exhaustive()
    }
}

/// Caps used when the owner gives none.
pub fn default_caps() -> Caps {
    Caps {
        max_episodes: 60,
        max_tokens: 5_000_000,
        max_wall_minutes: Some(8 * 60),
        max_steer_fuel: 6,
        attempts_per_obligation: 3,
        escalations_per_obligation: 1,
        reopens_per_obligation: 2,
    }
}

fn claude(model: &str, effort: Effort) -> ModelSpec {
    ModelSpec { provider: ProviderKind::Claude, model: model.into(), effort: Some(effort) }
}

fn codex(effort: Effort) -> ModelSpec {
    ModelSpec { provider: ProviderKind::Codex, model: "gpt-5-codex".into(), effort: Some(effort) }
}

/// The static ladder (DESIGN 19.1 C-7): Claude builds, the other family reviews.
pub fn default_routing() -> Routing {
    Routing {
        planner: vec![claude("opus", Effort::High)],
        builder: vec![claude("sonnet", Effort::Medium), claude("opus", Effort::High)],
        reviewer: vec![codex(Effort::High), claude("opus", Effort::High)],
        judge: vec![claude("haiku", Effort::Low), codex(Effort::Low)],
        navigator: vec![claude("opus", Effort::High)],
        critic: vec![codex(Effort::Medium)],
    }
}

/// Routing that only uses the mock provider (tests, the demo command line).
pub fn mock_routing() -> Routing {
    let m = ModelSpec { provider: ProviderKind::Mock, model: "mock".into(), effort: None };
    Routing {
        planner: vec![m.clone()],
        builder: vec![m.clone()],
        reviewer: vec![],
        judge: vec![],
        navigator: vec![],
        critic: vec![],
    }
}

impl KernelCfg {
    /// Defaults: the system clock, a runner with the built in redactor and [`TOOLCHAIN_ENV`], [`default_caps`],
    /// [`default_routing`], a 30 minute lease, a 5 minute provider backoff.
    pub fn new(data_dir: PathBuf, providers: Providers) -> KernelCfg {
        // Infallible: with no extra patterns only longhaul-store's constant built in patterns are compiled, and its own
        // tests compile them.
        let redactor = Arc::new(Redactor::new(&[]).expect("the built in redaction patterns compile"));
        let r = redactor.clone();
        let mut runner_cfg = RunnerCfg::new(Arc::new(move |s: &str| r.apply(s)));
        runner_cfg.env_allow = TOOLCHAIN_ENV.iter().map(|s| s.to_string()).collect();
        KernelCfg {
            data_dir,
            providers,
            clock: Arc::new(SystemClock),
            runner: Runner::new(runner_cfg),
            redactor,
            default_caps: default_caps(),
            default_routing: default_routing(),
            allowed_commands: vec!["git status*".into(), "git diff*".into(), "git log*".into()],
            project: ProjectFrame::default(),
            lease: Duration::from_secs(30 * 60),
            provider_backoff: Duration::from_secs(5 * 60),
            provider_failures_max: 5,
            root_rank: 3,
            mail_cap_chars: 6_000,
            allow_self: std::env::var("LONGHAUL_ALLOW_SELF").is_ok_and(|v| v == "1"),
        }
    }
}
