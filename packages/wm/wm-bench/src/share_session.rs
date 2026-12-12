//! Keep an output capture session open so the stop-sharing key has a real target.
//! Neither request nor copy a frame.

use super::{Result, State, private_connection};
use wayland_client::{delegate_noop, globals::registry_queue_init, protocol::wl_output::WlOutput};
use wayland_protocols::ext::image_capture_source::v1::client::{
    ext_image_capture_source_v1::ExtImageCaptureSourceV1,
    ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
};
use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
    ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
};

delegate_noop!(State: ignore WlOutput);
delegate_noop!(State: ignore ExtImageCaptureSourceV1);
delegate_noop!(State: ignore ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(State: ignore ExtImageCopyCaptureManagerV1);
delegate_noop!(State: ignore ExtImageCopyCaptureSessionV1);

pub(super) fn run() -> Result<()> {
    let conn = private_connection()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let handle = queue.handle();
    let output: WlOutput = globals.bind(&handle, 1..=1, ())?;
    let sources: ExtOutputImageCaptureSourceManagerV1 = globals.bind(&handle, 1..=1, ())?;
    let manager: ExtImageCopyCaptureManagerV1 = globals.bind(&handle, 1..=1, ())?;
    let source = sources.create_source(&output, &handle, ());
    let _session = manager.create_session(&source, Options::empty(), &handle, ());
    queue.roundtrip(&mut State)?;
    std::io::stdin().read_line(&mut String::new())?;
    Ok(())
}
