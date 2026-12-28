//! Screen capture core: sessions, damage per client buffer, copy into client buffers.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`. Protocol entry points live in
//! `handlers/capture/image_capture_source.rs` and `handlers/capture/image_copy_capture.rs`.

pub(crate) mod consent;
mod cursor;
pub(crate) mod exclude;
mod flush;
mod handoff;
mod hdr;
pub(crate) mod hdr_stream;
pub(crate) mod indicator;
pub(crate) mod jobs;
mod lifecycle;
mod main_copy;
mod pace;
pub(crate) mod policy;
mod session;
pub(crate) mod share;
pub(crate) mod source;
pub(crate) mod stream;
mod trace;
mod underlay;
mod window;

use wm_capture::{copy, damage, frame, overlay, scale, target, times};
pub(crate) use wm_capture::{jobs::TOKEN, ring, stream_cursor};

pub(crate) use cursor::CursorSession;
pub(crate) use frame::{Frame, FrameData, FrameObject, fail_frame};
pub(crate) use session::{Formats, Session};
pub(crate) use target::{Refused, XRGB8888};
pub(crate) use trace::{CaptureEvent, StopReason};
pub(crate) use wm_capture::content::Content;

pub(crate) use stream::{Purpose, Stream};
pub(crate) use target::Kind;
pub(crate) use trace::OUTPUT_NAME;

use crate::render::Damage;

/// Live sessions at most; more are stopped at creation. Bounds mappings per client buffer.
pub(crate) const MAX_SESSIONS: usize = 16;

/// Epoll token for deferred release of idle capture buffer pages.
pub(crate) const IDLE_PAGES: u64 = 19;

/// What a capture source shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// One output, identified by its wl_output data.
    Output(u32),
    /// One toplevel's surface tree, named by surface id and map generation.
    Toplevel { surface: u32, generation: u64 },
}

/// Every live capture session. Empty means capture costs one length check per frame.
#[derive(Default)]
pub(crate) struct Capture {
    pub(crate) indicator: indicator::Indicator,
    pub(crate) sessions: Vec<Session>,
    /// Cursor sessions; their capture sessions, if any, are in `sessions`.
    pub(crate) cursors: Vec<CursorSession>,
    /// Portal streams over `wm_share_v1`.
    pub(crate) streams: Vec<Stream>,
    /// Private mode: every stream shows the private card (`share private`).
    pub(crate) private: bool,
    next_id: u32,
    pub(crate) times: times::Times,
    /// The embedded sprite's last position, timing cursor-only frames.
    pointer: cursor::Pointer,
    /// `Cursor::generation` the cursor image bytes below were made from.
    sprite_generation: Option<u64>,
    /// The pointer image as ARGB8888 bytes and its size, the source of cursor sessions.
    sprite: Vec<u8>,
    pub(crate) sprite_size: (i32, i32),
    /// Content no capture shows, and the pixels saved under the hidden part.
    pub(crate) exclude: exclude::Exclusions,
    underlay: underlay::Underlay,
    /// Copies running on the capture worker.
    pub(crate) jobs: jobs::Jobs,
    idle_pages: handoff::IdlePages,
    /// Results the worker returned, kept to reuse the allocation.
    finished: Vec<jobs::Finished>,
    /// PQ pixels of the output as bytes, refilled each frame an HDR buffer waits for.
    pub(crate) hdr_bytes: Vec<u8>,
    /// The running screenshot tool's connection, so only one runs at a time.
    pub(crate) screenshot: Option<std::sync::Arc<policy::Origin>>,
    /// Generation bumped whenever composed pixels in `State.frame` may no longer be
    /// delivered as fresh (new capture, exclusion/lock/layout/color change).
    pub(crate) epoch: u64,
}

impl Capture {
    pub(crate) fn visit_memory(
        &self,
        mut memory: impl FnMut(&'static str, &'static str, (&'static str, u32), usize, (i32, i32)),
    ) {
        for stream in &self.streams {
            if let Some(ring) = &stream.ring {
                memory(
                    "memory:Capture ring",
                    "capacity",
                    ("capture_stream", stream.id),
                    ring.size * ring.slots.len(),
                    (ring.width, ring.height),
                );
            }
        }

        memory(
            "memory:Capture cursor sprite",
            "capacity",
            ("process", 0),
            self.sprite.capacity(),
            self.sprite_size,
        );
        memory(
            "memory:Capture HDR scratch",
            "capacity",
            ("process", 0),
            self.hdr_bytes.capacity(),
            (0, 0),
        );
    }

    pub(crate) fn active(&self) -> bool {
        !self.sessions.is_empty() || !self.streams.is_empty() || !self.cursors.is_empty()
    }

    /// Mark any previously completed GPU capture frame as stale for future deliveries.
    pub(crate) fn invalidate_frame(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Sessions of any kind, counted against [`MAX_SESSIONS`].
    pub(crate) fn live(&self) -> usize {
        self.sessions.len() + self.cursors.len()
    }

    /// Whether any session or stream copies the composed output from `State.frame`;
    /// window sources and cursor sessions do not.
    pub(crate) fn reads_frame(&self) -> bool {
        self.streams.iter().any(|stream| stream.window.is_none())
            || self.sessions.iter().any(Session::reads_frame)
    }

    /// Portal delivery follows completed composition even for an off-screen window
    /// source. Its timestamp and completion wake do not require output pixels.
    pub(crate) fn needs_composition(&self) -> bool {
        !self.streams.is_empty() || self.sessions.iter().any(Session::reads_frame)
    }

    /// A window capture shows `surface` whatever covers it on screen.
    pub(crate) fn watches_surface(&self, surface: u32) -> bool {
        self.sessions.iter().any(|session| {
            !session.detached
                && session
                    .window
                    .as_ref()
                    .is_some_and(|window| window.surface == surface)
        })
    }

    /// Portal timing, output capture and a visible indicator need display composition.
    pub(crate) fn blocks_direct(&self) -> bool {
        self.needs_composition() || !self.indicator.strips.is_empty()
    }

    /// Window streams keep their own trees readable through `Surface.captured`.
    /// Other captures and the indicator retain the existing CPU-reader guard.
    pub(crate) fn blocks_lazy(&self) -> bool {
        self.reads_frame() || !self.indicator.strips.is_empty()
    }

    /// Whether an output capture shows `area`; HDR surfaces there must render into `State.frame`.
    pub(crate) fn covers(&self, area: wm_core::layout::Rect) -> bool {
        let sdr = self.streams.iter().any(|stream| {
            stream.window.is_none()
                && stream
                    .ring
                    .as_ref()
                    .is_none_or(|ring| ring.fourcc != hdr_stream::XR30)
        }) || self.sessions.iter().any(Session::reads_frame);

        sdr && area.w > 0 && area.h > 0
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

        self.times.composed();

        for rect in dirty.iter() {
            // Window sessions take damage from their tree's commits instead.
            let outputs = self
                .sessions
                .iter_mut()
                .filter(|session| session.reads_frame());

            for session in outputs {
                session.damage(rect);
            }

            for stream in &mut self.streams {
                if stream.window.is_none() {
                    stream.damage(rect);
                }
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
