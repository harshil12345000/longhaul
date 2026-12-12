//! Memory and CPU of the app's whole process tree (the app plus every descendant: WebView2 children,
//! chat CLIs, terminals). Memory is the private working set on Windows (what Task Manager shows as
//! "Memory"), the resident set elsewhere. CPU is a share of the whole machine, 0 to 100, measured between
//! two samples, so the first sample reads 0.

use std::collections::{HashMap, HashSet};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// One reading of a process tree.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeSample {
    /// The root first, then its descendants.
    pub pids: Vec<u32>,
    pub memory_mb: f64,
    pub cpu_percent: f64,
}

/// Samples one process tree. Keep it alive between samples so CPU has a baseline.
pub struct ProcessMonitor {
    sys: System,
    root: u32,
}

impl ProcessMonitor {
    /// Watches `root` (usually `std::process::id()`) and its descendants.
    pub fn new(root: u32) -> Self {
        Self { sys: System::new(), root }
    }

    /// Refreshes every process (blocking, tens of milliseconds: call from `spawn_blocking`).
    pub fn sample(&mut self) -> TreeSample {
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu().with_memory());
        let parents: Vec<(u32, Option<u32>)> = self.sys.processes().iter().map(|(pid, p)| (pid.as_u32(), p.parent().map(Pid::as_u32))).collect();
        let pids = descendants(&parents, self.root);
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
        let mut bytes = 0u64;
        let mut cpu = 0f64;
        for pid in &pids {
            if let Some(p) = self.sys.process(Pid::from_u32(*pid)) {
                bytes += private_working_set(*pid).unwrap_or_else(|| p.memory());
                cpu += f64::from(p.cpu_usage());
            }
        }
        TreeSample { pids, memory_mb: bytes as f64 / (1024.0 * 1024.0), cpu_percent: (cpu / cores).clamp(0.0, 100.0) }
    }
}

/// `root` and every process below it, from (pid, parent) pairs. Robust to pid reuse cycles.
pub fn descendants(parents: &[(u32, Option<u32>)], root: u32) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, parent) in parents {
        if let Some(pp) = parent
            && pp != pid
        {
            children.entry(*pp).or_default().push(*pid);
        }
    }
    let mut out = vec![root];
    let mut seen: HashSet<u32> = HashSet::from([root]);
    let mut i = 0;
    while i < out.len() {
        if let Some(kids) = children.get(&out[i]) {
            for k in kids {
                if seen.insert(*k) {
                    out.push(*k);
                }
            }
        }
        i += 1;
    }
    out
}

/// The private working set of one process, in bytes (Windows only).
#[cfg(windows)]
pub fn private_working_set(pid: u32) -> Option<u64> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: plain Win32 calls on a handle we open and close here; the counters struct is sized by `cb`.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut counters = PROCESS_MEMORY_COUNTERS_EX2 { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
        let ok = GetProcessMemoryInfo(handle, (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX2).cast::<PROCESS_MEMORY_COUNTERS>(), counters.cb);
        let _ = CloseHandle(handle);
        ok.ok().map(|_| counters.PrivateWorkingSetSize as u64)
    }
}

/// The private working set of one process (not available here: the caller falls back to the RSS).
#[cfg(not(windows))]
pub fn private_working_set(_pid: u32) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descendants_walk_the_tree_and_ignore_cycles() {
        let parents = [(1, None), (2, Some(1)), (3, Some(2)), (4, Some(9)), (5, Some(5)), (6, Some(3)), (3, Some(6))];
        assert_eq!(descendants(&parents, 1), vec![1, 2, 3, 6]);
        assert_eq!(descendants(&parents, 42), vec![42]);
    }
}
