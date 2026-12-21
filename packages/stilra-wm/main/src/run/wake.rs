//! Wakeups that only `State` handles: shared by the product loop and the in-process
//! test fixture, so both serve these tokens the same way.

use crate::state::overdue;
use crate::{State, capture, diagnostics, gpu, handlers, input, render, session};
use stilra_sys::event::Poll;

/// Whether [`serve`] handles `token`.
pub(crate) fn owned(token: u64) -> bool {
    matches!(
        token,
        handlers::linux_dmabuf::fence::TOKEN
            | handlers::commit_timing::TOKEN
            | diagnostics::MAP_TIMEOUT
            | capture::TOKEN
            | capture::IDLE_PAGES..=handlers::shm_warm::TOKEN
            | gpu::COMPLETE..=gpu::STAGING_IDLE
            | render::animation::indicator::TOKEN
            | gpu::SHM_HOLD
            | gpu::HIDDEN_SNAPSHOT
            | overdue::TOKEN
            | 10
            | handlers::system_bell::TOKEN
            | render::night_light::TOKEN
            | session::idle::TOKEN
            | session::idle::SUPPLY_TOKEN
            | session::idle::SUSPEND_TOKEN
            | input::pointer::MOTION
            | input::pointer::FOCUS_DWELL
    )
}

/// Serves a wakeup for which [`owned`] holds.
pub(crate) fn serve(
    state: &mut State,
    token: u64,
    poll: &Poll,
    refresh: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    match token {
        handlers::linux_dmabuf::fence::TOKEN => state.ready_dma(),
        handlers::commit_timing::TOKEN => state.timing_wake()?,
        diagnostics::MAP_TIMEOUT => state.map_timeout()?,
        capture::TOKEN => state.capture_fence_ready(),
        token @ capture::IDLE_PAGES..=handlers::shm_warm::TOKEN => state.idle_pages(token)?,
        token @ gpu::COMPLETE..=gpu::STAGING_IDLE => state.gpu_wake(token, poll, refresh)?,
        render::animation::indicator::TOKEN => state.expire_indicator(),
        gpu::SHM_HOLD => state.expire_shm_holds(),
        gpu::HIDDEN_SNAPSHOT => state.collect_hidden_snapshot(),
        overdue::TOKEN => state.overdue_timer_fired()?,
        token @ (10 | handlers::system_bell::TOKEN) => state.expire_overlay(token)?,
        render::night_light::TOKEN => state.night_fired()?,
        session::idle::SUPPLY_TOKEN => state.idle_supply_changed(),
        session::idle::TOKEN => state.idle_timer_fired()?,
        session::idle::SUSPEND_TOKEN => state.suspend_ready(),
        input::pointer::MOTION => state.motion_timer_fired(),
        input::pointer::FOCUS_DWELL => state.hover_focus_timer_fired(),
        token => unreachable!("token {token} is not a State wakeup"),
    }

    Ok(())
}

#[cfg(feature = "unit-tests")]
mod tests;
