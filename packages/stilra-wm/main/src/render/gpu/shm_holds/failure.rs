//! What a failed import of a client buffer leads to, and the report of it.
use stilra_sys_dmabuf::shm_dmabuf::ineligible_step;
use stilra_sys_dmabuf::shm_route::{Cause, Counters, Latches, Step, latch, transient};

/// What one failed import does to its buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    /// The buffer copies on the CPU for good.
    Refused,
    /// Tried again from `retry_at`, waiting `backoff` more after the next failure.
    Retry { retry_at: u64, backoff: u64 },
    /// The device failed, not the buffer: the device latch decides, the buffer stays seen.
    Device,
}

/// The verdict on `cause`. Without `retry` every failure refuses the buffer for good. With it,
/// a failure of a device-wide step (a capability probe) is the device latch's, a transient
/// errno of any other step waits, per buffer, never longer than the cap (`backoff` is the wait it had), and the rest refuses.
pub(super) fn judge(retry: bool, cause: Cause, backoff: Option<u64>, now: u64) -> Verdict {
    if !retry {
        return Verdict::Refused;
    }

    if cause.step.device_wide() {
        return Verdict::Device;
    }

    if transient(cause.errno) {
        let backoff = backoff.map_or(latch::RETRY_NS, latch::next_backoff);

        return Verdict::Retry {
            retry_at: now.saturating_add(backoff),
            backoff,
        };
    }

    Verdict::Refused
}

/// Device latches and failure counts of one renderer.
#[derive(Default)]
pub(super) struct Failures {
    latches: Latches,
    counters: Counters,
}

impl Failures {
    /// The device-wide failure still in force, when retries are on.
    pub(super) fn blocked(&self, retry: bool, now: u64) -> Option<Cause> {
        retry.then(|| self.latches.blocked(now)).flatten()
    }

    /// Records a failed import of a `width`x`height` buffer pinning `len` bytes. The
    /// first of each (step, errno) class is logged, with sizes only.
    pub(super) fn failed(&mut self, retry: bool, cause: Cause, size: (u32, u32, u64), now: u64) {
        if retry && cause.step.device_wide() {
            self.latches.failed(cause, now);
        }

        if self.counters.record(cause) {
            stilra_log::info!(
                "shm",
                "shm import failed: step {} errno {} ({}x{}, {} bytes): copies on the CPU",
                cause.step.name(),
                cause.errno,
                size.0,
                size.1,
                size.2
            );
        }
    }

    /// An import went through every step.
    pub(super) fn succeeded(&mut self, retry: bool) {
        if retry {
            self.latches.succeeded();
        }
    }
}

/// The cause of a failure of `wrap_image`: its tagged steps, else the udmabuf ioctl
/// when it set an errno, else the check that refused the pool outright.
pub(super) fn wrap_cause(error: &std::io::Error) -> Cause {
    let step = if error.raw_os_error().is_some() {
        Step::UdmabufCreate
    } else {
        ineligible_step(error).unwrap_or(Step::Populated)
    };

    Cause::of(error, step)
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::os::fd::AsFd;

    fn cause(step: Step, errno: i32) -> Cause {
        Cause::new(step, errno)
    }

    #[stilra_unit::test]
    fn without_the_switch_every_failure_refuses() {
        for cause in [cause(Step::Allocate, 12), cause(Step::Cachestat, 11)] {
            assert_eq!(judge(false, cause, None, 0), Verdict::Refused);
        }
    }

    #[stilra_unit::test]
    fn transient_buffer_failures_retry_with_doubling_waits() {
        let busy = cause(Step::UdmabufCreate, 16);

        assert_eq!(
            judge(true, busy, None, 100),
            Verdict::Retry {
                retry_at: 100 + latch::RETRY_NS,
                backoff: latch::RETRY_NS
            }
        );
        assert_eq!(
            judge(true, busy, Some(latch::RETRY_NS), 0),
            Verdict::Retry {
                retry_at: 2 * latch::RETRY_NS,
                backoff: 2 * latch::RETRY_NS
            }
        );
        assert_eq!(
            judge(true, cause(Step::Reopen, 13), None, 0),
            Verdict::Refused
        );
        assert_eq!(
            judge(true, cause(Step::UdmabufCreate, 22), None, 0),
            Verdict::Refused
        );
    }

    #[stilra_unit::test]
    fn device_failures_belong_to_the_latch() {
        let mut failures = Failures::default();
        let denied = cause(Step::VkCaps, 22);

        assert_eq!(judge(true, denied, None, 0), Verdict::Device);
        assert_eq!(failures.blocked(true, 0), None);
        failures.failed(true, denied, (800, 600, 1 << 21), 0);
        assert_eq!(failures.blocked(true, 1 << 40), Some(denied));
        assert_eq!(
            failures.blocked(false, 1 << 40),
            None,
            "switch off: no latch"
        );

        let mut off = Failures::default();
        off.failed(false, denied, (800, 600, 1 << 21), 0);
        assert_eq!(off.blocked(true, 0), None);
    }

    #[stilra_unit::test]
    fn one_clients_buffer_failures_never_block_another_client() {
        let mut failures = Failures::default();

        for step in [
            Step::ImageCreate,
            Step::FdProps,
            Step::MemoryType,
            Step::Allocate,
            Step::Bind,
        ] {
            for errno in [22_i32, 5, 12] {
                let failed = cause(step, errno);

                failures.failed(true, failed, (8000, 8000, 1 << 28), 0);
                assert_eq!(failures.blocked(true, 0), None, "{step:?} errno {errno}");
                assert_eq!(failures.blocked(true, 1 << 40), None);

                match judge(true, failed, None, 0) {
                    Verdict::Refused => assert!(!transient(errno as u16)),
                    Verdict::Retry { retry_at, backoff } => {
                        assert!(transient(errno as u16));
                        assert_eq!((retry_at, backoff), (latch::RETRY_NS, latch::RETRY_NS));
                    }
                    Verdict::Device => panic!("{step:?} must not be device-wide"),
                }
            }
        }
    }

    #[stilra_unit::test]
    fn a_buffers_backoff_stays_under_the_cap() {
        let nomem = cause(Step::Allocate, 12);
        let mut backoff = None;

        for _ in 0..40 {
            let Verdict::Retry { backoff: next, .. } = judge(true, nomem, backoff, 0) else {
                panic!("ENOMEM retries");
            };

            assert!(next <= latch::RETRY_MAX_NS);
            backoff = Some(next);
        }

        assert_eq!(backoff, Some(latch::RETRY_MAX_NS));
    }

    #[stilra_unit::test]
    fn wrap_errors_name_their_step() {
        let ioctl = std::io::Error::from_raw_os_error(22);
        assert_eq!(wrap_cause(&ioctl), cause(Step::UdmabufCreate, 22));

        let unsealed = stilra_sys::memory::anonymous_file().unwrap();
        let device = std::fs::File::open("/dev/null").unwrap();

        for (pool, step) in [(&unsealed, Step::ShrinkSeal), (&device, Step::PoolKind)] {
            let refused = stilra_sys_dmabuf::shm_dmabuf::check_pool(pool.as_fd()).unwrap_err();
            assert_eq!(wrap_cause(&refused), cause(step, 0));
            // A name of its own must not change what the failure leads to.
            assert_eq!(judge(true, cause(step, 0), None, 0), Verdict::Refused);
        }
    }
}
