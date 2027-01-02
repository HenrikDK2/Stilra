//! `ext_foreign_toplevel_image_capture_source_manager_v1`: capture sources for the
//! toplevels announced by `ext_foreign_toplevel_list_v1` (`handlers/foreign_toplevel.rs`).
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`.
//! A handle names one mapping of a
//! toplevel; once it closes, sessions on its source stop at creation.

use crate::capture::Source;
use crate::handlers::*;
use crate::user_data::Data;
use wayland_protocols::ext::{
    foreign_toplevel_list::v1::server::ext_foreign_toplevel_handle_v1::ExtForeignToplevelHandleV1,
    image_capture_source::v1::server::ext_foreign_toplevel_image_capture_source_manager_v1::{
        self as toplevel_manager, ExtForeignToplevelImageCaptureSourceManagerV1,
    },
};

/// Surface id and map generation stored on every ext toplevel handle.
type ToplevelKey = (u32, u64);

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, ExtForeignToplevelImageCaptureSourceManagerV1, _>(1, Data(()));
}

restricted!(ExtForeignToplevelImageCaptureSourceManagerV1);

impl Dispatch<ExtForeignToplevelImageCaptureSourceManagerV1, Data<()>> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtForeignToplevelImageCaptureSourceManagerV1,
        request: toplevel_manager::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let toplevel_manager::Request::CreateSource {
            source,
            toplevel_handle,
        } = request
        else {
            return;
        };

        // Surface ids start at 1, so a handle without a key names no toplevel.
        let (surface, generation) = handle_key(&toplevel_handle).unwrap_or_default();

        init.init(
            source,
            wm_capture_proto::Data(Source::Toplevel {
                surface,
                generation,
            }),
        );
    }
}

fn handle_key(handle: &ExtForeignToplevelHandleV1) -> Option<ToplevelKey> {
    handle.data::<Data<(u32, u64)>>().map(|d| d.0)
}
