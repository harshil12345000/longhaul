//! P7.2: terminals. The pure rules (batching, backpressure, debounce, shell and environment choice) are
//! tested with synthetic time. The end to end tests start a real `cmd.exe` through ConPTY, so they run on
//! Windows only; every wait has a generous timeout (measured on a quiet laptop: each test below finishes in
//! about 1 second, the flood in about 3, so 30 seconds is roughly ten times the measurement).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use longhaul_app_lib::dto::TermOpts;
use longhaul_app_lib::pty::flow::{Batcher, Flow, ResizeDebounce, BATCH_BYTES, BATCH_DELAY, HIGH_WATER, RESIZE_DEBOUNCE};
use longhaul_app_lib::pty::tree::descendants_leaf_first;
use longhaul_app_lib::pty::{pick_default_shell, prepare, resolve_shell, shell_args, terminal_env, PtyError};

// ------------------------------------------------------------------------------------------------
// Pure rules
// ------------------------------------------------------------------------------------------------

#[test]
fn batcher_waits_8ms_for_small_output_and_not_at_all_for_a_full_batch() {
    let t0 = Instant::now();
    let mut b = Batcher::default();
    assert!(b.is_empty() && b.deadline().is_none() && !b.due(t0));
    b.push(t0, b"hello");
    assert_eq!(b.deadline(), Some(t0 + BATCH_DELAY));
    assert!(!b.due(t0 + Duration::from_millis(7)));
    assert!(b.due(t0 + Duration::from_millis(8)));
    // More output does not push the deadline back: the first byte sets it.
    b.push(t0 + Duration::from_millis(5), b" world");
    assert_eq!(b.deadline(), Some(t0 + BATCH_DELAY));
    assert_eq!(b.take(), b"hello world".to_vec());
    assert!(b.is_empty() && b.deadline().is_none());

    // 32 KB is due at once, whatever the clock says.
    b.push(t0, &vec![b'x'; BATCH_BYTES]);
    assert!(b.due(t0));
}

#[test]
fn batcher_never_sends_more_than_32kb_and_keeps_the_rest_due() {
    let t0 = Instant::now();
    let mut b = Batcher::default();
    b.push(t0, &vec![1u8; BATCH_BYTES * 2 + 100]);
    assert_eq!(b.take().len(), BATCH_BYTES);
    assert!(b.due(t0), "the rest is a full batch again");
    assert_eq!(b.take().len(), BATCH_BYTES);
    assert_eq!(b.len(), 100);
    assert!(b.due(t0 + BATCH_DELAY), "a small remainder is due after the delay");
    assert_eq!(b.take().len(), 100);
    assert!(b.is_empty());
}

#[test]
fn flow_pauses_above_512kb_unacknowledged_and_resumes_on_ack() {
    let mut f = Flow::default();
    f.on_read(HIGH_WATER);
    assert!(!f.paused(), "exactly 512 KB is still allowed");
    f.on_read(1);
    assert!(f.paused());
    assert_eq!(f.unacked(), HIGH_WATER as u64 + 1);
    f.on_ack(1);
    assert!(!f.paused());
    f.on_read(100_000);
    assert!(f.paused());
    f.on_ack(100_000);
    assert!(!f.paused());
    assert_eq!(f.read_total(), HIGH_WATER as u64 + 100_001);
    assert_eq!(f.acked_total(), 100_001);
}

#[test]
fn flow_ignores_acks_for_bytes_that_were_never_sent() {
    let mut f = Flow::default();
    f.on_read(10);
    f.on_ack(1_000_000);
    assert_eq!(f.unacked(), 0);
    assert_eq!(f.acked_total(), 10);
    f.on_ack(u64::MAX);
    assert_eq!(f.acked_total(), 10);
}

