//! Screen capture core: sessions, damage per client buffer, copy into client buffers.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`. Protocol entry points live in
//! `handlers/capture/image_capture_source.rs` and `handlers/capture/image_copy_capture.rs`.

mod flush;
mod handoff {
    mod idle_pages;
    pub(crate) use idle_pages::IdlePagesReady;
}
pub(crate) mod indicator;
pub(crate) mod policy;
pub(crate) mod share;
mod window;

#[cfg(feature = "unit-tests")]
use wm_capture::frame;
pub(crate) use wm_capture::jobs::TOKEN;

#[cfg(feature = "unit-tests")]
pub(crate) use frame::{FrameData, FrameObject};

pub(crate) use wm_capture_model::IDLE_PAGES;

pub(crate) use flush::FlushCaptures;
pub(crate) use handoff::IdlePagesReady;
pub(crate) use window::WindowIntake;

/// The object of an ext frame with the flags its user data holds.
#[cfg(feature = "unit-tests")]
pub fn ext_frame(
    object: wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1,
) -> FrameObject {
    use wayland_server::Resource;

    let data = object.data::<wm_capture_proto::Data<FrameData>>();
    let data = data.expect("frame data").0.clone();

    FrameObject::Ext(object, data)
}
