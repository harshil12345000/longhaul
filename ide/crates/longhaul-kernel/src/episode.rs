//! Episode tasks: the I/O half of an episode. The run task decides; these tasks do the slow work (the provider, the
//! guard, the oracles, the commit or the restore) and stream the records they produce back to the run task in order.
//!
//! - [`run_builder`]: guard, provider under the lease, guard report, pinned file check, candidate oracle, regression
//!   oracles (the repository's own tests among them, once approved), then one commit of exactly the files the guard
//!   saw, or a restore to the last green commit. A restore keeps what was rejected ([`RejectedChange`]) so the retry
//!   can be shown it, and its reason carries the last [`REASON_LINES`] lines of the failing check.
//! - [`run_read_only`]: guard, provider under the lease; any change to the tree is a violation and is restored. A
//!   reviewer's written files are read before the restore, so its failing test can be relayed to the builder.
//! - Both stop an episode whose progress shows it opening a secrets file (`.env`, `.secrets/`, keys), and a builder
//!   that writes one is restored.

use std::future::pending;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use longhaul_core::*;
use longhaul_provider::{EpisodeOutcome, EpisodeRequest, ProgressEvent, ProgressSink, Provider, run_cancellable};
use longhaul_safety::guard::{Guard, GuardReport, restore};
use longhaul_safety::oracle::allow::{progress_secret_reason, secret_path_reason};
use longhaul_safety::oracle::{Runner, pins};
use longhaul_safety::vcs::{self, Git};
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, mpsc, oneshot};

use crate::kstate::{EXT_GUARD, GuardExt};
use crate::util::{blocking, last_lines, tail};

/// How much oracle output goes into a ledger record (the rest is dropped; the head of a failure is in the notes).
pub(crate) const ORACLE_OUTPUT_CHARS: usize = 4_000;
/// The lines of failing check output a restore reason carries.
pub(crate) const REASON_LINES: usize = 20;
/// The most characters of a rejected change kept for the retry.
const CHANGE_CHARS: usize = 3_000;
/// The obligation id under which the repository's own tests run as a regression check.
pub(crate) const REPO_OID: &str = "REPO";
/// The obligation id of a check writer episode.
pub(crate) const CHECKS_OID: &str = "CHECKS";

/// Records an episode task hands to its run task, in order.
#[derive(Debug)]
pub(crate) struct Emit(pub Vec<Event>);

/// The channel to the run task.
pub(crate) type EmitTx = mpsc::UnboundedSender<Emit>;

/// A command oracle ready to run.
#[derive(Clone, Debug)]
pub(crate) struct CheckCmd {
    pub oid: Oid,
    pub oracle: OracleId,
    pub cmd: String,
    pub cwd: Option<String>,
    pub timeout_s: u32,
}

impl CheckCmd {
    /// The command form of an oracle, if it is a command.
    pub fn of(oid: &Oid, oracle: &Oracle) -> Option<CheckCmd> {
        match &oracle.kind {
            OracleKind::Command { cmd, cwd, timeout_s } => {
                Some(CheckCmd { oid: oid.clone(), oracle: oracle.id.clone(), cmd: cmd.clone(), cwd: cwd.clone(), timeout_s: *timeout_s })
            }
            _ => None,
        }
    }

    /// The repository's own test command as a regression check.
    pub fn repo_tests(cmd: &str) -> CheckCmd {
        CheckCmd { oid: Oid::new(REPO_OID), oracle: OracleId::new(format!("{REPO_OID}.tests")), cmd: cmd.to_string(), cwd: None, timeout_s: 600 }
    }
}

/// What a builder episode needs.
pub(crate) struct BuilderJob {
    pub eid: Eid,
    pub oid: Oid,
    pub repo: PathBuf,
    /// The last green commit: what a failure restores to.
    pub head: String,
    pub provider: Arc<dyn Provider>,
    pub req: EpisodeRequest,
    pub lease: Duration,
    /// The candidate oracle. `None` for soft work (a panel or the owner decides later).
    pub check: Option<CheckCmd>,
    /// The oracles of everything already retired.
    pub regression: Vec<CheckCmd>,
    /// Every pinned file of the run.
    pub pins: Vec<PinnedFile>,
    pub runner: Runner,
    pub commit_message: String,
    pub tx: EmitTx,
    pub cancel: oneshot::Receiver<()>,
    /// A check writer: every change must be a new or edited file under one of these folders.
    pub allow_only: Option<Vec<String>>,
    /// The check launchers written for this episode, with their text: an episode that changes one broke a rule.
    pub launchers: Vec<(PathBuf, String)>,
    /// The hash of the change rejected last time, to name a repeat.
    pub previous_change: Option<String>,
}

