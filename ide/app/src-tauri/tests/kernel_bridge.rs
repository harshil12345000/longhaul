//! Kernel bridge (unit P7.6): the replay host (demo and ledger files, seek, play with recorded timing,
//! pause), read only replays, one subscription with views coalesced to 10 per second, the KernelHost
//! trait with a fake live host, and quota feeding the usage store. Timing and rate tests use tokio's
//! paused clock; the throttle is also tested on synthetic instants.

use longhaul_app_lib::dto::KernelInfo;
use longhaul_app_lib::kernel_bridge::demo::{MAX_GAP, demo_records, load_ledger_file, validate};
use longhaul_store::fold::fold as store_fold;
use longhaul_app_lib::kernel_bridge::throttle::{VIEW_EVERY, ViewThrottle};
use longhaul_app_lib::kernel_bridge::live::LiveHost;
use longhaul_app_lib::kernel_bridge::{BridgeError, HostEvents, HostFuture, KernelBridge, KernelHost, KernelSink};
use longhaul_kernel::provider::{MockProvider, Script};
use longhaul_kernel::{KernelCfg, Providers, mock_routing};
use longhaul_app_lib::system::usage::UsageStore;
use longhaul_core::api::{Command, KernelEvent, RunSummary, RunView};
use longhaul_core::*;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

/// The store's fold of a prefix, named like the replay.
fn fold(run: RunId, records: &[Record]) -> RunView {
    let mut v = store_fold(records);
    v.summary.run = run;
    v
}

type Seen = Arc<Mutex<Vec<(Instant, KernelEvent)>>>;

fn collector() -> (KernelSink, Seen) {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let s = seen.clone();
    (Arc::new(move |e| s.lock().expect("lock").push((Instant::now(), e))), seen)
}

fn records_seen(seen: &Seen) -> Vec<u64> {
    seen.lock()
        .expect("lock")
        .iter()
        .filter_map(|(_, e)| match e {
            KernelEvent::Record { record } => Some(record.seq),
            _ => None,
        })
        .collect()
}

fn views_seen(seen: &Seen) -> Vec<(Instant, RunView)> {
    seen.lock()
        .expect("lock")
        .iter()
        .filter_map(|(t, e)| match e {
            KernelEvent::View { view } => Some((*t, view.clone())),
            _ => None,
        })
        .collect()
}

fn bridge(dir: &Path, usage: Option<Arc<UsageStore>>) -> KernelBridge {
    KernelBridge::demo(dir.join("data"), usage)
}

/// Lets the forwarding task catch up.
async fn settle() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
}

/// Waits until a replay has stopped playing (bounded).
async fn until_stopped(b: &KernelBridge, run: &RunId) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while b.replays().is_playing(run) {
        assert!(Instant::now() < deadline, "replay did not finish");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    // The last view may wait up to one throttle window before it goes out.
    tokio::time::sleep(VIEW_EVERY + Duration::from_millis(100)).await;
    settle().await;
}

#[test]
fn the_demo_ledger_comes_from_the_store_and_verifies() {
    let records = demo_records();
    validate(&records).expect("the demo chain verifies");
    assert!(records.len() >= 50, "{} records", records.len());
    assert_eq!(records, longhaul_store::demo::demo_records(), "the store's demo, not a copy");
    let view = fold(RunId::new("r"), &records);
    assert_eq!(view.last_seq, records.last().expect("last").seq);
    assert!(!view.obligations.is_empty() && !view.episodes.is_empty());
}

#[tokio::test]
async fn replay_opens_seeks_and_serves_only_what_has_happened() {
    let dir = tempfile::tempdir().expect("tempdir");
    let b = bridge(dir.path(), None);
    let (sink, seen) = collector();
    b.subscribe(sink);
    let run = b.replay_open("demo").await.expect("open demo");
    assert!(run.as_str().starts_with("replay-"), "{run}");
    settle().await;
    let views = views_seen(&seen);
    assert_eq!(views.len(), 1, "opening shows the first view");
    assert_eq!(views[0].1.summary.run, run);
    assert_eq!(views[0].1, fold(run.clone(), &demo_records()[..1]));
    assert_eq!(b.records(&run, 0, 100).await.expect("records").len(), 1);
    assert!(b.runs().await.iter().any(|s: &RunSummary| s.run == run));

    let total = demo_records().len() as u64;
    b.replay_seek(&run, 3).expect("seek");
    assert_eq!(b.view(&run).await.expect("view"), fold(run.clone(), &demo_records()[..4]));
    assert_eq!(b.records(&run, 0, 100).await.expect("records").len(), 4);
    assert_eq!(b.records(&run, 2, 1).await.expect("records")[0].seq, 2, "from_seq and limit");
    b.replay_seek(&run, 2).expect("seek back");
    assert_eq!(b.view(&run).await.expect("view"), fold(run.clone(), &demo_records()[..3]));
    b.replay_seek(&run, u64::MAX).expect("seek to the end");
    let end = b.view(&run).await.expect("view");
    assert_eq!(end.last_seq, total - 1);
    assert_eq!(end, fold(run.clone(), &demo_records()));

    assert!(matches!(b.view(&RunId::new("nope")).await, Err(BridgeError::UnknownRun(_))));
    assert!(b.replay_seek(&RunId::new("nope"), 1).is_err());
    assert!(b.replay_open("  ").await.is_err());
}

