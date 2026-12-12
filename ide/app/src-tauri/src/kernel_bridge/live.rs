//! The live host: the real `longhaul_kernel::Kernel`, in process, behind [`KernelHost`].
//!
//! - `open` shuts down any kernel this host had, then opens `Kernel::open(make_cfg(data_dir))` (which
//!   recovers running and paused runs) and forwards `Kernel::subscribe()` into the bridge's [`HostEvents`].
//! - `command` passes every owner command through; a [`Refusal`] becomes [`BridgeError::Refused`] with the
//!   kernel's own plain reason (the kernel also broadcasts it as `KernelEvent::Refused`).
//! - `runs`, `view` and `records` read the kernel (the ledger on disk), so nothing is mirrored here.
//!
//! The app builds its configuration with [`app_cfg`] (Claude Code and Codex from the owner's machine); tests
//! pass a configuration that only has the mock provider.

use super::{BridgeError, HostEvents, HostFactory, HostFuture, KernelHost};
use crate::dto::KernelInfo;
use crate::system::paths::forward_slashes;
use crate::system::proc::{Launcher, runtime};
use longhaul_core::api::{CheckTest, Command, KernelEvent, RunStatus, RunSummary, RunView};
use longhaul_core::{Record, RunId};
use longhaul_kernel::provider::{ClaudeCfg, ClaudeProvider, CodexCfg, CodexProvider};
use longhaul_kernel::{Kernel, KernelCfg, Providers, Refusal};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;

/// Builds the kernel configuration for one repository's data folder.
pub type CfgMaker = Arc<dyn Fn(PathBuf) -> KernelCfg + Send + Sync>;

struct Open {
    kernel: Kernel,
    forward: JoinHandle<()>,
}

/// The real kernel behind the bridge.
pub struct LiveHost {
    make_cfg: CfgMaker,
    events: Mutex<Option<HostEvents>>,
    open: tokio::sync::Mutex<Option<Open>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl From<Refusal> for BridgeError {
    fn from(r: Refusal) -> Self {
        BridgeError::Refused(r.reason)
    }
}

impl LiveHost {
    pub fn new(make_cfg: CfgMaker) -> Arc<Self> {
        Arc::new(Self { make_cfg, events: Mutex::new(None), open: tokio::sync::Mutex::new(None) })
    }

    /// A [`HostFactory`] for [`super::KernelBridge::new`]: every `kernel_open` gets a fresh live host.
    pub fn factory(make_cfg: impl Fn(PathBuf) -> KernelCfg + Send + Sync + 'static) -> HostFactory {
        let make_cfg: CfgMaker = Arc::new(make_cfg);
        Arc::new(move || LiveHost::new(make_cfg.clone()) as Arc<dyn KernelHost>)
    }

    async fn kernel(&self) -> Option<Kernel> {
        self.open.lock().await.as_ref().map(|o| o.kernel.clone())
    }

    async fn close(&self) {
        let old = self.open.lock().await.take();
        if let Some(o) = old {
            o.kernel.shutdown().await;
            o.forward.abort();
        }
    }

    async fn open_kernel(&self, repo_path: &Path, data_dir: &Path) -> Result<KernelInfo, BridgeError> {
        self.close().await;
        std::fs::create_dir_all(data_dir).map_err(|e| BridgeError::Io(format!("Could not create the data folder: {e}")))?;
        let kernel = Kernel::open((self.make_cfg)(data_dir.to_path_buf()))
            .await
            .map_err(|e| BridgeError::Io(format!("The kernel could not open its ledger: {e}")))?;
        let runs = kernel.runs().await.map(|r| r.len()).unwrap_or(0);
        let mut rx = kernel.subscribe();
        let events = lock(&self.events).clone();
        let k = kernel.clone();
        let forward = runtime().spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(mut e) => {
                        // Before approval the pending plan's test results come from the ledger (the run task's own
                        // view lacks them, see `Kernel::overlay_plan`).
                        if let KernelEvent::View { view } = &mut e
                            && matches!(view.summary.status, RunStatus::Draft | RunStatus::PlanReview)
                        {
                            let run = view.summary.run.clone();
                            let _ = k.overlay_plan(&run, view).await;
                        }
                        if let Some(tx) = &events {
                            tx.send(e);
                        }
                    }
                    // A slow subscriber missed events; the next view carries the current state.
                    Err(RecvError::Lagged(n)) => tracing::warn!("kernel bridge skipped {n} kernel events"),
                    Err(RecvError::Closed) => break,
                }
            }
        });
        *self.open.lock().await = Some(Open { kernel, forward });
        Ok(KernelInfo { repo_path: forward_slashes(repo_path), data_dir: forward_slashes(data_dir), runs: u32::try_from(runs).unwrap_or(u32::MAX) })
    }
}

