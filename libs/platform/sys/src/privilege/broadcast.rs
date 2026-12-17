//! Drops `CAP_SYS_NICE` on every thread. A thread can change only its own capabilities, so
//! each thread that still holds it is sent `SIGSYS` and drops it in the handler, as libcap's
//! psx does. Mesa's driver threads block every signal except `SIGSYS` and `SIGSEGV`, and
//! Stilra's workers block only event, termination and realtime signals, so all of them run
//! it. `/proc/self/task` is then re-read until no thread holds the capability; a thread that
//! cannot drop it, or never answers, fails the whole drop.

use super::{caps, tasks};
use crate::event::{SignalAction, SignalSet, sigaction};
use crate::syscall::check;
use std::{
    ffi::c_void,
    io,
    sync::atomic::{AtomicUsize, Ordering},
};

const SIGSYS: i32 = 31;
/// `si_code` of a signal sent with `tgkill`.
const SI_TKILL: i32 = -6;
// asm-generic/signal-defs.h sigaction flags.
const SA_SIGINFO: u32 = 4;
const SA_RESTART: u32 = 0x1000_0000;
/// Walks of `/proc/self/task`: a thread may spawn another before it drops.
const ROUNDS: usize = 16;
/// How long the signalled threads of one walk have to answer.
const ANSWER_NS: u64 = 2_000_000_000;

static ANSWERED: AtomicUsize = AtomicUsize::new(0);
static FAILED: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" {
    fn getpid() -> i32;
    fn tgkill(process: i32, thread: i32, signal: i32) -> i32;
    fn __errno_location() -> *mut i32;
}

/// The leading `siginfo_t` fields of a `kill`/`tgkill` signal (64-bit layout).
#[repr(C)]
struct SignalInfo {
    signo: i32,
    errno: i32,
    code: i32,
    _pad: i32,
    pid: i32,
}

/// Drops the capability on the thread the signal interrupted. Only syscalls and atomics;
/// the interrupted code's `errno` is saved on entry and restored on exit.
extern "C" fn on_signal(_: i32, info: *const SignalInfo, _: *mut c_void) {
    // SAFETY: __errno_location returns this thread's errno, valid for the thread's life.
    let errno = unsafe { __errno_location() };
    // SAFETY: as above.
    let saved = unsafe { *errno };

    // SAFETY: with SA_SIGINFO the kernel passes a valid siginfo_t.
    let info = unsafe { &*info };

    // SAFETY: getpid takes no arguments.
    if info.code == SI_TKILL && info.pid == unsafe { getpid() } {
        if caps::drop_nice().is_err() {
            FAILED.fetch_add(1, Ordering::SeqCst);
        }

        ANSWERED.fetch_add(1, Ordering::SeqCst);
    }

    // SAFETY: as above.
    unsafe { *errno = saved };
}

/// Drops the capability on every thread and verifies it; returns how many other threads
/// had to be signalled. Restores the previous `SIGSYS` action either way.
pub(super) fn drop_everywhere() -> io::Result<usize> {
    FAILED.store(0, Ordering::SeqCst);
    let action = SignalAction {
        handler: on_signal as extern "C" fn(i32, *const SignalInfo, *mut c_void) as usize,
        mask: SignalSet::default(),
        flags: SA_SIGINFO | SA_RESTART,
        restorer: 0,
    };
    let mut previous = SignalAction {
        handler: 0,
        mask: SignalSet::default(),
        flags: 0,
        restorer: 0,
    };
    // SAFETY: both pointers reference initialized glibc sigaction storage for the call.
    check(unsafe { sigaction(SIGSYS, &action, &mut previous) })?;

    let result = caps::drop_nice().and_then(|()| rounds());

    // SAFETY: `previous` is the initialized action sigaction returned above.
    unsafe { sigaction(SIGSYS, &previous, std::ptr::null_mut()) };

    match result {
        Ok(_) if FAILED.load(Ordering::SeqCst) > 0 => {
            Err(io::Error::other("a thread failed to drop CAP_SYS_NICE"))
        }
        result => result,
    }
}

fn rounds() -> io::Result<usize> {
    let me = crate::scheduling::thread_id() as i32;
    // SAFETY: getpid takes no arguments.
    let process = unsafe { getpid() };
    let mut signalled = 0;

    for _ in 0..ROUNDS {
        let holders: Vec<i32> = tasks::tasks()?
            .into_iter()
            .filter(|task| task.holds(caps::NICE_BIT))
            .map(|task| task.tid)
            .collect();

        if holders.is_empty() {
            return Ok(signalled);
        }

        if holders.contains(&me) {
            return Err(io::Error::other("this thread still holds CAP_SYS_NICE"));
        }

        let before = ANSWERED.load(Ordering::SeqCst);
        let mut sent = 0;

        for tid in holders {
            // SAFETY: tgkill takes scalar IDs and a signal number.
            if unsafe { tgkill(process, tid, SIGSYS) } == 0 {
                sent += 1;
            } else if io::Error::last_os_error().raw_os_error() != Some(3) {
                // Anything but ESRCH (the thread exited meanwhile).
                return Err(io::Error::last_os_error());
            }
        }

        let deadline = crate::time::monotonic_ns() + ANSWER_NS;

        while ANSWERED.load(Ordering::SeqCst) - before < sent {
            if crate::time::monotonic_ns() > deadline {
                return Err(io::Error::other(
                    "a thread did not answer the CAP_SYS_NICE drop signal",
                ));
            }

            std::thread::yield_now();
        }

        signalled += sent;
    }

    Err(io::Error::other("threads kept regaining CAP_SYS_NICE"))
}
