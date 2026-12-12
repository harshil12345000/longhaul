//! One running terminal: the pty, its child process and the three threads that serve it.
//!
//! - the reader thread blocks in `read`, pushes bytes into the [`Batcher`] and pauses while the frontend
//!   is more than 512 KB behind ([`Flow`]);
//! - the pump thread sends batches to the frontend (32 KB or 8 ms), applies debounced resizes and finally
//!   reports the exit;
//! - the waiter thread blocks in `wait` and, once the shell has ended, closes the pty so the reader sees the
//!   end of the output.
//!
//! Everything runs on one mutex and two condition variables, so there is no polling: a thread sleeps until
//! it is woken or until the next deadline of the batcher or the resize debouncer.

use std::io::{Read, Write};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};

use super::flow::{Batcher, Flow, ResizeDebounce};
use super::tree::TreeKiller;
use super::{PtyError, Spawn};
use crate::dto::{TermExit, TermInfo};

/// How long the pump waits for the end of the output after the shell has exited, before it reports the
/// exit anyway. Normally the output ends a few milliseconds after the exit.
const EXIT_GRACE: Duration = Duration::from_secs(2);

/// Sends one batch of output to the frontend. Returns false when nobody is listening any more.
pub type DataFn = Box<dyn FnMut(Vec<u8>) -> bool + Send + 'static>;
/// Called once when the shell has ended and all its output was sent.
pub type ExitFn = Box<dyn FnOnce(TermExit) + Send + 'static>;
/// Called once when the terminal is gone for any reason (the registry forgets it).
pub type FinishedFn = Box<dyn FnOnce() + Send + 'static>;

struct State {
    batcher: Batcher,
    flow: Flow,
    resize: ResizeDebounce,
    reader_done: bool,
    /// The shell's exit code and when it ended.
    exit: Option<(Option<i32>, Instant)>,
    closed: bool,
}

struct Shared {
    state: Mutex<State>,
    /// Wakes the pump: new output, a resize, the exit, a close.
    pump_wake: Condvar,
    /// Wakes the reader: an ack lowered the backlog, or a close.
    reader_wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // The state is only ever updated in short, complete steps, so it is consistent even after a panic.
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// A snapshot of one terminal's flow control, for diagnostics and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermStats {
    /// Bytes read from the pty so far.
    pub read_total: u64,
    /// Bytes the frontend has acknowledged.
    pub acked_total: u64,
    /// `read_total - acked_total`.
    pub unacked: u64,
    /// True while reading is paused by backpressure.
    pub paused: bool,
    /// The size last applied to the pty (columns, rows).
    pub size: (u16, u16),
    /// Whether a Job Object guards the process tree (Windows).
    pub job: bool,
}

/// A running terminal.
pub struct Session {
    info: TermInfo,
    shared: Shared,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    tree: TreeKiller,
}