#[test]
fn resize_burst_applies_once_with_the_last_size_after_50ms_of_quiet() {
    let t0 = Instant::now();
    let mut r = ResizeDebounce::new(80, 24);
    assert_eq!(r.deadline(), None);
    for i in 0..10u64 {
        r.request(t0 + Duration::from_millis(i * 10), 90 + i as u16, 30);
    }
    let last = t0 + Duration::from_millis(90);
    assert_eq!(r.deadline(), Some(last + RESIZE_DEBOUNCE));
    assert_eq!(r.take_due(last + Duration::from_millis(49)), None, "still inside the quiet period");
    assert_eq!(r.take_due(last + RESIZE_DEBOUNCE), Some((99, 30)));
    assert_eq!(r.take_due(last + Duration::from_secs(1)), None, "applied exactly once");
    assert_eq!(r.applied(), (99, 30));
}

#[test]
fn resize_to_the_applied_size_is_dropped_and_cancels_a_pending_one() {
    let t0 = Instant::now();
    let mut r = ResizeDebounce::new(80, 24);
    r.request(t0, 80, 24);
    assert_eq!(r.deadline(), None);
    r.request(t0, 100, 40);
    assert!(r.deadline().is_some());
    r.request(t0 + Duration::from_millis(10), 80, 24);
    assert_eq!(r.deadline(), None, "back where it started: nothing to apply");
    assert_eq!(r.take_due(t0 + Duration::from_secs(1)), None);
}

#[test]
fn process_tree_order_is_children_before_parents() {
    // 1 -> 2 -> (4, 5 -> 6), 1 -> 3, and an unrelated 9 -> 10.
    let table = [(1, Some(0)), (2, Some(1)), (3, Some(1)), (4, Some(2)), (5, Some(2)), (6, Some(5)), (9, Some(8)), (10, Some(9)), (7, None)];
    let order = descendants_leaf_first(1, table);
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, vec![2, 3, 4, 5, 6]);
    let pos = |pid: u32| order.iter().position(|p| *p == pid).unwrap();
    assert!(pos(6) < pos(5) && pos(5) < pos(2) && pos(4) < pos(2));
    // A cycle in a corrupt table (a pid reused as its own ancestor) must not loop forever.
    let cyclic = descendants_leaf_first(1, [(2, Some(1)), (1, Some(2)), (3, Some(3))]);
    assert_eq!(cyclic, vec![2]);
}

#[test]
fn environment_has_the_terminal_variables_and_caller_values_win() {
    let env = terminal_env(&[]).unwrap();
    let get = |name: &str| env.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    assert_eq!(get("TERM"), Some("xterm-256color"));
    assert_eq!(get("COLORTERM"), Some("truecolor"));
    assert_eq!(get("TERM_PROGRAM"), Some("longhaul"));
    let env = terminal_env(&[("term".into(), "dumb".into()), ("FOO".into(), "bar".into())]).unwrap();
    assert_eq!(env.iter().filter(|(k, _)| k.eq_ignore_ascii_case("term")).count(), 1, "no duplicate TERM");
    assert_eq!(env.iter().find(|(k, _)| k.eq_ignore_ascii_case("term")).unwrap().1, "dumb");
    assert!(env.iter().any(|(k, v)| k == "FOO" && v == "bar"));
    for bad in ["", "A=B", "A\0B"] {
        assert!(matches!(terminal_env(&[(bad.into(), "x".into())]), Err(PtyError::BadEnv(_))), "{bad:?}");
    }
    assert!(matches!(terminal_env(&[("OK".into(), "a\0b".into())]), Err(PtyError::BadEnv(_))));
}

#[test]
fn default_shell_prefers_pwsh_then_powershell_then_cmd() {
    if !cfg!(windows) {
        return; // the order below is the Windows order
    }
    let all = |name: &str| Some(PathBuf::from(format!("C:/x/{name}")));
    assert_eq!(pick_default_shell(all), Some(PathBuf::from("C:/x/pwsh.exe")));
    let no_pwsh = |name: &str| (name != "pwsh.exe").then(|| PathBuf::from(format!("C:/x/{name}")));
    assert_eq!(pick_default_shell(no_pwsh), Some(PathBuf::from("C:/x/powershell.exe")));
    let only_cmd = |name: &str| (name == "cmd.exe").then(|| PathBuf::from("C:/x/cmd.exe"));
    assert_eq!(pick_default_shell(only_cmd), Some(PathBuf::from("C:/x/cmd.exe")));
    assert_eq!(pick_default_shell(|_| None), None);
}

