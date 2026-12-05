//! Capture side of the fake wm: what flows configure (picker outputs and
//! toplevels, negotiation values) and what the portal's stream producer
//! asked for (sources, sessions, pools, armed slots).
#![allow(dead_code, reason = "each flow uses a different subset")]

use super::wm::protocol::{wm_share_pool_v1::WmSharePoolV1, wm_share_session_v1::WmShareSessionV1};
use std::fs::File;

/// DRM fourcc XR24 (BGRx in memory), the one format the fake wm produces.
pub const FORMAT_XRGB8888: u32 = 0x3432_5258;

/// DRM fourcc AR24 (BGRA in memory), offered only when a flow adds it.
pub const FORMAT_ARGB8888: u32 = 0x3432_5241;

/// `wm_share_picker_v1.output` scale is 120ths.
pub const SCALE_ONE: u32 = 120;

/// Fake compose interval: 60 Hz in nanoseconds.
pub const FRAME_INTERVAL_NS: u64 = 16_666_667;

/// First fake pts; any nonzero monotonic value works.
pub const FIRST_PTS_NS: u64 = 1_000_000_000;

/// Rectangle in buffer pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Smallest rectangle covering every rectangle in `rects`.
    pub fn bounding(rects: &[Rect]) -> Rect {
        let left = rects.iter().map(|r| r.x).min().unwrap_or(0);
        let top = rects.iter().map(|r| r.y).min().unwrap_or(0);
        let right = rects.iter().map(|r| r.x + r.width).max().unwrap_or(0);
        let bottom = rects.iter().map(|r| r.y + r.height).max().unwrap_or(0);

        Rect::new(left, top, right - left, bottom - top)
    }
}

/// One `wm_share_picker_v1.output` event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputSpec {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: u32,
    pub refresh_mhz: u32,
    pub hdr: u32,
}

impl Default for OutputSpec {
    fn default() -> Self {
        Self {
            name: "HEADLESS-1".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale: SCALE_ONE,
            refresh_mhz: 60_000,
            hdr: 0,
        }
    }
}

/// One `wm_share_picker_v1.toplevel` event; geometry and workspace are fixed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToplevelSpec {
    pub handle: u32,
    pub focus_serial: u32,
    pub app_id: String,
    pub title: String,
    pub output: String,
}

/// `wm_share_session_v1.constraints` arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Constraints {
    pub stream_width: u32,
    pub stream_height: u32,
    pub max_width: u32,
    pub max_height: u32,
}

impl Default for Constraints {
    fn default() -> Self {
        Self {
            stream_width: 1920,
            stream_height: 1080,
            max_width: 1920,
            max_height: 1080,
        }
    }
}

/// What a `wm_share_source_v1` describes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceSpec {
    Output {
        name: String,
    },
    Toplevel {
        handle: u32,
    },
    Region {
        output: String,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        pin: u32,
    },
    Ultrawide {
        output: String,
        part: u32,
    },
    Switchable(Box<SourceSpec>),
    Thumbnail {
        source: Box<SourceSpec>,
        max_width: u32,
        max_height: u32,
    },
    Still(Box<SourceSpec>),
}

/// One `buffer_pool` request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolRecord {
    pub serial: u32,
    pub slots: u32,
    pub fourcc: u32,
    pub modifiers: Vec<u64>,
    pub memory: u32,
    pub max_width: u32,
    pub max_height: u32,
    /// False when the fake wm answered `alloc_failed`.
    pub accepted: bool,
}

/// One `create_session` request and every later request on that session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRecord {
    pub source: SourceSpec,
    pub cursor_mode: u32,
    pub size_mode: u32,
    pub stream_width: u32,
    pub stream_height: u32,
    pub app_id: String,
    pub label: String,
    /// `stop` reason from the portal.
    pub stopped: Option<u32>,
    pub refreshes: u32,
    pub pauses: Vec<bool>,
    pub viewers_added: Vec<(u32, String)>,
    pub viewers_removed: Vec<u32>,
    pub transports: Vec<u32>,
    pub retargets: Vec<SourceSpec>,
    pub pools: Vec<PoolRecord>,
    /// Slots of the current pool armed by `capture`, oldest first.
    pub armed: Vec<u32>,
    /// `capture` requests on a replaced or inert pool.
    pub stale_captures: u32,
}

/// Picker and negotiation values flows may change before the portal asks.
#[derive(Clone, Debug, Default)]
pub struct CaptureConfig {
    pub outputs: Vec<OutputSpec>,
    pub toplevels: Vec<ToplevelSpec>,
    pub constraints: Constraints,
    pub keepalive_ms: u32,
    /// Formats offered after XRGB8888.
    pub extra_formats: Vec<u32>,
}

impl CaptureConfig {
    fn with_default_output() -> Self {
        Self {
            outputs: vec![OutputSpec::default()],
            ..Self::default()
        }
    }
}

/// Live objects of one session; `sessions[i]` and `links[i]` match.
pub(super) struct SessionLink {
    pub(super) resource: WmShareSessionV1,
    /// Latest `done` serial; 0 before the first.
    pub(super) serial: u32,
    pub(super) pool: Option<LivePool>,
    /// Pool generations count up; a pool request tags its pool with one.
    pub(super) next_pool: u32,
    /// Last `ready` seq.
    pub(super) seq: u32,
    /// wm sent `stopped`; requests other than stop are ignored.
    pub(super) inert: bool,
}

/// Current pool of a session with the memfds the fake wm writes.
pub(super) struct LivePool {
    pub(super) resource: WmSharePoolV1,
    pub(super) generation: u32,
    pub(super) files: Vec<File>,
    pub(super) stride: u32,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// Capture state of the fake wm.
pub struct CaptureState {
    pub config: CaptureConfig,
    /// `get_picker` requests.
    pub pickers: u32,
    /// Every source created, in request order.
    pub sources: Vec<SourceSpec>,
    pub sessions: Vec<SessionRecord>,
    /// `set_private` values.
    pub private: Vec<u32>,
    pub(super) links: Vec<SessionLink>,
    /// Fake CLOCK_MONOTONIC of the last produced frame.
    pub(super) clock_ns: u64,
}

impl Default for CaptureState {
    fn default() -> Self {
        Self {
            config: CaptureConfig::with_default_output(),
            pickers: 0,
            sources: Vec::new(),
            sessions: Vec::new(),
            private: Vec::new(),
            links: Vec::new(),
            clock_ns: FIRST_PTS_NS - FRAME_INTERVAL_NS,
        }
    }
}