/// A rejected change, as the builder left it before the restore.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RejectedChange {
    pub files: Vec<String>,
    /// The new text of each created or edited file (capped), and the deleted files.
    pub text: String,
    /// A hash of the whole change (not capped).
    pub hash: String,
}

/// How a builder episode came out.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Verdict {
    /// The oracle and the regression set passed and the change is committed.
    Retired { commit: String, files: Vec<String> },
    /// The change was rejected and the checkout restored.
    Failed { reason: String, output: Option<String>, change: Option<RejectedChange> },
    /// The provider failed (auth, network, limit, crash). Restored, nothing charged to the obligation.
    Infra,
    /// Cancelled by the kernel. Restored, nothing charged.
    Cancelled,
    /// The kernel could not do its own part (git, the file system). The run must pause.
    Error(String),
}

/// The end of a builder episode.
#[derive(Debug)]
pub(crate) struct BuilderDone {
    pub eid: Eid,
    pub oid: Oid,
    pub exit: ExitClass,
    pub result: Option<EpisodeResult>,
    pub usage: Usage,
    pub verdict: Verdict,
}

/// What a read only episode needs.
pub(crate) struct ReadOnlyJob {
    pub eid: Eid,
    pub oid: Oid,
    pub role: Role,
    pub repo: PathBuf,
    pub head: String,
    pub provider: Arc<dyn Provider>,
    pub req: EpisodeRequest,
    pub lease: Duration,
    pub tx: EmitTx,
    pub cancel: oneshot::Receiver<()>,
}

/// The end of a read only episode.
#[derive(Debug)]
pub(crate) struct ReadOnlyDone {
    pub eid: Eid,
    pub oid: Oid,
    pub role: Role,
    pub exit: ExitClass,
    /// The result. A reviewer's is kept even when it broke the read only rule (it may have written a failing test
    /// instead of returning it), so its findings can still be relayed.
    pub result: Option<EpisodeResult>,
    pub usage: Usage,
    /// The kernel failed (git, the file system).
    pub error: Option<String>,
    /// A reviewer's files, read before they were thrown away: `(path, text)`, capped, never a secrets file.
    pub wrote: Vec<(String, String)>,
}

/// What a finished episode task returns.
#[derive(Debug)]
pub(crate) enum Done {
    Builder(BuilderDone),
    ReadOnly(ReadOnlyDone),
}

fn send(tx: &EmitTx, events: Vec<Event>) {
    // The run task owns the receiver for as long as any episode runs; a closed channel means it is shutting down.
    let _ = tx.send(Emit(events));
}

/// Set by the progress sink when an episode touches a secret; wakes the episode's lease so it is stopped.
#[derive(Default)]
struct SecretWatch {
    hit: Mutex<Option<String>>,
    notify: Notify,
}

impl SecretWatch {
    fn hit(&self) -> Option<String> {
        self.hit.lock().ok().and_then(|h| h.clone())
    }
}

fn sink(tx: &EmitTx, eid: &Eid, watch: Arc<SecretWatch>) -> ProgressSink {
    let tx = tx.clone();
    let eid = eid.clone();
    Arc::new(move |p: ProgressEvent| {
        if let Some(why) = progress_secret_reason(&p.label)
            && let Ok(mut h) = watch.hit.lock()
            && h.is_none()
        {
            *h = Some(why);
            watch.notify.notify_one();
        }
        send(&tx, vec![Event::EpisodeProgress { eid: eid.clone(), label: p.label, detail: p.detail }])
    })
}

