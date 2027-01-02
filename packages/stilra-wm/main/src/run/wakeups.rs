//! Names of the event-loop tokens the loop dispatches, so wakeup reports read as sources.

use crate::{State, profile};
use std::{io, path::Path};

/// The profile control socket, which registers the loop's token names.
pub(super) fn profile_control(
    runtime: &Path,
    name: &str,
    state: &State,
    restricted: bool,
    backend: &str,
) -> io::Result<Option<profile::Control>> {
    profile::Control::new(runtime, name, state, restricted, backend, LOOP_TOKENS)
}

const LOOP_TOKENS: &[(u64, &str)] = &[
    (1, "client accept"),
    (2, "wayland clients"),
    (3, "signals"),
    (5, "headless tick"),
    (6, "drm flip events"),
    (7, "repaint timer"),
    (wm_gpu::COMPLETE, "gpu complete"),
    (wm_gpu_frame::lost::RETRY, "gpu retry timer"),
    (wm_render::gpu_capture::CAPTURE, "gpu frame fence"),
    (wm_gpu::staging::STAGING_IDLE, "gpu staging idle"),
    (wm_gpu_model::holds::TOKEN, "shm hold deadline"),
    (
        wm_gpu_scene::retention::snapshot::HIDDEN_SNAPSHOT,
        "hidden snapshot",
    ),
    (wm_render::frame_callbacks::overdue::TOKEN, "overdue frames"),
    (wm_xwayland::WIRE, "wm_xwayland wire"),
    (8, "config saved"),
    (10, "overlay timer"),
    (crate::commit::dmabuf::fence::TOKEN, "dma-buf fence"),
    (crate::commit::timing::TOKEN, "commit timing"),
    (
        wm_ops_base::diagnostics::mapping::MAP_TIMEOUT,
        "map timeout",
    ),
    (wm_commit_shm::shm_warm::TOKEN, "shm pool release"),
    (wm_capture::jobs::TOKEN, "capture fence"),
    (wm_seat_model::idle::TOKEN, "idle timer"),
    (wm_seat_model::idle::SUPPLY_TOKEN, "power supply"),
    (
        wm_ops_base::diagnostics::mapping::MAP_TIMEOUT,
        "map timeout",
    ),
    (wm_commit_shm::shm_warm::TOKEN, "shm pool release"),
    (wm_capture::jobs::TOKEN, "capture fence"),
    (wm_seat_model::idle::TOKEN, "idle timer"),
    (wm_seat_model::idle::SUPPLY_TOKEN, "power supply"),
    (
        wm_input_base::input::pointer::coalesce::TOKEN,
        "pointer motion coalescing",
    ),
    (wm_boot::config_source::RELOAD_TOKEN, "config reload"),
    (wm_color_ops::night_light::TOKEN, "night light timer"),
    (wm_capture_ops::autostart::TOKEN, "autostart"),
];