fn plock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Session {
    /// Start the shell in a new pty and the threads that serve it.
    pub fn start(
        id: String,
        spawn: Spawn,
        on_data: DataFn,
        on_exit: ExitFn,
        on_finished: FinishedFn,
    ) -> Result<std::sync::Arc<Session>, PtyError> {
        let size = PtySize { rows: spawn.rows, cols: spawn.cols, pixel_width: 0, pixel_height: 0 };
        let pair = native_pty_system().openpty(size).map_err(|e| PtyError::Spawn(e.to_string()))?;

        let mut cmd = CommandBuilder::new(&spawn.shell);
        cmd.args(&spawn.args);
        cmd.cwd(&spawn.cwd);
        for (key, value) in &spawn.env {
            cmd.env(key, value);
        }
        let child = pair.slave.spawn_command(cmd).map_err(|e| PtyError::Spawn(format!("{}: {e}", spawn.shell.display())))?;
        // The slave side belongs to the child now. Keeping it open would stop the reader from ever seeing the end.
        drop(pair.slave);

        let pid = child.process_id().unwrap_or(0);
        #[cfg(windows)]
        let raw_handle = child.as_raw_handle();
        #[cfg(not(windows))]
        let raw_handle = None;
        let tree = TreeKiller::new(pid, raw_handle);

        let reader = pair.master.try_clone_reader().map_err(|e| PtyError::Spawn(e.to_string()))?;
        let writer = pair.master.take_writer().map_err(|e| PtyError::Spawn(e.to_string()))?;

        let session = std::sync::Arc::new(Session {
            info: TermInfo { term_id: id, shell: spawn.shell.to_string_lossy().into_owned(), pid },
            shared: Shared {
                state: Mutex::new(State {
                    batcher: Batcher::default(),
                    flow: Flow::default(),
                    resize: ResizeDebounce::new(spawn.cols, spawn.rows),
                    reader_done: false,
                    exit: None,
                    closed: false,
                }),
                pump_wake: Condvar::new(),
                reader_wake: Condvar::new(),
            },
            master: Mutex::new(Some(pair.master)),
            writer: Mutex::new(Some(writer)),
            tree,
        });

        let name = |role: &str| format!("pty-{role}-{}", session.info.term_id);
        let spawn_thread = |role: &str, work: Box<dyn FnOnce() + Send>| {
            std::thread::Builder::new().name(name(role)).spawn(work).map_err(|e| PtyError::Spawn(e.to_string()))
        };

        let s = session.clone();
        spawn_thread("read", Box::new(move || s.read_loop(reader)))?;
        let s = session.clone();
        spawn_thread("pump", Box::new(move || s.pump_loop(on_data, on_exit, on_finished)))?;
        let s = session.clone();
        spawn_thread("wait", Box::new(move || s.wait_loop(child)))?;
        Ok(session)
    }

    /// The id, shell and pid of this terminal.
    pub fn info(&self) -> &TermInfo {
        &self.info
    }

    /// Type into the shell. Blocks while the shell is not reading its input.
    pub fn write(&self, bytes: &[u8]) -> Result<(), PtyError> {
        let mut guard = plock(&self.writer);
        let writer = guard.as_mut().ok_or(PtyError::Ended)?;
        writer.write_all(bytes)?;
        writer.flush()?;
        Ok(())
    }

    /// Ask for a new size. It is applied 50 ms after the last request of a burst.
    pub fn resize(&self, cols: u16, rows: u16) {
        let mut st = self.shared.lock();
        st.resize.request(Instant::now(), cols, rows);
        drop(st);
        self.shared.pump_wake.notify_all();
    }

    /// The frontend has consumed `bytes` of output: reading may resume.
    pub fn ack(&self, bytes: u64) {
        let mut st = self.shared.lock();
        st.flow.on_ack(bytes);
        let resume = !st.flow.paused();
        drop(st);
        if resume {
            self.shared.reader_wake.notify_all();
        }
    }

    /// Flow control numbers right now.
    pub fn stats(&self) -> TermStats {
        let st = self.shared.lock();
        TermStats {
            read_total: st.flow.read_total(),
            acked_total: st.flow.acked_total(),
            unacked: st.flow.unacked(),
            paused: st.flow.paused(),
            size: st.resize.applied(),
            job: self.tree.has_job(),
        }
    }

    /// End the terminal: kill the whole process tree and release the pty. Safe to call twice.
    pub fn close(&self) {
        let shell_ended = {
            let mut st = self.shared.lock();
            st.closed = true;
            st.exit.is_some()
        };
        self.shared.pump_wake.notify_all();
        self.shared.reader_wake.notify_all();
        self.tree.kill(!shell_ended);
        drop(plock(&self.writer).take());
        self.release_master();
    }

    /// Close the pseudo console without blocking the caller: on some Windows versions closing it waits until
    /// its output has been read.
    fn release_master(&self) {
        if let Some(master) = plock(&self.master).take() {
            let _ = std::thread::Builder::new().name("pty-release".into()).spawn(move || drop(master));
        }
    }

    fn read_loop(&self, mut reader: Box<dyn Read + Send>) {
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            {
                let mut st = self.shared.lock();
                while st.flow.paused() && !st.closed {
                    st = self.shared.reader_wake.wait(st).unwrap_or_else(|p| p.into_inner());
                }
                if st.closed {
                    break;
                }
            }
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let mut st = self.shared.lock();
                    st.flow.on_read(n);
                    st.batcher.push(Instant::now(), &buf[..n]);
                    drop(st);
                    self.shared.pump_wake.notify_all();
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                // A broken pipe is how the end of the output looks on Windows.
                Err(_) => break,
            }
        }
        let mut st = self.shared.lock();
        st.reader_done = true;
        drop(st);
        self.shared.pump_wake.notify_all();
    }

    fn wait_loop(&self, mut child: Box<dyn portable_pty::Child + Send + Sync>) {
        let code = match child.wait() {
            Ok(status) => Some(status.exit_code() as i32),
            Err(_) => None,
        };
        {
            let mut st = self.shared.lock();
            st.exit = Some((code, Instant::now()));
        }
        self.shared.pump_wake.notify_all();
        // The shell is gone. Closing the pty is what lets the reader reach the end of the output.
        drop(plock(&self.writer).take());
        if let Some(master) = plock(&self.master).take() {
            drop(master);
        }
    }

    fn pump_loop(&self, mut on_data: DataFn, on_exit: ExitFn, on_finished: FinishedFn) {
        let mut on_exit = Some(on_exit);
        let mut frontend_gone = false;
        let mut st = self.shared.lock();
        loop {
            if st.closed {
                break;
            }
            let now = Instant::now();

            if let Some((cols, rows)) = st.resize.take_due(now) {
                drop(st);
                self.apply_resize(cols, rows);
                st = self.shared.lock();
                continue;
            }

            // The shell has ended and its output is complete (or has had its grace period).
            let finishing = st.exit.is_some_and(|(_, at)| st.reader_done || now >= at + EXIT_GRACE);

            if st.batcher.due(now) || (finishing && !st.batcher.is_empty()) {
                let chunk = st.batcher.take();
                drop(st);
                if !on_data(chunk) {
                    frontend_gone = true;
                    st = self.shared.lock();
                    break;
                }
                st = self.shared.lock();
                continue;
            }

            if finishing {
                let code = st.exit.and_then(|(code, _)| code);
                drop(st);
                if let Some(f) = on_exit.take() {
                    f(TermExit { code });
                }
                st = self.shared.lock();
                break;
            }

            let mut deadline = [st.batcher.deadline(), st.resize.deadline()].into_iter().flatten().min();
            if let (Some((_, at)), false) = (st.exit, st.reader_done) {
                let grace = at + EXIT_GRACE;
                deadline = Some(deadline.map_or(grace, |d| d.min(grace)));
            }
            st = match deadline {
                Some(d) => self.shared.pump_wake.wait_timeout(st, d.saturating_duration_since(now)).unwrap_or_else(|p| p.into_inner()).0,
                None => self.shared.pump_wake.wait(st).unwrap_or_else(|p| p.into_inner()),
            };
        }
        drop(st);
        if frontend_gone {
            // Nobody is watching this terminal any more: do not leave a shell running unseen.
            self.close();
        }
        on_finished();
    }

    fn apply_resize(&self, cols: u16, rows: u16) {
        if let Some(master) = plock(&self.master).as_ref() {
            let _ = master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
        }
    }
}

