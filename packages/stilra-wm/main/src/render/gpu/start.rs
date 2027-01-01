//! The first frame, and keeping the renderer when watching it fails.

use super::frame_loop::GpuModState as _;
use crate::state::State;
use std::io::Result;
use stilra_sys::event::Poll;

pub(crate) fn watch_or_restore<T>(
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
        .prepare(crate::commit::dmabuf::sampled::device(&state.render.gpu));
    state.headless_compose(poll)
}
