//! Capture sessions, pacing, sharing and consent on the compositor state.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod autostart;
pub mod close;
// Consent resources carry this crate's user data, so their dispatch is here.
pub mod consent;
mod consent_dispatch;
pub mod cursor;
pub mod flush;
pub mod handoff {
    pub mod idle_pages;
    pub use idle_pages::IdlePagesReady;
    pub(crate) use wm_capture_model::handoff::*;
}
pub mod indicator;
pub mod jobs;
pub mod lazy;
pub mod lifecycle;
pub mod pace;
pub mod policy;
pub mod share;
pub mod surface_scale;
pub mod user_data;
pub mod window;

use wm_capture::{copy, overlay};
use wm_capture::{ring, stream_cursor};
use wm_capture_model::stream;
use wm_capture_model::{session, trace};
use wm_render::hdr_stream;
use wm_scene::underlay;
mod source {
    pub use wm_capture_model::source::{Resolved, ShareSource};
    pub use wm_capture_window::source::{Desktop, ResolveSource};
}
mod exclude {
    pub use wm_scene::exclude::Exclusions;
}

use session::{Formats, Session};
use source::ResolveSource;
use stream::{Purpose, Stream};
use trace::{CaptureEvent, StopReason};
use window::ComposeWindow;
use wm_capture::content::Content;
use wm_capture::frame::FrameObject;
use wm_capture::target::Kind;
use wm_capture_model::{Capture, Source};
use wm_render::capture_hdr::HdrCapture;
use wm_scene::exclude::ApplyExclusions;

use cursor::CursorSessions;
use lifecycle::CaptureLifecycle;
use pace::StreamPacing;
use share::ShareStreams;
use window::{DirectWindowCapture, HiddenWindowCapture, WindowIntake};