#[tokio::test]
async fn replays_are_read_only_and_live_commands_need_a_kernel() {
    let dir = tempfile::tempdir().expect("tempdir");
    let b = bridge(dir.path(), None);
    let run = b.replay_open("demo").await.expect("open");
    let cmd = Command::Start { run: run.clone() };
    assert!(matches!(b.command(cmd).await, Err(BridgeError::ReadOnly)));
    assert!(matches!(b.command(Command::Pause { run: run.clone(), reason: "x".into() }).await, Err(BridgeError::ReadOnly)));
    let create = Command::CreateRun { goal: "x".into(), repo_path: "y".into(), caps: None, routing: None, context: None, origin_chat: None };
    assert!(matches!(b.command(create.clone()).await, Err(BridgeError::NotOpen)));
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    b.open(&repo.to_string_lossy()).await.expect("open");
    assert!(matches!(b.command(create).await, Err(BridgeError::NoKernel)));
    assert!(matches!(b.command(Command::Start { run }).await, Err(BridgeError::ReadOnly)), "still read only with a kernel open");
}

#[tokio::test(start_paused = true)]
async fn play_follows_recorded_timing_and_wakes_only_when_due() {
    let dir = tempfile::tempdir().expect("tempdir");
    let b = bridge(dir.path(), None);
    let (sink, seen) = collector();
    b.subscribe(sink);
    let run = b.replay_open("demo").await.expect("open");
    let records = demo_records();
    let gap = |i: usize| Duration::from_millis((records[i].ts - records[i - 1].ts) as u64).min(MAX_GAP);
    // When each record is due at 1x (records with the same timestamp come together).
    let due: Vec<Duration> = (1..records.len()).scan(Duration::ZERO, |t, i| {
        *t += gap(i);
        Some(*t)
    }).collect();
    let ms = Duration::from_millis(2);
    // A record that is clearly apart from the ones before and after it.
    let k = (0..due.len() - 1).find(|&k| due[k] > ms && (k == 0 || due[k] > due[k - 1] + ms) && due[k + 1] > due[k] + ms).expect("a spaced record");
    let before: Vec<u64> = (1..=k as u64).filter(|i| due[*i as usize - 1] < due[k]).collect();
    let at: Vec<u64> = (1..=k as u64 + 1).collect();
    b.replay_play(&run, 1.0).expect("play");
    assert!(b.replays().is_playing(&run));
    tokio::time::sleep(due[k] - Duration::from_millis(1)).await;
    settle().await;
    assert_eq!(records_seen(&seen), before, "nothing is applied before it is due");
    tokio::time::sleep(ms).await;
    settle().await;
    assert_eq!(records_seen(&seen), at, "exactly the records that are due");

    b.replay_pause(&run).expect("pause");
    let at = b.replays().position(&run).expect("position");
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(b.replays().position(&run), Some(at), "a paused replay does not move");
    assert!(!b.replays().is_playing(&run));

    assert!(b.replay_play(&run, 0.0).is_err() && b.replay_play(&run, f64::NAN).is_err() && b.replay_play(&run, 1000.0).is_err());
    b.replay_play(&run, 100.0).expect("play fast");
    until_stopped(&b, &run).await;
    let all: Vec<u64> = (1..records.len() as u64).collect();
    assert_eq!(records_seen(&seen), all, "every record once, in order");
    let views = views_seen(&seen);
    let last = &views.last().expect("views").1;
    assert_eq!(last.last_seq, records.last().expect("last").seq, "the final view is not lost to coalescing");
    assert_eq!(last, &fold(run.clone(), &records));

    b.replay_play(&run, 100.0).expect("play again from the end restarts");
    assert!(b.replays().is_playing(&run));
    until_stopped(&b, &run).await;
    assert_eq!(records_seen(&seen).len(), 2 * all.len());
}

