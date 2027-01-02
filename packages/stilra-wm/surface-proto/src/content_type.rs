//! `wp_content_type_v1`: what a surface shows (photo, video, game). Used in `commit/hints.rs`.
use crate::user_data::Data;
use wayland_protocols::wp::content_type::v1::server::{
    wp_content_type_manager_v1 as manager, wp_content_type_v1 as content,
};
use wayland_server::Resource as _;
use wayland_server::protocol::wl_surface;
use wayland_server::{DisplayHandle, WEnum};
use wm_commit::hints::ContentKind;
use wm_state::State;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpContentTypeManagerV1, _>(1, Data(()));
}

global!(manager::WpContentTypeManagerV1);

surface_extension!(
    manager::WpContentTypeManagerV1,
    GetSurfaceContentType,
    |surface| surface.hints.content_type.claim(),
    manager::Error::AlreadyConstructed,
    "surface already has a content type object",
);

requests!(
    content::WpContentTypeV1,
    Data<wl_surface::WlSurface>,
    |state, _object, req, resource, _init| {
        let Some(surface) = state.surface_mut(resource) else {
            return;
        };

        match req {
            content::Request::SetContentType {
                content_type: WEnum::Value(kind),
            } => surface.hints.content_type.pending = Some(kind.into()),
            content::Request::Destroy => surface.hints.content_type.release(ContentKind::None),
            _ => {}
        }
    }
);