/// Run the provider until it ends, the lease expires (the future is dropped, which kills the process tree), the
/// kernel cancels, or the episode is seen touching a secret (then it ends as a violation, whatever it returned).
async fn run_leased(provider: &dyn Provider, req: EpisodeRequest, tx: &EmitTx, eid: &Eid, lease: Duration, cancel: oneshot::Receiver<()>) -> EpisodeOutcome {
    let watch = Arc::new(SecretWatch::default());
    let cancelled = async move {
        // A dropped sender is not a cancel: only an explicit send is.
        if cancel.await.is_err() {
            pending::<()>().await;
        }
    };
    let w = watch.clone();
    let stop = async move { w.notify.notified().await };
    let run = async {
        tokio::select! {
            out = run_cancellable(provider, req, sink(tx, eid, watch.clone()), cancelled) => out,
            () = stop => EpisodeOutcome::failed(ExitClass::Cancelled),
        }
    };
    let mut out = match tokio::time::timeout(lease, run).await {
        Ok(out) => out,
        Err(_) => EpisodeOutcome::failed(ExitClass::Timeout),
    };
    if let Some(why) = watch.hit() {
        out.exit = ExitClass::Violation { detail: why };
        out.result = None;
    }
    out
}

fn is_infra(exit: &ExitClass) -> bool {
    matches!(exit, ExitClass::Auth | ExitClass::Network | ExitClass::Limit { .. } | ExitClass::CliCrash { .. })
}

/// The events at the end of an episode: an updated session (when the provider chose its own), `EpisodeEnded`, and
/// one `Quota` per sample.
fn end_events(eid: &Eid, passed_session: &Option<String>, out: &EpisodeOutcome, exit: &ExitClass) -> Vec<Event> {
    let mut ev = Vec::new();
    if out.session_id.is_some() && &out.session_id != passed_session {
        ev.push(Event::EpisodeStarted { eid: eid.clone(), session: out.session_id.clone() });
    }
    let result = if matches!(exit, ExitClass::Clean) { out.result.clone() } else { None };
    ev.push(Event::EpisodeEnded { eid: eid.clone(), exit: exit.clone(), result, usage: out.usage.clone() });
    ev.extend(out.quota.iter().map(|q| Event::Quota { sample: q.clone() }));
    ev
}

struct Begun {
    git: Git,
    guard: Guard,
}