#[test]
fn powershell_starts_without_its_banner_and_other_shells_get_no_arguments() {
    assert_eq!(shell_args("C:/Program Files/PowerShell/7/pwsh.exe".as_ref()), vec!["-NoLogo".to_string()]);
    assert_eq!(shell_args("C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe".as_ref()), vec!["-NoLogo".to_string()]);
    assert!(shell_args("C:/Windows/System32/cmd.exe".as_ref()).is_empty());
    assert!(shell_args("/bin/bash".as_ref()).is_empty());
}

#[test]
fn a_missing_shell_or_folder_is_a_plain_error() {
    let missing = if cfg!(windows) { "C:/definitely/not/here/shell.exe" } else { "/definitely/not/here/shell" };
    assert!(matches!(resolve_shell(Some(missing)), Err(PtyError::ShellNotFound(_))));
    assert!(matches!(resolve_shell(Some("no-such-shell-anywhere")), Err(PtyError::ShellNotFound(_))));
    let opts = |cwd: &str, shell: Option<&str>| TermOpts { cwd: cwd.into(), shell: shell.map(Into::into), cols: 80, rows: 24, env: vec![] };
    let err = prepare(&opts("Z:/no/such/folder", Some(&cmd_path()))).unwrap_err();
    assert!(matches!(err, PtyError::BadFolder(_)), "{err}");
    assert!(err.to_string().contains("does not exist"));
}

#[test]
fn sizes_are_defaulted_and_clamped_before_the_pty_sees_them() {
    let dir = tempfile::tempdir().unwrap();
    let mk = |cols, rows| TermOpts { cwd: dir.path().to_string_lossy().into(), shell: Some(cmd_path()), cols, rows, env: vec![] };
    let s = prepare(&mk(0, 0)).unwrap();
    assert_eq!((s.cols, s.rows), (80, 24));
    let s = prepare(&mk(65535, 65535)).unwrap();
    assert_eq!((s.cols, s.rows), (1000, 500));
    let s = prepare(&mk(132, 43)).unwrap();
    assert_eq!((s.cols, s.rows), (132, 43));
    assert!(s.env.iter().any(|(k, v)| k == "TERM" && v == "xterm-256color"));
}

fn cmd_path() -> String {
    if cfg!(windows) { "cmd.exe".into() } else { "sh".into() }
}

#[test]
fn browser_pane_webviews_are_never_trusted_callers() {
    use longhaul_app_lib::browser::guard::{ensure_trusted_label, is_browser_label};
    assert!(is_browser_label("browser-main"));
    assert!(is_browser_label("browser-"));
    assert!(is_browser_label("BROWSER-x"));
    assert!(!is_browser_label("main"));
    assert!(!is_browser_label("my-browser-pane"));
    assert!(!is_browser_label("brow"));
    assert!(!is_browser_label("é"));
    assert!(ensure_trusted_label("main").is_ok());
    assert!(ensure_trusted_label("browser-main").is_err());
}

/// Compile check: the five commands have signatures Tauri can register.
#[test]
fn the_commands_fit_the_tauri_handler() {
    fn accepts_handler(_: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static) {}
    accepts_handler(tauri::generate_handler![
        longhaul_app_lib::pty::term_open,
        longhaul_app_lib::pty::term_write,
        longhaul_app_lib::pty::term_resize,
        longhaul_app_lib::pty::term_ack,
        longhaul_app_lib::pty::term_close,
    ]);
}

// ------------------------------------------------------------------------------------------------
// End to end with a real shell (Windows only)
// ------------------------------------------------------------------------------------------------

