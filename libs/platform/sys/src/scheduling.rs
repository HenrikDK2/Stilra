//! Scheduling controls for the calling Linux thread.
use std::io;

const RLIMIT_RTTIME: i32 = 15;
const PRIO_PROCESS: i32 = 0;
const SCHED_OTHER: i32 = 0;
const SCHED_IDLE: i32 = 5;
const SCHED_RESET_ON_FORK: i32 = 0x4000_0000;

#[repr(C)]
struct Limit {
    soft: u64,
    hard: u64,
}

#[repr(C)]
struct SchedulingParameters {
    priority: i32,
}

unsafe extern "C" {
    fn gettid() -> i32;
    fn sched_getcpu() -> i32;
    fn getrlimit(resource: i32, limit: *mut Limit) -> i32;
    fn setrlimit(resource: i32, limit: *const Limit) -> i32;
    fn getpriority(which: i32, who: u32) -> i32;
    fn setpriority(which: i32, who: u32, priority: i32) -> i32;
    fn sched_getscheduler(pid: i32) -> i32;
    fn sched_setscheduler(pid: i32, policy: i32, params: *const SchedulingParameters) -> i32;
}

/// CPU executing the calling thread at the time of the query.
pub fn current_cpu() -> Option<u32> {
    // SAFETY: sched_getcpu takes no arguments and returns a CPU number or -1.
    unsafe { sched_getcpu() }.try_into().ok()
}

/// Linux scheduling policy of the calling thread, without RESET_ON_FORK.
pub fn current_policy() -> Option<u32> {
    // SAFETY: PID zero queries the calling thread.
    let policy = unsafe { sched_getscheduler(0) };
    u32::try_from(policy)
        .ok()
        .map(|policy| policy & !(SCHED_RESET_ON_FORK as u32))
}

/// Kernel thread ID for a scheduling request, such as an RTKit request.
pub fn thread_id() -> u64 {
    // SAFETY: gettid takes no arguments and returns the calling thread's ID.
    unsafe { gettid() as u64 }
}

/// Bound continuous realtime CPU use while preserving tighter inherited limits.
pub fn limit_realtime_use(max_us: std::num::NonZeroU64) -> io::Result<()> {
    let mut limit = Limit { soft: 0, hard: 0 };

    // SAFETY: limit is writable storage for the Linux rlimit structure.
    if unsafe { getrlimit(RLIMIT_RTTIME, &mut limit) } != 0 {
        return Err(io::Error::last_os_error());
    }

    let maximum = max_us.get();

    if limit.hard <= maximum {
        return Ok(());
    }

    limit.hard = maximum;
    limit.soft = limit.soft.min(maximum);

    // SAFETY: limit holds initialized values with soft <= hard.
    if unsafe { setrlimit(RLIMIT_RTTIME, &limit) } != 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(())
}

/// Raise a normal thread's priority without changing its scheduler or its children.
pub fn raise_nice(priority: i32) -> bool {
    // SAFETY: PID zero selects the calling thread for these Linux scheduler APIs.
    let policy = unsafe { sched_getscheduler(0) };

    if policy < 0 || policy & !SCHED_RESET_ON_FORK != SCHED_OTHER {
        return false;
    }

    // SAFETY: PRIO_PROCESS with ID zero selects the calling thread.
    if unsafe { getpriority(PRIO_PROCESS, 0) } <= priority {
        return false;
    }

    let params = SchedulingParameters { priority: 0 };

    // SAFETY: params is initialized with the required zero priority for SCHED_OTHER.
    if unsafe { sched_setscheduler(0, policy | SCHED_RESET_ON_FORK, &params) } != 0 {
        return false;
    }

    // SAFETY: PRIO_PROCESS with ID zero selects the calling thread.
    unsafe { setpriority(PRIO_PROCESS, 0, priority) == 0 }
}

/// Move the calling thread to `SCHED_IDLE`, so it runs only when CPUs are otherwise idle.
/// Children do not inherit the policy. Returns false when the kernel refuses.
///
/// ```
/// let _ = stilra_sys::scheduling::idle_thread();
/// ```
pub fn idle_thread() -> bool {
    let params = SchedulingParameters { priority: 0 };

    // SAFETY: PID zero selects the calling thread; SCHED_IDLE requires the zero priority.
    unsafe { sched_setscheduler(0, SCHED_IDLE | SCHED_RESET_ON_FORK, &params) == 0 }
}