async fn begin(repo: &Path, role: Role, eid: &Eid, tx: &EmitTx) -> Result<Begun, String> {
    let repo = repo.to_path_buf();
    let (git, untracked, guard) = blocking(move || -> Result<(Git, Vec<String>, Guard), vcs::Error> {
        let git = Git::new(&repo)?;
        let untracked: Vec<String> = git.untracked()?.into_iter().collect();
        let guard = Guard::begin(&git, role)?;
        Ok((git, untracked, guard))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("could not snapshot the checkout: {e}"))?;
    let data = serde_json::to_value(GuardExt { eid: eid.clone(), untracked }).unwrap_or_default();
    send(tx, vec![Event::Ext { kind: EXT_GUARD.into(), data }]);
    Ok(Begun { git, guard })
}

async fn finish(guard: Guard) -> Result<GuardReport, String> {
    blocking(move || guard.finish()).await.map_err(|e| e.to_string())?.map_err(|e| format!("could not compare the checkout: {e}"))
}

async fn restore_to(git: &Git, head: &str, created: &[String]) -> Result<(), String> {
    let (git, head, created) = (git.clone(), head.to_string(), created.to_vec());
    blocking(move || restore(&git, &head, &created)).await.map_err(|e| e.to_string())?.map_err(|e| format!("could not restore the checkout: {e}"))
}

async fn run_check(runner: &Runner, repo: &Path, c: &CheckCmd, phase: OraclePhase, tx: &EmitTx) -> (bool, String) {
    let dir = match c.cwd.as_deref().map(str::trim).filter(|s| !s.is_empty() && *s != ".") {
        Some(rel) => repo.join(rel),
        None => repo.to_path_buf(),
    };
    let (passed, code, output, ms) = match runner.run(&c.cmd, &dir, Duration::from_secs(u64::from(c.timeout_s))).await {
        Ok(o) => (o.passed(), o.exit_code, if o.timed_out { format!("The check timed out.\n{}", o.output) } else { o.output }, o.duration_ms),
        Err(e) => (false, None, format!("The check could not run: {e}"), 0),
    };
    let output = tail(&output, ORACLE_OUTPUT_CHARS);
    send(tx, vec![Event::OracleRun { oid: c.oid.clone(), oracle: c.oracle.clone(), phase, exit_code: code, output: output.clone(), duration_ms: ms }]);
    (passed, output)
}

/// A restore reason: what failed, then the last [`REASON_LINES`] lines of its output.
fn failure_reason(what: &str, output: &str) -> String {
    let tail = last_lines(output, REASON_LINES);
    if tail.is_empty() { format!("{what} It printed nothing.") } else { format!("{what} The last lines of its output:\n{tail}") }
}

/// Read the change an episode left, before it is restored: the new text of created and edited files (secrets never
/// read), the deleted files, and a hash of the whole change.
async fn capture_change(repo: &Path, report: &GuardReport) -> RejectedChange {
    let repo = repo.to_path_buf();
    let written: Vec<String> = report.created.iter().chain(&report.modified).cloned().collect();
    let deleted = report.deleted.clone();
    blocking(move || {
        let mut files: Vec<String> = written.iter().chain(&deleted).cloned().collect();
        files.sort();
        files.dedup();
        let mut h = Sha256::new();
        let mut text = String::new();
        let mut paths = written.clone();
        paths.sort();
        for p in &paths {
            h.update(p.as_bytes());
            h.update([0u8]);
            if secret_path_reason(p).is_some() {
                h.update(b"secret");
                text.push_str(&format!("--- {p} (a secrets file: not shown)\n"));
                continue;
            }
            let body = std::fs::read(repo.join(p)).unwrap_or_default();
            h.update(Sha256::digest(&body));
            let s = String::from_utf8_lossy(&body);
            let left = CHANGE_CHARS.saturating_sub(text.chars().count());
            if left > 0 {
                let shown: String = s.chars().take(left.min(1_500)).collect();
                let cut = if shown.chars().count() < s.chars().count() { "\n[... cut]" } else { "" };
                text.push_str(&format!("--- {p} (as you wrote it)\n{shown}{cut}\n"));
            }
        }
        let mut gone = deleted.clone();
        gone.sort();
        for p in &gone {
            h.update(b"deleted:");
            h.update(p.as_bytes());
            text.push_str(&format!("--- {p} (deleted)\n"));
        }
        RejectedChange { files, text, hash: hex::encode(h.finalize()) }
    })
    .await
    .unwrap_or_default()
}

/// A secrets file among the changed paths, as a plain reason.
fn secret_in(paths: &[String]) -> Option<String> {
    paths.iter().find_map(|p| secret_path_reason(p))
}

/// True when `path` lies under one of `dirs` (repository relative, normalized).
fn under(path: &str, dirs: &[String]) -> bool {
    let key = longhaul_safety::paths::path_key(path);
    dirs.iter().any(|d| key.starts_with(&format!("{}/", longhaul_safety::paths::path_key(d.trim_end_matches('/')))))
}

/// A launcher that no longer holds the text the kernel wrote.
fn tampered_launcher(launchers: &[(PathBuf, String)]) -> Option<String> {
    launchers.iter().find(|(p, text)| std::fs::read_to_string(p).ok().as_deref() != Some(text.as_str())).map(|(p, _)| p.display().to_string())
}

/// The builder pipeline. Every path that does not retire restores the checkout to `job.head`.
pub(crate) async fn run_builder(job: BuilderJob) -> BuilderDone {
    let BuilderJob { eid, oid, repo, head, provider, req, lease, check, regression, pins, runner, commit_message, tx, cancel, allow_only, launchers, previous_change } = job;
    let done = |exit: ExitClass, result: Option<EpisodeResult>, usage: Usage, verdict: Verdict| BuilderDone {
        eid: eid.clone(),
        oid: oid.clone(),
        exit,
        result,
        usage,
        verdict,
    };
    let begun = match begin(&repo, Role::Builder, &eid, &tx).await {
        Ok(b) => b,
        Err(e) => {
            send(&tx, vec![Event::EpisodeEnded { eid: eid.clone(), exit: ExitClass::Cancelled, result: None, usage: Usage::default() }]);
            return done(ExitClass::Cancelled, None, Usage::default(), Verdict::Error(e));
        }
    };
    let session = req.session.clone();
    send(&tx, vec![Event::EpisodeStarted { eid: eid.clone(), session: session.clone() }]);
    let out = run_leased(&*provider, req, &tx, &eid, lease, cancel).await;
    let report = match finish(begun.guard).await {
        Ok(r) => r,
        Err(e) => {
            send(&tx, end_events(&eid, &session, &out, &out.exit));
            return done(out.exit.clone(), None, out.usage.clone(), Verdict::Error(e));
        }
    };
    let mut changed: Vec<String> = report.created.iter().chain(&report.modified).chain(&report.deleted).cloned().collect();
    changed.sort();
    changed.dedup();
    // Rules the guard cannot see: a secrets file written, a launcher changed.
    let broken = report
        .violation
        .clone()
        .or_else(|| secret_in(&changed))
        .or_else(|| tampered_launcher(&launchers).map(|p| format!("the episode changed the check launcher {p}, which only Longhaul writes")));
    let exit = match (&broken, &out.exit) {
        (Some(v), ExitClass::Clean | ExitClass::Timeout) => ExitClass::Violation { detail: v.clone() },
        _ => out.exit.clone(),
    };
    send(&tx, end_events(&eid, &session, &out, &exit));
    let result = if exit == ExitClass::Clean { out.result.clone() } else { None };
    let usage = out.usage.clone();
    let git = begun.git;
    let repeat = |reason: String, change: &RejectedChange| {
        if !change.files.is_empty() && previous_change.as_deref() == Some(change.hash.as_str()) {
            format!("This is the same change as the attempt rejected before. {reason}")
        } else {
            reason
        }
    };

    // Everything but a clean, rule abiding result is restored here.
    let early = match &exit {
        ExitClass::Clean => None,
        ExitClass::Cancelled => Some(Verdict::Cancelled),
        e if is_infra(e) => Some(Verdict::Infra),
        ExitClass::Timeout => {
            let change = capture_change(&repo, &report).await;
            Some(Verdict::Failed { reason: repeat("The episode ran out of time and was stopped.".into(), &change), output: None, change: Some(change) })
        }
        ExitClass::Violation { detail } => {
            let kind = if detail.contains("never lets an episode open secrets") { "secret" } else { "rule" };
            send(&tx, vec![Event::Violation { eid: Some(eid.clone()), kind: kind.into(), detail: detail.clone() }]);
            let change = capture_change(&repo, &report).await;
            Some(Verdict::Failed { reason: repeat(format!("The episode broke a rule: {detail}"), &change), output: None, change: Some(change) })
        }
        _ => Some(Verdict::Infra),
    };
    if let Some(v) = early {
        return match restore_to(&git, &head, &report.created).await {
            Ok(()) => done(exit, result, usage, v),
            Err(e) => done(exit, result, usage, Verdict::Error(e)),
        };
    }

    let touched = pins::touches_pinned(&changed, &pins);
    let outside: Vec<&String> = match &allow_only {
        Some(dirs) => changed.iter().filter(|p| report.deleted.contains(*p) || !under(p, dirs)).collect(),
        None => Vec::new(),
    };
    let verdict = if let (Some(dirs), false) = (&allow_only, outside.is_empty()) {
        let names: Vec<&str> = outside.iter().take(5).map(|s| s.as_str()).collect();
        let detail = format!("the check writer may only write test files under {}; it also changed {}", dirs.join(", "), names.join(", "));
        send(&tx, vec![Event::Violation { eid: Some(eid.clone()), kind: "check_writer".into(), detail: detail.clone() }]);
        Some((format!("Rejected: {detail}."), None))
    } else if !touched.is_empty() {
        let detail = format!("the change touched pinned file(s) {}", touched.join(", "));
        send(&tx, vec![Event::Violation { eid: Some(eid.clone()), kind: "pinned_file".into(), detail: detail.clone() }]);
        Some((format!("Rejected: {detail}. Checks and the files they depend on are frozen."), None))
    } else {
        let mut v = None;
        if let Some(c) = &check {
            let (ok, output) = run_check(&runner, &repo, c, OraclePhase::Candidate, &tx).await;
            if !ok {
                v = Some((failure_reason("The check failed.", &output), Some(output)));
            }
        }
        if v.is_none() {
            for r in &regression {
                let (ok, output) = run_check(&runner, &repo, r, OraclePhase::Regression, &tx).await;
                if !ok {
                    let what = if r.oid.as_str() == REPO_OID {
                        format!("The change broke the repository's own tests (`{}`), which passed before it.", r.cmd)
                    } else {
                        format!("The change broke the check of {}, which had already passed.", r.oid)
                    };
                    v = Some((failure_reason(&what, &output), Some(output)));
                    break;
                }
            }
        }
        v
    };
    if let Some((reason, output)) = verdict {
        let change = capture_change(&repo, &report).await;
        let v = Verdict::Failed { reason: repeat(reason, &change), output, change: Some(change) };
        return match restore_to(&git, &head, &report.created).await {
            Ok(()) => done(exit, result, usage, v),
            Err(e) => done(exit, result, usage, Verdict::Error(e)),
        };
    }

    // Retire: one commit of exactly the files the guard saw.
    let commit = {
        let (git, msg, files, head) = (git.clone(), commit_message, changed.clone(), head.clone());
        blocking(move || {
            if files.is_empty() {
                return Ok(head);
            }
            match git.commit_paths(&msg, &files) {
                Ok(sha) => Ok(sha),
                Err(vcs::Error::NothingToCommit) => Ok(head),
                Err(e) => Err(e),
            }
        })
        .await
    };
    match commit {
        Ok(Ok(sha)) => {
            let files = if sha == head { Vec::new() } else { changed };
            done(exit, result, usage, Verdict::Retired { commit: sha, files })
        }
        Ok(Err(e)) => {
            let why = format!("could not commit: {e}");
            match restore_to(&git, &head, &report.created).await {
                Ok(()) => done(exit, result, usage, Verdict::Error(why)),
                Err(e2) => done(exit, result, usage, Verdict::Error(format!("{why}; {e2}"))),
            }
        }
        Err(e) => done(exit, result, usage, Verdict::Error(e.to_string())),
    }
}

/// The text of the files a read only episode wrote, before the restore throws them away (capped, no secrets).
async fn read_written(repo: &Path, report: &GuardReport) -> Vec<(String, String)> {
    let repo = repo.to_path_buf();
    let paths: Vec<String> = report.created.iter().chain(&report.modified).filter(|p| secret_path_reason(p).is_none()).take(4).cloned().collect();
    blocking(move || {
        paths
            .into_iter()
            .filter_map(|p| {
                let body = std::fs::read(repo.join(&p)).ok()?;
                let s: String = String::from_utf8_lossy(&body).chars().take(CHANGE_CHARS).collect();
                Some((p, s))
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// A read only episode: any change to the checkout is a violation, recorded and restored.
pub(crate) async fn run_read_only(job: ReadOnlyJob) -> ReadOnlyDone {
    let ReadOnlyJob { eid, oid, role, repo, head, provider, req, lease, tx, cancel } = job;
    let mut done = ReadOnlyDone { eid: eid.clone(), oid, role, exit: ExitClass::Cancelled, result: None, usage: Usage::default(), error: None, wrote: Vec::new() };
    let begun = match begin(&repo, role, &eid, &tx).await {
        Ok(b) => b,
        Err(e) => {
            send(&tx, vec![Event::EpisodeEnded { eid: eid.clone(), exit: ExitClass::Cancelled, result: None, usage: Usage::default() }]);
            done.error = Some(e);
            return done;
        }
    };
    let session = req.session.clone();
    send(&tx, vec![Event::EpisodeStarted { eid: eid.clone(), session: session.clone() }]);
    let out = run_leased(&*provider, req, &tx, &eid, lease, cancel).await;
    let report = match finish(begun.guard).await {
        Ok(r) => r,
        Err(e) => {
            send(&tx, end_events(&eid, &session, &out, &out.exit));
            done.exit = out.exit;
            done.error = Some(e);
            return done;
        }
    };
    done.exit = match (&report.violation, &out.exit) {
        // A secret seen in the progress outranks a write.
        (_, ExitClass::Violation { .. }) => out.exit.clone(),
        (Some(v), _) => ExitClass::Violation { detail: v.clone() },
        (None, _) => out.exit.clone(),
    };
    send(&tx, end_events(&eid, &session, &out, &done.exit));
    done.usage = out.usage.clone();
    if let ExitClass::Violation { detail } = &done.exit {
        let kind = if report.violation.is_none() { "secret" } else { "read_only" };
        send(&tx, vec![Event::Violation { eid: Some(eid.clone()), kind: kind.into(), detail: detail.clone() }]);
        if role == Role::Reviewer && report.violation.is_some() && out.exit == ExitClass::Clean {
            // The pilot's reviewers wrote their failing test to disk instead of returning it: keep its text and the
            // result, so the findings still reach the builder.
            done.wrote = read_written(&repo, &report).await;
            done.result = out.result.clone();
        }
        if report.violation.is_some()
            && let Err(e) = restore_to(&begun.git, &head, &report.created).await
        {
            done.error = Some(e);
        }
    } else if done.exit == ExitClass::Clean {
        done.result = out.result;
    }
    done
}
