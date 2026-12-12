//! Killing a terminal's whole process tree.
//!
//! On Windows the shell is put in a Job Object with "kill on close": terminating the job (or closing its
//! last handle, even when the app crashes) ends the shell and everything it started. The job is made with a
//! few kernel32 calls declared by hand, because the `windows` crate features this app builds with do not
//! include `Win32_System_JobObjects` and `Cargo.toml` is not ours to change.
//!
//! Where no job is available (other platforms, or when the job could not be created) [`kill_process_tree`]
//! walks the process table with `sysinfo` and kills descendants first, the root last.

use std::collections::{HashMap, HashSet};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// Kills one terminal's processes. Dropping it kills them too when it holds a Windows Job Object.
pub struct TreeKiller {
    pid: u32,
    #[cfg(windows)]
    job: Option<job::Job>,
}

impl TreeKiller {
    /// Track the process `pid`. `raw_handle` is its process handle (Windows only), used to assign the
    /// process to a Job Object.
    pub fn new(pid: u32, raw_handle: Option<*mut std::ffi::c_void>) -> Self {
        #[cfg(windows)]
        {
            let job = raw_handle.and_then(job::Job::with_process);
            if job.is_none() {
                tracing::warn!("pty: no job object for pid {pid}; falling back to a process table walk");
            }
            Self { pid, job }
        }
        #[cfg(not(windows))]
        {
            let _ = raw_handle;
            Self { pid }
        }
    }

    /// True when a Job Object guards this tree.
    pub fn has_job(&self) -> bool {
        #[cfg(windows)]
        {
            self.job.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    /// Kill the shell and everything below it. `shell_may_be_alive` is false once the shell has been seen to
    /// exit: a Job Object still ends the processes it started, but the process table walk is skipped
    /// because the shell's pid could belong to someone else by now.
    pub fn kill(&self, shell_may_be_alive: bool) {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.terminate();
            return;
        }
        if shell_may_be_alive {
            kill_process_tree(self.pid);
        }
    }
}

/// Kill `root` and all its descendants, deepest first. Best effort: a process that already ended is fine.
pub fn kill_process_tree(root: u32) {
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let order = descendants_leaf_first(
        root,
        system.processes().iter().map(|(pid, p)| (pid.as_u32(), p.parent().map(|pp| pp.as_u32()))),
    );
    for pid in order.into_iter().chain(std::iter::once(root)) {
        if let Some(process) = system.process(Pid::from_u32(pid)) {
            process.kill();
        }
    }
}

/// Descendants of `root` given `(pid, parent)` pairs, children before their parents. Pure, so it is tested
/// without starting processes.
pub fn descendants_leaf_first(root: u32, table: impl IntoIterator<Item = (u32, Option<u32>)>) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, parent) in table {
        if let Some(parent) = parent
            && pid != parent
        {
            children.entry(parent).or_default().push(pid);
        }
    }
    let mut out = Vec::new();
    let mut seen = HashSet::from([root]);
    let mut stack = vec![root];
    while let Some(pid) = stack.pop() {
        for &child in children.get(&pid).into_iter().flatten() {
            if seen.insert(child) {
                out.push(child);
                stack.push(child);
            }
        }
    }
    // `out` lists parents before children (a pre order walk), so reverse it for leaf first.
    out.reverse();
    out
}

#[cfg(windows)]
mod job {
    use std::ffi::c_void;

    type Handle = *mut c_void;

    #[repr(C)]
    struct IoCounters {
        counters: [u64; 6],
    }

    #[repr(C)]
    struct BasicLimits {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    struct ExtendedLimits {
        basic: BasicLimits,
        io: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(job: Handle, class: i32, info: *const c_void, len: u32) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn TerminateJobObject(job: Handle, exit_code: u32) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    /// An owned Job Object handle that kills its processes when closed.
    pub struct Job(Handle);

    // SAFETY: a job handle is just a kernel object reference; the calls we make on it are thread safe.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        /// Make a kill-on-close job and put `process` in it. `None` if any step fails.
        pub fn with_process(process: Handle) -> Option<Job> {
            // SAFETY: plain kernel32 calls. The structure matches JOBOBJECT_EXTENDED_LIMIT_INFORMATION
            // (zeroed except the flags), and the handles are only used while they are valid.
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if handle.is_null() {
                    return None;
                }
                let job = Job(handle);
                let mut limits: ExtendedLimits = std::mem::zeroed();
                limits.basic.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    handle,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                    (&raw const limits).cast(),
                    std::mem::size_of::<ExtendedLimits>() as u32,
                );
                if ok == 0 || AssignProcessToJobObject(handle, process) == 0 {
                    return None; // `job` drops here and closes the handle
                }
                Some(job)
            }
        }

        /// End every process in the job.
        pub fn terminate(&self) {
            // SAFETY: the handle is valid for the life of `self`.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is valid and closed exactly once. Closing the last handle of a
            // kill-on-close job ends the processes still in it.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
