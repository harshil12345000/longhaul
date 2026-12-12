//! The Phase 1 kernel fixes that need no new API.
//!
//! - Task 4: a builder can run its declared check, also an inline `node -e "..."` one, through a launcher.
//! - Task 5: a builder can delete and move tracked files with `git rm` and `git mv`, never a pinned check.
//! - Task 6: a restore reason carries the last 20 lines of the failing check, in the ledger and the digest.
//! - Task 7: a reviewer's findings and the failing test it wrote reach the next builder turn, with no messages.
//! - Task 8: the retry after a restore is told its edit was rolled back, with the rejected change, and does not
//!   repeat it.
//! - Task 9 (part): a check that is red only because a file is missing (any stub passes it) is refused.
//! - Task 14: an episode that opens or writes a secrets file is stopped and restored with a plain reason.

mod common;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use common::*;
use longhaul_core::api::{Command, RunStatus};
use longhaul_core::*;
use longhaul_kernel::Kernel;
use longhaul_kernel::provider::{BoxFuture, EpisodeOutcome, EpisodeRequest, MockOutcome, MockProvider, ProgressSink, Provider, Rule, Script};

// ---------------------------------------------------------------------------------------------------------------------
// A provider driven by a closure, for episodes the scripted mock cannot play (git commands, a builder that reads its
// prompt, running the launcher it was given).
// ---------------------------------------------------------------------------------------------------------------------

type Act = Box<dyn Fn(&EpisodeRequest, u32) -> EpisodeOutcome + Send + Sync>;

struct FnProvider {
    act: Act,
    seen: Mutex<Vec<EpisodeRequest>>,
    attempts: Mutex<HashMap<Oid, u32>>,
}

impl FnProvider {
    fn new(act: impl Fn(&EpisodeRequest, u32) -> EpisodeOutcome + Send + Sync + 'static) -> Arc<FnProvider> {
        Arc::new(FnProvider { act: Box::new(act), seen: Mutex::new(Vec::new()), attempts: Mutex::new(HashMap::new()) })
    }
    fn requests(&self) -> Vec<EpisodeRequest> {
        self.seen.lock().unwrap().clone()
    }
}

impl Provider for FnProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Mock
    }
    fn run(&self, req: EpisodeRequest, _sink: ProgressSink) -> BoxFuture<'_, EpisodeOutcome> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(req.clone());
            let n = {
                let mut a = self.attempts.lock().unwrap();
                let n = a.entry(req.oid.clone()).or_insert(0);
                *n += 1;
                *n
            };
            (self.act)(&req, n)
        })
    }
    fn version(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async { Some("fn".to_string()) })
    }
}

fn clean(req: &EpisodeRequest, summary: &str) -> EpisodeOutcome {
    EpisodeOutcome {
        exit: ExitClass::Clean,
        result: Some(EpisodeResult { summary: summary.into(), ..Default::default() }),
        usage: Usage::default(),
        session_id: req.session.clone(),
        final_text: summary.into(),
        quota: Vec::new(),
        log_blob: None,
    }
}

fn cfg_with(f: &Fixture, p: Arc<dyn Provider>) -> longhaul_kernel::KernelCfg {
    let mut c = longhaul_kernel::KernelCfg::new(f.data.clone(), longhaul_kernel::Providers::new().with(p));
    c.clock = clock();
    c.default_routing = routing();
    c.default_caps = caps();
    c.allow_self = false;
    c
}

/// Add files to the fixture's base commit (amending it), so every check is red on base and pinned files exist.
fn add_to_base(f: &mut Fixture, files: &[(&str, &str)]) {
    for (p, c) in files {
        let path = f.repo.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, c).unwrap();
        git(&f.repo, &["add", p]);
    }
    git(&f.repo, &["commit", "-q", "--amend", "--no-edit"]);
    f.base = git(&f.repo, &["rev-parse", "HEAD"]);
}

