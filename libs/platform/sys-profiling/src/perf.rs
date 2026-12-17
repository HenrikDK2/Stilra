//! In-process CPU-time sampler over `perf_event_open(2)`.
//!
//! One software `task-clock` event per thread, each with its own small mmap ring (the kernel
//! cannot share a ring between per-task events, and refuses `mmap` on inherited ones). The
//! kernel walks frame pointers, so no unwinder and no signal handler run in this process.
//! Samples fire only while a thread burns CPU: an idle process produces none. The rings are
//! drained by a thread blocked in [`CpuSampler::wait`], woken by the kernel at a watermark.
mod event;
mod timer;

use event::PerfSampler;
use std::{io, os::fd::RawFd};

/// One CPU sample: where a thread was while burning CPU.
#[derive(Clone, Debug, Default)]
pub struct CpuSample {
    /// `CLOCK_MONOTONIC` ns, the same clock as [`stilra_sys::time::monotonic_ns`].
    pub time_ns: u64,
    pub tid: u32,
    /// Innermost user address first; frame-pointer walk of the sampled thread.
    pub frames: Vec<u64>,
    /// The sample hit while the thread ran kernel code (frames are its user call path).
    pub kernel: bool,
}

/// Which backend produces the samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SamplerMode {
    /// `perf_event_open` task-clock events; the kernel walks the stacks.
    Perf,
    /// Per-thread CPU-time timers and an in-process signal handler walking frame pointers.
    Timer,
}

impl SamplerMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Perf => "perf",
            Self::Timer => "timer",
        }
    }
}

enum Backend {
    Perf(PerfSampler),
    Timer(timer::TimerSampler),
}

/// In-process CPU sampler for every thread: `perf_event_open`, or per-thread timers when perf
/// is forbidden (`EACCES`/`EPERM`/`ENOSYS`) or `STILRA_PROFILE_SAMPLER=timer` asks for them.
pub struct CpuSampler {
    backend: Backend,
    reason: String,
}

impl CpuSampler {
    /// Sample every thread of this process at about `hz` CPU-time samples per second, with
    /// a perf ring of `2^pages_log2` pages per thread. Call [`CpuSampler::refresh`] to cover
    /// later threads.
    ///
    /// `STILRA_PROFILE_SAMPLER` is `timer` (force the fallback), `perf` (never fall back) or
    /// unset/`auto`. Errors name why neither backend is available.
    pub fn open(hz: u64, pages_log2: u32) -> io::Result<Self> {
        let choice = std::env::var("STILRA_PROFILE_SAMPLER").unwrap_or_default();

        if choice == "timer" {
            return Self::timer(hz, "forced by STILRA_PROFILE_SAMPLER=timer".into());
        }

        match PerfSampler::open(hz, pages_log2) {
            Ok(sampler) => Ok(Self {
                backend: Backend::Perf(sampler),
                reason: "perf_event_open available".into(),
            }),
            Err(error) if choice != "perf" && matches!(error.raw_os_error(), Some(1 | 13 | 38)) => {
                Self::timer(hz, format!("perf_event_open: {error}"))
            }
            Err(error) => Err(io::Error::new(
                error.kind(),
                format!("perf_event_open: {error}"),
            )),
        }
    }

    fn timer(hz: u64, reason: String) -> io::Result<Self> {
        let sampler = timer::TimerSampler::open(hz)
            .map_err(|error| io::Error::new(error.kind(), format!("{reason}; timer: {error}")))?;

        Ok(Self {
            backend: Backend::Timer(sampler),
            reason,
        })
    }

    pub fn mode(&self) -> SamplerMode {
        match self.backend {
            Backend::Perf(_) => SamplerMode::Perf,
            Backend::Timer(_) => SamplerMode::Timer,
        }
    }

    /// Why this backend was chosen.
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Cover threads started since the last call and forget threads that exited.
    pub fn refresh(&mut self) {
        match &mut self.backend {
            Backend::Perf(sampler) => sampler.refresh(),
            Backend::Timer(sampler) => sampler.refresh(),
        }
    }

    /// Whether kernel-mode samples are recorded; the timer backend only sees user stacks.
    pub fn kernel_included(&self) -> bool {
        match &self.backend {
            Backend::Perf(sampler) => sampler.kernel_included(),
            Backend::Timer(_) => false,
        }
    }

    /// Threads without a ring or timer (limit reached or just exited).
    pub fn uncovered(&self) -> u32 {
        match &self.backend {
            Backend::Perf(sampler) => sampler.uncovered(),
            Backend::Timer(sampler) => sampler.uncovered(),
        }
    }

    /// Block until samples pass a watermark, `extra` becomes readable (stop request) or
    /// `timeout_ms` passes (-1 forever). Returns whether samples are waiting.
    pub fn wait(&self, extra: RawFd, timeout_ms: i32) -> bool {
        match &self.backend {
            Backend::Perf(sampler) => sampler.wait(extra, timeout_ms),
            Backend::Timer(sampler) => sampler.wait(extra, timeout_ms),
        }
    }

    /// Samples dropped because a ring was full when they were taken.
    pub fn lost(&self) -> u64 {
        match &self.backend {
            Backend::Perf(sampler) => sampler.lost(),
            Backend::Timer(sampler) => sampler.lost(),
        }
    }

    /// Move every complete record out of every ring.
    pub fn drain(&mut self, out: &mut Vec<CpuSample>) {
        match &mut self.backend {
            Backend::Perf(sampler) => sampler.drain(out),
            Backend::Timer(sampler) => sampler.drain(out),
        }
    }
}
