//! `longhaul`: the headless command line.
//!
//! - `run --repo <path> --plan <plan.json> [--provider mock|claude|codex] [--data-dir <dir>] [--mock-script <file>]`:
//!   a headless run. Prints the worst case first, then one plain line per retire, restore and park, then a summary.
//! - `plan --repo <path> --goal <text> [--context-file <file>] [--provider claude|codex|mock] [--data-dir <dir>]`:
//!   creates a run and has a read only planner draft its plan (`DraftPlan`). Prints every task with its check
//!   command, pins and changed files, or the named reason the plan could not be used. Never approves and runs no
//!   check: the run waits in plan review for the owner ("Test checks", then approve, in the app).
//! - `demo --out <file>`: writes the demo ledger, as JSON lines when the name ends in `.jsonl`, otherwise as a
//!   ledger data folder (`<out>/longhaul.db`).
//! - `bound --plan <plan.json>`: prints the worst case.
//! - `verify-ledger --data-dir <dir> --run <id>`: walks the hash chain.
//! - `replay --data-dir <dir> --run <id>`: prints the fold at the end, with the cost.
//! - `digest --data-dir <dir> --run <id> [--json]`: the morning digest (proofs with the red output on base, the
//!   landing commit and its passing output, actuals with the cost, checkpoints, the Why list).
//!
//! A plan's `routing`, when given, replaces the built in ladder of `--provider` (and is recorded in `run_created`); a
//! plan field the command line does not know is refused. `LONGHAUL_CLAUDE_BIN` picks the Claude Code binary (or a
//! node script), as in the app. `run` and `replay` print what the run cost, or "cost not reported".
//!
//! Exit codes: 0 ok, 1 the run stopped or left parked work (or the ledger is broken), 2 usage (bad arguments, a
//! file that cannot be read, a repository the kernel refuses).
//!
//! A plan file is `{"goal": "...", "caps": {...}?, "drafts": [ObligationDraft...]}` or a bare array of drafts. A mock
//! script is a JSON array of rules `{"oid"?, "role"?, "attempt"?, "files"?: [[path, content]], "summary"?, "exit"?}`
//! where `exit` is `clean` (the default), `timeout`, `network`, `auth` or `crash`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use clap::{Parser, Subcommand, ValueEnum};
use longhaul_core::api::{Command, KernelEvent, RunStatus};
use longhaul_core::*;
use longhaul_kernel::provider::{ClaudeCfg, ClaudeProvider, CodexCfg, CodexProvider, MockOutcome, MockProvider, Rule, Script};
use longhaul_kernel::{Kernel, KernelCfg, Providers};
use longhaul_store::{ManualClock, Store};
use serde::Deserialize;

#[derive(Parser)]
#[command(name = "longhaul", about = "Longhaul: an obligation driven agent kernel", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ProviderArg {
    Mock,
    Claude,
    Codex,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run a plan headless on a repository.
    Run {
        #[arg(long)]
        repo: PathBuf,
        #[arg(long)]
        plan: PathBuf,
        #[arg(long, value_enum, default_value = "mock")]
        provider: ProviderArg,
        #[arg(long)]
        data_dir: Option<PathBuf>,
        /// Rules for the mock provider (JSON).
        #[arg(long)]
        mock_script: Option<PathBuf>,
    },
    /// Draft a plan with a planner episode and print it. Never approves; runs no check.
    Plan {
        #[arg(long)]
        repo: PathBuf,
        /// What the job must achieve.
        #[arg(long)]
        goal: String,
        /// What is already settled (a chat's plan turn, notes), given to the planner. Cut to about 2k tokens.
        #[arg(long)]
        context_file: Option<PathBuf>,
        #[arg(long, value_enum, default_value = "claude")]
        provider: ProviderArg,
        #[arg(long)]
        data_dir: Option<PathBuf>,
    },
    /// Write the demo ledger.
    Demo {
        #[arg(long)]
        out: PathBuf,
    },
    /// Print a plan's worst case.
    Bound {
        #[arg(long)]
        plan: PathBuf,
    },
    /// Check a run's hash chain.
    VerifyLedger {
        #[arg(long)]
        data_dir: PathBuf,
        #[arg(long)]
        run: String,
    },
    /// Print a run's state at the end of its ledger.
    Replay {
        #[arg(long)]
        data_dir: PathBuf,
        #[arg(long)]
        run: String,
    },
    /// Print a run's morning digest: proofs, actuals with cost, checkpoints and the Why list.
    Digest {
        #[arg(long)]
        data_dir: PathBuf,
        #[arg(long)]
        run: String,
        /// Print the digest as JSON.
        #[arg(long)]
        json: bool,
    },
}

