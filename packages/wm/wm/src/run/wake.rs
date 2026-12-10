//! Wakeups that only `State` handles: shared by the product loop and the in-process
//! test fixture, so both serve these tokens the same way.

use crate::{State, capture, diagnostics, effects, gpu, handlers, render, session};
use stilra_sys::event::Poll;

/// Whether [`state`] serves `token`.
pub(crate) fn owned(token: u64) -> bool {
    matches!(
        token,
        handlers::linux_dmabuf::fence::TOKEN
            | handlers::commit_timing::TOKEN
            | diagnostics::MAP_TIMEOUT
            | capture::TOKEN
            | capture::IDLE_PAGES..=handlers::shm_warm::TOKEN
            | effects::PREWARM_TOKEN
            | gpu::COMPLETE..=gpu::STAGING_IDLE
            | render::animation::indicator::TOKEN
            | gpu::SHM_HOLD
            | 10
            | handlers::system_bell::TOKEN
            | render::night_light::TOKEN
            | session::idle::TOKEN
            | session::idle::SUSPEND_TOKEN
    )
}

/// Serves a wakeup for which [`owned`] holds.
pub(crate) fn state(
    s: &mut State,
    token: u64,
    poll: &Poll,
    refresh: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    match token {
        handlers::linux_dmabuf::fence::TOKEN => s.ready_dma(),
        handlers::commit_timing::TOKEN => s.timing_wake()?,
        diagnostics::MAP_TIMEOUT => s.map_timeout()?,
        capture::TOKEN => s.capture_fence_ready(),
        token @ capture::IDLE_PAGES..=handlers::shm_warm::TOKEN => s.idle_pages(token)?,
        effects::PREWARM_TOKEN => s.backdrop.prewarm_ready(&mut s.dirty),
        token @ gpu::COMPLETE..=gpu::STAGING_IDLE => s.gpu_wake(token, poll, refresh)?,
        render::animation::indicator::TOKEN => s.expire_indicator(),
        gpu::SHM_HOLD => s.expire_shm_holds(),
        token @ (10 | handlers::system_bell::TOKEN) => s.expire_overlay(token)?,
        render::night_light::TOKEN => s.night_fired()?,
        session::idle::TOKEN => s.idle_timer_fired()?,
        session::idle::SUSPEND_TOKEN => s.suspend_ready(),
        token => unreachable!("token {token} is not a State wakeup"),
    }

    Ok(())
}
