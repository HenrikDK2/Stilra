//! `ext_image_capture_source_v1`: output capture sources
//! (`docs/usage/capture.md` `# Screen sharing`).

use crate::Data;
use crate::prelude::*;
use wayland_protocols::ext::image_capture_source::v1::server::{
    ext_image_capture_source_v1::ExtImageCaptureSourceV1,
    ext_output_image_capture_source_manager_v1::{
        self as output_manager, ExtOutputImageCaptureSourceManagerV1,
    },
};
use wm_capture_model::Source;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, ExtOutputImageCaptureSourceManagerV1, _>(1, Data(()));
}

pub(super) fn output_name(state: &State, source: Option<&Source>) -> Option<String> {
    let Some(Source::Output(id)) = source else {
        return None;
    };

    state
        .outputs
        .iter()
        .find(|output| output.id == *id)
        .map(|output| output.name.clone())
}

restricted!(ExtOutputImageCaptureSourceManagerV1);

impl Dispatch<ExtOutputImageCaptureSourceManagerV1, Data<()>> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtOutputImageCaptureSourceManagerV1,
        request: output_manager::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let output_manager::Request::CreateSource { source, output } = request {
            init.init(
                source,
                Data(Source::Output(wm_dispatch_base::output_globals::output_id(
                    &output,
                ))),
            );
        }
    }
}

impl Dispatch<ExtImageCaptureSourceV1, Data<Source>> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtImageCaptureSourceV1,
        _: <ExtImageCaptureSourceV1 as Resource>::Request,
        _: &Data<Source>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