async fn start_plan(k: &Kernel, f: &Fixture, plan: Vec<ObligationDraft>) -> RunId {
    let run = k.create_run("phase one", &f.repo, None, None).await.expect("run created");
    k.command(Command::SubmitPlan { run: run.clone(), drafts: plan }).await.expect("plan submitted");
    k.command(Command::ApprovePlan { run: run.clone() }).await.expect("plan approved");
    k.command(Command::Start { run: run.clone() }).await.expect("run started");
    run
}

fn restores(recs: &[Record]) -> Vec<String> {
    recs.iter()
        .filter_map(|r| match &r.event {
            Event::RetireRestore { reason, .. } => Some(reason.clone()),
            _ => None,
        })
        .collect()
}

#[cfg(windows)]
fn run_cmdline(cmdline: &str) -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("cmd").raw_arg(format!("/D /S /C \"{cmdline}\"")).status().map(|s| s.success()).unwrap_or(false)
}

#[cfg(not(windows))]
fn run_cmdline(cmdline: &str) -> bool {
    std::process::Command::new("sh").arg("-c").arg(cmdline).status().map(|s| s.success()).unwrap_or(false)
}

/// The command inside an exact `Bash(...)` rule.
fn rule_cmd(rule: &str) -> &str {
    rule.strip_prefix("Bash(").and_then(|r| r.strip_suffix(')')).unwrap_or(rule)
}

// ---------------------------------------------------------------------------------------------------------------------
// Task 4
// ---------------------------------------------------------------------------------------------------------------------

/// The pilot's form of check: inline JavaScript, quotes and parentheses that no plain allow rule can hold.
const INLINE: &str = "node -e \"const {add}=require('./lib/add.js'); if (add(2,3)!==5) { console.error('add(2,3) should be 5'); process.exit(1) }\"";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_inline_check_runs_through_a_launcher_the_builder_may_run_and_nothing_else() {
    let f = fixture();
    // What the builder saw when it ran the one launcher rule it was given: before and after writing add.js.
    let seen: Arc<Mutex<Vec<(String, bool)>>> = Arc::default();
    let s2 = seen.clone();
    let p = FnProvider::new(move |req, _| {
        let launcher = req.allowed_tools.iter().find(|t| t.contains("lh-check-O1")).map(|t| rule_cmd(t).to_string());
        if let Some(cmd) = &launcher {
            s2.lock().unwrap().push((cmd.clone(), run_cmdline(cmd)));
        }
        std::fs::write(req.cwd.join("lib/add.js"), ADD_OK).unwrap();
        if let Some(cmd) = &launcher {
            s2.lock().unwrap().push((cmd.clone(), run_cmdline(cmd)));
        }
        clean(req, "wrote add")
    });
    let k = Kernel::open(cfg_with(&f, p.clone())).await.unwrap();
    let mut d = draft("add", "o1.js", &[]);
    d.oracle = OracleKind::Command { cmd: INLINE.into(), cwd: None, timeout_s: 60 };
    let run = start_plan(&k, &f, vec![d]).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    assert_eq!(ob(&k.view(&run).await.unwrap(), "O1").obligation.status, ObStatus::Discharged);

    let req = p.requests().into_iter().find(|r| r.role == Role::Builder).unwrap();
    let rules: Vec<&String> = req.allowed_tools.iter().filter(|t| t.contains("lh-check-")).collect();
    assert!(!rules.is_empty(), "the builder is given a launcher for its check: {:?}", req.allowed_tools);
    for r in &rules {
        assert!(r.starts_with("Bash(") && !r.contains('*'), "one exact rule, never a prefix or wildcard: {r}");
        assert!(r.contains("lh-check-O1"), "only its own check: {r}");
    }
    assert!(!req.allowed_tools.iter().any(|t| t == "Bash" || t.starts_with("Bash(*") || t.starts_with("Bash(node:") || t.starts_with("Bash(cmd")), "no blanket shell: {:?}", req.allowed_tools);
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.iter().map(|(_, ok)| *ok).collect::<Vec<_>>(), vec![false, true], "red before the work, green after: {seen:?}");
    // The launcher lives outside the repository, where the builder cannot edit it.
    let path = seen[0].0.trim_matches('"').to_string();
    assert!(!Path::new(&path).starts_with(&f.repo), "{path}");
    assert!(Path::new(&path).exists(), "{path}");
    assert!(req.prompt.contains(&seen[0].0), "the prompt names the launcher command: {}", req.prompt);
}

