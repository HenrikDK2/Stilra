//! Screen capture core: sessions, damage per client buffer, copy into client buffers.
//!
//! Behavior: `docs/phase1.md` `## Screen sharing`. Protocol entry points live in
//! `handlers/image_capture_source.rs` and `handlers/image_copy_capture.rs`.

mod copy;
mod damage;
mod flush;
mod frame;
mod pace;
pub(crate) mod policy;
pub(crate) mod ring;
mod scale;
mod session;
pub(crate) mod source;
pub(crate) mod stream;
mod target;
mod trace;
mod window;

pub(crate) use frame::{Frame, FrameData, FrameObject, fail_frame};
pub(crate) use session::Session;
pub(crate) use target::{Refused, XRGB8888};
pub(crate) use trace::{CaptureEvent, StopReason};

pub(crate) use stream::{Purpose, Stream};
pub(crate) use target::Kind;
pub(crate) use trace::OUTPUT_NAME;

use crate::render::Damage;

/// Live sessions at most; more are stopped at creation. Bounds mappings per client buffer.
pub(crate) const MAX_SESSIONS: usize = 16;

/// Epoll token for write fences of busy dma-buf capture targets.
pub(crate) const TOKEN: u64 = 12;

/// What a capture source shows.
#[derive(Clone, Copy)]
pub(crate) enum Source {
    /// The single output.
    Output,
    /// One toplevel's surface tree, named by surface id and map generation.
    Toplevel { surface: u32, generation: u64 },
}

/// Every live capture session. Empty means capture costs one length check per frame.
#[derive(Default)]
pub(crate) struct Capture {
    pub(crate) sessions: Vec<Session>,
    /// Portal streams over `wm_share_v1`.
    pub(crate) streams: Vec<Stream>,
    /// Private mode: every stream shows the private card (`share private`).
    pub(crate) private: bool,
    next_id: u32,
    /// CLOCK_MONOTONIC time of the last composed frame, reported as presentation time.
    composed_ns: u64,
}

impl Capture {
    pub(crate) fn active(&self) -> bool {
        !self.sessions.is_empty() || !self.streams.is_empty()
    }

    /// Whether any session or portal stream reads `State.frame`; window sessions read
    /// surface pixels.
    pub(crate) fn captures_output(&self) -> bool {
        !self.streams.is_empty() || self.sessions.iter().any(|session| session.window.is_none())
    }

    /// Output capture reads `State.frame`, so direct scanout of a client buffer stays off.
    pub(crate) fn blocks_direct(&self) -> bool {
        self.captures_output()
    }

    /// Whether a capture shows `area`; HDR surfaces there must render into `State.frame`.
    pub(crate) fn covers(&self, area: wm_core::layout::Rect) -> bool {
        self.captures_output() && area.w > 0 && area.h > 0
    }

    pub(crate) fn allocate_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// Record damage of a frame about to be composed, before the compositor clears it.
    pub(crate) fn record(&mut self, dirty: &Damage) {
        if !self.active() || dirty.is_empty() {
            return;
        }

        self.composed_ns = wm_sys::time::monotonic_ns();

        for rect in dirty.iter() {
            for session in &mut self.sessions {
                if session.window.is_none() {
                    session.damage(rect);
                }
            }

            for stream in &mut self.streams {
                stream.damage(rect);
            }
        }
    }

    pub(crate) fn session_mut(&mut self, id: u32) -> Option<&mut Session> {
        self.sessions.iter_mut().find(|session| session.id == id)
    }

    pub(crate) fn stream_mut(&mut self, id: u32) -> Option<&mut Stream> {
        self.streams.iter_mut().find(|stream| stream.id == id)
    }
}