#[cfg(windows)]
mod live {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex, MutexGuard};

    use longhaul_app_lib::dto::TermExit;
    use longhaul_app_lib::pty::{PtyState, TermStats};
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

    // These tests must keep passing on a busy machine (a build running next to them). So no wait is tuned to a
    // quiet run: waits are long (a quiet run needs 1 to 3 seconds for most of them), and the ones that follow
    // a stream of output wait for progress instead of for a fixed time (see `STALL`).
    const WAIT: Duration = Duration::from_secs(90);
    /// A stream of output may take as long as it needs while bytes keep arriving. It fails only when nothing
    /// has arrived for this long...
    const STALL: Duration = Duration::from_secs(60);
    /// ... or when it has run for this long altogether.
    const STREAM_CAP: Duration = Duration::from_secs(600);

    /// Lock a mutex even if a failing test thread poisoned it: helper threads must never panic because of
    /// something that went wrong in the test thread.
    fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn wait_on<'a, T>(cv: &Condvar, guard: MutexGuard<'a, T>, limit: Duration) -> MutexGuard<'a, T> {
        cv.wait_timeout(guard, limit).unwrap_or_else(|poisoned| poisoned.into_inner()).0
    }

    /// Everything the "frontend" received. Nothing in the callbacks that fill it can panic.
    #[derive(Default)]
    struct Log {
        bytes: Mutex<Vec<u8>>,
        exit: Mutex<Option<(TermExit, usize)>>,
        changed: Condvar,
        /// Batches that were larger than 32 KB (checked by the test thread, never inside the pump thread).
        oversized: AtomicUsize,
        /// Set when the pump thread has dropped its data callback, that is, when it has ended.
        pump_ended: Mutex<bool>,
        pump_ended_changed: Condvar,
    }

    /// Dropped together with the data callback, which the pump thread owns: tells the test the pump is over.
    struct PumpEnded(Arc<Log>);

    impl Drop for PumpEnded {
        fn drop(&mut self) {
            *lk(&self.0.pump_ended) = true;
            self.0.pump_ended_changed.notify_all();
        }
    }

    /// Remove terminal escape sequences so assertions can look at plain text.
    fn strip_ansi(bytes: &[u8]) -> String {
        let text = String::from_utf8_lossy(bytes);
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '\u{1b}' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('[') => {
                    for n in chars.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(n) = chars.next() {
                        if n == '\u{7}' {
                            break;
                        }
                        if n == '\u{1b}' {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The part of a terminal emulator that the shell needs in order to start: ConPTY asks "where is the
    /// cursor?" (`ESC [ 6 n`) and waits for the answer before it prints anything. xterm.js answers by
    /// itself in the app; this stands in for it. Each question is answered exactly once.
    #[derive(Default)]
    struct Wire {
        target: Mutex<(Option<(PtyState, String)>, usize)>,
    }

    impl Wire {
        const ASK: &'static [u8] = b"\x1b[6n";
        const ANSWER: &'static [u8] = b"\x1b[1;1R";

        fn saw(&self, chunk: &[u8]) {
            let asks = chunk.windows(Self::ASK.len()).filter(|w| *w == Self::ASK).count();
            if asks == 0 {
                return;
            }
            let mut guard = lk(&self.target);
            match &guard.0 {
                Some((state, id)) => {
                    for _ in 0..asks {
                        let _ = state.write(id, Self::ANSWER);
                    }
                }
                None => guard.1 += asks,
            }
        }

        fn connect(&self, state: &PtyState, id: &str) {
            let mut guard = lk(&self.target);
            for _ in 0..std::mem::take(&mut guard.1) {
                let _ = state.write(id, Self::ANSWER);
            }
            guard.0 = Some((state.clone(), id.to_string()));
        }

        /// Acknowledge `n` bytes, the way the frontend does after `xterm.write`.
        fn ack(&self, n: u64) {
            if let Some((state, id)) = &lk(&self.target).0 {
                state.ack(id, n);
            }
        }
    }

    struct Term {
        state: PtyState,
        id: String,
        pid: u32,
        log: Arc<Log>,
        auto_ack: Arc<AtomicBool>,
    }

    impl Drop for Term {
        /// However a test ends (also by a failed assertion), the terminal is closed and the pump thread is
        /// waited for, so no helper thread outlives its test.
        fn drop(&mut self) {
            self.state.close(&self.id);
            let deadline = Instant::now() + WAIT;
            let mut ended = lk(&self.log.pump_ended);
            while !*ended {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    drop(ended);
                    if !std::thread::panicking() {
                        panic!("the pump thread did not end after the terminal was closed");
                    }
                    return;
                }
                ended = wait_on(&self.log.pump_ended_changed, ended, left);
            }
        }
    }

    impl Term {
        fn open_with(state: &PtyState, cwd: &std::path::Path, shell: Option<&str>, env: Vec<(String, String)>, ack: bool) -> Term {
            let log = Arc::new(Log::default());
            let auto_ack = Arc::new(AtomicBool::new(ack));
            let wire = Arc::new(Wire::default());
            let (l, a, w) = (log.clone(), auto_ack.clone(), wire.clone());
            let ended = PumpEnded(log.clone());
            let l2 = log.clone();
            let info = state
                .open(
                    TermOpts { cwd: cwd.to_string_lossy().into(), shell: shell.map(Into::into), cols: 80, rows: 24, env },
                    Box::new(move |chunk| {
                        let _owned_by_the_pump_thread = &ended;
                        if chunk.len() > BATCH_BYTES {
                            l.oversized.fetch_add(1, Ordering::SeqCst);
                        }
                        lk(&l.bytes).extend_from_slice(&chunk);
                        l.changed.notify_all();
                        w.saw(&chunk);
                        if a.load(Ordering::SeqCst) {
                            w.ack(chunk.len() as u64);
                        }
                        true
                    }),
                    Box::new(move |exit| {
                        let seen = lk(&l2.bytes).len();
                        *lk(&l2.exit) = Some((exit, seen));
                        l2.changed.notify_all();
                    }),
                )
                .expect("open terminal");
            wire.connect(state, &info.term_id);
            Term { state: state.clone(), id: info.term_id, pid: info.pid, log, auto_ack }
        }

        fn open(state: &PtyState, cwd: &std::path::Path) -> Term {
            Self::open_with(state, cwd, Some("cmd.exe"), vec![], true)
        }

        fn send(&self, text: &str) {
            self.state.write(&self.id, text.as_bytes()).expect("write to terminal");
        }

        /// How many bytes the "frontend" has received so far.
        fn received(&self) -> usize {
            lk(&self.log.bytes).len()
        }

        fn text(&self) -> String {
            strip_ansi(&lk(&self.log.bytes))
        }

        fn stats(&self) -> TermStats {
            self.state.stats(&self.id).expect("the terminal is open")
        }

        fn wait_text(&self, what: &str, pred: impl Fn(&str) -> bool) -> String {
            let deadline = Instant::now() + WAIT;
            let mut guard = lk(&self.log.bytes);
            loop {
                let text = strip_ansi(&guard);
                if pred(&text) {
                    return text;
                }
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    drop(guard); // never panic while holding the lock: it would poison it for the pump thread
                    panic!("timed out waiting for {what}; got: {text:?}");
                }
                guard = wait_on(&self.log.changed, guard, left);
            }
        }

        /// Wait for `needle` at the end of a long output. Only the last 16 KB is looked at, so waiting does
        /// not cost more with every chunk. Fails only after [`STALL`] without any new byte (or [`STREAM_CAP`]).
        fn wait_tail(&self, what: &str, needle: &str) {
            let started = Instant::now();
            let mut guard = lk(&self.log.bytes);
            let mut seen = guard.len();
            let mut last_progress = Instant::now();
            loop {
                let from = guard.len().saturating_sub(16 * 1024);
                if strip_ansi(&guard[from..]).contains(needle) {
                    return;
                }
                if guard.len() != seen {
                    seen = guard.len();
                    last_progress = Instant::now();
                }
                let left = (last_progress + STALL).min(started + STREAM_CAP).saturating_duration_since(Instant::now());
                if left.is_zero() {
                    let message = format!("timed out waiting for {what}; {} bytes arrived, the end is {:?}", guard.len(), strip_ansi(&guard[from..]));
                    drop(guard);
                    panic!("{message}");
                }
                guard = wait_on(&self.log.changed, guard, left);
            }
        }

        /// Wait until `pred` holds for the flow control numbers. Fails only after [`STALL`] without the
        /// number of bytes read changing (or [`STREAM_CAP`] altogether).
        fn wait_stats(&self, what: &str, pred: impl Fn(&TermStats) -> bool) -> TermStats {
            let started = Instant::now();
            let mut last = self.stats();
            let mut last_progress = Instant::now();
            loop {
                let now = self.stats();
                if pred(&now) {
                    return now;
                }
                if now.read_total != last.read_total {
                    last_progress = Instant::now();
                }
                last = now;
                if last_progress.elapsed() > STALL || started.elapsed() > STREAM_CAP {
                    panic!("timed out waiting for {what}; flow control is {now:?}");
                }
                std::thread::sleep(Duration::from_millis(10)); // test code only: the product code never polls
            }
        }

        /// Wait until the bytes read stop growing: five samples 100 ms apart see the same number.
        fn settled(&self) -> TermStats {
            let started = Instant::now();
            let mut last = self.stats();
            let mut same = 0;
            while same < 5 {
                std::thread::sleep(Duration::from_millis(100)); // bounded sampling of a number, test code only
                let now = self.stats();
                same = if now.read_total == last.read_total { same + 1 } else { 0 };
                last = now;
                assert!(started.elapsed() < STREAM_CAP, "the read count never settled: {last:?}");
            }
            last
        }

        /// Wait until the frontend has received at least `bytes` bytes.
        fn wait_received(&self, what: &str, bytes: usize) {
            let started = Instant::now();
            let mut guard = lk(&self.log.bytes);
            let mut seen = guard.len();
            let mut last_progress = Instant::now();
            while guard.len() < bytes {
                if guard.len() != seen {
                    seen = guard.len();
                    last_progress = Instant::now();
                }
                let left = (last_progress + STALL).min(started + STREAM_CAP).saturating_duration_since(Instant::now());
                if left.is_zero() {
                    let message = format!("timed out waiting for {what}: {} of {bytes} bytes arrived", guard.len());
                    drop(guard);
                    panic!("{message}");
                }
                guard = wait_on(&self.log.changed, guard, left);
            }
        }

        fn wait_exit(&self) -> (TermExit, usize) {
            let deadline = Instant::now() + WAIT;
            let mut guard = lk(&self.log.exit);
            loop {
                if let Some(e) = guard.clone() {
                    return e;
                }
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    drop(guard);
                    panic!("timed out waiting for the exit; got: {:?}", self.text());
                }
                guard = wait_on(&self.log.changed, guard, left);
            }
        }
    }

    fn alive(pid: u32) -> bool {
        let mut sys = System::new();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
        sys.process(Pid::from_u32(pid)).is_some()
    }

    fn children_of(pid: u32) -> Vec<(u32, String)> {
        let mut sys = System::new();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
        sys.processes()
            .iter()
            .filter(|(_, p)| p.parent().is_some_and(|pp| pp.as_u32() == pid))
            .map(|(p, proc_)| (p.as_u32(), proc_.name().to_string_lossy().to_ascii_lowercase()))
            .collect()
    }

    fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
        let deadline = Instant::now() + WAIT;
        while !cond() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(25)); // test code only: the product code never polls
        }
    }

    #[test]
    fn echo_comes_back_through_the_pty() {
        let dir = tempfile::tempdir().unwrap();
        let state = PtyState::default();
        let term = Term::open(&state, dir.path());
        term.send("echo longhaul-ok\r\n");
        term.wait_text("the echoed text", |t| t.contains("longhaul-ok"));
        // The typed command line and its result both contain the word; a computed result proves the
        // shell really ran the command.
        term.send("set /a 40+2\r\n");
        term.wait_text("42", |t| t.contains("\n42") || t.contains("\r42"));
        state.close(&term.id);
    }

    #[test]
    fn the_shell_runs_in_the_folder_with_the_terminal_variables() {
        let dir = tempfile::tempdir().unwrap();
        let state = PtyState::default();
        let term = Term::open_with(&state, dir.path(), Some("cmd.exe"), vec![("LONGHAUL_PROBE".into(), "probe-value".into())], true);
        term.send("cd\r\n");
        let folder = dir.path().file_name().unwrap().to_string_lossy().into_owned();
        term.wait_text("the working folder", |t| t.contains(&folder));
        term.send("echo [%TERM%] [%COLORTERM%] [%TERM_PROGRAM%] [%LONGHAUL_PROBE%]\r\n");
        term.wait_text("the variables", |t| t.contains("[xterm-256color] [truecolor] [longhaul] [probe-value]"));
        state.close(&term.id);
    }

    #[test]
    fn exit_reports_the_code_after_the_last_output_and_forgets_the_terminal() {
        let dir = tempfile::tempdir().unwrap();
        let state = PtyState::default();
        let term = Term::open(&state, dir.path());
        term.send("echo before-exit\r\nexit 3\r\n");
        let (exit, bytes_before_exit) = term.wait_exit();
        assert_eq!(exit.code, Some(3));
        let total = term.received();
        assert_eq!(bytes_before_exit, total, "no output may arrive after the exit event");
        assert!(term.text().contains("before-exit"));
        wait_until("the terminal to be forgotten", || state.count() == 0);
        assert!(matches!(state.write(&term.id, b"x"), Err(PtyError::NoSuchTerminal)));
        assert!(!alive(term.pid));
        state.close(&term.id); // closing a forgotten terminal is fine
    }

    #[test]
    fn resize_is_debounced_and_reaches_the_shell() {
        let dir = tempfile::tempdir().unwrap();
        let state = PtyState::default();
        let term = Term::open(&state, dir.path());
        assert_eq!(state.stats(&term.id).unwrap().size, (80, 24));
        for i in 0..20u16 {
            state.resize(&term.id, 90 + i % 3, 30).unwrap();
        }
        state.resize(&term.id, 100, 31).unwrap();
        wait_until("the debounced resize", || state.stats(&term.id).unwrap().size == (100, 31));
        term.send("mode con\r\n");
        let text = term.wait_text("the console size", |t| t.contains("Columns:") && t.contains("Lines:"));
        let columns: String = text.split("Columns:").nth(1).unwrap().chars().take_while(|c| *c != '\r' && *c != '\n').collect();
        assert_eq!(columns.trim(), "100", "console reports: {text:?}");
        assert!(state.resize(&term.id, 0, 10).is_err());
        state.close(&term.id);
    }

    #[test]
    fn a_flood_pauses_at_512kb_until_the_frontend_acknowledges() {
        let dir = tempfile::tempdir().unwrap();
        let state = PtyState::default();
        // The "frontend" acknowledges nothing at first.
        let term = Term::open_with(&state, dir.path(), Some("cmd.exe"), vec![], false);
        // 100,000 numbered lines, about 1.6 MB. `type` prints a file in big chunks; a cmd `for` loop would
        // be slow (it also rewrites the window title on every turn).
        let flood: String = (1..=100_000).map(|i| format!("flood line {i}\r\n")).collect();
        std::fs::write(dir.path().join("flood.txt"), flood).unwrap();
        term.send("type flood.txt\r\n");

        // 1. The unacknowledged bytes cross the 512 KB mark.
        term.wait_stats("the unacknowledged bytes to pass 512 KB", |s| s.unacked > HIGH_WATER as u64);

        // 2. Reading pauses: the number of bytes read stops growing, however long we look. The overshoot is at
        //    most the read that was already under way (16 KB).
        let paused = term.settled();
        assert!(paused.paused, "{paused:?}");
        assert!(paused.unacked > HIGH_WATER as u64 && paused.unacked <= HIGH_WATER as u64 + 64 * 1024, "overshoot is one read: {paused:?}");
        // Everything that was read reaches the frontend (the pump delivers its queue), and nothing more is read.
        term.wait_received("the bytes read so far to be delivered", paused.read_total as usize);
        assert_eq!(term.received() as u64, paused.read_total, "the frontend got exactly what was read");
        assert_eq!(term.stats().read_total, paused.read_total, "reading continued while paused");

        // 3. The frontend catches up: acknowledging what it received resumes reading.
        let delivered = term.received() as u64;
        state.ack(&term.id, delivered);
        assert!(!term.stats().paused, "an acknowledgement below the mark must lift the pause");
        term.wait_stats("reading to resume", |s| s.read_total > paused.read_total);

        // 4. From now on the frontend acknowledges every chunk, and the flood completes.
        term.auto_ack.store(true, Ordering::SeqCst);
        state.ack(&term.id, term.stats().unacked); // whatever was read before the switch
        term.wait_tail("the end of the flood", "flood line 100000");
        let stats = term.stats();
        assert!(stats.read_total > 1_000_000, "the whole flood was read: {stats:?}");
        assert_eq!(term.log.oversized.load(Ordering::SeqCst), 0, "no batch may be larger than 32 KB");
        // The terminal is still usable afterwards. The typed command line is "echo after-flood", so only the
        // result starts a line with the word.
        term.send("echo after-flood\r\n");
        term.wait_tail("the result after the flood", "\r\nafter-flood\r\n");
    }

    #[test]
    fn close_kills_the_shell_and_everything_it_started() {
        let dir = tempfile::tempdir().unwrap();
        let state = PtyState::default();
        let term = Term::open(&state, dir.path());
        assert!(state.stats(&term.id).unwrap().job, "the shell should be in a job object");
        term.send("ping -n 300 127.0.0.1\r\n");
        let mut grandchild = None;
        wait_until("ping to start under the shell", || {
            grandchild = children_of(term.pid).into_iter().find(|(_, name)| name.starts_with("ping"));
            grandchild.is_some()
        });
        let (ping_pid, _) = grandchild.unwrap();
        assert!(alive(term.pid) && alive(ping_pid));
        state.close(&term.id);
        wait_until("the shell and its child to end", || !alive(term.pid) && !alive(ping_pid));
        assert_eq!(state.count(), 0);
        assert!(matches!(state.write(&term.id, b"x"), Err(PtyError::NoSuchTerminal)));
        state.close(&term.id); // twice is fine
    }

    #[test]
    fn close_all_leaves_no_process() {
        let dir = tempfile::tempdir().unwrap();
        let state = PtyState::default();
        let terms: Vec<Term> = (0..3).map(|_| Term::open(&state, dir.path())).collect();
        assert_eq!(state.count(), 3);
        state.close_all();
        assert_eq!(state.count(), 0);
        for t in &terms {
            wait_until("a shell to end", || !alive(t.pid));
        }
    }

    #[test]
    fn a_frontend_that_goes_away_does_not_leave_a_shell_behind() {
        let dir = tempfile::tempdir().unwrap();
        let state = PtyState::default();
        let info = state
            .open(
                TermOpts { cwd: dir.path().to_string_lossy().into(), shell: Some("cmd.exe".into()), cols: 80, rows: 24, env: vec![] },
                Box::new(|_| false), // the channel is gone
                Box::new(|_| {}),
            )
            .unwrap();
        wait_until("the terminal to close itself", || state.count() == 0);
        wait_until("the shell to end", || !alive(info.pid));
    }

    #[test]
    fn the_default_shell_starts() {
        let dir = tempfile::tempdir().unwrap();
        let state = PtyState::default();
        let term = Term::open_with(&state, dir.path(), None, vec![], true);
        let info_shell = state.stats(&term.id).map(|_| ()).is_some();
        assert!(info_shell);
        term.wait_text("some output from the shell", |t| !t.trim().is_empty());
        state.close(&term.id);
        wait_until("the shell to end", || !alive(term.pid));
    }

    #[test]
    fn unknown_terminals_are_refused_or_ignored_without_panicking() {
        let state = PtyState::default();
        assert!(matches!(state.write("term-nope", b"x"), Err(PtyError::NoSuchTerminal)));
        assert!(matches!(state.resize("term-nope", 80, 24), Err(PtyError::NoSuchTerminal)));
        state.ack("term-nope", 100);
        state.close("term-nope");
        assert!(state.stats("term-nope").is_none());
    }
}
