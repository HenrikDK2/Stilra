use super::{Clock, Timer, Wake, monotonic_ns};
use std::io;
use wm_backend_kms::frame_trace;

const STALL_NS: u64 = 20_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Delay {
    Client,
    Compose,
    Gpu,
    Busy,
    Scheduling,
    Timer,
    TestOnly,
}

impl Delay {
    pub(super) fn from_env() -> Option<Self> {
        match stilra_sys::test_string!("WM_TEST_FRAME_PROFILE_DELAY").as_deref() {
            Some("client") => Some(Self::Client),
            Some("compose") => Some(Self::Compose),
            Some("gpu") => Some(Self::Gpu),
            Some("busy") => Some(Self::Busy),
            Some("scheduling") => Some(Self::Scheduling),
            Some("timer") => Some(Self::Timer),
            Some("test-only") => Some(Self::TestOnly),
            _ => None,
        }
    }
}

impl Clock {
    pub(super) fn repaint_timer_at(&self, deadline: u64) -> u64 {
        if self.profile_test == Some(Delay::Timer) {
            deadline.saturating_add(STALL_NS)
        } else {
            deadline
        }
    }

    pub(super) fn repaint_deadline(&self, now: u64) -> Option<u64> {
        if self.profile_test == Some(Delay::Scheduling) {
            // Leave time for an ordinary Vulkan render while the CPU hogs fill the run queue.
            self.timing.deadline_with_lead(now, 3_000_000)
        } else {
            self.timing.deadline(now)
        }
    }

    pub(super) fn profile_target(&self) -> u64 {
        if self.profile_test == Some(Delay::Client) {
            // This fixture commits once per callback, so each commit targets the next vblank.
            self.timing.after_anchor().unwrap_or(0)
        } else {
            self.timing.predicted()
        }
    }

    pub(super) fn commit_flip(
        &mut self,
        sequence: u64,
        timer: &Timer,
        flip: bool,
    ) -> io::Result<()> {
        let now = monotonic_ns();

        if !flip {
            return self.arm_flip(timer, false, now);
        }

        match self.profile_test {
            Some(Delay::Gpu) => {
                timer.set_at(now + STALL_NS)?;
                self.wake = Some(Wake::TestGpu(sequence));
                Ok(())
            }
            Some(Delay::Busy) => {
                let refused = frame_trace::atomic(sequence, false, || {
                    Err(io::Error::from_raw_os_error(frame_trace::EBUSY))
                });
                debug_assert!(refused.is_err());
                frame_trace::atomic(sequence, false, || {
                    self.arm_flip(timer, true, now + STALL_NS)
                })
            }
            Some(Delay::TestOnly) => {
                let refused = frame_trace::atomic(sequence, true, || {
                    Err(io::Error::from(io::ErrorKind::InvalidInput))
                });
                debug_assert!(refused.is_err());
                // This fixture is testing the classifier with a known synthetic plane.
                stilra_trace::profile::instant!("kms-test-refused-plane", [sequence, 1, 0, 0]);
                frame_trace::atomic(sequence, false, || self.arm_flip(timer, true, now))
            }
            _ => frame_trace::atomic(sequence, false, || self.arm_flip(timer, true, now)),
        }
    }

    pub(super) fn test_gpu_ready(&mut self, sequence: u64, timer: &Timer) -> io::Result<()> {
        if self.sim_ready(sequence, timer)? {
            // The simulated render fence signalled: the same evidence a real frame emits.
            return Ok(());
        }

        stilra_trace::profile::instant!("frame-test-gpu-done", [sequence, 0, 0, 0]);

        frame_trace::atomic(sequence, false, || {
            self.arm_flip(timer, true, monotonic_ns())
        })
    }
}
