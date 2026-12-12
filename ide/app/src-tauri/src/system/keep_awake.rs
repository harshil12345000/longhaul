//! Keeps the machine from sleeping while a run works. On Windows a dedicated long lived thread holds
//! `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)` (the flag belongs to the thread that set
//! it, so one thread owns it for the app's life). The display may still turn off. Elsewhere it records the
//! wish and does nothing. The request is released on `set(false)` and when the value is dropped (app exit).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

enum Msg {
    Set(bool, mpsc::Sender<bool>),
    Quit,
}

/// The keep awake switch. Cheap to call repeatedly with the same value.
pub struct KeepAwake {
    tx: Mutex<mpsc::Sender<Msg>>,
    on: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Default for KeepAwake {
    fn default() -> Self {
        Self::new()
    }
}

impl KeepAwake {
    /// Starts the owning thread (idle until asked).
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<Msg>();
        let on = Arc::new(AtomicBool::new(false));
        let flag = on.clone();
        let thread = std::thread::Builder::new()
            .name("longhaul-keep-awake".into())
            .spawn(move || {
                while let Ok(msg) = rx.recv() {
                    match msg {
                        Msg::Set(want, done) => {
                            let applied = apply(want);
                            flag.store(want && applied, Ordering::SeqCst);
                            let _ = done.send(applied);
                        }
                        Msg::Quit => break,
                    }
                }
                apply(false);
                flag.store(false, Ordering::SeqCst);
            })
            .ok();
        Self { tx: Mutex::new(tx), on, thread: Mutex::new(thread) }
    }

    /// Turns keep awake on or off. Returns an error only if the OS refused.
    pub fn set(&self, on: bool) -> Result<(), String> {
        let (done_tx, done_rx) = mpsc::channel();
        self.tx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .send(Msg::Set(on, done_tx))
            .map_err(|_| "Keep awake is not available.".to_string())?;
        match done_rx.recv() {
            Ok(true) => Ok(()),
            Ok(false) => Err("Windows did not accept the keep awake request.".into()),
            Err(_) => Err("Keep awake is not available.".into()),
        }
    }

    /// True while the machine is held awake.
    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        let _ = self.tx.lock().unwrap_or_else(|p| p.into_inner()).send(Msg::Quit);
        if let Some(t) = self.thread.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = t.join();
        }
    }
}

#[cfg(windows)]
fn apply(on: bool) -> bool {
    use windows::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, EXECUTION_STATE, SetThreadExecutionState};
    let flags = if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS };
    // SAFETY: SetThreadExecutionState only changes this thread's power request flags.
    let previous = unsafe { SetThreadExecutionState(flags) };
    previous != EXECUTION_STATE(0)
}

#[cfg(not(windows))]
fn apply(_on: bool) -> bool {
    true
}
