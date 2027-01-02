//! The first frame, and keeping the renderer when watching it fails.

use crate::frame_loop::GpuModState as _;
use std::io::Result;
use stilra_sys::event::Poll;
use wm_state::State;

pub fn watch_or_restore<T>(
    slot: &mut Option<T>,
    gpu: T,
    watch: impl FnOnce() -> Result<()>,
) -> Result<T> {
    match watch() {
        Ok(()) => Ok(gpu),
        Err(err) => {
            *slot = Some(gpu);
            Err(err)
        }
    }
}

pub fn initial_frame(state: &mut State, poll: &Poll) -> Result<()> {
    state
        .render
        .copier
        .prepare(wm_commit_intake::sampled::device(&state.render.gpu));
    state.headless_compose(poll)
}