#[tokio::test(start_paused = true)]
async fn views_are_coalesced_to_ten_per_second_per_run() {
    let dir = tempfile::tempdir().expect("tempdir");
    let b = bridge(dir.path(), None);
    let (sink, seen) = collector();
    b.subscribe(sink);
    let run = b.replay_open("demo").await.expect("open");
    let started = Instant::now();
    b.replay_play(&run, 100.0).expect("play");
    until_stopped(&b, &run).await;
    let views: Vec<Instant> = views_seen(&seen).into_iter().filter(|(_, v)| v.summary.run == run).map(|(t, _)| t).collect();
    let records = records_seen(&seen).len();
    assert!(views.len() < records, "{} views for {records} records", views.len());
    for pair in views.windows(2) {
        assert!(pair[1] - pair[0] >= VIEW_EVERY, "views {:?} apart", pair[1] - pair[0]);
    }
    let elapsed = views.last().expect("view").duration_since(started);
    let per_second = (views.len() as f64 - 1.0) / elapsed.as_secs_f64();
    assert!(views.len() >= 5, "the replay took long enough to need several views: {}", views.len());
    assert!(per_second <= 10.0 + 1e-9, "{per_second} views per second");
}

fn summary(run: &str) -> RunView {
    fold(RunId::new(run), &demo_records()[..1])
}

#[tokio::test]
async fn throttle_lets_the_first_view_through_and_keeps_the_newest() {
    let mut t = ViewThrottle::new(VIEW_EVERY);
    let t0 = Instant::now();
    let mut out = Vec::new();
    for i in 0..1000u64 {
        let mut v = summary("a");
        v.last_seq = i;
        let now = t0 + Duration::from_millis(i);
        out.extend(t.offer(v, now));
        out.extend(t.take_due(now));
    }
    assert_eq!(out[0].last_seq, 0, "the first view goes out at once");
    assert!(out.len() <= 11, "{} views in one second", out.len());
    assert_eq!(t.next_due(), Some(t0 + Duration::from_millis(900) + VIEW_EVERY), "the newest waits for its window");
    let last = t.take_due(t0 + Duration::from_millis(1000));
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].last_seq, 999, "the newest view wins");
    assert_eq!(t.next_due(), None, "nothing pending, no timer");
    assert_eq!(t.offer(summary("b"), t0 + Duration::from_millis(1000)).map(|v| v.summary.run), Some(RunId::new("b")), "runs are throttled apart");
}

#[tokio::test]
async fn ledger_files_replay_and_broken_ones_are_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let b = bridge(dir.path(), None);
    let records = demo_records();
    let jsonl: String = records.iter().map(|r| serde_json::to_string(r).expect("json") + "\n").collect();
    let good = dir.path().join("run.jsonl");
    std::fs::write(&good, &jsonl).expect("write");
    let run = b.replay_open(&good.to_string_lossy()).await.expect("open file");
    b.replay_seek(&run, u64::MAX).expect("seek");
    assert_eq!(b.view(&run).await.expect("view").last_seq, records.last().expect("last").seq);

    let array = dir.path().join("run.json");
    std::fs::write(&array, serde_json::to_string(&records).expect("json")).expect("write");
    assert_eq!(load_ledger_file(&array).expect("array form").len(), records.len());

    let mut broken = records.clone();
    broken[5].prev = "0000".into();
    let bad = dir.path().join("broken.jsonl");
    std::fs::write(&bad, broken.iter().map(|r| serde_json::to_string(r).expect("json") + "\n").collect::<String>()).expect("write");
    let err = b.replay_open(&bad.to_string_lossy()).await.expect_err("broken chain");
    assert!(err.to_string().contains("record 5"), "{err}");

    let headless = dir.path().join("headless.jsonl");
    std::fs::write(&headless, records[1..].iter().map(|r| serde_json::to_string(r).expect("json") + "\n").collect::<String>()).expect("write");
    assert!(b.replay_open(&headless.to_string_lossy()).await.is_err(), "must start with a run");

    let sqlite = dir.path().join("ledger.db");
    std::fs::write(&sqlite, b"SQLite format 3\0rest").expect("write");
    assert!(b.replay_open(&sqlite.to_string_lossy()).await.expect_err("sqlite").to_string().contains("database"));
    let garbage = dir.path().join("garbage.jsonl");
    std::fs::write(&garbage, "hello\n").expect("write");
    assert!(b.replay_open(&garbage.to_string_lossy()).await.is_err());
    std::fs::write(dir.path().join("empty.jsonl"), "").expect("write");
    assert!(b.replay_open(&dir.path().join("empty.jsonl").to_string_lossy()).await.is_err());
    assert!(b.replay_open(&dir.path().join("missing.jsonl").to_string_lossy()).await.is_err());
}

