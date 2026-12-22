//! Commits that wait for a frame (`wp_fifo_v1`) or a time (`wp_commit_timing_v1`).

use super::State;
use stilra_sys::{
    event::{Poll, Timer},
    file_limit::exhausted,
    time::monotonic_ns,
};
use wayland_protocols::wp::{
    commit_timing::v1::server::wp_commit_timer_v1::WpCommitTimerV1,
    fifo::v1::server::wp_fifo_v1::WpFifoV1,
};

pub(crate) const TOKEN: u64 = 15;

#[derive(Default)]
pub(crate) struct SurfaceTiming {
    pub(crate) fifo: Option<WpFifoV1>,
    pub(crate) timer: Option<WpCommitTimerV1>,
    pub(crate) pending: Constraint,
    pub(crate) cached: Constraint,
    pub(crate) ready: bool,
    pub(crate) submitted: bool,
}

#[derive(Default)]
pub(crate) struct Constraint {
    pub(crate) set: bool,
    pub(crate) wait: bool,
    pub(crate) at: Option<u64>,
}

impl Constraint {
    pub(crate) fn deadline(&self, timing: &SurfaceTiming, visible: bool) -> Option<u64> {
        if self.wait && visible && (timing.ready || timing.submitted) {
            return Some(u64::MAX);
        }

        self.at.filter(|at| *at > monotonic_ns())
    }
}

impl SurfaceTiming {
    /// No timing constraint staged or cached for a commit.
    pub(crate) fn idle(&self) -> bool {
        [&self.pending, &self.cached]
            .iter()
            .all(|slot| !slot.set && !slot.wait && slot.at.is_none())
    }

    pub(crate) fn constraint(&self, cached: bool) -> &Constraint {
        if cached { &self.cached } else { &self.pending }
    }

    pub(crate) fn slot(&mut self, cached: bool) -> &mut Constraint {
        if cached {
            &mut self.cached
        } else {
            &mut self.pending
        }
    }
}

#[derive(Default)]
pub(crate) struct Scheduler {
    pub(crate) queued: bool,
    timer: Option<Timer>,
    armed: Option<u64>,
}

impl Scheduler {
    pub(crate) fn arm(&mut self, poll: &Poll, deadline: Option<u64>) -> std::io::Result<()> {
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

impl State {
    pub(crate) fn timing_wake(&mut self) -> std::io::Result<()> {
        if let Some(timer) = &self.sync.scheduler.timer
            && !timer.expired()?
        {
            return Ok(());
        }

        self.sync.scheduler.armed = None;

        Ok(())
    }

    pub(crate) fn schedule_commits(&mut self) -> std::io::Result<()> {
        let _schedule = stilra_trace::profile::span!("commit-schedule");

        if !self.sync.scheduler.queued {
            return Ok(());
        }

        let (mut queued, mut deadline, mut ready) = self.timed_queue_state();

        if ready {
            self.ready_dma();
            (queued, deadline, ready) = self.timed_queue_state();

            if ready {
                deadline = Some(monotonic_ns());
            }
        }

        self.sync.scheduler.queued = queued;

        self.sync.scheduler.arm(&self.sync.poll, deadline)
    }
}
