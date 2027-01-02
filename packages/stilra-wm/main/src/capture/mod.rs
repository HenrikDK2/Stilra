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
#[cfg(feature = "unit-tests")]
pub(crate) use wm_render::hdr_stream;
pub(crate) mod indicator;
pub(crate) mod jobs;
mod lifecycle;
mod pace;
pub(crate) mod policy;
#[cfg(feature = "unit-tests")]
use wm_capture_model::session;
pub(crate) mod share;
pub(crate) mod source;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture_model::stream;
#[cfg(feature = "unit-tests")]
use wm_capture_model::trace;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_scene::underlay;
mod window;

#[cfg(feature = "unit-tests")]
use wm_capture::damage;
#[cfg(feature = "unit-tests")]
use wm_capture::frame;
pub(crate) use wm_capture::jobs::TOKEN;
#[cfg(feature = "unit-tests")]
use wm_capture::target;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture::{ring, stream_cursor};

#[cfg(feature = "unit-tests")]
pub(crate) use cursor::CursorSession;
#[cfg(feature = "unit-tests")]
pub(crate) use frame::{Frame, FrameData, FrameObject};
#[cfg(feature = "unit-tests")]
pub(crate) use session::{Formats, Session};
#[cfg(feature = "unit-tests")]
pub(crate) use trace::StopReason;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture::content::Content;

#[cfg(feature = "unit-tests")]
pub(crate) use stream::{Purpose, Stream};

#[cfg(feature = "unit-tests")]
pub(crate) use exclude::ApplyExclusions;
#[cfg(feature = "unit-tests")]
use window::ComposeWindow;
pub(crate) use wm_capture_model::IDLE_PAGES;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture_model::Source;

pub(crate) use flush::FlushCaptures;
pub(crate) use handoff::IdlePagesReady;
#[cfg(feature = "unit-tests")]
pub(crate) use hdr::HdrCapture;
#[cfg(feature = "unit-tests")]
pub(crate) use lifecycle::CaptureLifecycle;
#[cfg(feature = "unit-tests")]
pub(crate) use share::ShareStreams;
#[cfg(feature = "unit-tests")]
pub(in crate::capture) use window::HiddenWindowCapture;
#[cfg(feature = "unit-tests")]
pub(crate) use window::WindowIntake;

/// The object of an ext frame with the flags its user data holds.
#[cfg(feature = "unit-tests")]
pub(crate) fn ext_frame(
    object: wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1,
) -> FrameObject {
    use wayland_server::Resource;

    let data = object.data::<wm_capture_proto::Data<FrameData>>();
    let data = data.expect("frame data").0.clone();

    FrameObject::Ext(object, data)
}
