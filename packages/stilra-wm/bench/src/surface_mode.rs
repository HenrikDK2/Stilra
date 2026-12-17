//! Surface modes selected by the first argument after `surface`, and the requested size and
//! buffer scale.
use super::{DEFAULT_SIZE, MAX_DIMENSION, Result};
use crate::surface::Surface;
use std::env;
use wayland_client::{
    QueueHandle,
    globals::GlobalList,
    protocol::{wl_compositor::WlCompositor, wl_surface::WlSurface},
};

/// Behavior of the benchmark surface, chosen by the first argument after `surface`.
///
/// Unknown or missing names select `Still`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Commit one frame and then only react to configure events.
    Still,
    /// Commit a new frame on every frame callback.
    Animate,
    /// Commit a new frame for every key press and pointer motion or button, so input
    /// latency can be traced to a client commit that reflects it.
    Echo,
}

impl Mode {
    pub(crate) fn parse(name: Option<&str>) -> Self {
        match name {
            Some("animate") => Self::Animate,
            Some("echo") => Self::Echo,
            _ => Self::Still,
        }
    }

    pub(crate) fn animates(self) -> bool {
        self == Self::Animate
    }

    /// Whether each commit shows new content.
    pub(crate) fn varies(self) -> bool {
        self != Self::Still
    }
}

/// Parse `WIDTHxHEIGHT` from `WM_BENCH_SIZE` (default `DEFAULT_SIZE`).
pub(crate) fn requested_size() -> Result<(i32, i32)> {
    let size = env::var("WM_BENCH_SIZE").unwrap_or_else(|_| DEFAULT_SIZE.into());
    let (width, height) = size.split_once('x').ok_or("invalid size")?;
    let (width, height) = (width.parse::<i32>()?, height.parse::<i32>()?);

    if !(1..=MAX_DIMENSION).contains(&width) || !(1..=MAX_DIMENSION).contains(&height) {
        return Err("invalid size".into());
    }

    Ok((width, height))
}

/// Buffer scale from `WM_BENCH_BUFFER_SCALE` (default 1), like a toolkit rendering at scale 2
/// on a fractional output: `WM_BENCH_SIZE` stays in buffer pixels, configure sizes are
/// multiplied by it.
pub(crate) fn requested_buffer_scale() -> Result<i32> {
    let Ok(text) = env::var("WM_BENCH_BUFFER_SCALE") else {
        return Ok(1);
    };

    let scale = text.parse::<i32>()?;

    if !(1..=4).contains(&scale) {
        return Err("WM_BENCH_BUFFER_SCALE takes 1 to 4".into());
    }

    Ok(scale)
}

/// Bind `wl_compositor` and read the requested buffer scale. Scaled runs bind version 3 for
/// `set_buffer_scale`; other runs keep the version 1 they always bound.
pub(crate) fn bind_compositor(
    globals: &GlobalList,
    queue: &QueueHandle<Surface>,
) -> Result<(WlCompositor, i32)> {
    let scale = requested_buffer_scale()?;
    let version = if scale > 1 { 3 } else { 1 };

    Ok((globals.bind(queue, version..=version, ())?, scale))
}

/// Create the toplevel's surface with its buffer scale.
pub(crate) fn scaled_surface(
    compositor: &WlCompositor,
    queue: &QueueHandle<Surface>,
    scale: i32,
) -> WlSurface {
    let surface = compositor.create_surface(queue, ());

    if scale > 1 {
        surface.set_buffer_scale(scale);
    }

    surface
}
