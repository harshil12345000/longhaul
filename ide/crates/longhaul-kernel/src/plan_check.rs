//! "Test checks": the owner's explicit action that tries a planner's pending checks on the base commit
//! before approving the plan.
//!
//! - [`test_drafts`]: runs admission of every command check (red on base, twice the same, pins hashed) in the
//!   checkout at the base commit and returns one [`CheckTest`] per draft: Fails now / Already passes / Broken. Nothing
//!   is admitted and no work starts; the checkout is left as it was (admission refuses a check that changes it).
//! - [`approval_refusal`]: why `ApprovePlan` must wait: command checks that are neither tested red nor waived.
//! - [`summary_note`]: the plain words recorded next to the results.
//!
//! The security rule stays: a model written check runs only when the owner presses "Test checks"
//! or approves; the commands are in the run view (`RunView::pending_plan`) as text before that.

use std::path::Path;

use longhaul_core::api::{CheckTest, CheckVerdict, PendingPlan};
use longhaul_core::{ObligationDraft, OracleKind};
use longhaul_safety::oracle::{Rejection, Runner, admit_with_evidence};
use longhaul_safety::vcs::Git;

use crate::episode::ORACLE_OUTPUT_CHARS;
use crate::util::{blocking, tail};

fn short(c: &str) -> &str {
    c.get(..7).unwrap_or(c)
}

/// The checkout is at `base` with nothing uncommitted, so "red on base" can be measured.
async fn on_base(repo: &Path, base: &str) -> Result<(), String> {
    let (repo, base) = (repo.to_path_buf(), base.to_string());
    let probe = blocking(move || -> Result<(), String> {
        let git = Git::new(&repo).map_err(|e| format!("The repository cannot be opened: {e}"))?;
        let head = git.head().map_err(|e| e.to_string())?;
        if head != base {
            return Err(format!("The checkout is at {}, not at the run's base commit {}. Check out the base commit so the checks can be tried on it.", short(&head), short(&base)));
        }
        if !git.is_clean().map_err(|e| e.to_string())? {
            return Err("The checkout has uncommitted changes, so the checks cannot be tried on the base commit. Commit or undo them first.".into());
        }
        Ok(())
    })
    .await;
    probe.map_err(|e| e.to_string())?
}

fn first_line(s: &str) -> Option<String> {
    s.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(200).collect())
}

fn sentence(r: &Rejection) -> String {
    let t = r.to_string();
    let mut c = t.chars();
    match c.next() {
        Some(f) => format!("{}{}.", f.to_uppercase(), c.as_str()),
        None => t,
    }
}

/// Test every draft's check on the base commit. `Err` only when nothing could be tested (the checkout is off base or
/// dirty); a check that cannot be used is a `Broken` verdict with its reason.
pub(crate) async fn test_drafts(drafts: &[ObligationDraft], repo: &Path, base: &str, runner: &Runner) -> Result<Vec<CheckTest>, String> {
    on_base(repo, base).await?;
    let mut out = Vec::with_capacity(drafts.len());
    for d in drafts {
        let command = match &d.oracle {
            OracleKind::Command { cmd, .. } => Some(cmd.clone()),
            OracleKind::PanelRubric { .. } | OracleKind::Human { .. } => None,
        };
        let mut t = CheckTest {
            key: d.key.clone(),
            title: d.title.clone(),
            command: command.clone(),
            pinned: d.pinned_paths.clone(),
            verdict: None,
            reason: "Decided by a person or a panel; nothing runs.".into(),
            exit_code: None,
            output: String::new(),
            waived: false,
        };
        if command.is_some() {
            match admit_with_evidence(d, repo, base, runner).await {
                Ok(a) => {
                    let output = if a.red.timed_out { format!("The check timed out.\n{}", a.red.output) } else { a.red.output.clone() };
                    t.verdict = Some(CheckVerdict::FailsNow);
                    t.exit_code = a.red.exit_code;
                    t.reason = match first_line(&output) {
                        Some(l) => format!("Fails now, as it should: {l}"),
                        None => format!("Fails now, as it should (exit {}).", a.red.exit_code.map_or_else(|| "none".into(), |c| c.to_string())),
                    };
                    t.output = tail(&output, ORACLE_OUTPUT_CHARS);
                }
                Err(Rejection::AlreadyGreen) => {
                    t.verdict = Some(CheckVerdict::AlreadyPasses);
                    t.reason = "Already passes on the base commit, so passing it later proves nothing: not a real check.".into();
                }
                Err(Rejection::NotOnBase { head, base }) => return Err(format!("The checkout moved to {} while the checks ran (the base commit is {}).", short(&head), short(&base))),
                Err(e) => {
                    t.verdict = Some(CheckVerdict::Broken);
                    t.reason = sentence(&e);
                }
            }
        }
        out.push(t);
    }
    Ok(out)
}

/// The plain summary recorded with the results.
pub(crate) fn summary_note(results: &[CheckTest]) -> String {
    let n = |v: CheckVerdict| results.iter().filter(|c| c.verdict == Some(v)).count();
    let mut s = format!(
        "Checks tested on the base commit, nothing started: {} fails now, as it should; {} already passes (not a real check); {} broken.",
        n(CheckVerdict::FailsNow),
        n(CheckVerdict::AlreadyPasses),
        n(CheckVerdict::Broken)
    );
    for c in results.iter().filter(|c| matches!(c.verdict, Some(CheckVerdict::AlreadyPasses | CheckVerdict::Broken))) {
        s.push_str(&format!(" {}: {}", c.key, c.reason));
    }
    s
}

/// Why the pending plan cannot be approved yet, or `None` when it can.
pub(crate) fn approval_refusal(p: &PendingPlan) -> Option<String> {
    let blocking = p.blocking();
    if blocking.is_empty() {
        return None;
    }
    if blocking.iter().all(|c| c.verdict.is_none()) && p.checks.iter().all(|c| c.verdict.is_none()) {
        return Some("The plan's checks have not been tested yet. Press Test checks first: each check must fail now on the base commit, or be waived.".into());
    }
    let names: Vec<String> = blocking
        .iter()
        .map(|c| match c.verdict {
            None => format!("{} (not tested)", c.key),
            Some(CheckVerdict::AlreadyPasses) => format!("{} (already passes)", c.key),
            Some(CheckVerdict::Broken) => format!("{} (broken)", c.key),
            Some(CheckVerdict::FailsNow) => c.key.clone(),
        })
        .collect();
    Some(format!("These checks are not tested red: {}. Press Test checks again, ask for a new plan, or waive them.", names.join(", ")))
}
