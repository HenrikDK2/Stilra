//! Screen capture values: sessions, streams, and what a delivery reads and writes. No `State`.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`. The compositor behaviour that needs
//! `State` or its surfaces stays in `stilra-wm` (`capture/`).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod consent;
pub mod cursor_session;
pub mod exclusions;
pub mod handoff;
pub mod indicator;
pub mod main_copy;
pub mod pace;
pub mod session;
pub mod shortcut_policy;
pub mod source;
pub mod stream;
pub mod trace;
pub mod underlay;
pub mod window;

use cursor_session::CursorSession;
use session::Session;
use stream::Stream;
pub use trace::CaptureEvent;
pub use wm_capture::target::Kind;
pub use wm_capture::{
    content, copy, cursor, damage, frame, jobs, overlay, ring, scale, stream_cursor, target, times,
};
use wm_core_api::{damage::Damage, layout::Rect};

/// DRM fourcc of the HDR stream format.
pub const XR30: u32 = u32::from_le_bytes(*b"XR30");

/// Live sessions at most; more are stopped at creation. Bounds mappings per client buffer.
pub const MAX_SESSIONS: usize = 16;

/// Epoll token for deferred release of idle capture buffer pages.
pub const IDLE_PAGES: u64 = 19;

/// What a capture source shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// One output, identified by its wl_output data.
    Output(u32),
    /// One toplevel's surface tree, named by surface id and map generation.
    Toplevel { surface: u32, generation: u64 },
}

/// Every live capture session. Empty means capture costs one length check per frame.
#[derive(Default)]
pub struct Capture {
    pub indicator: indicator::Indicator,
    pub sessions: Vec<Session>,
    /// Cursor sessions; their capture sessions, if any, are in `sessions`.
    pub cursors: Vec<CursorSession>,
    /// Portal streams over `wm_share_v1`.
    pub streams: Vec<Stream>,
    /// Private mode: every stream shows the private card (`share private`).
    pub private: bool,
    pub next_id: u32,
    pub times: times::Times,
    /// The embedded sprite's last position, timing cursor-only frames.
    pub pointer: cursor::Pointer,
    /// `Cursor::generation` the cursor image bytes below were made from.
    pub sprite_generation: Option<u64>,
    /// The pointer image as ARGB8888 bytes and its size, the source of cursor sessions.
    pub sprite: Vec<u8>,
    pub sprite_size: (i32, i32),
    /// Content no capture shows, and the pixels saved under the hidden part.
    pub exclude: exclusions::Exclusions,
    pub underlay: underlay::Underlay,
    /// Copies running on the capture worker.
    pub jobs: jobs::Jobs,
    pub idle_pages: handoff::IdlePages,
    /// Results the worker returned, kept to reuse the allocation.
    pub finished: Vec<jobs::Finished>,
    /// PQ pixels of the output as bytes, refilled each frame an HDR buffer waits for.
    pub hdr_bytes: Vec<u8>,
    /// The running screenshot tool's connection, so only one runs at a time.
    pub screenshot: Option<std::sync::Arc<wm_capture::policy::Origin>>,
    /// Generation bumped whenever composed pixels in `State.frame` may no longer be
    /// delivered as fresh (new capture, exclusion/lock/layout/color change).
    pub epoch: u64,
}

impl Capture {
    pub fn visit_memory(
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

    #[inline]
    pub fn active(&self) -> bool {
        !self.sessions.is_empty() || !self.streams.is_empty() || !self.cursors.is_empty()
    }

    /// Mark any previously completed GPU capture frame as stale for future deliveries.
    #[inline]
    pub fn invalidate_frame(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Sessions of any kind, counted against [`MAX_SESSIONS`].
    #[inline]
    pub fn live(&self) -> usize {
        self.sessions.len() + self.cursors.len()
    }

    /// Whether any session or stream copies the composed output from `State.frame`;
    /// window sources and cursor sessions do not.
    #[inline]
    pub fn reads_frame(&self) -> bool {
        self.streams.iter().any(|stream| stream.window.is_none())
            || self.sessions.iter().any(Session::reads_frame)
    }

    /// Portal delivery follows completed composition even for an off-screen window
    /// source. Its timestamp and completion wake do not require output pixels.
    #[inline]
    pub fn needs_composition(&self) -> bool {
        !self.streams.is_empty() || self.sessions.iter().any(Session::reads_frame)
    }

    /// A window capture shows `surface` whatever covers it on screen.
    #[inline]
    pub fn watches_surface(&self, surface: u32) -> bool {
        self.sessions.iter().any(|session| {
            !session.detached
                && session
                    .window
                    .as_ref()
                    .is_some_and(|window| window.surface == surface)
        })
    }

    /// Portal timing, output capture and a visible indicator need display composition.
    #[inline]
    pub fn blocks_direct(&self) -> bool {
        self.needs_composition() || !self.indicator.strips.is_empty()
    }

    /// Window streams keep their own trees readable through `Surface.captured`.
    /// Other captures and the indicator retain the existing CPU-reader guard.
    #[inline]
    pub fn blocks_lazy(&self) -> bool {
        self.reads_frame() || !self.indicator.strips.is_empty()
    }

    /// Whether an output capture shows `area`; HDR surfaces there must render into `State.frame`.
    #[inline]
    pub fn covers(&self, area: Rect) -> bool {
        let sdr = self.streams.iter().any(|stream| {
            stream.window.is_none() && stream.ring.as_ref().is_none_or(|ring| ring.fourcc != XR30)
        }) || self.sessions.iter().any(Session::reads_frame);

        sdr && area.w > 0 && area.h > 0
    }

    pub fn allocate_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// Record damage of a frame about to be composed, before the compositor clears it.
    #[inline]
    pub fn record(&mut self, dirty: &Damage) {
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

    #[inline]
    pub fn session_mut(&mut self, id: u32) -> Option<&mut Session> {
        self.sessions.iter_mut().find(|session| session.id == id)
    }

    #[inline]
    pub fn stream_mut(&mut self, id: u32) -> Option<&mut Stream> {
        self.streams.iter_mut().find(|stream| stream.id == id)
    }
}

impl Capture {
    #[inline]
    pub fn reads_pq_stream(&self) -> bool {
        self.streams.iter().any(|stream| stream.pq_offered)
    }
}

impl Capture {
    /// Whether any session or stream exists that could hold a window.
    #[inline]
    pub fn has_window_capture(&self) -> bool {
        !self.sessions.is_empty() || !self.streams.is_empty()
    }

    /// Whether a session or stream captures the toplevel `surface` as mapped at `generation`.
    #[inline]
    pub fn captures_toplevel(&self, surface: u32, generation: u64) -> bool {
        self.sessions
            .iter()
            .filter_map(|session| session.window.as_deref())
            .chain(
                self.streams
                    .iter()
                    .filter_map(|stream| stream.window.as_deref()),
            )
            .any(|window| window.shows(surface, generation))
    }
}

/// A delivery that failed: its session or stream ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failed;
