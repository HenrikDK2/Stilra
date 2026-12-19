use std::{
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{Receiver, channel},
    },
    time::Instant,
};

use super::*;
use crate::event::Timer;

const TIMEOUT_US: u32 = 100_000;
const TIMEOUT: Duration = Duration::from_micros(TIMEOUT_US as u64);
/// Scheduling slack on top of the documented `timeout + timeout / 2` bound.
const SLACK: Duration = Duration::from_millis(250);

fn watched(clock: fn() -> u64) -> (StallWatchdog, Receiver<()>) {
    let (sender, receiver) = channel();
    let watchdog = StallWatchdog::with(TIMEOUT_US, clock, move || {
        let _ = sender.send(());
    })
    .unwrap();

    (watchdog, receiver)
}

/// A hand-moved clock that, like CLOCK_MONOTONIC across suspend, only
/// advances when the test says so.
macro_rules! fake_clock {
    ($now:ident, $clock:ident) => {
        static $now: AtomicU64 = AtomicU64::new(1_000);

        fn $clock() -> u64 {
            $now.load(Relaxed)
        }
    };
}

#[test]
fn stalled_dispatch_is_killed_within_timeout_plus_interval() {
    let (watchdog, killed) = watched(crate::time::monotonic_ns);
    let started = Instant::now();
    watchdog.restart();

    killed.recv_timeout(TIMEOUT * 3 / 2 + SLACK).unwrap();
    assert!(started.elapsed() >= TIMEOUT);
}

#[test]
fn idle_loop_is_never_killed() {
    let (watchdog, killed) = watched(crate::time::monotonic_ns);
    let poll = Poll::new().unwrap();
    let timer = Timer::new().unwrap();
    timer.set(5 * TIMEOUT.as_nanos() as u64).unwrap();
    timer.watch(&poll, 3).unwrap();

    // Blocks idle for five timeouts, then the dispatch ends at once.
    assert_eq!(watchdog.wait(&poll).unwrap(), 3);
    watchdog.shared.stamp.store(IDLE, Release);
    assert!(killed.recv_timeout(TIMEOUT * 2).is_err());
}

#[test]
fn many_short_dispatches_are_never_killed() {
    let (watchdog, killed) = watched(crate::time::monotonic_ns);
    let end = Instant::now() + 5 * TIMEOUT;

    while Instant::now() < end {
        watchdog.restart();
        std::thread::sleep(TIMEOUT / 20);
    }

    watchdog.shared.stamp.store(IDLE, Release);
    assert!(killed.try_recv().is_err());
}

#[test]
fn suspend_does_not_count_and_a_later_real_stall_still_kills() {
    fake_clock!(NOW, clock);
    let (watchdog, killed) = watched(clock);
    watchdog.restart();

    // Real time passes (the machine "sleeps") while the clock stands still.
    assert!(killed.recv_timeout(5 * TIMEOUT).is_err());

    NOW.fetch_add(TIMEOUT.as_nanos() as u64, Relaxed);
    killed.recv_timeout(TIMEOUT + SLACK).unwrap();
}

#[repr(C)]
#[derive(Default)]
struct Timeval {
    seconds: i64,
    microseconds: i64,
}

#[repr(C)]
#[derive(Default)]
struct Itimerval {
    interval: Timeval,
    value: Timeval,
}

unsafe extern "C" {
    fn getitimer(which: i32, current: *mut Itimerval) -> i32;
}

fn itimer_real_armed() -> bool {
    let mut current = Itimerval::default();

    // SAFETY: `current` is writable storage for one itimerval.
    assert_eq!(unsafe { getitimer(0, &mut current) }, 0);

    current.value.seconds != 0 || current.value.microseconds != 0
}

/// Per-turn bookkeeping must not touch the process timer: ITIMER_REAL stays
/// unarmed through ready turns, an idle wake and a restart (0 setitimer per turn).
#[test]
fn turns_never_arm_the_process_timer() {
    let poll = Poll::new().unwrap();
    let timer = Timer::new().unwrap();
    timer.set(1).unwrap();
    timer.watch(&poll, 7).unwrap();
    let watchdog = StallWatchdog::new(60_000_000).unwrap();

    for _ in 0..8 {
        assert_eq!(watchdog.wait(&poll).unwrap(), 7);
    }

    watchdog.restart();
    assert!(!itimer_real_armed());
}

#[test]
fn idle_watchdog_has_zero_wakeups_and_wakes_on_stall() {
    let (watchdog, killed) = watched(crate::time::monotonic_ns);

    // Wait briefly until the watchdog thread enters its idle park.
    let deadline = Instant::now() + Duration::from_millis(200);
    while !watchdog.shared.parked.load(Acquire) {
        assert!(
            Instant::now() < deadline,
            "watchdog never parked while idle"
        );
        std::thread::yield_now();
    }

    let wakeups_before = watchdog.shared.wakeups.load(Relaxed);
    // Stay idle across multiple timeout intervals: 0 wakeups should occur.
    std::thread::sleep(TIMEOUT * 3);
    assert_eq!(
        watchdog.shared.wakeups.load(Relaxed),
        wakeups_before,
        "idle watchdog must not wake periodically"
    );
    assert!(killed.try_recv().is_err());

    // Starting a dispatch unparks the watchdog and a real stall still triggers promptly.
    let started = Instant::now();
    watchdog.restart();
    killed.recv_timeout(TIMEOUT * 3 / 2 + SLACK).unwrap();
    assert!(started.elapsed() >= TIMEOUT);
}
