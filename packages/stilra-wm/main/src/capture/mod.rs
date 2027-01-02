//! Screen capture core: sessions, damage per client buffer, copy into client buffers.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`. Protocol entry points live in
//! `handlers/capture/image_capture_source.rs` and `handlers/capture/image_copy_capture.rs`.

pub(crate) mod consent;
mod cursor;
pub(crate) mod exclude;
mod flush;
mod handoff {
    mod idle_pages;
    pub(crate) use idle_pages::IdlePagesReady;
    #[cfg(feature = "unit-tests")]
    pub(super) use wm_capture_model::handoff::*;
}
mod hdr;
pub(crate) use wm_render::hdr_stream;
pub(crate) mod indicator;
pub(crate) mod jobs;
mod lifecycle;
mod pace;
pub(crate) mod policy;
use wm_capture_model::session;
pub(crate) mod share;
pub(crate) mod source;
pub(crate) use wm_capture_model::stream;
use wm_capture_model::trace;
pub(crate) use wm_scene::underlay;
mod window;

#[cfg(feature = "unit-tests")]
use wm_capture::damage;
use wm_capture::{frame, target};
pub(crate) use wm_capture::{jobs::TOKEN, ring, stream_cursor};

pub(crate) use cursor::CursorSession;
pub(crate) use frame::{Frame, FrameData, FrameObject, fail_frame};
pub(crate) use session::{Formats, Session};
pub(crate) use target::{Refused, XRGB8888};
pub(crate) use trace::{CaptureEvent, StopReason};
pub(crate) use wm_capture::content::Content;

pub(crate) use stream::{Purpose, Stream};
pub(crate) use trace::OUTPUT_NAME;

#[cfg(feature = "unit-tests")]
pub(crate) use exclude::ApplyExclusions;
pub(crate) use source::ResolveSource;
#[cfg(feature = "unit-tests")]
use window::ComposeWindow;
pub(crate) use wm_capture_model::{IDLE_PAGES, MAX_SESSIONS, Source};

pub(crate) use cursor::CursorSessions;
pub(crate) use flush::FlushCaptures;
pub(crate) use handoff::IdlePagesReady;
pub(crate) use hdr::HdrCapture;
pub(crate) use lifecycle::CaptureLifecycle;
pub(crate) use pace::StreamPacing;
pub(crate) use share::ShareStreams;
#[cfg(feature = "unit-tests")]
pub(in crate::capture) use window::HiddenWindowCapture;
pub(crate) use window::{DirectWindowCapture, WindowIntake};

/// The object of an ext frame with the flags its user data holds.
#[cfg(feature = "unit-tests")]
pub(crate) fn ext_frame(
    object: wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1,
) -> FrameObject {
    use wayland_server::Resource;

    let data = object.data::<crate::user_data::Data<FrameData>>();
    let data = data.expect("frame data").0.clone();

    FrameObject::Ext(object, data)
}
