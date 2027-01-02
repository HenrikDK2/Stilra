//! Screen capture core: sessions, damage per client buffer, copy into client buffers.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`. Protocol entry points live in
//! `handlers/capture/image_capture_source.rs` and `handlers/capture/image_copy_capture.rs`.

#[cfg(feature = "unit-tests")]
use wm_capture::frame;

#[cfg(feature = "unit-tests")]
pub(crate) use frame::{FrameData, FrameObject};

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
