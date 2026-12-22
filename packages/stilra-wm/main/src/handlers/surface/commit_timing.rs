use crate::handlers::*;
use stilra_sys::{
    event::{Poll, Timer},
    file_limit::exhausted,
    time::monotonic_ns,
};
use wayland_protocols::wp::{
    commit_timing::v1::server::{
        wp_commit_timer_v1 as timer, wp_commit_timing_manager_v1 as timing,
    },
    fifo::v1::server::{wp_fifo_manager_v1 as fifo_manager, wp_fifo_v1 as fifo},
};

use wl_surface::WlSurface;

pub(crate) const TOKEN: u64 = 15;
const SECOND: u64 = 1_000_000_000;

#[derive(Default)]
pub(crate) struct SurfaceTiming {
    fifo: Option<fifo::WpFifoV1>,
    timer: Option<timer::WpCommitTimerV1>,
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

pub(in crate::handlers) fn register(display: &DisplayHandle) {
    display.create_global::<State, fifo_manager::WpFifoManagerV1, _>(1, ());
    display.create_global::<State, timing::WpCommitTimingManagerV1, _>(1, ());
}

global!(fifo_manager::WpFifoManagerV1);
global!(timing::WpCommitTimingManagerV1);

requests!(
    fifo_manager::WpFifoManagerV1,
    (),
    |state, object, message, _data, init| {
        if let fifo_manager::Request::GetFifo { id, surface } = message {
            let fifo = init.init(id, surface.clone());
            let Some(target) = state.surface_mut(&surface) else {
                return;
            };

            if target
                .frames
                .timing
                .fifo
                .as_ref()
                .is_some_and(Resource::is_alive)
            {
                object.post_error(
                    fifo_manager::Error::AlreadyExists,
                    "surface already has a FIFO",
                );
            } else {
                target.frames.timing.fifo = Some(fifo);
            }
        }
    }
);

requests!(
    timing::WpCommitTimingManagerV1,
    (),
    |state, object, message, _data, init| {
        if let timing::Request::GetTimer { id, surface } = message {
            let timer = init.init(id, surface.clone());
            let Some(target) = state.surface_mut(&surface) else {
                return;
            };

            if target
                .frames
                .timing
                .timer
                .as_ref()
                .is_some_and(Resource::is_alive)
            {
                object.post_error(
                    timing::Error::CommitTimerExists,
                    "surface already has a timer",
                );
            } else {
                target.frames.timing.timer = Some(timer);
            }
        }
    }
);

requests!(
    fifo::WpFifoV1,
    WlSurface,
    |state, object, message, surface, _init| {
        if matches!(message, fifo::Request::Destroy) {
            return;
        }

        let Some(target) = state.surface_mut(surface).filter(|_| surface.is_alive()) else {
            object.post_error(fifo::Error::SurfaceDestroyed, "surface destroyed");
            return;
        };

        match message {
            fifo::Request::SetBarrier => target.frames.timing.pending.set = true,
            fifo::Request::WaitBarrier => target.frames.timing.pending.wait = true,
            _ => {}
        }
    }
);

requests!(
    timer::WpCommitTimerV1,
    WlSurface,
    |state, object, message, surface, _init| {
        if let timer::Request::SetTimestamp {
            tv_sec_hi,
            tv_sec_lo,
            tv_nsec,
        } = message
        {
            let Some(target) = state.surface_mut(surface).filter(|_| surface.is_alive()) else {
                object.post_error(timer::Error::SurfaceDestroyed, "surface destroyed");
                return;
            };

            let pending = &mut target.frames.timing.pending;
            let seconds = (u64::from(tv_sec_hi) << 32) | u64::from(tv_sec_lo);

            if u64::from(tv_nsec) >= SECOND {
                object.post_error(timer::Error::InvalidTimestamp, "invalid nanoseconds");
            } else if pending.at.is_some() {
                object.post_error(
                    timer::Error::TimestampExists,
                    "commit already has a timestamp",
                );
            } else {
                pending.at = Some(
                    seconds
                        .saturating_mul(SECOND)
                        .saturating_add(u64::from(tv_nsec))
                        .min(i64::MAX as u64),
                );
            }
        }
    }
);
