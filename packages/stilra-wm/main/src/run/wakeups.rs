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
    (crate::render::gpu::COMPLETE, "gpu complete"),
    (crate::render::gpu::lost::RETRY, "gpu retry timer"),
    (crate::render::gpu::CAPTURE, "gpu frame fence"),
    (crate::render::gpu::STAGING_IDLE, "gpu staging idle"),
    (wm_gpu_model::holds::TOKEN, "shm hold deadline"),
    (crate::render::gpu::HIDDEN_SNAPSHOT, "hidden snapshot"),
    (
        crate::render::frame_callbacks::overdue::TOKEN,
        "overdue frames",
    ),
    (wm_xwayland::WIRE, "wm_xwayland wire"),
    (8, "config saved"),
    (10, "overlay timer"),
    (crate::commit::dmabuf::fence::TOKEN, "dma-buf fence"),
    (crate::commit::timing::TOKEN, "commit timing"),
    (
        wm_ops_base::diagnostics::mapping::MAP_TIMEOUT,
        "map timeout",
    ),
    (crate::commit::shm_warm::TOKEN, "shm pool release"),
    (wm_capture::jobs::TOKEN, "capture fence"),
    (wm_seat_model::idle::TOKEN, "idle timer"),
    (wm_seat_model::idle::SUPPLY_TOKEN, "power supply"),
    (
        wm_input_base::input::pointer::coalesce::TOKEN,
        "pointer motion coalescing",
    ),
    (wm_boot::config_source::RELOAD_TOKEN, "config reload"),
    (crate::render::night_light::TOKEN, "night light timer"),
    (wm_capture_ops::autostart::TOKEN, "autostart"),
];
