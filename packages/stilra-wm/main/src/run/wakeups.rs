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
    (crate::xwayland::WIRE, "xwayland wire"),
    (8, "config saved"),
    (10, "overlay timer"),
    (crate::commit::dmabuf::fence::TOKEN, "dma-buf fence"),
    (crate::commit::timing::TOKEN, "commit timing"),
    (crate::diagnostics::MAP_TIMEOUT, "map timeout"),
    (wm_commit_shm::shm_warm::TOKEN, "shm pool release"),
    (crate::capture::TOKEN, "capture fence"),
    (crate::session::idle::TOKEN, "idle timer"),
    (crate::session::idle::SUPPLY_TOKEN, "power supply"),
    (
        crate::input::pointer::coalesce::TOKEN,
        "pointer motion coalescing",
    ),
    (crate::config::RELOAD_TOKEN, "config reload"),
    (wm_color_ops::night_light::TOKEN, "night light timer"),
    (crate::session::autostart::TOKEN, "autostart"),
];