// ---------------------------------------------------------------------------------------------------------------------
// Task 5
// ---------------------------------------------------------------------------------------------------------------------

const MV_CHECK: &str = "const fs = require('fs');\nif (!fs.existsSync('lib/new.js') || fs.existsSync('lib/old.js')) { console.error('lib/old.js must move to lib/new.js'); process.exit(1); }\n";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_builder_may_move_and_delete_tracked_files_but_never_a_pinned_check() {
    let mut f = fixture();
    add_to_base(&mut f, &[("checks/mv.js", MV_CHECK), ("lib/old.js", "exports.v = 1;\n")]);
    let p = FnProvider::new(|req, n| {
        let repo = req.cwd.clone();
        if n == 1 {
            // Deleting its own check would make anything pass: thrown away.
            git(&repo, &["rm", "-q", "checks/mv.js"]);
            git(&repo, &["mv", "lib/old.js", "lib/new.js"]);
        } else {
            git(&repo, &["mv", "lib/old.js", "lib/new.js"]);
        }
        clean(req, "moved")
    });
    let k = Kernel::open(cfg_with(&f, p.clone())).await.unwrap();
    let mut d = draft("mv", "mv.js", &[]);
    d.title = "move lib/old.js to lib/new.js".into();
    let run = start_plan(&k, &f, vec![d]).await;
    let snap = settle(&k, &run).await;
    let said: Vec<String> = records(&f.data, &run)
        .iter()
        .filter_map(|r| match &r.event {
            Event::RunPaused { reason } | Event::Note { text: reason } => Some(reason.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(snap.status, RunStatus::Finished, "{said:?}");

    let req = p.requests().into_iter().find(|r| r.role == Role::Builder).unwrap();
    assert!(req.allowed_tools.contains(&"Bash(git rm:*)".to_string()), "{:?}", req.allowed_tools);
    assert!(req.allowed_tools.contains(&"Bash(git mv:*)".to_string()), "{:?}", req.allowed_tools);
    assert!(req.prompt.contains("git rm") && req.prompt.contains("git mv"), "the builder is told how to delete and move: {}", req.prompt);

    let recs = records(&f.data, &run);
    let why = restores(&recs);
    assert_eq!(why.len(), 1, "{why:?}");
    assert!(why[0].contains("checks/mv.js"), "the pinned check was protected: {}", why[0]);
    assert_eq!(ob(&k.view(&run).await.unwrap(), "O1").obligation.status, ObStatus::Discharged);
    let files = recs.iter().find_map(|r| if let Event::RetireCommit { files, .. } = &r.event { Some(files.clone()) } else { None }).unwrap();
    assert!(files.contains(&"lib/new.js".to_string()) && files.contains(&"lib/old.js".to_string()), "the move is one commit: {files:?}");
    let tracked = git(&f.repo, &["ls-files"]);
    assert!(tracked.contains("lib/new.js") && !tracked.contains("lib/old.js") && tracked.contains("checks/mv.js"), "{tracked}");
    assert_eq!(git(&f.repo, &["status", "--porcelain", "--untracked-files=all"]), "");
}

// ---------------------------------------------------------------------------------------------------------------------
// Task 6
// ---------------------------------------------------------------------------------------------------------------------

const NOISY: &str = "for (let i = 1; i <= 30; i++) console.error('noise line ' + i);\nlet v = 0;\ntry { v = require('../lib/n.js').n; } catch (e) {}\nif (v !== 12) { console.error('AssertionError: expected 12, got ' + v); process.exit(1); }\n";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restore_reason_shows_the_last_20_lines_of_the_failing_check_in_the_ledger_and_the_digest() {
    let mut f = fixture();
    add_to_base(&mut f, &[("checks/noisy.js", NOISY)]);
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::clean("wrote n").with_file("lib/n.js", "exports.n = 7;\n"))
        .on_attempt("O1", 2, MockOutcome::clean("fixed n").with_file("lib/n.js", "exports.n = 12;\n"));
    let k = Kernel::open(cfg(&f, Arc::new(MockProvider::new(script)), clock())).await.unwrap();
    let run = start_plan(&k, &f, vec![draft("n", "noisy.js", &[])]).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let why = restores(&records(&f.data, &run));
    assert_eq!(why.len(), 1);
    let r = &why[0];
    assert!(r.contains("AssertionError: expected 12, got 7"), "the assertion, not the first line: {r}");
    assert!(r.contains("noise line 30") && r.contains("noise line 12"), "the last 20 lines: {r}");
    assert!(!r.contains("noise line 11") && !r.contains("noise line 5"), "not more than 20 lines: {r}");
    let d = k.digest(&run).await.unwrap();
    let w = d.why.iter().find(|w| w.what == "restored").expect("a restored entry");
    assert!(w.reason.contains("AssertionError: expected 12, got 7"), "{}", w.reason);
}

// ---------------------------------------------------------------------------------------------------------------------
// Task 7
// ---------------------------------------------------------------------------------------------------------------------

const REVIEW_TEST: &str = "// REVIEW_TEST_MARKER\nconst { add } = require('../lib/add.js');\nif (add('2', '3') !== 5) { console.error('add must take digit strings'); process.exit(1); }\n";

fn reviewer_rule(outcome: MockOutcome) -> Rule {
    Rule { oid: Some(Oid::new("O1")), role: Some(Role::Reviewer), attempt: None, outcome }
}

fn builder_rule(attempt: u32, outcome: MockOutcome) -> Rule {
    Rule { oid: Some(Oid::new("O1")), role: Some(Role::Builder), attempt: Some(attempt), outcome }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reviewer_finding_without_messages_and_its_failing_test_reach_the_next_builder_turn() {
    let f = fixture();
    let finding = EpisodeResult {
        summary: "add breaks on digit strings".into(),
        notes_for_next: vec!["add('2', '3') returns '23', not 5: digit strings are concatenated".into()],
        ..Default::default()
    };
    let script = Script {
        rules: vec![
            // The pilot's reviewer: no messages, findings in its notes, and a failing test written to disk.
            reviewer_rule(MockOutcome::clean("review").with_result(finding).with_file("checks/review_add.js", REVIEW_TEST)),
            builder_rule(1, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK)),
            builder_rule(3, MockOutcome::clean("digit strings").with_file("lib/add.js", "exports.add = (a, b) => Number(a) + Number(b);\n")),
        ],
    };
    let mock = Arc::new(MockProvider::new(script));
    let mut c = cfg(&f, mock.clone(), clock());
    c.default_routing.reviewer = vec![mock_big()];
    let k = Kernel::open(c).await.unwrap();
    let mut d = draft("add", "o1.js", &[]);
    d.risk = Risk::Med;
    let run = start_plan(&k, &f, vec![d]).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);

    let builders: Vec<EpisodeRequest> = mock.requests().into_iter().filter(|r| r.role == Role::Builder).collect();
    assert_eq!(builders.len(), 2, "the finding started a second builder turn");
    let p = &builders[1].prompt;
    assert!(p.contains("digit strings are concatenated"), "the finding is in the next turn: {p}");
    assert!(p.contains("REVIEW_TEST_MARKER"), "the reviewer's failing test is in the next turn: {p}");
    assert!(builders[1].resume && builders[1].session == builders[0].session, "the same session continues");
    assert!(!f.repo.join("checks/review_add.js").exists(), "the read only reviewer's file was not kept");
    let recs = records(&f.data, &run);
    assert_eq!(recs.iter().filter(|r| matches!(&r.event, Event::Ext { kind, .. } if kind == "kernel.relay")).count(), 1);
    assert!(std::fs::read_to_string(f.repo.join("lib/add.js")).unwrap().contains("Number(a)"));
    assert_head_green_at_every_retire_and_restore(&f.repo, &recs, &format!("longhaul/{run}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reviewer_that_concedes_starts_no_relay() {
    let f = fixture();
    let script = Script { rules: vec![reviewer_rule(MockOutcome::clean("looks right to me")), builder_rule(1, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK))] };
    let mock = Arc::new(MockProvider::new(script));
    let mut c = cfg(&f, mock.clone(), clock());
    c.default_routing.reviewer = vec![mock_big()];
    let k = Kernel::open(c).await.unwrap();
    let mut d = draft("add", "o1.js", &[]);
    d.risk = Risk::Med;
    let run = start_plan(&k, &f, vec![d]).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    assert_eq!(mock.requests().iter().filter(|r| r.role == Role::Builder).count(), 1);
}

// ---------------------------------------------------------------------------------------------------------------------
// Task 8
// ---------------------------------------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_a_restore_the_retry_is_told_its_edit_was_rolled_back_and_does_not_repeat_it() {
    let f = fixture();
    let written: Arc<Mutex<Vec<String>>> = Arc::default();
    let w2 = written.clone();
    // The pilot's misreading builder: unless it is told plainly that its edit was rolled back and shown what was
    // rejected, it believes the edit "is not on disk" and writes the same thing again.
    let p = FnProvider::new(move |req, n| {
        let text = if req.oid.as_str() == "O1" {
            ADD_OK
        } else if n == 1 {
            MUL_WRONG
        } else {
            let told = req.prompt.contains("rolled back") && req.prompt.contains(MUL_WRONG.trim()) && req.prompt.contains("mul(3, 4) should be 12");
            if told { MUL_OK } else { MUL_WRONG }
        };
        let file = if req.oid.as_str() == "O1" { "lib/add.js" } else { "lib/mul.js" };
        std::fs::write(req.cwd.join(file), text).unwrap();
        if req.oid.as_str() == "O2" {
            w2.lock().unwrap().push(text.to_string());
        }
        clean(req, "wrote it")
    });
    let k = Kernel::open(cfg_with(&f, p.clone())).await.unwrap();
    let run = start_plan(&k, &f, two_plan()).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let written = written.lock().unwrap().clone();
    assert_eq!(written.len(), 2, "one restore, then a different change: {written:?}");
    assert_ne!(written[0], written[1], "the retry did not repeat the rejected change");
    assert_eq!(ob(&k.view(&run).await.unwrap(), "O2").obligation.status, ObStatus::Discharged);
    let retry = p.requests().into_iter().filter(|r| r.oid.as_str() == "O2").nth(1).unwrap();
    let pr = &retry.prompt;
    assert!(pr.contains("rolled back"), "{pr}");
    assert!(pr.to_lowercase().contains("do not repeat"), "{pr}");
    assert!(pr.contains("lib/mul.js"), "the rejected file is named: {pr}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_same_rejected_change_twice_is_named_as_a_repeat() {
    let f = fixture();
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::clean("wrong").with_file("lib/add.js", "exports.add = (a, b) => a - b;\n"))
        .on_attempt("O1", 2, MockOutcome::clean("wrong again").with_file("lib/add.js", "exports.add = (a, b) => a - b;\n"))
        .on_attempt("O1", 3, MockOutcome::clean("right").with_file("lib/add.js", ADD_OK));
    let k = Kernel::open(cfg(&f, Arc::new(MockProvider::new(script)), clock())).await.unwrap();
    let run = start_plan(&k, &f, vec![draft("add", "o1.js", &[])]).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let why = restores(&records(&f.data, &run));
    assert_eq!(why.len(), 2, "{why:?}");
    assert!(!why[0].contains("same change"), "{}", why[0]);
    assert!(why[1].contains("same change"), "the repeat is named: {}", why[1]);
}

// ---------------------------------------------------------------------------------------------------------------------
// Task 9 (part): trap checks
// ---------------------------------------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_check_red_only_because_a_file_is_missing_is_refused_and_leaves_no_stub() {
    let mut f = fixture();
    add_to_base(
        &mut f,
        &[
            // A trap: any file at lib/trap.js, even an empty one, makes it pass.
            ("checks/trap.js", "require('../lib/trap.js');\nconsole.log('loaded');\n"),
            // A real check: an empty lib/real.js still fails it.
            ("checks/real.js", "const { t } = require('../lib/real.js');\nif (t() !== 1) process.exit(1);\n"),
        ],
    );
    let k = Kernel::open(cfg(&f, Arc::new(MockProvider::new(Script::new())), clock())).await.unwrap();
    let run = k.create_run("traps", &f.repo, None, None).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![draft("trap", "trap.js", &[]), draft("real", "real.js", &[])] }).await.unwrap();
    let recs = records(&f.data, &run);
    let refused: Vec<(String, String)> = recs.iter().filter_map(|r| if let Event::OracleRejected { key, reason } = &r.event { Some((key.clone(), reason.clone())) } else { None }).collect();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].0, "trap");
    assert!(refused[0].1.contains("missing") && refused[0].1.contains("lib/trap.js"), "a plain reason: {}", refused[0].1);
    let view = k.view(&run).await.unwrap();
    assert_eq!(view.obligations.len(), 1, "the real check is admitted");
    assert!(!f.repo.join("lib/trap.js").exists() && !f.repo.join("lib/real.js").exists(), "no stub is left behind");
    assert_eq!(git(&f.repo, &["status", "--porcelain", "--untracked-files=all"]), "");
}