#[tokio::test]
async fn kernel_open_keeps_one_data_folder_per_repository() {
    let dir = tempfile::tempdir().expect("tempdir");
    let b = bridge(dir.path(), None);
    let repo = dir.path().join("my repo");
    std::fs::create_dir_all(&repo).expect("repo");
    let info: KernelInfo = b.open(&repo.to_string_lossy()).await.expect("open");
    let expected = b.repo_data_dir(&repo);
    assert!(expected.starts_with(dir.path().join("data").join("kernels")));
    assert_eq!(expected.file_name().expect("name").len(), 16);
    assert!(expected.is_dir(), "created");
    assert_eq!(info.data_dir, expected.to_string_lossy().replace('\\', "/"));
    assert!(!info.repo_path.contains('\\'));
    let again = b.open(&repo.to_string_lossy()).await.expect("open again");
    assert_eq!(again.data_dir, info.data_dir, "same repository, same folder");
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).expect("other");
    assert_ne!(b.repo_data_dir(&other), expected);
    assert!(b.open(&dir.path().join("missing").to_string_lossy()).await.is_err());
    assert!(b.open("").await.is_err());
}

/// A live host the way K6 will bind one: it remembers its event sender and pushes into it.
#[derive(Default)]
struct FakeHost {
    events: Mutex<Option<HostEvents>>,
    commands: Mutex<Vec<Command>>,
}

impl KernelHost for FakeHost {
    fn open<'a>(&'a self, repo_path: &'a Path, data_dir: &'a Path) -> HostFuture<'a, Result<KernelInfo, BridgeError>> {
        let info = KernelInfo { repo_path: repo_path.to_string_lossy().into(), data_dir: data_dir.to_string_lossy().into(), runs: 0 };
        Box::pin(async move { Ok(info) })
    }
    fn subscribe(&self, events: HostEvents) {
        *self.events.lock().expect("lock") = Some(events);
    }
    fn command(&self, cmd: Command) -> HostFuture<'_, Result<(), BridgeError>> {
        self.commands.lock().expect("lock").push(cmd);
        Box::pin(async { Ok(()) })
    }
    fn runs(&self) -> HostFuture<'_, Vec<RunSummary>> {
        Box::pin(async { vec![summary("live-1").summary] })
    }
    fn view<'a>(&'a self, run: &'a RunId) -> HostFuture<'a, Option<RunView>> {
        Box::pin(async move { (run.as_str() == "live-1").then(|| summary("live-1")) })
    }
    fn records<'a>(&'a self, run: &'a RunId, _from: u64, _limit: usize) -> HostFuture<'a, Option<Vec<Record>>> {
        Box::pin(async move { (run.as_str() == "live-1").then(|| demo_records()[..1].to_vec()) })
    }
}

#[tokio::test]
async fn a_live_host_binds_through_the_trait_and_its_quota_feeds_usage() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = Arc::new(FakeHost::default());
    let h = host.clone();
    let usage = Arc::new(UsageStore::new());
    let b = KernelBridge::new(dir.path().join("data"), Arc::new(move || h.clone() as Arc<dyn KernelHost>), Some(usage.clone()));
    let (first, first_seen) = collector();
    b.subscribe(first);
    let (sink, seen) = collector();
    b.subscribe(sink);

    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    b.open(&repo.to_string_lossy()).await.expect("open");
    b.command(Command::Start { run: RunId::new("live-1") }).await.expect("command reaches the host");
    assert_eq!(host.commands.lock().expect("lock").len(), 1);
    assert_eq!(b.runs().await[0].run, RunId::new("live-1"), "live runs come first");
    assert_eq!(b.view(&RunId::new("live-1")).await.expect("view").summary.run, RunId::new("live-1"));
    assert_eq!(b.records(&RunId::new("live-1"), 0, 10).await.expect("records").len(), 1);

    let sample = QuotaSample { provider: ProviderKind::Claude, window: "five_hour".into(), utilization: Some(0.3), resets_at: Some(1), status: "allowed".into(), source: QuotaSource::Observed, at: 5 };
    let record = Record { seq: 9, ts: 9, prev: String::new(), event: Event::Quota { sample: sample.clone() }, hash: String::new() };
    let events = host.events.lock().expect("lock").clone().expect("subscribed");
    events.send(KernelEvent::Record { record });
    settle().await;
    assert_eq!(usage.snapshot(), vec![sample], "live quota reaches usage_get");
    assert_eq!(records_seen(&seen), vec![9], "records pass straight through");
    assert!(first_seen.lock().expect("lock").is_empty(), "a new subscription replaces the old one");

    let run = b.replay_open("demo").await.expect("replay");
    b.replay_play(&run, 100.0).expect("play");
    until_stopped(&b, &run).await;
    assert_eq!(usage.snapshot().len(), 1, "replayed quota does not count as real usage");
}

