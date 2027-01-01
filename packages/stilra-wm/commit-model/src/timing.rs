//! Commits that wait for a frame (`wp_fifo_v1`) or a time (`wp_commit_timing_v1`).

use stilra_sys::{
    event::{Poll, Timer},
    file_limit::exhausted,
    time::monotonic_ns,
};
use wayland_protocols::wp::{
    commit_timing::v1::server::wp_commit_timer_v1::WpCommitTimerV1,
    fifo::v1::server::wp_fifo_v1::WpFifoV1,
};

/// Epoll token of the commit-timing deadline.
pub const TOKEN: u64 = 15;

#[derive(Default)]
pub struct SurfaceTiming {
    pub fifo: Option<WpFifoV1>,
    pub timer: Option<WpCommitTimerV1>,
    pub pending: Constraint,
    pub cached: Constraint,
    pub ready: bool,
    pub submitted: bool,
}

#[derive(Default)]
pub struct Constraint {
    pub set: bool,
    pub wait: bool,
    pub at: Option<u64>,
}

impl Constraint {
    #[inline]
    pub fn deadline(&self, timing: &SurfaceTiming, visible: bool) -> Option<u64> {
        if self.wait && visible && (timing.ready || timing.submitted) {
            return Some(u64::MAX);
        }

        self.at.filter(|at| *at > monotonic_ns())
    }
}

impl SurfaceTiming {
    /// No timing constraint staged or cached for a commit.
    #[inline]
    pub fn idle(&self) -> bool {
        [&self.pending, &self.cached]
            .iter()
            .all(|slot| !slot.set && !slot.wait && slot.at.is_none())
    }

    #[inline]
    pub fn constraint(&self, cached: bool) -> &Constraint {
        if cached { &self.cached } else { &self.pending }
    }

    #[inline]
    pub fn slot(&mut self, cached: bool) -> &mut Constraint {
        if cached {
            &mut self.cached
        } else {
            &mut self.pending
        }
    }
}

#[derive(Default)]
pub struct Scheduler {
    pub queued: bool,
    timer: Option<Timer>,
    armed: Option<u64>,
}

impl Scheduler {
    /// Whether the armed deadline has passed; it is then forgotten.
    #[inline]
    pub fn expired(&mut self) -> std::io::Result<bool> {
        if let Some(timer) = &self.timer
            && !timer.expired()?
        {
            return Ok(false);
        }

        self.armed = None;
        Ok(true)
    }

    #[inline]
    pub fn arm(&mut self, poll: &Poll, deadline: Option<u64>) -> std::io::Result<()> {
        if deadline == self.armed {
            return Ok(());
        }

        if let Some(deadline) = deadline {
            let timer = match &self.timer {
                Some(timer) => timer,
                None => match Timer::registered(poll, TOKEN) {
                    Ok(timer) => self.timer.insert(timer),
                    // Nothing is armed, so the next pass tries again.
                    Err(error) if exhausted(&error) => return Ok(()),
                    Err(error) => return Err(error),
                },
            };

            timer.set_at(deadline)?;
        } else if let Some(timer) = &self.timer {
            timer.set_at(0)?;
        }

        self.armed = deadline;

        Ok(())
    }
}
