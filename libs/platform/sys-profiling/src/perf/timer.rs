//! Fallback CPU sampler for hosts where `perf_event_open(2)` is forbidden
//! (`perf_event_paranoid`, seccomp).
//!
//! One `timer_create(2)` per thread on that thread's CPU-time clock, delivering `SIGURG` to the
//! thread itself (`SIGEV_THREAD_ID`). A CPU-time clock only advances while the thread runs, so an
//! idle process takes no signals and no wakeups. The handler reads the interrupted frame pointer
//! chain into a preallocated per-thread ring (no allocation, no locks, only async-signal-safe
//! calls); the drain thread is woken through an eventfd when a ring is half full. Memory behind a
//! frame pointer is copied with `process_vm_readv` on our own pid, which fails with `EFAULT`
//! instead of faulting and is never dereferenced directly, so neither a corrupt chain nor a
//! stack another thread unmaps mid-walk can crash the process.
//!
mod handler;

use super::CpuSample;
use handler::*;
use std::{
    fs, io,
    os::fd::RawFd,
    ptr,
    sync::atomic::{AtomicBool, Ordering::*},
};

const MAX_HZ: u64 = 1_000_000_000;
static ACTIVE: AtomicBool = AtomicBool::new(false);

struct Thread {
    tid: u32,
    slot: usize,
    timer: usize,
    /// Timer deleted; the slot is freed once its ring is empty.
    retiring: bool,
}

/// Per-thread CPU-time timers for this process and their rings.
pub(super) struct TimerSampler {
    interval_ns: i64,
    threads: Vec<Thread>,
    lost: u64,
    uncovered: u32,
}

