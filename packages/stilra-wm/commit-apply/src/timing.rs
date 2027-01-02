//! Commits that wait for a frame (`wp_fifo_v1`) or a time (`wp_commit_timing_v1`).

use crate::CommitHooks;
use crate::drain::DrainStateOps as _;
use stilra_sys::time::monotonic_ns;
use wm_commit_dmabuf::commit::{DmabufCommitStateOps as _, TimedQueue};
use wm_state::State;

/// `State` operations of this module.
pub trait TimingStateOps {
    fn timing_wake(&mut self) -> std::io::Result<()>;

    fn schedule_commits<H: CommitHooks>(&mut self) -> std::io::Result<()>;
}

impl TimingStateOps for State {
    fn timing_wake(&mut self) -> std::io::Result<()> {
        if !self.sync.scheduler.expired()? {
            return Ok(());
        }

        Ok(())
    }

    fn schedule_commits<H: CommitHooks>(&mut self) -> std::io::Result<()> {
        let _schedule = stilra_trace::profile::span!("commit-schedule");

        if !self.sync.scheduler.queued {
            return Ok(());
        }

        let TimedQueue {
            mut queued,
            mut deadline,
            mut ready,
        } = self.timed_queue_state();

        if ready {
            self.ready_dma::<H>();
            TimedQueue {
                queued,
                deadline,
                ready,
            } = self.timed_queue_state();

            if ready {
                deadline = Some(monotonic_ns());
            }
        }

        self.sync.scheduler.queued = queued;

        self.sync.scheduler.arm(&self.sync.poll, deadline)
    }
}
