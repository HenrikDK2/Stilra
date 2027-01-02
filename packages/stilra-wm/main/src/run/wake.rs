//! Wakeups that only `State` handles: shared by the product loop and the in-process
//! test fixture, so both serve these tokens the same way.

use crate::State;
use crate::capture;
use crate::capture::FlushCaptures as _;
use crate::capture::IdlePagesReady as _;
use crate::commit;
use crate::commit::drain::DrainStateOps as _;
use crate::commit::shm_warm::ShmWarmStateOps as _;
use crate::commit::timing::TimingStateOps as _;
use crate::diagnostics;
use crate::diagnostics::mapping::MappingState as _;
use crate::gpu;
use crate::handlers;
use crate::handlers::session::system_bell::expire_overlay;
use crate::input;
use crate::input::pointer::coalesce::CoalesceState as _;
use crate::input::pointer::follow::PointerFollowState as _;
use crate::profile;
use crate::render;
use crate::render::frame_callbacks::overdue;
use crate::render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use crate::render::gpu::frame_loop::GpuLostState;
use crate::render::gpu::retention::snapshot::RetentionSnapshotStateOps as _;
use crate::render::gpu::shm_holds::GpuShmHoldsState;
use crate::render::gpu::staging::GpuStagingState;
use crate::render::night_light::night_fired;
use crate::session;
use crate::session::idle::logind::IdleLogindState as _;
use crate::window_management::indicator::IndicatorArrangeState as _;
use stilra_sys::event::Poll;
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_idle::supply::IdleSupplyState as _;

/// Whether [`serve`] handles `token`.
pub(crate) fn owned(token: u64) -> bool {
    matches!(
        token,
        commit::dmabuf::fence::TOKEN
            | commit::timing::TOKEN
            | diagnostics::MAP_TIMEOUT
            | profile::issue::TOKEN
            | capture::TOKEN
            | capture::IDLE_PAGES..=commit::shm_warm::TOKEN
            | gpu::COMPLETE..=gpu::STAGING_IDLE
            | render::animation::indicator::TOKEN
            | wm_gpu_model::holds::TOKEN
            | gpu::HIDDEN_SNAPSHOT
            | overdue::TOKEN
            | 10
            | handlers::session::system_bell::TOKEN
            | render::night_light::TOKEN
            | session::idle::TOKEN
            | session::idle::SUPPLY_TOKEN
            | session::idle::SUSPEND_TOKEN
            | input::pointer::coalesce::TOKEN
            | input::pointer::follow::FOCUS_DWELL_TOKEN
    )
}

/// Serves a wakeup for which [`owned`] holds. Returns `true` when the wakeup
/// was pure internal maintenance that emitted no Wayland client events.
pub(crate) fn serve(
    state: &mut State,
    token: u64,
    poll: &Poll,
    refresh: u32,
) -> Result<bool, Box<dyn std::error::Error>> {
    let mut maintenance_quiet = false;

    match token {
        commit::dmabuf::fence::TOKEN => state.ready_dma(),
        commit::timing::TOKEN => state.timing_wake()?,
        diagnostics::MAP_TIMEOUT => state.map_timeout()?,
        profile::issue::TOKEN => profile::issue::finish(state),
        capture::TOKEN => state.capture_fence_ready(),
        capture::IDLE_PAGES => {
            state.capture_idle_pages_ready()?;
            maintenance_quiet = false;
        }
        commit::shm_warm::TOKEN => {
            state.release_quiet_pools();
            maintenance_quiet = true;
        }
        gpu::STAGING_IDLE => {
            maintenance_quiet = !state.gpu_staging_idle(poll);
        }
        token @ gpu::COMPLETE..=gpu::CAPTURE => state.gpu_wake(token, poll, refresh)?,
        render::animation::indicator::TOKEN => state.expire_indicator(),
        wm_gpu_model::holds::TOKEN => {
            maintenance_quiet = !state.expire_shm_holds();
        }
        gpu::HIDDEN_SNAPSHOT => state.collect_hidden_snapshot(),
        overdue::TOKEN => {
            maintenance_quiet = !state.overdue_timer_fired()?;
        }
        token @ (10 | handlers::session::system_bell::TOKEN) => expire_overlay(state, token)?,
        render::night_light::TOKEN => night_fired(state)?,
        session::idle::SUPPLY_TOKEN => state.idle_supply_changed(),
        session::idle::TOKEN => state.idle_timer_fired()?,
        session::idle::SUSPEND_TOKEN => state.suspend_ready(),
        input::pointer::coalesce::TOKEN => state.motion_timer_fired(),
        input::pointer::follow::FOCUS_DWELL_TOKEN => state.hover_focus_timer_fired(),
        token => unreachable!("token {token} is not a State wakeup"),
    }

    Ok(maintenance_quiet)
}

#[cfg(feature = "unit-tests")]
mod tests;
