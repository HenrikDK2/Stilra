//! Scheduling controls for Linux threads.
use std::{
    io,
    sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering},
};

use crate::{
    event::{SignalAction, SignalSet, sigaction},
    syscall::check,
};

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

/// Nice value of the calling thread (PID zero queries the caller).
pub fn current_nice() -> i32 {
    // SAFETY: getpriority takes plain integers; glibc returns the nice value directly.
    unsafe { getpriority(PRIO_PROCESS, 0) }
}

/// Set a specific thread's nice value. A process ID selects its main thread.
pub fn set_thread_nice(tid: u32, nice: i32) -> io::Result<()> {
    if tid == 0 || !(-20..=19).contains(&nice) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: PRIO_PROCESS accepts a numeric thread ID and a nice value.
    check(unsafe { setpriority(PRIO_PROCESS, tid, nice) }).map(drop)
}

/// CPU time the calling thread has consumed, in nanoseconds.
pub fn thread_cpu_ns() -> u64 {
    const CLOCK_THREAD_CPUTIME_ID: i32 = 3;
    cpu_clock_ns(CLOCK_THREAD_CPUTIME_ID)
}

/// CPU time all threads of the calling process have consumed, in nanoseconds.
pub fn process_cpu_ns() -> u64 {
    const CLOCK_PROCESS_CPUTIME_ID: i32 = 2;
    cpu_clock_ns(CLOCK_PROCESS_CPUTIME_ID)
}

fn cpu_clock_ns(clock: i32) -> u64 {
    #[repr(C)]
    struct Timespec {
        seconds: i64,
        nanoseconds: i64,
    }

    unsafe extern "C" {
        fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
    }

    let mut time = Timespec {
        seconds: 0,
        nanoseconds: 0,
    };

    // SAFETY: time is writable storage for the kernel's timespec.
    if unsafe { clock_gettime(clock, &mut time) } != 0 {
        return 0;
    }

    time.seconds as u64 * 1_000_000_000 + time.nanoseconds as u64
}

/// Kernel thread ID for a scheduling request, such as an RTKit request.
pub fn thread_id() -> u64 {
    // SAFETY: gettid takes no arguments and returns the calling thread's ID.
    unsafe { gettid() as u64 }
}

/// `RLIM_INFINITY`.
#[cfg(test)]
const UNLIMITED: u64 = u64::MAX;

/// Limits that bound continuous realtime CPU use to `max_us` while keeping tighter
/// inherited limits. The soft limit stays strictly below the hard one, so the kernel
/// sends SIGXCPU before it sends SIGKILL.
pub fn bounded_realtime_limits(soft: u64, hard: u64, max_us: u64) -> (u64, u64) {
    let hard = hard.min(max_us.max(2));
    let soft = soft.min((hard / 2).max(1));

    (soft, hard)
}

/// Current `(soft, hard)` RLIMIT_RTTIME in microseconds; `u64::MAX` means unlimited.
pub fn realtime_limits() -> Option<(u64, u64)> {
    let mut limit = Limit { soft: 0, hard: 0 };

    // SAFETY: limit is writable storage for the Linux rlimit structure.
    (unsafe { getrlimit(RLIMIT_RTTIME, &mut limit) } == 0).then_some((limit.soft, limit.hard))
}

/// Bound continuous realtime CPU use while preserving tighter inherited limits.
pub fn limit_realtime_use(max_us: std::num::NonZeroU64) -> io::Result<()> {
    let (soft, hard) = realtime_limits().ok_or_else(io::Error::last_os_error)?;
    let (soft, hard) = bounded_realtime_limits(soft, hard, max_us.get());
    let limit = Limit { soft, hard };

    // SAFETY: limit holds initialized values with soft < hard.
    if unsafe { setrlimit(RLIMIT_RTTIME, &limit) } != 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(())
}

const SIGXCPU: i32 = 24;
const SA_RESTART: u32 = 0x1000_0000;

/// Kernel thread guarded against the RLIMIT_RTTIME kill; zero means none.
static GUARDED_TID: AtomicI32 = AtomicI32::new(0);
/// Demotions the SIGXCPU handler performed and the main loop has not yet reported.
static PENDING_DEMOTIONS: AtomicU32 = AtomicU32::new(0);
static FAILED_DEMOTIONS: AtomicU32 = AtomicU32::new(0);
static PHASE: AtomicU64 = AtomicU64::new(0);
static DEMOTION_PHASE: AtomicU64 = AtomicU64::new(0);

/// A SIGXCPU demotion of the guarded thread to `SCHED_OTHER`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Demotion {
    /// Demotions since the last report (SIGXCPU repeats while the limit is exceeded).
    pub count: u32,
    /// Attempts for which the kernel rejected the scheduler change.
    pub failures: u32,
    /// Phase set by [`mark_phase`] when the signal arrived.
    pub phase: u64,
}

