//! Messages between the stream producer and wm's private `wm_share_v1`
//! connection (slice S10).
//!
//! The producer never touches Wayland objects: it queues [`WmRequest`]s,
//! which `WmLink` applies, and receives [`CaptureEvent`]s keyed by the
//! session ticket. wm allocates every slot; fds arrive here and go to
//! PipeWire unchanged.
use std::os::fd::OwnedFd;

/// Session ticket of the ScreenCast session a capture belongs to.
pub type Key = u64;

/// What a capture shows, resolved to wm names and handles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureSource {
    Output {
        name: String,
    },
    /// `handle` from a `wm_share_picker_v1.toplevel` event.
    Toplevel {
        handle: u32,
    },
    /// Logical pixels, output-local; `pin` is a toplevel handle or 0.
    Region {
        output: String,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        pin: u32,
    },
    /// `part` is a `wm_share_v1.ultrawide_part` value.
    Ultrawide {
        output: String,
        part: u32,
    },
}

/// `wm_share_session_v1.reason` values.
pub mod reason {
    pub const CLIENT: u32 = 0;
    pub const USER: u32 = 1;
    pub const DENIED: u32 = 2;
    pub const SOURCE_GONE: u32 = 3;
    pub const VERSION: u32 = 4;
    pub const ERROR: u32 = 5;
}

/// `wm_share_v1.memory` bits.
pub mod memory {
    pub const MEMFD: u32 = 1;
    pub const DMABUF: u32 = 2;
}

/// Picker data a stream needs before it creates its session: the output
/// refresh rate (maxFramerate) and toplevel handles for restores.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Topology {
    pub outputs: Vec<OutputInfo>,
    pub toplevels: Vec<ToplevelInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputInfo {
    pub name: String,
    /// Logical rectangle in the global layout.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Output scale in 1/120 units.
    pub scale: u32,
    pub refresh_mhz: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToplevelInfo {
    pub handle: u32,
    pub focus_serial: u32,
    pub app_id: String,
    pub title: String,
    pub output: String,
    /// Logical rectangle, output-local; zero size when not visible.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Empty when capturable.
    pub excluded_by: String,
}

/// Request to wm, applied in order by `WmLink::apply`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WmRequest {
    /// Opens a short-lived picker feed; wm answers with one
    /// [`CaptureEvent::Topology`] (after the first picker `done`), then the
    /// feed is destroyed.
    QueryTopology {
        key: Key,
    },
    /// Creates source (wrapped in a switchable source when `switchable`)
    /// and session. `cursor_mode`, `size_mode` are protocol values;
    /// stream size 0x0 lets wm choose.
    CreateSession {
        key: Key,
        source: CaptureSource,
        switchable: bool,
        cursor_mode: u32,
        size_mode: u32,
        stream_width: u32,
        stream_height: u32,
        app_id: String,
        label: String,
    },
    /// Creates a `still_source` session over `source`: one native-size frame
    /// for Screenshot or Print, no capture ring, LIVE entry or trace.
    CreateStill {
        key: Key,
        source: CaptureSource,
        app_id: String,
    },
    /// Replaces the session's pool. `serial` echoes the latest
    /// [`CaptureEvent::Done`].
    BufferPool {
        key: Key,
        serial: u32,
        slots: u32,
        fourcc: u32,
        modifiers: Vec<u64>,
        memory: u32,
        max_width: u32,
        max_height: u32,
    },
    /// Arms `slot` of the current pool.
    Capture {
        key: Key,
        slot: u32,
    },
    Refresh {
        key: Key,
    },
    Pause {
        key: Key,
        on: bool,
    },
    ViewerAdded {
        key: Key,
        viewer_id: u32,
        name: String,
    },
    ViewerRemoved {
        key: Key,
        viewer_id: u32,
    },
    /// Negotiated memory (one [`memory`] bit) for the panel.
    Transport {
        key: Key,
        memory: u32,
    },
    /// Stops the session with a [`reason`] value and forgets its objects.
    Stop {
        key: Key,
        reason: u32,
    },
}

/// Event from wm for one capture.
#[derive(Debug)]
pub enum CaptureEvent {
    Topology(Topology),
    Constraints {
        stream_width: u32,
        stream_height: u32,
        max_width: u32,
        max_height: u32,
    },
    /// Producible MemFd format (DRM fourcc), preference order.
    Format {
        fourcc: u32,
    },
    Modifier {
        fourcc: u32,
        modifier: u64,
    },
    Policy {
        share_dmabuf: bool,
        keepalive_ms: u32,
    },
    /// End of a negotiation sequence.
    Done {
        serial: u32,
    },
    /// `wm_share_session_v1.state` value.
    State {
        state: u32,
    },
    /// wm ended the session; `WmLink` already sent stop and dropped it.
    Stopped {
        reason: u32,
    },
    StopViewer {
        viewer_id: u32,
    },
    /// Pointer position in the stream's crop; `serial` 0: hidden.
    Cursor {
        x: i32,
        y: i32,
        serial: u32,
    },
    /// Cursor sprite: sealed memfd of ARGB8888 premultiplied pixels.
    CursorImage {
        fd: OwnedFd,
        width: u32,
        height: u32,
        hotspot_x: i32,
        hotspot_y: i32,
        serial: u32,
    },
    SlotMemfd {
        slot: u32,
        fd: OwnedFd,
        offset: u32,
        stride: u32,
        size: u32,
    },
    SlotDmabuf {
        slot: u32,
        plane: u32,
        fd: OwnedFd,
        offset: u32,
        stride: u32,
    },
    PoolDone {
        fourcc: u32,
        modifier: u64,
        width: u32,
        height: u32,
    },
    AllocFailed,
    /// Damage of the next `Ready`, buffer pixels.
    Damage {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    Ready {
        slot: u32,
        crop_x: u32,
        crop_y: u32,
        crop_width: u32,
        crop_height: u32,
        pts: u64,
        seq: u32,
    },
    /// `reason`: 0 stale, 1 error.
    CaptureFailed {
        slot: u32,
        reason: u32,
    },
}
