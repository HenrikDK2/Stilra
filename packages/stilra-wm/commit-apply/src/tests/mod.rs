//! Commit tests that drive a whole `State`, with no window manager above it.
use crate::CommitHooks;
use wm_state::State;

struct NoHooks;

impl CommitHooks for NoHooks {
    fn unmap_surface(_: &mut State, _: usize) -> bool {
        false
    }
    fn arrange_after_hint(_: &mut State) {}
    fn arrange_after_commit(_: &mut State, _: Option<bool>) {}
    fn layer_pointer_mapped(_: &mut State, _: bool) {}
}

trait ApplyStateOps {
    fn apply_commit(&mut self, index: usize);
}

impl ApplyStateOps for State {
    fn apply_commit(&mut self, index: usize) {
        crate::apply::apply_commit::<NoHooks>(self, index);
    }
}

mod corner_key;
mod fast_digest;
mod scaled;
mod shm_burst;
mod shm_downscale;
mod shm_recovery;
mod shm_restore;
mod shm_restore_cap;
mod shm_warm;
