//! Scheduling controls for the calling Linux thread.
use std::io;

const RLIMIT_RTTIME: i32 = 15;
const PRIO_PROCESS: i32 = 0;
const SCHED_OTHER: i32 = 0;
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
    fn getrlimit(resource: i32, limit: *mut Limit) -> i32;
    fn setrlimit(resource: i32, limit: *const Limit) -> i32;
    fn getpriority(which: i32, who: u32) -> i32;
    fn setpriority(which: i32, who: u32, priority: i32) -> i32;
    fn sched_getscheduler(pid: i32) -> i32;
    fn sched_setscheduler(pid: i32, policy: i32, params: *const SchedulingParameters) -> i32;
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
