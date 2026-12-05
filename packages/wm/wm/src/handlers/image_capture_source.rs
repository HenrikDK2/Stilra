//! `ext_image_capture_source_v1`: output capture sources (`docs/phase1.md` `## Screen sharing`).

use super::*;
use crate::capture::Source;
use wayland_protocols::ext::image_capture_source::v1::server::{
    ext_image_capture_source_v1::ExtImageCaptureSourceV1,
    ext_output_image_capture_source_manager_v1::{
        self as output_manager, ExtOutputImageCaptureSourceManagerV1,
    },
};

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, ExtOutputImageCaptureSourceManagerV1, _>(1, ());
}

restricted!(ExtOutputImageCaptureSourceManagerV1);

impl Dispatch<ExtOutputImageCaptureSourceManagerV1, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtOutputImageCaptureSourceManagerV1,
        request: output_manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        // Every wl_output names the single output.
        if let output_manager::Request::CreateSource { source, output: _ } = request {
            init.init(source, Source::Output);
        }
    }
}

impl Dispatch<ExtImageCaptureSourceV1, Source> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtImageCaptureSourceV1,
        _: <ExtImageCaptureSourceV1 as Resource>::Request,
        _: &Source,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