/// A failure that is the caller's: exit 2.
#[derive(Debug)]
struct Usage(String);

impl std::fmt::Display for Usage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Usage {}

fn usage(msg: impl Into<String>) -> anyhow::Error {
    anyhow!(Usage(msg.into()))
}

/// A plan file. A field the command line does not know is refused, never silently dropped (live run 1, D1).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanFile {
    #[serde(default)]
    goal: Option<String>,
    #[serde(default)]
    caps: Option<Caps>,
    /// Which model does which role. When present it replaces the built in ladder of `--provider`.
    #[serde(default)]
    routing: Option<Routing>,
    drafts: Vec<ObligationDraft>,
}

struct Plan {
    goal: String,
    caps: Option<Caps>,
    routing: Option<Routing>,
    drafts: Vec<ObligationDraft>,
}

fn read_plan(path: &Path) -> Result<Plan> {
    let text = std::fs::read_to_string(path).map_err(|e| usage(format!("cannot read the plan {}: {e}", path.display())))?;
    let bad = |e: serde_json::Error| usage(format!("the plan {} is not valid: {e}", path.display()));
    if text.trim_start().starts_with('[') {
        let drafts: Vec<ObligationDraft> = serde_json::from_str(&text).map_err(bad)?;
        return Ok(Plan { goal: "Headless run".into(), caps: None, routing: None, drafts });
    }
    let f: PlanFile = serde_json::from_str(&text).map_err(bad)?;
    Ok(Plan { goal: f.goal.unwrap_or_else(|| "Headless run".into()), caps: f.caps, routing: f.routing, drafts: f.drafts })
}

/// Claude Code: `LONGHAUL_CLAUDE_BIN` (an executable, or a `.js`/`.mjs`/`.cjs` script run by node, as in the app),
/// else `claude` on PATH.
fn claude_cfg() -> ClaudeCfg {
    match std::env::var_os("LONGHAUL_CLAUDE_BIN").filter(|v| !v.is_empty()) {
        Some(v) => {
            let p = PathBuf::from(v);
            if matches!(p.extension().and_then(|e| e.to_str()), Some("js" | "mjs" | "cjs")) {
                ClaudeCfg { path: PathBuf::from("node"), prefix_args: vec![p.to_string_lossy().into_owned()], ..ClaudeCfg::default() }
            } else {
                ClaudeCfg { path: p, ..ClaudeCfg::default() }
            }
        }
        None => ClaudeCfg::default(),
    }
}

/// `cost $0.0038`, or `cost not reported` when no episode said what it cost.
fn cost_line(cost: Option<f64>) -> String {
    match cost {
        Some(c) => format!("cost ${c:.4}"),
        None => "cost not reported".into(),
    }
}

#[derive(Deserialize)]
struct MockRule {
    oid: Option<String>,
    role: Option<Role>,
    attempt: Option<u32>,
    #[serde(default)]
    files: Vec<(String, String)>,
    summary: Option<String>,
    exit: Option<String>,
}