impl TimerSampler {
    pub(super) fn open(hz: u64) -> io::Result<Self> {
        if hz == 0 || hz > MAX_HZ {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "sampling frequency must be between 1 and 1_000_000_000 Hz",
            ));
        }

        if ACTIVE
            .compare_exchange(false, true, AcqRel, Acquire)
            .is_err()
        {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                "timer sampler already active",
            ));
        }

        let mut sampler = Self {
            interval_ns: (1_000_000_000 / hz) as i64,
            threads: Vec::new(),
            lost: 0,
            uncovered: 0,
        };

        global()?;
        sampler.refresh();

        if sampler.threads.is_empty() {
            return Err(io::Error::other("timer_create armed no thread"));
        }

        Ok(sampler)
    }

    fn slot(index: usize) -> &'static Slot {
        // SAFETY: the table exists once `global()` succeeded and is never unmapped.
        unsafe { &*TABLE.load(Acquire).add(index) }
    }

    fn arm(&self, tid: u32) -> io::Result<Thread> {
        let index = (0..SLOTS)
            .find(|&index| {
                Self::slot(index)
                    .state
                    .compare_exchange(FREE, CLAIMED, AcqRel, Relaxed)
                    .is_ok()
            })
            .ok_or_else(|| io::Error::other("no free sampler slot"))?;
        let slot = Self::slot(index);
        slot.tid.store(tid, Relaxed);
        slot.head.store(0, Relaxed);
        slot.tail.store(0, Relaxed);
        slot.lost.store(0, Relaxed);
        // CPUCLOCK_PERTHREAD | CPUCLOCK_SCHED for `tid`, valid for any thread of this process.
        let clock = (!(tid as i32) << 3) | 6;
        let mut event = [0u64; 8];
        event[0] = index as u64;
        event[1] = SAMPLE_SIGNAL as u64 | (SIGEV_THREAD_ID << 32);
        event[2] = u64::from(tid);
        let mut timer = 0usize;
        // SAFETY: valid sigevent (x86_64 layout) and timer out-pointer.
        let created = unsafe { timer_create(clock, &mut event, &mut timer) };

        if created < 0 {
            let error = io::Error::last_os_error();
            slot.state.store(FREE, Release);
            return Err(error);
        }

        let sec = self.interval_ns / 1_000_000_000;
        let nsec = self.interval_ns % 1_000_000_000;
        let timerspec = [sec, nsec, sec, nsec];
        slot.state.store(ARMED, Release);
        // SAFETY: `timer` was just created; `timerspec` is {interval, value} as two timespecs.
        let armed = unsafe { timer_settime(timer, 0, &timerspec, ptr::null_mut()) };

        if armed < 0 {
            let error = io::Error::last_os_error();
            slot.state.store(FREE, Release);

            // SAFETY: deleting the timer created above.
            unsafe { timer_delete(timer) };
            return Err(error);
        }

        Ok(Thread {
            tid,
            slot: index,
            timer,
            retiring: false,
        })
    }

    pub(super) fn refresh(&mut self) {
        let Ok(entries) = fs::read_dir("/proc/self/task") else {
            return;
        };

        let live: Vec<u32> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .collect();

        for thread in self.threads.iter_mut().filter(|t| !t.retiring) {
            // perf-ok: small bounded `live`; linear scan beats building an index
            if !live.contains(&thread.tid) {
                // SAFETY: deleting our own timer.
                unsafe { timer_delete(thread.timer) };
                Self::slot(thread.slot).state.store(CLAIMED, Release);
                thread.retiring = true;
            }
        }

        self.uncovered = 0;

        for tid in live {
            // perf-ok: small bounded `threads`; linear scan beats building an index
            if self.threads.iter().any(|thread| thread.tid == tid) {
                continue;
            }

            match self.arm(tid) {
                Ok(thread) => self.threads.push(thread),
                Err(_) => self.uncovered += 1,
            }
        }
    }

    pub(super) fn uncovered(&self) -> u32 {
        self.uncovered
    }

    pub(super) fn lost(&self) -> u64 {
        self.lost
    }

    /// Block until a ring passes its watermark, `extra` is readable or `timeout_ms` passes.
    pub(super) fn wait(&self, extra: RawFd, timeout_ms: i32) -> bool {
        let mut fds = [
            PollFd {
                fd: WAKE_FD.load(Relaxed),
                events: POLLIN,
                revents: 0,
            },
            PollFd {
                fd: extra,
                events: POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: valid two-element pollfd array.
        let ready = unsafe { poll(fds.as_mut_ptr(), 2, timeout_ms) };

        ready > 0 && fds[0].revents != 0
    }

    pub(super) fn drain(&mut self, out: &mut Vec<CpuSample>) {
        let mut counter = 0u64;

        // SAFETY: consume the wakeup counter into an 8-byte local.
        unsafe { read(WAKE_FD.load(Relaxed), ptr::from_mut(&mut counter).cast(), 8) };

        for thread in &self.threads {
            let slot = Self::slot(thread.slot);
            let head = slot.head.load(Acquire);
            let mut tail = slot.tail.load(Relaxed);

            while tail != head {
                // SAFETY: published by `head` (Acquire); not rewritten until `tail` advances.
                let entry = unsafe { &*slot.samples[tail as usize % RING].get() };
                out.push(CpuSample {
                    time_ns: entry.time_ns,
                    tid: thread.tid,
                    frames: entry.frames[..(entry.len as usize).min(DEPTH)].to_vec(),
                    kernel: false,
                });
                tail = tail.wrapping_add(1);
            }

            slot.tail.store(tail, Release);
            self.lost += slot.lost.swap(0, Relaxed);
        }

        self.threads.retain(|thread| {
            if thread.retiring {
                release_slot(Self::slot(thread.slot));
            }

            !thread.retiring
        });
    }
}

fn release_slot(slot: &Slot) {
    slot.state.store(RETIRING, Release);

    while slot.in_handler.load(Acquire) != 0 {
        std::hint::spin_loop();
    }

    slot.state.store(FREE, Release);
}

impl Drop for TimerSampler {
    fn drop(&mut self) {
        for thread in &self.threads {
            if !thread.retiring {
                // SAFETY: deleting our own timer.
                unsafe { timer_delete(thread.timer) };
            }

            release_slot(Self::slot(thread.slot));
        }

        ACTIVE.store(false, Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use stilra_sys::scheduling::thread_cpu_ns;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    /// Burn `ms` of this thread's CPU time, however long a busy machine takes to grant it.
    fn spin(ms: u64) {
        let start = stilra_sys::scheduling::thread_cpu_ns();
        let mut x = 1u64;

        while stilra_sys::scheduling::thread_cpu_ns() - start < ms * 1_000_000 {
            x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
        }
    }

    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
        fn timer_gettime(timer: usize, current: *mut [i64; 4]) -> i32;
    }

    #[test]
    fn rejects_invalid_frequency_and_concurrent_open() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            TimerSampler::open(0).err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
        assert_eq!(
            TimerSampler::open(MAX_HZ + 1).err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );

        let first = TimerSampler::open(199).unwrap();
        assert_eq!(
            TimerSampler::open(199).err().map(|e| e.kind()),
            Some(io::ErrorKind::ResourceBusy)
        );
        drop(first);
        assert!(TimerSampler::open(199).is_ok());
    }

    #[test]
    fn stray_process_signal_is_ignored() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _sampler = TimerSampler::open(199).unwrap();
        // SAFETY: signalling ourselves with a signal whose action is our handler.
        assert_eq!(unsafe { kill(std::process::id() as i32, SAMPLE_SIGNAL) }, 0);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    #[test]
    fn samples_cpu_burn_and_stays_silent_when_idle() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut sampler = TimerSampler::open(199).unwrap();
        let mut out = Vec::new();
        std::thread::sleep(std::time::Duration::from_millis(300));
        sampler.drain(&mut out);
        assert!(out.len() <= 1, "idle produced {} samples", out.len());

        // Beside other load the kernel's tick may see this thread rarely, so the burst lasts until
        // its samples arrived. A sampler that takes none fails after 10 s of CPU time.
        let start = thread_cpu_ns();

        while out.len() < 40 && thread_cpu_ns() - start < 10_000_000_000 {
            spin(50);
            sampler.drain(&mut out);
        }

        assert!(out.len() >= 40, "burst produced {} samples", out.len());
        assert!(out.iter().all(|s| !s.frames.is_empty() && s.time_ns > 0));
    }

    #[test]
    fn every_timer_fires_at_the_requested_frequency() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sampler = TimerSampler::open(199).unwrap();

        for thread in &sampler.threads {
            let mut armed = [0; 4];
            // SAFETY: the sampler's own timer and writable storage for its itimerspec.
            assert_eq!(unsafe { timer_gettime(thread.timer, &mut armed) }, 0);
            assert_eq!(armed[..2], [0, 1_000_000_000 / 199]);
        }
    }
}
