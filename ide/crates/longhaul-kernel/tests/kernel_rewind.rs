//! Checkpoints are real commits and the owner can go back to one (`Kernel::rewind`); the
//! digest carries a "kept" reason per retire and per provider actuals; and the safety claims that had no test yet
//! (resume refuses a moved branch or a checkout on another branch; the owner's `main` never moves, even on rewind).

mod common;

use std::sync::Arc;

use common::*;
use longhaul_core::api::{Command, RunStatus};
use longhaul_core::*;
use longhaul_kernel::Kernel;
use longhaul_provider::{MockOutcome, MockProvider};
use longhaul_store::Store;

async fn finished_two_plan(f: &Fixture, mock: Arc<MockProvider>) -> (Kernel, RunId) {
    let k = Kernel::open(cfg(f, mock, clock())).await.expect("kernel opens");
    let run = k.create_run("tiny shop math", &f.repo, None, None).await.expect("run created");
    k.command(Command::SubmitPlan { run: run.clone(), drafts: two_plan() }).await.expect("plan submitted");
    k.command(Command::ApprovePlan { run: run.clone() }).await.expect("plan approved");
    k.command(Command::Start { run: run.clone() }).await.expect("run started");
    let snap = settle(&k, &run).await;
    assert_eq!(snap.status, RunStatus::Finished);
    (k, run)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rewind_reverts_later_checkpoints_reopens_them_and_never_moves_main() {
    let f = fixture();
    // After the rewind, O2 is redone by its fallback outcome.
    let script = happy_script().on_oid("O2", MockOutcome::clean("redid mul").with_file("lib/mul.js", MUL_OK));
    let (k, run) = finished_two_plan(&f, Arc::new(MockProvider::new(script))).await;
    let main_before = git(&f.repo, &["rev-parse", "main"]);

    // Checkpoints are the real retire commits, oldest first, all live.
    let d = k.digest(&run).await.expect("digest");
    assert_eq!(d.checkpoints.len(), 2);
    assert!(d.checkpoints.iter().all(|c| c.live));
    let (c1, c2) = (d.checkpoints[0].clone(), d.checkpoints[1].clone());
    assert_eq!(c1.oid.as_str(), "O1");
    assert_eq!(c2.oid.as_str(), "O2");
    assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), c2.commit);
    // Every kept change has a Why entry with a reason.
    let kept: Vec<_> = d.why.iter().filter(|w| w.what == "kept").collect();
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().all(|w| w.reason.contains("check passed")), "{kept:?}");
    // Actuals per provider add up.
    assert_eq!(d.actuals.per_provider.len(), 1);
    assert_eq!(d.actuals.per_provider[0].provider, ProviderKind::Mock);
    assert_eq!(d.actuals.per_provider[0].episodes, d.actuals.episodes);

    // Refusals: an unknown commit, a too short name, the current checkpoint.
    let r = k.rewind(&run, "0123456789abcdef", "no").await.expect_err("unknown commit refused");
    assert!(r.reason.contains("not a checkpoint"), "{}", r.reason);
    let r = k.rewind(&run, "abc", "no").await.expect_err("short name refused");
    assert!(r.reason.contains("at least 7"), "{}", r.reason);
    let r = k.rewind(&run, &c2.commit, "no").await.expect_err("already there");
    assert!(r.reason.contains("already at that checkpoint"), "{}", r.reason);
    // A dirty checkout is refused and left as it is.
    std::fs::write(f.repo.join("owner.txt"), "mine").unwrap();
    let r = k.rewind(&run, &c1.commit[..10], "no").await.expect_err("dirty checkout refused");
    assert!(r.reason.contains("uncommitted"), "{}", r.reason);
    assert!(f.repo.join("owner.txt").exists(), "the owner's file is untouched");
    std::fs::remove_file(f.repo.join("owner.txt")).unwrap();

    // Go back to O1's checkpoint (by a prefix).
    k.rewind(&run, &c1.commit[..10], "try another mul").await.expect("rewind works");
    let view = k.view(&run).await.expect("view");
    assert_eq!(view.summary.status, RunStatus::Paused, "a finished run is left paused after a rewind");
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Discharged, "work before the checkpoint stays");
    let o2 = ob(&view, "O2");
    assert_eq!(o2.obligation.status, ObStatus::Open, "work after the checkpoint is reopened");
    assert_eq!(o2.obligation.budget.reopens_left, caps().reopens_per_obligation - 1, "the reopen is charged");
    assert!(o2.obligation.notes_for_next[0].contains("try another mul"), "{:?}", o2.obligation.notes_for_next);
    // The revert is a new commit on the run branch: history kept, tree equal to the checkpoint, main untouched.
    let head = git(&f.repo, &["rev-parse", "HEAD"]);
    assert_ne!(head, c1.commit, "a revert commit, not a reset");
    assert_eq!(view.summary.head_commit, head);
    git(&f.repo, &["merge-base", "--is-ancestor", &c2.commit, "HEAD"]);
    assert_eq!(git(&f.repo, &["diff", "--stat", &c1.commit, "HEAD"]), "", "the tree equals the checkpoint");
    assert!(!f.repo.join("lib/mul.js").exists());
    assert_eq!(git(&f.repo, &["rev-parse", "--abbrev-ref", "HEAD"]), format!("longhaul/{run}"));
    assert_eq!(git(&f.repo, &["rev-parse", "main"]), main_before, "the owner's branch never moves");
    assert_eq!(git(&f.repo, &["status", "--porcelain", "--untracked-files=all"]), "");

    // The digest marks the reverted checkpoint dead and drops O2's proof of landing.
    let d = k.digest(&run).await.expect("digest");
    assert!(d.checkpoints.iter().find(|c| c.commit == c2.commit).is_some_and(|c| !c.live));
    assert!(d.checkpoints.iter().find(|c| c.commit == c1.commit).is_some_and(|c| c.live));
    assert!(d.proofs.iter().find(|p| p.oid.as_str() == "O2").is_some_and(|p| p.head_sha.is_none()));
    assert!(d.why.iter().any(|w| w.what == "restored" && w.reason.contains("rewound to")));

    // A paused run cannot be rewound while running; resuming redoes O2 and finishes.
    k.command(Command::Resume { run: run.clone() }).await.expect("resume");
    let snap = settle(&k, &run).await;
    assert_eq!(snap.status, RunStatus::Finished);
    let view = k.view(&run).await.expect("view");
    assert_eq!(ob(&view, "O2").obligation.status, ObStatus::Discharged);
    assert_eq!(git(&f.repo, &["rev-parse", "main"]), main_before, "main still has not moved");

    let recs = records(&f.data, &run);
    assert!(Store::open(&f.data).unwrap().verify(&run).unwrap().ok, "the ledger verifies");
    assert_eq!(longhaul_store::fold::fold(&recs), view, "the view is the fold of the ledger");
    assert_head_green_at_every_retire_and_restore(&f.repo, &recs, &format!("longhaul/{run}"));

    // Back to the very start: everything is reverted and reopened.
    k.command(Command::Pause { run: run.clone(), reason: String::new() }).await.expect_err("a finished run is not running");
    k.rewind(&run, &f.base, "start over").await.expect("rewind to the base");
    let view = k.view(&run).await.expect("view");
    assert_eq!(view.summary.status, RunStatus::Paused);
    assert_eq!(git(&f.repo, &["diff", "--stat", &f.base, "HEAD"]), "", "the tree equals the base commit");
    assert_eq!(git(&f.repo, &["rev-parse", "main"]), main_before);
    // O2 has no reopen left (caps allow one), so it parks; O1 is reopened.
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Open);
    assert_eq!(ob(&view, "O2").obligation.status, ObStatus::Parked);
    k.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rewind_is_refused_while_running_and_resume_refuses_a_moved_branch() {
    let f = fixture();
    // O1 retires; O2's builder is slow so the run is still running when we ask.
    let script = happy_script()
        .on_attempt("O2", 1, MockOutcome::clean("slow mul").with_file("lib/mul.js", MUL_OK).with_sleep(std::time::Duration::from_secs(2)));
    let k = Kernel::open(cfg(&f, Arc::new(MockProvider::new(script)), clock())).await.expect("kernel opens");
    let run = k.create_run("tiny shop math", &f.repo, None, None).await.expect("run created");
    k.command(Command::SubmitPlan { run: run.clone(), drafts: two_plan() }).await.expect("plan");
    k.command(Command::ApprovePlan { run: run.clone() }).await.expect("approve");
    k.command(Command::Start { run: run.clone() }).await.expect("start");
    let r = k.rewind(&run, &f.base, "no").await.expect_err("refused while running");
    assert!(r.reason.contains("Pause the run"), "{}", r.reason);

    // Pause, let the episode end, then move the run branch by hand: resume must refuse.
    k.command(Command::Pause { run: run.clone(), reason: "lunch".into() }).await.expect("pause");
    let snap = settle(&k, &run).await;
    assert_eq!(snap.status, RunStatus::Paused);
    std::fs::write(f.repo.join("owner.txt"), "mine").unwrap();
    git(&f.repo, &["add", "owner.txt"]);
    git(&f.repo, &["commit", "-q", "-m", "owner commit on the run branch"]);
    let r = k.command(Command::Resume { run: run.clone() }).await.expect_err("a moved branch is refused");
    assert!(r.reason.contains("moved"), "{}", r.reason);
    let r = k.rewind(&run, &f.base, "no").await.expect_err("rewind refuses a moved branch too");
    assert!(r.reason.contains("moved"), "{}", r.reason);

    // A checkout on another branch is refused as well, and the kernel does not switch it back.
    git(&f.repo, &["checkout", "-q", "main"]);
    let r = k.command(Command::Resume { run: run.clone() }).await.expect_err("another branch is refused");
    assert!(r.reason.contains("not on the run branch"), "{}", r.reason);
    assert_eq!(git(&f.repo, &["rev-parse", "--abbrev-ref", "HEAD"]), "main", "the kernel leaves the owner's checkout alone");
    assert_eq!(git(&f.repo, &["rev-parse", "main"]), f.base, "main never moved");
    k.shutdown().await;
}
