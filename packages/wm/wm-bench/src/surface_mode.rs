//! Surface modes selected by the first argument after `surface`, and the requested
//! size and progress frame count.
use super::{DEFAULT_SIZE, MAX_DIMENSION, Result};
use crate::surface::Surface;
use std::{env, num::NonZeroU32};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::GlobalList,
    protocol::{wl_compositor::WlCompositor, wl_pointer, wl_seat, wl_surface::WlSurface},
};

/// Frame count reported by `progress` and `gated` modes when none is given.
const DEFAULT_PROGRESS_FRAMES: u32 = 512;

/// Behavior of the benchmark surface, chosen by the first argument after `surface`.
///
/// Unknown or missing names select `Still`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Commit one frame and then only react to configure events.
    Still,
    /// Like `Still`, with a `shown` report for every committed size.
    ResizeFrames,
    /// Commit a new frame on every frame callback.
    Animate,
    /// Animate and print the frame count once `progress_frames` callbacks arrived.
    Progress,
    /// Like `Progress`, but wait for a `start` line on stdin after the first frame.
    Gated,
    /// Animate and print a timestamp before every commit.
    Commits,
    /// Print `shown` per frame and commit the next one on a `next` stdin line.
    Step,
    /// Still surface that prints a timestamp for every key press.
    Keys,
    /// Like `Keys`, and also print `shown` once the first frame is visible.
    ReadyKeys,
    /// Still surface that timestamps pointer motion at delivery.
    ReadyMotion,
    /// Redraw on each key press and report the resulting frame callback.
    KeyFrames,
    /// Request a callback with A, perform a control sync with B, or redraw with C.
    PacingFrames,
    /// Redraw on each pointer press and report the resulting frame callback.
    ClickFrames,
    /// Ask for a frame callback on motion without attaching a new buffer.
    CursorFrames,
    /// Redraw the whole surface whenever the xdg `activated` state changes, like a toolkit
    /// that restyles its window chrome; prints `redraw` per commit.
    ActivateFrames,
    /// Commit a subsurface and its parent on every frame callback of the subsurface; prints
    /// `sub-callback` per callback. A second argument `desync` makes the subsurface desynchronized.
    SubsurfaceFrames,
    /// Map a desynchronized subsurface once, then on each of its frame callbacks commit only
    /// a new frame callback request without a buffer, like a browser's idle content layer;
    /// prints `cycles N` every `CALLBACK_LOOP_REPORT` callbacks.
    CallbackLoop,
    /// Commit `WM_BENCH_BURST` (default 8) frames back to back per frame callback, as fast as
    /// buffer releases allow: a fast-commit client that out-runs the compositor's frame rate.
    Burst,
}

impl Mode {
    pub(crate) fn bind_seat(self, seat: &wl_seat::WlSeat, queue: &QueueHandle<Surface>) {
        if matches!(
            self,
            Self::ReadyMotion | Self::ClickFrames | Self::CursorFrames
        ) {
            seat.get_pointer(queue, ());
        } else {
            seat.get_keyboard(queue, ());
        }
    }

    /// External drivers wait for this frame before issuing the next resize or key.
    pub(crate) fn report_driven_frame(self) -> bool {
        if !matches!(
            self,
            Self::ResizeFrames
                | Self::KeyFrames
                | Self::PacingFrames
                | Self::ClickFrames
                | Self::CursorFrames
        ) {
            return false;
        }

        if matches!(
            self,
            Self::KeyFrames | Self::PacingFrames | Self::ClickFrames
        ) {
            println!("callback {}", stilra_sys::time::monotonic_ns());
        }

        println!("shown");

        true
    }

    pub(crate) fn parse(name: Option<&str>) -> Self {
        match name {
            Some("animate") => Self::Animate,
            Some("resize-frames") => Self::ResizeFrames,
            Some("progress") => Self::Progress,
            Some("gated") => Self::Gated,
            Some("commits") => Self::Commits,
            Some("step") => Self::Step,
            Some("keys") => Self::Keys,
            Some("ready-keys") => Self::ReadyKeys,
            Some("ready-motion") => Self::ReadyMotion,
            Some("key-frames") => Self::KeyFrames,
            Some("pacing-frames") => Self::PacingFrames,
            Some("click-frames") => Self::ClickFrames,
            Some("cursor-frames") => Self::CursorFrames,
            Some("activate-frames") => Self::ActivateFrames,
            Some("subsurface-frames") => Self::SubsurfaceFrames,
            Some("callback-loop") => Self::CallbackLoop,
            Some("burst") => Self::Burst,
            _ => Self::Still,
        }
    }

    pub(crate) fn animates(self) -> bool {
        matches!(
            self,
            Self::Animate
                | Self::Progress
                | Self::Gated
                | Self::Commits
                | Self::Step
                | Self::KeyFrames
                | Self::PacingFrames
                | Self::ClickFrames
                | Self::Burst
        )
    }

    /// Modes that create a child surface under the toplevel.
    pub(crate) fn has_subsurface(self) -> bool {
        matches!(self, Self::SubsurfaceFrames | Self::CallbackLoop)
    }

    pub(crate) fn counts_progress(self) -> bool {
        matches!(self, Self::Progress | Self::Gated)
    }

    pub(crate) fn stamps_keys(self) -> bool {
        matches!(self, Self::Keys | Self::ReadyKeys)
    }

    /// One-shot work the next frame callback performs instead of committing.
    pub(crate) fn first_callback_action(self) -> FirstCallback {
        match self {
            Self::ReadyKeys | Self::ReadyMotion | Self::CursorFrames => FirstCallback::ReportShown,
            Self::Gated => FirstCallback::WaitForStart,
            _ => FirstCallback::Commit,
        }
    }
}

impl Surface {
    pub(crate) fn input_frame(&mut self, queue: &QueueHandle<Self>) {
        let received = stilra_sys::time::monotonic_ns();

        if std::env::var_os("WM_TEST_PROFILE_CLIENT_LATE").is_some() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        self.frame(queue);
        println!("received {received}");
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Surface {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { .. } => println!("pointer-enter"),
            wl_pointer::Event::Motion { .. } if state.mode == Mode::CursorFrames => {
                state.surface.frame(queue, ());
                state.surface.commit();
            }
            wl_pointer::Event::Motion { .. } if state.mode == Mode::ReadyMotion => {
                println!("motion {}", stilra_sys::time::monotonic_ns());
            }
            wl_pointer::Event::Button {
                state: wayland_client::WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } if state.mode == Mode::ClickFrames => state.input_frame(queue),
            _ => {}
        }
    }
}

/// What the next frame callback does; consumed after it ran once.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FirstCallback {
    /// Print `shown` and stop requesting callbacks.
    ReportShown,
    /// Block on a `start` stdin line, then commit.
    WaitForStart,
    /// Behave like every later callback.
    Commit,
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

/// Frame count after which `progress` and `gated` modes print their report.
pub(crate) fn requested_progress_frames(mode: Mode, argument: Option<&String>) -> Result<u32> {
    if !mode.counts_progress() {
        return Ok(DEFAULT_PROGRESS_FRAMES);
    }

    let text = argument.map_or("512", String::as_str);

    Ok(text.parse::<NonZeroU32>()?.get())
}