extern "C" fn demote(_: i32) {
    let tid = GUARDED_TID.load(Ordering::Relaxed);

    if tid != 0 {
        let params = SchedulingParameters { priority: 0 };

        // SAFETY: sched_setscheduler is async-signal-safe; params is a valid SCHED_OTHER
        // parameter block. Record failures without logging or allocating in the handler.
        if unsafe { sched_setscheduler(tid, SCHED_OTHER | SCHED_RESET_ON_FORK, &params) } != 0 {
            FAILED_DEMOTIONS.fetch_add(1, Ordering::Relaxed);
        }
        DEMOTION_PHASE.store(PHASE.load(Ordering::Relaxed), Ordering::Relaxed);
        PENDING_DEMOTIONS.fetch_add(1, Ordering::Release);
    }
}

/// Make SIGXCPU demote the calling thread to `SCHED_OTHER` instead of ending the process.
/// Call on the thread that is about to become realtime, before it does.
pub fn guard_realtime_thread() -> io::Result<()> {
    GUARDED_TID.store(thread_id() as i32, Ordering::Relaxed);

    let action = SignalAction {
        handler: demote as extern "C" fn(i32) as usize,
        mask: SignalSet::default(),
        flags: SA_RESTART,
        restorer: 0,
    };

    // SAFETY: action is an initialized sigaction that the kernel copies.
    check(unsafe { sigaction(SIGXCPU, &action, std::ptr::null_mut()) }).map(drop)
}

/// Record what the guarded thread is doing, for the demotion report.
pub fn mark_phase(phase: u64) {
    PHASE.store(phase, Ordering::Relaxed);
}

/// Report and clear demotions since the last call.
pub fn take_demotion() -> Option<Demotion> {
    let count = PENDING_DEMOTIONS.swap(0, Ordering::Acquire);

    (count > 0).then(|| Demotion {
        count,
        failures: FAILED_DEMOTIONS.swap(0, Ordering::Relaxed),
        phase: DEMOTION_PHASE.load(Ordering::Relaxed),
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiny_limits_stay_ordered() {
        let (soft, hard) = bounded_realtime_limits(UNLIMITED, UNLIMITED, 1);
        assert!(soft < hard);
    }

    // Run in a separate test process: RLIMIT_RTTIME is process-wide and lowering
    // its hard limit cannot be undone without privilege.
    #[test]
    #[ignore = "requires CAP_SYS_NICE or RLIMIT_RTPRIO >= 1; run explicitly"]
    fn kernel_realtime_limit_demotes_before_hard_limit() {
        const SCHED_RR: i32 = 2;
        if std::env::var_os("STILRA_RTTIME_TEST_CHILD").is_some() {
            limit_realtime_use(std::num::NonZeroU64::new(200_000).unwrap()).unwrap();
            let (soft, hard) = realtime_limits().unwrap();
            assert!(soft > 0 && soft < hard);
            guard_realtime_thread().unwrap();
            let params = SchedulingParameters { priority: 1 };
            // SAFETY: this isolated process requests the minimum realtime priority.
            assert_eq!(
                unsafe { sched_setscheduler(0, SCHED_RR | SCHED_RESET_ON_FORK, &params) },
                0,
                "realtime permission required: {}",
                io::Error::last_os_error()
            );
            let start = thread_cpu_ns();
            // No blocking calls: let the kernel generate SIGXCPU itself.
            while thread_cpu_ns().saturating_sub(start) < hard.saturating_mul(2_000) {
                std::hint::spin_loop();
            }
            assert_eq!(current_policy(), Some(SCHED_OTHER as u32));
            let report = take_demotion().expect("kernel SIGXCPU was not observed");
            assert!(report.count > 0);
            assert_eq!(report.failures, 0);
            return;
        }

        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "scheduling::tests::kernel_realtime_limit_demotes_before_hard_limit", "--ignored", "--nocapture"])
            .env("STILRA_RTTIME_TEST_CHILD", "1")
            .spawn()
            .unwrap();
        let start = std::time::Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "realtime regression child: {status}");
                break;
            }
            if start.elapsed() > std::time::Duration::from_secs(10) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("realtime regression child timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn sigxcpu_demotes_the_guarded_thread() {
        unsafe extern "C" {
            fn raise(signal: i32) -> i32;
        }

        const SCHED_BATCH: i32 = 3;

        std::thread::spawn(|| {
            let params = SchedulingParameters { priority: 0 };
            // SAFETY: SCHED_BATCH takes priority zero; PID zero is this thread.
            assert_eq!(unsafe { sched_setscheduler(0, SCHED_BATCH, &params) }, 0);
            assert_eq!(current_policy(), Some(SCHED_BATCH as u32));
            mark_phase(77);
            guard_realtime_thread().unwrap();
            // SAFETY: raise delivers the signal to this thread synchronously.
            assert_eq!(unsafe { raise(SIGXCPU) }, 0);
            assert_eq!(current_policy(), Some(SCHED_OTHER as u32));
        })
        .join()
        .unwrap();

        assert_eq!(
            take_demotion(),
            Some(Demotion {
                count: 1,
                failures: 0,
                phase: 77
            })
        );
        assert_eq!(take_demotion(), None);
    }
}