fn read_script(path: Option<&Path>) -> Result<Script> {
    let Some(path) = path else { return Ok(Script::new()) };
    let text = std::fs::read_to_string(path).map_err(|e| usage(format!("cannot read the mock script {}: {e}", path.display())))?;
    let rules: Vec<MockRule> = serde_json::from_str(&text).map_err(|e| usage(format!("the mock script is not valid: {e}")))?;
    let mut script = Script::new();
    for r in rules {
        let exit = match r.exit.as_deref().unwrap_or("clean") {
            "clean" => ExitClass::Clean,
            "timeout" => ExitClass::Timeout,
            "network" => ExitClass::Network,
            "auth" => ExitClass::Auth,
            "crash" => ExitClass::CliCrash { detail: "scripted crash".into() },
            other => return Err(usage(format!("unknown exit {other:?} in the mock script"))),
        };
        let mut outcome = if exit == ExitClass::Clean { MockOutcome::clean(r.summary.unwrap_or_else(|| "done".into())) } else { MockOutcome::exit(exit) };
        for (p, c) in r.files {
            outcome = outcome.with_file(p, c);
        }
        script.rules.push(Rule { oid: r.oid.map(Oid::new), role: r.role, attempt: r.attempt, outcome });
    }
    Ok(script)
}

fn default_data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("LONGHAUL_DATA_DIR") {
        return PathBuf::from(d);
    }
    if let Ok(d) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(d).join("longhaul");
    }
    match std::env::var("HOME") {
        // Not `~/.longhaul`: that is the Longhaul skill's own home folder.
        Ok(h) => PathBuf::from(h).join(".longhaul-app"),
        Err(_) => std::env::temp_dir().join("longhaul"),
    }
}

fn bound_line(c: &Caps) -> String {
    let wall = match c.max_wall_minutes {
        Some(m) => format!("{m} minutes"),
        None => "no time limit".into(),
    };
    format!("Worst case: {} episodes, {} tokens, {wall}.", c.max_episodes, c.max_tokens)
}

fn routing_for(p: ProviderArg) -> Routing {
    let spec = |provider: ProviderKind, model: &str, effort: Option<Effort>| ModelSpec { provider, model: model.into(), effort };
    match p {
        ProviderArg::Mock => longhaul_kernel::mock_routing(),
        ProviderArg::Claude => {
            let mut r = longhaul_kernel::default_routing();
            r.reviewer.retain(|s| s.provider == ProviderKind::Claude);
            r.judge.clear();
            r.critic = vec![spec(ProviderKind::Claude, "sonnet", Some(Effort::Medium))];
            r
        }
        ProviderArg::Codex => {
            let c = spec(ProviderKind::Codex, "gpt-5-codex", Some(Effort::Medium));
            Routing { planner: vec![c.clone()], builder: vec![c.clone()], reviewer: vec![], judge: vec![], navigator: vec![c.clone()], critic: vec![c] }
        }
    }
}

fn describe(e: &Event) -> Option<String> {
    let short = |s: &str| s.chars().take(10).collect::<String>();
    match e {
        Event::RetireCommit { oid, commit, files, .. } => Some(format!("retired {oid} at {} ({})", short(commit), if files.is_empty() { "no files".into() } else { files.join(", ") })),
        Event::RetireRestore { oid, to_commit, reason, .. } => Some(format!("restored {oid} to {}: {reason}", short(to_commit))),
        Event::Status { oid, status: ObStatus::Parked } => Some(format!("parked {oid}")),
        Event::ProviderPaused { provider, reason, .. } => Some(format!("paused the {provider:?} provider: {reason}")),
        Event::RunFinished { summary } => Some(format!("finished: {summary}")),
        Event::RunStopped { reason } => Some(format!("stopped: {reason}")),
        Event::RunPaused { reason } => Some(format!("paused: {reason}")),
        _ => None,
    }
}