/// A throwaway git repository with one commit (the kernel needs a checkout with a HEAD).
fn git_repo(dir: &Path) -> std::path::PathBuf {
    let repo = dir.join("shop");
    std::fs::create_dir_all(&repo).expect("repo");
    std::fs::write(repo.join("README.md"), "tiny shop\n").expect("readme");
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").args(args).current_dir(&repo).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").output().expect("git runs");
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.name", "Test Owner"]);
    git(&["config", "user.email", "owner@example.invalid"]);
    git(&["config", "commit.gpgsign", "false"]);
    git(&["add", "README.md"]);
    git(&["commit", "-q", "-m", "base"]);
    repo
}

/// The live kernel with only the mock provider (no real provider is ever started here).
fn mock_live(dir: &Path, usage: Option<Arc<UsageStore>>) -> KernelBridge {
    let factory = LiveHost::factory(|data_dir| {
        let mut cfg = KernelCfg::new(data_dir, Providers::new().with(Arc::new(MockProvider::new(Script::new()))));
        cfg.default_routing = mock_routing();
        cfg
    });
    KernelBridge::new(dir.join("data"), factory, usage)
}

/// Waits (bounded) until the subscriber has seen a record of `run`.
async fn until_record_of(seen: &Seen, run: &RunId) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let found = seen.lock().expect("lock").iter().any(|(_, e)| matches!(e, KernelEvent::Record { record } if matches!(&record.event, Event::RunCreated { run: r, .. } if r == run)));
        if found {
            return;
        }
        assert!(Instant::now() < deadline, "no record of {run} reached the subscriber");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_live_kernel_creates_runs_streams_records_and_explains_refusals() {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = git_repo(dir.path());
    let b = mock_live(dir.path(), None);
    let (sink, seen) = collector();
    b.subscribe(sink);

    let create = |goal: &str, path: &Path| Command::CreateRun { goal: goal.into(), repo_path: path.to_string_lossy().into(), caps: None, routing: None, context: None, origin_chat: None };
    assert!(matches!(b.command(create("x", &repo)).await, Err(BridgeError::NotOpen)), "nothing is open yet");

    let info = b.open(&repo.to_string_lossy()).await.expect("the live kernel opens");
    assert_eq!(info.runs, 0);
    assert!(!info.data_dir.contains('\\') && !info.repo_path.contains('\\'));
    assert!(b.repo_data_dir(&repo).join("longhaul.db").exists(), "the kernel keeps its ledger in the repository's data folder");

    b.command(create("make the shop add numbers", &repo)).await.expect("a live run is created, not refused");
    let runs = b.runs().await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    let run = runs[0].run.clone();
    assert_eq!(runs[0].goal, "make the shop add numbers");
    until_record_of(&seen, &run).await;
    assert_eq!(b.view(&run).await.expect("live view").summary.run, run);
    let records = b.records(&run, 0, 100).await.expect("live records");
    assert!(!records.is_empty());
    assert_eq!(records[0].seq, 0);

    // Refusals come back as the kernel's own plain reason, never as "needs the kernel".
    let err = b.command(create("   ", &repo)).await.expect_err("an empty goal is refused");
    assert!(matches!(&err, BridgeError::Refused(r) if r.contains("goal")), "{err:?}");
    let not_git = dir.path().join("plain");
    std::fs::create_dir_all(&not_git).expect("plain");
    let err = b.command(create("x", &not_git)).await.expect_err("a folder without git is refused");
    assert!(matches!(&err, BridgeError::Refused(r) if r.contains("git")), "{err:?}");
    let err = b.command(Command::Start { run: RunId::new("r-missing") }).await.expect_err("an unknown run is refused");
    assert!(matches!(err, BridgeError::Refused(_)), "{err:?}");
    assert!(seen.lock().expect("lock").iter().any(|(_, e)| matches!(e, KernelEvent::Refused { .. })), "refusals are broadcast too");

    // Replays still sit next to live runs and stay read only.
    let replay = b.replay_open("demo").await.expect("replay");
    assert_eq!(b.runs().await.len(), 2);
    assert!(matches!(b.command(Command::Start { run: replay }).await, Err(BridgeError::ReadOnly)));

    // Opening the same repository again reuses its kernel, which still knows the run.
    let again = b.open(&repo.to_string_lossy()).await.expect("reopen");
    assert_eq!(again.runs, 1, "the run survived the reopen");
    assert_eq!(b.view(&run).await.expect("view after reopen").summary.run, run);
}

