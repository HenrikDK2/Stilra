//! Wakeups that only `State` handles: shared by the product loop and the in-process
//! test fixture, so both serve these tokens the same way.

use crate::State;
use crate::commit;
use crate::commit::drain::DrainStateOps as _;
use crate::commit::timing::TimingStateOps as _;
use stilra_sys::event::Poll;
use wm_capture_ops::flush::FlushCaptures as _;
use wm_capture_ops::handoff::idle_pages::IdlePagesReady as _;
use wm_color_ops::night_light::night_fired;
use wm_commit_shm::shm_warm::ShmWarmStateOps as _;
use wm_compose::pointer_follow::PointerFollowState as _;
use wm_gpu_frame::frame_loop::GpuLostState;
use wm_gpu_frame::shm_holds::GpuShmHoldsState;
use wm_gpu_frame::staging::GpuStagingState;
use wm_gpu_scene::retention::snapshot::RetentionSnapshotStateOps as _;
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_idle::supply::IdleSupplyState as _;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;
use wm_ops_base::diagnostics::mapping::MappingState as _;
use wm_ops_base::idle::logind::IdleLogindState as _;
use wm_proto_base::handlers::session::system_bell::expire_overlay;
use wm_render::frame_callbacks::overdue;
use wm_render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use wm_window_ops::indicator::IndicatorArrangeState as _;

/// Whether [`serve`] handles `token`.
pub fn owned(token: u64) -> bool {
    matches!(
        token,
        commit::dmabuf::fence::TOKEN
            | commit::timing::TOKEN
            | wm_ops_base::diagnostics::mapping::MAP_TIMEOUT
            | wm_profile_glue::issue::TOKEN
            | wm_capture::jobs::TOKEN
            | wm_capture_model::IDLE_PAGES..=wm_commit_shm::shm_warm::TOKEN
            | wm_gpu::COMPLETE..=wm_gpu::staging::STAGING_IDLE
            | wm_anim::indicator::TOKEN
            | wm_gpu_model::holds::TOKEN
            | wm_gpu_scene::retention::snapshot::HIDDEN_SNAPSHOT
            | overdue::TOKEN
            | 10
            | wm_proto_base::handlers::session::system_bell::TOKEN
            | wm_color_ops::night_light::TOKEN
            | wm_seat_model::idle::TOKEN
            | wm_seat_model::idle::SUPPLY_TOKEN
            | wm_ops_base::idle::logind::SUSPEND_TOKEN
            | wm_input_base::input::pointer::coalesce::TOKEN
            | wm_compose::pointer_follow::FOCUS_DWELL_TOKEN
    )
}

/// Serves a wakeup for which [`owned`] holds. Returns `true` when the wakeup
/// was pure internal maintenance that emitted no Wayland client events.
pub fn serve(
    state: &mut State,
    token: u64,
    poll: &Poll,
    refresh: u32,
) -> Result<bool, Box<dyn std::error::Error>> {
    let mut maintenance_quiet = false;

    match token {
        commit::dmabuf::fence::TOKEN => state.ready_dma(),
        commit::timing::TOKEN => state.timing_wake()?,
        wm_ops_base::diagnostics::mapping::MAP_TIMEOUT => state.map_timeout()?,
        wm_profile_glue::issue::TOKEN => wm_profile_glue::issue::finish(state),
        wm_capture::jobs::TOKEN => state.capture_fence_ready(),
        wm_capture_model::IDLE_PAGES => {
            state.capture_idle_pages_ready()?;
            maintenance_quiet = false;
        }
        wm_commit_shm::shm_warm::TOKEN => {
            state.release_quiet_pools();
            maintenance_quiet = true;
        }
        wm_gpu::staging::STAGING_IDLE => {
            maintenance_quiet = !state.gpu_staging_idle(poll);
        }
        token @ wm_gpu::COMPLETE..=wm_render::gpu_capture::CAPTURE => {
            state.gpu_wake(token, poll, refresh)?
        }
        wm_anim::indicator::TOKEN => state.expire_indicator(),
        wm_gpu_model::holds::TOKEN => {
            maintenance_quiet = !state.expire_shm_holds();
        }
        wm_gpu_scene::retention::snapshot::HIDDEN_SNAPSHOT => state.collect_hidden_snapshot(),
        overdue::TOKEN => {
            maintenance_quiet = !state.overdue_timer_fired()?;
        }
        token @ (10 | wm_proto_base::handlers::session::system_bell::TOKEN) => {
            expire_overlay(state, token)?
        }
        wm_color_ops::night_light::TOKEN => night_fired(state)?,
        wm_seat_model::idle::SUPPLY_TOKEN => state.idle_supply_changed(),
        wm_seat_model::idle::TOKEN => state.idle_timer_fired()?,
        wm_ops_base::idle::logind::SUSPEND_TOKEN => state.suspend_ready(),
        wm_input_base::input::pointer::coalesce::TOKEN => state.motion_timer_fired(),
        wm_compose::pointer_follow::FOCUS_DWELL_TOKEN => state.hover_focus_timer_fired(),
        token => unreachable!("token {token} is not a State wakeup"),
    }

    Ok(maintenance_quiet)
}
