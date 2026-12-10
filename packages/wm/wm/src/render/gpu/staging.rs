use super::{COMPLETE, State};
use std::io::{ErrorKind, Result};
use stilra_sys::event::{Poll, Timer};
use stilra_sys::time::monotonic_ns;
use stilra_sys_vulkan::vk::Canvas;

pub(crate) const STAGING_IDLE: u64 = COMPLETE + 3;
const RETAIN_NS: u64 = 100_000_000;

/// When to arm the trim timer. Pure bookkeeping so the wake count is testable.
#[derive(Default)]
struct Plan {
    /// Last submit + `RETAIN_NS`; 0 when nothing waits for a trim.
    deadline: u64,
    /// The timer holds a deadline.
    armed: bool,
}

impl Plan {
    fn submitted(&mut self, now: u64) {
        self.deadline = now + RETAIN_NS;
    }

    /// A frame completed. Arms only when no frame follows: while frames flow the deadline just
    /// moves, so the timer never wakes the loop.
    fn completed(&mut self, frame_follows: bool) -> Option<u64> {
        if self.deadline == 0 || self.armed || frame_follows {
            return None;
        }

        self.armed = true;

        Some(self.deadline)
    }

    /// The timer fired: re-arm for a moved deadline, else trim.
    fn fired(&mut self, now: u64) -> Option<u64> {
        if now < self.deadline {
            return Some(self.deadline);
        }

        self.armed = false;

        None
    }

    fn trimmed(&mut self) {
        self.deadline = 0;
    }
}

/// Keep large staging allocations through a burst without waking the loop per frame.
#[derive(Default)]
pub(super) struct StagingIdle {
    timer: Option<Timer>,
    plan: Plan,
}

impl StagingIdle {
    pub(super) fn submitted(&mut self) {
        self.plan.submitted(monotonic_ns());
    }

    pub(super) fn completed(&mut self, poll: &Poll, frame_follows: bool) -> Result<()> {
        let Some(deadline) = self.plan.completed(frame_follows) else {
            return Ok(());
        };

        let timer = match &self.timer {
            Some(timer) => timer,
            None => self.timer.insert(Timer::registered(poll, STAGING_IDLE)?),
        };

        timer.set_at(deadline)
    }

    fn expire(&mut self, canvas: &mut Canvas) -> Result<()> {
        let Some(timer) = &mut self.timer else {
            return Ok(());
        };

        match timer.consume() {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error),
        }

        if let Some(deadline) = self.plan.fired(monotonic_ns()) {
            return timer.set_at(deadline);
        }

        // The queue is busy, or a commit spare waits out its retention: come back then.
        if let Some(wait) = canvas.trim_idle_uploads(RETAIN_NS)? {
            self.plan.armed = true;

            return timer.set(wait.max(1));
        }

        self.plan.trimmed();

        Ok(())
    }
}

impl State {
    pub(super) fn gpu_staging_idle(&mut self, poll: &Poll) {
        if let Some(gpu) = &mut self.render.gpu
            && let Err(error) = gpu.staging.expire(&mut gpu.canvas)
            && let Some(gpu) = self.render.gpu.take()
        {
            self.gpu_lost(gpu, error, poll);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Timer arms for `frames` frames at 120 Hz; `follows(i)` says damage waits after frame i.
    fn timer_arms(frames: u64, follows: impl Fn(u64) -> bool) -> u64 {
        let mut plan = Plan::default();
        let mut arms = 0;

        for frame in 0..frames {
            plan.submitted(frame * 8_333_333);
            arms += u64::from(plan.completed(follows(frame)).is_some());
        }

        arms
    }

    #[test]
    fn flowing_frames_never_arm_the_timer() {
        assert_eq!(
            timer_arms(120, |frame| frame + 1 < 120),
            1,
            "only the last frame arms"
        );
        assert_eq!(timer_arms(119, |_| true), 0);
    }

    #[test]
    fn last_frame_arms_at_its_retention_deadline() {
        let mut plan = Plan::default();
        plan.submitted(1_000);

        assert_eq!(plan.completed(false), Some(1_000 + RETAIN_NS));
        assert_eq!(plan.completed(false), None, "already armed");
    }

    #[test]
    fn a_frame_after_arming_moves_the_deadline_with_one_wake() {
        let mut plan = Plan::default();
        plan.submitted(0);
        plan.completed(false);
        plan.submitted(RETAIN_NS / 2);

        assert_eq!(plan.fired(RETAIN_NS), Some(RETAIN_NS / 2 + RETAIN_NS));
        assert_eq!(plan.fired(RETAIN_NS * 2), None, "due: trim");
        plan.trimmed();
        assert_eq!(plan.completed(false), None, "nothing left to trim");
    }
}