impl KernelHost for LiveHost {
    fn open<'a>(&'a self, repo_path: &'a Path, data_dir: &'a Path) -> HostFuture<'a, Result<KernelInfo, BridgeError>> {
        Box::pin(self.open_kernel(repo_path, data_dir))
    }

    fn subscribe(&self, events: HostEvents) {
        *lock(&self.events) = Some(events);
    }

    fn command(&self, cmd: Command) -> HostFuture<'_, Result<(), BridgeError>> {
        Box::pin(async move {
            let kernel = self.kernel().await.ok_or(BridgeError::NotOpen)?;
            kernel.command(cmd).await.map_err(BridgeError::from)
        })
    }

    fn runs(&self) -> HostFuture<'_, Vec<RunSummary>> {
        Box::pin(async move {
            let Some(kernel) = self.kernel().await else { return Vec::new() };
            kernel.runs().await.unwrap_or_else(|e| {
                tracing::warn!("kernel runs failed: {e}");
                Vec::new()
            })
        })
    }

    fn view<'a>(&'a self, run: &'a RunId) -> HostFuture<'a, Option<RunView>> {
        Box::pin(async move { self.kernel().await?.view(run).await.ok() })
    }

    fn records<'a>(&'a self, run: &'a RunId, from_seq: u64, limit: usize) -> HostFuture<'a, Option<Vec<Record>>> {
        Box::pin(async move { self.kernel().await?.records(run, from_seq, limit).await.ok() })
    }

    fn shutdown(&self) -> HostFuture<'_, ()> {
        Box::pin(self.close())
    }

    fn run_for_chat<'a>(&'a self, chat: &'a str) -> HostFuture<'a, Option<RunId>> {
        Box::pin(async move { self.kernel().await?.run_for_chat(chat).await.ok().flatten() })
    }

    fn test_checks<'a>(&'a self, run: &'a RunId) -> HostFuture<'a, Result<Vec<CheckTest>, BridgeError>> {
        Box::pin(async move {
            let kernel = self.kernel().await.ok_or(BridgeError::NotOpen)?;
            kernel.test_checks(run).await.map_err(BridgeError::from)
        })
    }

    fn waive_check<'a>(&'a self, run: &'a RunId, key: &'a str, waived: bool) -> HostFuture<'a, Result<(), BridgeError>> {
        Box::pin(async move {
            let kernel = self.kernel().await.ok_or(BridgeError::NotOpen)?;
            kernel.waive_check(run, key, waived).await.map_err(BridgeError::from)
        })
    }
}

/// The app's kernel configuration: Claude Code and Codex as found on this machine (the same lookup the
/// chat uses, so `LONGHAUL_CLAUDE_BIN` and npm shims work). A missing one is left out; the kernel then
/// refuses runs whose routing needs it, in plain words.
pub fn app_cfg(data_dir: PathBuf) -> KernelCfg {
    let mut providers = Providers::new();
    if let Some(l) = Launcher::claude() {
        providers = providers.with(Arc::new(ClaudeProvider::new(ClaudeCfg { path: l.program, prefix_args: l.prefix_args, ..ClaudeCfg::default() })));
    }
    if let Some(l) = Launcher::codex() {
        providers = providers.with(Arc::new(CodexProvider::new(CodexCfg { path: l.program, prefix_args: l.prefix_args, ..CodexCfg::default() })));
    }
    KernelCfg::new(data_dir, providers)
}
