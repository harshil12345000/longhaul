//! P6.3: crash recovery. Killing the kernel at any record boundary and reopening gives the fold of the records
//! before the crash plus the recovery records, a checkout at the last green commit, and a run that resumes to the end.

mod common;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use longhaul_core::api::{Command, EpisodeState, RunStatus};
use longhaul_core::*;
use longhaul_kernel::Kernel;
use longhaul_provider::{MockOutcome, MockProvider, Script};
use longhaul_store::{ManualClock, Store};

/// Copy `records` into a fresh ledger in `dir` with the same timestamps (so the same hashes).
fn write_prefix(dir: &Path, records: &[Record]) -> Arc<ManualClock> {
    let clock = Arc::new(ManualClock::new(T0));
    let store = Store::open_with_clock(dir, clock.clone()).unwrap();
    let Event::RunCreated { run, .. } = &records[0].event else { panic!("seq 0 is RunCreated") };
    for r in records {
        clock.set(r.ts);
        let rec = store.append(run, r.event.clone()).unwrap();
        assert_eq!(rec.hash, r.hash, "the copy is the same ledger");
    }
    clock
}

/// Records recovery may add.
fn recovery_kind(e: &Event) -> bool {
    matches!(
        e,
        Event::EpisodeEnded { exit: ExitClass::Cancelled, result: None, .. }
            | Event::Status { status: ObStatus::Open, .. }
            | Event::RetireRestore { .. }
            | Event::Note { .. }
            | Event::RunPaused { .. }
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn killing_at_any_record_boundary_recovers_to_the_fold_plus_recovery_records() {
    let f = fixture();
    let mock = Arc::new(MockProvider::new(happy_script()));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let run = k.create_run("tiny shop math", &f.repo, None, None).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: two_plan() }).await.unwrap();
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    k.shutdown().await;
    drop(k);
    let full = records(&f.data, &run);
    let branch = format!("longhaul/{run}");
    let started = full.iter().position(|r| matches!(r.event, Event::RunStarted)).unwrap();
    let mut resumed = 0;
    let mut checked = 0;
    for cut in (started + 1)..full.len() {
        let prefix = &full[..cut];
        let before = longhaul_store::fold::fold(prefix);
        // The checkout as the crash left it: at the last recorded green commit, or one commit further when the
        // builder had committed but the retire was not recorded yet; with a stray file while a builder was busy.
        let pending_commit = {
            let planned = prefix.iter().rev().find_map(|r| match &r.event {
                Event::EpisodePlanned { eid, role: Role::Builder, .. } => Some(eid.clone()),
                _ => None,
            });
            let settled = planned.as_ref().is_some_and(|e| {
                prefix.iter().any(|r| matches!(&r.event, Event::RetireCommit { eid, .. } | Event::RetireRestore { eid, .. } if eid == e))
            });
            match (planned, settled) {
                (Some(e), false) => {
                    let guarded = prefix.iter().any(|r| matches!(&r.event, Event::Ext { kind, data } if kind == "kernel.guard" && data["eid"] == e.as_str()));
                    let commit = full[cut..].iter().find_map(|r| match &r.event {
                        Event::RetireCommit { eid, commit, .. } if *eid == e => Some(commit.clone()),
                        _ => None,
                    });
                    Some((guarded, commit))
                }
                _ => None,
            }
        };
        let head = match &pending_commit {
            Some((_, Some(c))) => c.clone(),
            _ => before.summary.head_commit.clone(),
        };
        git(&f.repo, &["checkout", "-q", "-B", &branch, &head]);
        git(&f.repo, &["reset", "-q", "--hard", &head]);
        let stray = f.repo.join("lib/stray.js");
        let _ = std::fs::remove_file(&stray);
        if matches!(pending_commit, Some((true, _))) {
            std::fs::write(&stray, "half written\n").unwrap();
        }

        let data = f.dir.path().join(format!("crash-{cut}"));
        let c = write_prefix(&data, prefix);
        let mock = Arc::new(MockProvider::new(happy_script()));
        let mut kc = cfg(&f, mock, c);
        kc.data_dir = data.clone();
        let k = Kernel::open(kc).await.unwrap();
        let view = k.view(&run).await.unwrap();
        let after = records(&data, &run);
        assert_eq!(&after[..cut], prefix, "recovery only appends");
        assert!(after[cut..].iter().all(|r| recovery_kind(&r.event)), "cut {cut}: unexpected recovery records {:?}", kinds(&after[cut..]));
        assert_eq!(view, longhaul_store::fold::fold(&after), "cut {cut}: the view is the fold");
        if before.summary.status == RunStatus::Running {
            assert_eq!(view.summary.status, RunStatus::Paused, "cut {cut}");
            assert!(matches!(after.last().map(|r| &r.event), Some(Event::RunPaused { reason }) if reason == "Recovered after a restart"));
            assert!(view.episodes.iter().all(|e| e.state == EpisodeState::Ended), "cut {cut}: no episode is left open");
            assert!(view.obligations.iter().all(|o| o.obligation.status != ObStatus::Active), "cut {cut}");
            assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), view.summary.head_commit, "cut {cut}: HEAD is the last green commit");
            assert_eq!(git(&f.repo, &["status", "--porcelain", "--untracked-files=all"]), "", "cut {cut}: the checkout is clean");
            checked += 1;
            // Resume a share of the cut points to the end.
            if cut % 3 == 0 {
                k.command(Command::Resume { run: run.clone() }).await.unwrap();
                assert_eq!(settle(&k, &run).await.status, RunStatus::Finished, "cut {cut}");
                let end = records(&data, &run);
                assert!(Store::open(&data).unwrap().verify(&run).unwrap().ok);
                let v = k.view(&run).await.unwrap();
                assert!(v.obligations.iter().all(|o| o.obligation.status == ObStatus::Discharged), "cut {cut}");
                assert_head_green_at_every_retire_and_restore(&f.repo, &end, &branch);
                resumed += 1;
            }
        } else {
            assert_eq!(after.len(), cut, "cut {cut}: a run that was not running needs no recovery");
        }
        k.shutdown().await;
    }
    assert!(checked >= 10, "{checked} running cut points were checked");
    assert!(resumed >= 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_kernel_dropped_mid_episode_kills_it_and_recovers_on_reopen() {
    let f = fixture();
    let slow = Script::new().on_oid("O1", MockOutcome::clean("slow").with_file("lib/add.js", ADD_OK).with_sleep(Duration::from_secs(600)));
    let mock = Arc::new(MockProvider::new(slow));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let run = k.create_run("drop", &f.repo, None, None).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: vec![draft("add", "o1.js", &[])] }).await.unwrap();
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    let mut ev = k.subscribe();
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    // Wait (event driven) for the episode to start.
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Ok(longhaul_core::api::KernelEvent::Record { record }) = ev.recv().await
                && matches!(record.event, Event::EpisodeStarted { .. })
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    k.shutdown().await;
    drop(k);

    let mock = Arc::new(MockProvider::new(happy_script()));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let view = k.view(&run).await.unwrap();
    assert_eq!(view.summary.status, RunStatus::Paused);
    let recs = records(&f.data, &run);
    assert!(recs.iter().any(|r| matches!(r.event, Event::EpisodeEnded { exit: ExitClass::Cancelled, .. })));
    assert_eq!(ob(&view, "O1").attempts_used, 0, "a cancelled episode charges nothing");
    assert_eq!(ob(&view, "O1").obligation.status, ObStatus::Open);
    k.command(Command::Resume { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
    assert_eq!(ob(&k.view(&run).await.unwrap(), "O1").obligation.status, ObStatus::Discharged);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_refuses_a_dirty_checkout() {
    let f = fixture();
    let mock = Arc::new(MockProvider::new(happy_script()));
    let k = Kernel::open(cfg(&f, mock, clock())).await.unwrap();
    let run = k.create_run("pause", &f.repo, None, None).await.unwrap();
    k.command(Command::SubmitPlan { run: run.clone(), drafts: two_plan() }).await.unwrap();
    k.command(Command::ApprovePlan { run: run.clone() }).await.unwrap();
    k.command(Command::Start { run: run.clone() }).await.unwrap();
    k.command(Command::Pause { run: run.clone(), reason: String::new() }).await.unwrap();
    let snap = settle(&k, &run).await;
    assert_eq!(snap.status, RunStatus::Paused);
    std::fs::write(f.repo.join("lib/owner.txt"), "owner was here\n").unwrap();
    let err = k.command(Command::Resume { run: run.clone() }).await.unwrap_err();
    assert!(err.reason.contains("uncommitted"), "{err}");
    std::fs::remove_file(f.repo.join("lib/owner.txt")).unwrap();
    k.command(Command::Resume { run: run.clone() }).await.unwrap();
    assert_eq!(settle(&k, &run).await.status, RunStatus::Finished);
}
