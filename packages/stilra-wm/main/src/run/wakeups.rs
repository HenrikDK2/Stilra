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
    (crate::render::gpu::SHM_HOLD, "shm hold deadline"),
    (crate::render::gpu::HIDDEN_SNAPSHOT, "hidden snapshot"),
    (
        crate::render::frame_callbacks::overdue::TOKEN,
        "overdue frames",
    ),
    (crate::xwayland::WIRE, "xwayland wire"),
    (8, "config saved"),
    (10, "overlay timer"),
    (crate::commit::dmabuf::fence::TOKEN, "dma-buf fence"),
    (crate::commit::timing::TOKEN, "commit timing"),
    (crate::diagnostics::MAP_TIMEOUT, "map timeout"),
    (crate::commit::shm_warm::TOKEN, "shm pool release"),
    (crate::capture::TOKEN, "capture fence"),
    (crate::session::idle::TOKEN, "idle timer"),
    (crate::session::idle::SUPPLY_TOKEN, "power supply"),
    (
        crate::input::pointer::coalesce::TOKEN,
        "pointer motion coalescing",
    ),
    (crate::config::RELOAD_TOKEN, "config reload"),
    (crate::render::night_light::TOKEN, "night light timer"),
    (crate::session::autostart::TOKEN, "autostart"),
];
