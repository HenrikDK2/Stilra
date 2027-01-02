//! Lives in `wm_commit_apply::timing`; this supplies the window manager's hooks.

use crate::commit::apply::Hooks;
use crate::state::State;

pub(crate) use wm_commit_model::timing::TOKEN;

/// `State` operations of this module.
pub(crate) trait TimingStateOps {
    fn timing_wake(&mut self) -> std::io::Result<()>;

    fn schedule_commits(&mut self) -> std::io::Result<()>;
}

impl TimingStateOps for State {
    #[inline]
    fn timing_wake(&mut self) -> std::io::Result<()> {
        wm_commit_apply::timing::TimingStateOps::timing_wake(self)
    }

    #[inline]
    fn schedule_commits(&mut self) -> std::io::Result<()> {
        wm_commit_apply::timing::TimingStateOps::schedule_commits::<Hooks>(self)
    }
}