async fn run_cmd(repo: PathBuf, plan: PathBuf, provider: ProviderArg, data_dir: Option<PathBuf>, mock_script: Option<PathBuf>) -> Result<ExitCode> {
    let plan = read_plan(&plan)?;
    let providers = match provider {
        ProviderArg::Mock => Providers::new().with(Arc::new(MockProvider::new(read_script(mock_script.as_deref())?))),
        ProviderArg::Claude => Providers::new().with(Arc::new(ClaudeProvider::new(claude_cfg()))),
        ProviderArg::Codex => Providers::new().with(Arc::new(CodexProvider::new(CodexCfg::default()))),
    };
    let mut cfg = KernelCfg::new(data_dir.unwrap_or_else(default_data_dir), providers);
    cfg.default_routing = routing_for(provider);
    let caps = plan.caps.clone().unwrap_or_else(|| cfg.default_caps.clone());
    // The plan's own routing wins over the provider's built in ladder, and is recorded in run_created.
    let routing = plan.routing.clone().unwrap_or_else(|| cfg.default_routing.clone());
    let kernel = Kernel::open(cfg).await.context("could not open the ledger")?;
    let mut events = kernel.subscribe();
    let run = kernel.create_run(&plan.goal, &repo, Some(caps.clone()), Some(routing)).await.map_err(|r| usage(r.reason))?;
    println!("run {run} on {}", repo.display());
    println!("{}", bound_line(&caps));
    kernel.command(Command::SubmitPlan { run: run.clone(), drafts: plan.drafts }).await.map_err(|r| usage(r.reason))?;
    let view = kernel.view(&run).await?;
    for r in kernel.records(&run, 0, usize::MAX).await? {
        if let Event::OracleRejected { key, reason } = &r.event {
            println!("refused check {key}: {reason}");
        }
    }
    if view.obligations.is_empty() {
        return Err(usage("no obligation of the plan was admitted"));
    }
    // Passing the plan file on the command line is the owner's approval of its checks.
    kernel.command(Command::ApprovePlan { run: run.clone() }).await.map_err(|r| usage(r.reason))?;
    kernel.command(Command::Start { run: run.clone() }).await.map_err(|r| usage(r.reason))?;
    let printer = {
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(KernelEvent::Record { record }) => {
                        if let Some(line) = describe(&record.event) {
                            println!("{line}");
                        }
                        if matches!(record.event, Event::RunFinished { .. } | Event::RunStopped { .. } | Event::RunPaused { .. }) {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
        })
    };
    let snap = kernel.wait_until(&run, |s| s.status != RunStatus::Running && !s.busy).await?;
    // The printer stops at the run's last record; a lagged receiver may have missed it, so bound the wait.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), printer).await;
    let view = kernel.view(&run).await?;
    let unfinished = view.obligations.iter().any(|o| matches!(o.obligation.status, ObStatus::Parked | ObStatus::Blocked | ObStatus::Open | ObStatus::Stale));
    let digest = kernel.digest(&run).await?;
    println!("{} episodes, {} tokens, {}", digest.actuals.episodes, digest.actuals.tokens, cost_line(digest.actuals.cost_usd));
    kernel.shutdown().await;
    Ok(if snap.status == RunStatus::Finished && !unfinished { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

fn providers_for(provider: ProviderArg, mock_script: Option<&Path>) -> Result<Providers> {
    Ok(match provider {
        ProviderArg::Mock => Providers::new().with(Arc::new(MockProvider::new(read_script(mock_script)?))),
        ProviderArg::Claude => Providers::new().with(Arc::new(ClaudeProvider::new(claude_cfg()))),
        ProviderArg::Codex => Providers::new().with(Arc::new(CodexProvider::new(CodexCfg::default()))),
    })
}

fn list(items: &[String]) -> String {
    if items.is_empty() { "none".into() } else { items.join(", ") }
}

async fn plan_cmd(repo: PathBuf, goal: String, context_file: Option<PathBuf>, provider: ProviderArg, data_dir: Option<PathBuf>) -> Result<ExitCode> {
    if goal.trim().is_empty() {
        return Err(usage("the goal is empty"));
    }
    let context = match &context_file {
        Some(p) => Some(std::fs::read_to_string(p).map_err(|e| usage(format!("cannot read the context file {}: {e}", p.display())))?),
        None => None,
    };
    let mut cfg = KernelCfg::new(data_dir.unwrap_or_else(default_data_dir), providers_for(provider, None)?);
    cfg.default_routing = routing_for(provider);
    let kernel = Kernel::open(cfg).await.context("could not open the ledger")?;
    let run = kernel
        .create_run_with(&goal, &repo, None, None, longhaul_kernel::RunExtras { context, origin_chat: None, ..Default::default() })
        .await
        .map_err(|r| usage(r.reason))?;
    println!("run {run} on {}", repo.display());
    println!("A read only planner is drafting the plan.");
    let mut events = kernel.subscribe();
    kernel.command(Command::DraftPlan { run: run.clone() }).await.map_err(|r| usage(r.reason))?;
    // Wait for the planner episode to end, then for the run task to settle (its drafts are recorded by then).
    let ended = tokio::time::timeout(std::time::Duration::from_secs(60 * 60), async {
        loop {
            match events.recv().await {
                Ok(KernelEvent::Record { record }) if matches!(record.event, Event::EpisodeEnded { .. }) => return Some(record),
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => return None,
            }
        }
    })
    .await
    .ok()
    .flatten();
    kernel.wait_until(&run, |s| !s.busy).await?;
    let records = kernel.records(&run, 0, usize::MAX).await?;
    let ended = ended.or_else(|| records.iter().rev().find(|r| matches!(r.event, Event::EpisodeEnded { .. })).cloned());
    let code = match ended.map(|r| r.event) {
        Some(Event::EpisodeEnded { exit: ExitClass::Clean, result, usage, .. }) => {
            let pending = kernel.pending_plan(&run).await?;
            match (pending, result.as_ref().and_then(|r| r.plan_error.clone())) {
                (Some(p), _) => {
                    println!("Drafted plan: {} task{}. It is not approved and no check has run.", p.drafts.len(), if p.drafts.len() == 1 { "" } else { "s" });
                    for (i, d) in p.drafts.iter().enumerate() {
                        println!("{}. {}: {}", i + 1, d.key, d.title);
                        println!("   spec: {}", d.spec);
                        match &d.oracle {
                            OracleKind::Command { cmd, cwd, timeout_s } => {
                                let place = cwd.as_deref().map(|c| format!(" in {c}")).unwrap_or_default();
                                println!("   check: {cmd}{place} (times out after {timeout_s} s)");
                            }
                            OracleKind::PanelRubric { rubric, .. } => println!("   check: a panel judges \"{rubric}\""),
                            OracleKind::Human { prompt } => println!("   check: the owner decides: {prompt}"),
                        }
                        println!("   pins: {}", list(&d.pinned_paths));
                        if !d.deps.is_empty() {
                            println!("   after: {}", d.deps.join(", "));
                        }
                    }
                    println!("{}", cost_line(usage.cost_usd));
                    println!("Next: open run {run} in Longhaul, press Test checks, then approve. Nothing runs before that.");
                    ExitCode::SUCCESS
                }
                (None, Some(err)) => {
                    println!("{err}");
                    ExitCode::from(1)
                }
                (None, None) => {
                    println!("The planner returned no plan.");
                    ExitCode::from(1)
                }
            }
        }
        Some(Event::EpisodeEnded { exit, .. }) => {
            println!("The planner did not finish: {exit:?}");
            ExitCode::from(1)
        }
        _ => {
            println!("The planner did not run.");
            ExitCode::from(1)
        }
    };
    kernel.shutdown().await;
    Ok(code)
}

fn demo_cmd(out: &Path) -> Result<ExitCode> {
    let records = longhaul_store::demo::demo_records();
    if out.extension().is_some_and(|e| e == "jsonl") {
        let mut body = String::new();
        for r in &records {
            body.push_str(&serde_json::to_string(r)?);
            body.push('\n');
        }
        std::fs::write(out, body).map_err(|e| usage(format!("cannot write {}: {e}", out.display())))?;
    } else {
        let clock = Arc::new(ManualClock::new(0));
        let store = Store::open_with_clock(out, clock.clone()).map_err(|e| usage(format!("cannot open {}: {e}", out.display())))?;
        let Some(Event::RunCreated { run, .. }) = records.first().map(|r| &r.event) else {
            return Err(anyhow!("the demo ledger does not start with RunCreated"));
        };
        let run = run.clone();
        if store.last_seq(&run)?.is_some() {
            return Err(usage(format!("{} already holds the demo run", out.display())));
        }
        for r in &records {
            clock.set(r.ts);
            store.append(&run, r.event.clone())?;
        }
    }
    println!("wrote {} records to {}", records.len(), out.display());
    Ok(ExitCode::SUCCESS)
}

fn verify_cmd(data_dir: &Path, run: &str) -> Result<ExitCode> {
    if !data_dir.join("longhaul.db").exists() {
        return Err(usage(format!("{} holds no ledger", data_dir.display())));
    }
    let store = Store::open(data_dir)?;
    let report = match store.verify(&RunId::new(run)) {
        Ok(r) => r,
        Err(longhaul_store::Error::UnknownRun(_)) => return Err(usage(format!("there is no run {run}"))),
        Err(e) => return Err(e.into()),
    };
    if report.ok {
        println!("ledger ok: {} records", report.records);
        Ok(ExitCode::SUCCESS)
    } else {
        println!("ledger broken at record {}: {}", report.first_bad.unwrap_or(0), report.reason);
        Ok(ExitCode::from(1))
    }
}

fn replay_cmd(data_dir: &Path, run: &str) -> Result<ExitCode> {
    if !data_dir.join("longhaul.db").exists() {
        return Err(usage(format!("{} holds no ledger", data_dir.display())));
    }
    let store = Store::open(data_dir)?;
    let records = store.records(&RunId::new(run), 0, usize::MAX)?;
    if records.is_empty() {
        return Err(usage(format!("there is no run {run}")));
    }
    let view = longhaul_store::fold::fold(&records);
    let status = serde_json::to_value(view.summary.status)?.as_str().unwrap_or("unknown").to_string();
    println!("run {} {status}: {}", view.summary.run, view.summary.goal);
    println!("head {} on {}", view.summary.head_commit, view.summary.branch);
    for o in &view.obligations {
        let st = serde_json::to_value(o.obligation.status)?.as_str().unwrap_or("unknown").to_string();
        println!("{} {st}: {} (attempts used {})", o.obligation.id, o.obligation.title, o.attempts_used);
    }
    let digest = longhaul_kernel::digest::digest(&records);
    println!("{} episodes, {} records, {} violations, {}", view.episodes.len(), records.len(), view.violations, cost_line(digest.actuals.cost_usd));
    Ok(ExitCode::SUCCESS)
}

/// The first `n` non empty lines of a check's output, indented under a proof.
fn output_lines(out: &str, n: usize) -> Vec<String> {
    out.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).take(n).map(|l| format!("      {}", l.chars().take(200).collect::<String>())).collect()
}

fn digest_cmd(data_dir: &Path, run: &str, json: bool) -> Result<ExitCode> {
    if !data_dir.join("longhaul.db").exists() {
        return Err(usage(format!("{} holds no ledger", data_dir.display())));
    }
    let store = Store::open(data_dir)?;
    let records = store.records(&RunId::new(run), 0, usize::MAX)?;
    if records.is_empty() {
        return Err(usage(format!("there is no run {run}")));
    }
    let d = longhaul_kernel::digest::digest(&records);
    if json {
        println!("{}", serde_json::to_string_pretty(&d)?);
        return Ok(ExitCode::SUCCESS);
    }
    let view = longhaul_store::fold::fold(&records);
    let short = |s: &str| s.chars().take(10).collect::<String>();
    let status = serde_json::to_value(view.summary.status)?.as_str().unwrap_or("unknown").to_string();
    println!("run {} {status}: {}", view.summary.run, view.summary.goal);
    println!("Proofs:");
    for p in &d.proofs {
        println!("  {} {}", p.oid, p.title);
        let red = if p.red_on_base { "failed" } else { "not run" };
        match p.base_exit {
            Some(code) => println!("    on the base commit {} the check {red} (exit {code}):", short(&p.base_sha)),
            None => println!("    on the base commit {} the check {red}", short(&p.base_sha)),
        }
        for l in output_lines(p.base_output.as_deref().unwrap_or(""), 3) {
            println!("{l}");
        }
        match &p.head_sha {
            Some(h) => {
                println!("    landed at {} (exit {}):", short(h), p.head_exit.map_or_else(|| "none".into(), |c| c.to_string()));
                for l in output_lines(p.head_output.as_deref().unwrap_or(""), 3) {
                    println!("{l}");
                }
            }
            None => println!("    not landed"),
        }
    }
    let a = &d.actuals;
    println!(
        "Actuals: {} episodes, {} tokens, {}, {} kept, {} thrown away, {} provider pauses, {} s",
        a.episodes,
        a.tokens,
        cost_line(a.cost_usd),
        a.retires,
        a.restores,
        a.provider_pauses,
        a.wall_ms / 1000
    );
    println!("Checkpoints:");
    for c in &d.checkpoints {
        println!("  {} {}{}: {}", short(&c.commit), c.oid, if c.live { "" } else { " (undone)" }, if c.files.is_empty() { "no files".into() } else { c.files.join(", ") });
    }
    if d.checkpoints.is_empty() {
        println!("  none");
    }
    println!("Why:");
    for w in &d.why {
        let oid = w.oid.as_ref().map(|o| format!(" {o}")).unwrap_or_default();
        println!("  #{}{oid} {}: {}", w.seq, w.what, w.reason);
    }
    if d.why.is_empty() {
        println!("  nothing to explain");
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            return ExitCode::from(if e.use_stderr() { 2 } else { 0 });
        }
    };
    let result = match cli.cmd {
        Cmd::Run { repo, plan, provider, data_dir, mock_script } => match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
            Ok(rt) => rt.block_on(run_cmd(repo, plan, provider, data_dir, mock_script)),
            Err(e) => Err(e.into()),
        },
        Cmd::Plan { repo, goal, context_file, provider, data_dir } => match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
            Ok(rt) => rt.block_on(plan_cmd(repo, goal, context_file, provider, data_dir)),
            Err(e) => Err(e.into()),
        },
        Cmd::Demo { out } => demo_cmd(&out),
        Cmd::Bound { plan } => read_plan(&plan).map(|p| {
            let caps = p.caps.unwrap_or_else(longhaul_kernel::default_caps);
            println!("{}", bound_line(&caps));
            println!("{} obligation{} in the plan.", p.drafts.len(), if p.drafts.len() == 1 { "" } else { "s" });
            ExitCode::SUCCESS
        }),
        Cmd::VerifyLedger { data_dir, run } => verify_cmd(&data_dir, &run),
        Cmd::Replay { data_dir, run } => replay_cmd(&data_dir, &run),
        Cmd::Digest { data_dir, run, json } => digest_cmd(&data_dir, &run, json),
    };
    match result {
        Ok(code) => code,
        Err(e) if e.downcast_ref::<Usage>().is_some() => {
            eprintln!("longhaul: {e}");
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("longhaul: {e:#}");
            ExitCode::from(1)
        }
    }
}