// ---------------------------------------------------------------------------------------------------------------------
// Task 14
// ---------------------------------------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_episode_that_opens_or_writes_a_secret_is_stopped_and_restored_with_a_plain_reason() {
    let f = fixture();
    let script = Script::new()
        .on_attempt("O1", 1, MockOutcome::clean("peeked").with_progress("Read .env.local").with_file("lib/add.js", ADD_OK))
        .on_attempt("O1", 2, MockOutcome::clean("wrote a key").with_file(".env", "TOKEN=x\n").with_file("lib/add.js", ADD_OK))
        .on_attempt("O1", 3, MockOutcome::clean("wrote add").with_file("lib/add.js", ADD_OK));
    let k = Kernel::open(cfg(&f, Arc::new(MockProvider::new(script)), clock())).await.unwrap();
    let run = start_plan(&k, &f, vec![draft("add", "o1.js", &[])]).await;
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    let recs = records(&f.data, &run);
    let violations: Vec<String> = recs.iter().filter_map(|r| if let Event::Violation { detail, .. } = &r.event { Some(detail.clone()) } else { None }).collect();
    assert_eq!(violations.len(), 2, "{violations:?}");
    assert!(violations[0].contains("never lets an episode open secrets") && violations[0].contains(".env.local"), "{}", violations[0]);
    assert!(violations[1].contains("never lets an episode open secrets") && violations[1].contains(".env"), "{}", violations[1]);
    let why = restores(&recs);
    assert!(why.iter().take(2).all(|w| w.contains("secrets")), "{why:?}");
    assert!(!f.repo.join(".env").exists(), "the secret file was not kept");
    assert_eq!(ob(&k.view(&run).await.unwrap(), "O1").obligation.status, ObStatus::Discharged);
}