/// A second throwaway repository next to the first.
fn git_repo_named(dir: &Path, name: &str) -> std::path::PathBuf {
    let base = dir.join(name);
    std::fs::create_dir_all(&base).expect("dir");
    git_repo(&base)
}

/// LONG-HORIZON-IN-CHAT item 4: the bridge keeps ONE kernel per repository. Opening another project must not cut
/// off a job: the first repository's kernel stays open, its runs stay listed, and its commands still reach it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opening_another_repository_keeps_the_first_kernel_and_its_job() {
    let dir = tempfile::tempdir().expect("tempdir");
    let a = git_repo_named(dir.path(), "a");
    let bb = git_repo_named(dir.path(), "b");
    let b = mock_live(dir.path(), None);
    let (sink, seen) = collector();
    b.subscribe(sink);
    let create = |path: &Path, chat: Option<&str>| Command::CreateRun {
        goal: "work on this repository".into(),
        repo_path: path.to_string_lossy().into(),
        caps: None,
        routing: None,
        context: Some("the chat already agreed on the API".into()),
        origin_chat: chat.map(str::to_string),
    };

    b.open(&a.to_string_lossy()).await.expect("open a");
    b.command(create(&a, Some("chat-a"))).await.expect("a run in a");
    let run_a = b.runs().await[0].run.clone();
    until_record_of(&seen, &run_a).await;

    let info_b = b.open(&bb.to_string_lossy()).await.expect("open b");
    assert_eq!(info_b.runs, 0);
    let runs = b.runs().await;
    assert!(runs.iter().any(|s| s.run == run_a), "a's run is still listed after opening b: {runs:?}");
    assert_eq!(b.open_repos().len(), 2, "both kernels are open");
    assert!(b.open_repos()[0].ends_with("/b/shop"), "b is current: {:?}", b.open_repos());

    // A run created now goes to b's kernel; a command for a's run still reaches a's kernel.
    b.command(create(&bb, None)).await.expect("a run in b");
    let run_b = b.runs().await.into_iter().find(|s| s.run != run_a).expect("b's run").run;
    assert!(b.view(&run_b).await.expect("b view").summary.repo_path.ends_with("/b/shop"));
    b.command(Command::Stop { run: run_a.clone(), reason: "test".into() }).await.expect("a's kernel answers");
    assert_eq!(b.view(&run_a).await.expect("a view").summary.status, longhaul_core::api::RunStatus::Stopped);
    assert!(b.view(&run_a).await.expect("a view").summary.repo_path.ends_with("/a/shop"));

    // The chat finds its run whichever repository is current, and switching back reuses a's kernel.
    assert_eq!(b.run_for_chat("chat-a").await, Some(run_a.clone()));
    assert_eq!(b.run_for_chat("chat-b").await, None);
    let back = b.open(&a.to_string_lossy()).await.expect("back to a");
    assert_eq!(back.runs, 1);
    assert_eq!(b.open_repos().len(), 2, "no third kernel");

    // The digest of a live run, and of a replay.
    let d = b.digest(&run_a).await.expect("digest of a live run");
    assert!(d.proofs.is_empty() && d.actuals.cost_usd.is_none());
    assert!(d.safety_claims.iter().any(|c| c.contains("never moves your branch")));
    let replay = b.replay_open("demo").await.expect("replay");
    b.replay_seek(&replay, u64::MAX).expect("seek");
    let rd = b.digest(&replay).await.expect("digest of a replay");
    assert!(rd.proofs.iter().any(|p| p.head_sha.is_some()), "the demo landed work");
    assert!(matches!(b.digest(&RunId::new("nope")).await, Err(BridgeError::UnknownRun(_))));
}
