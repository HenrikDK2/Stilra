//! `wp_content_type_v1` hint of the default flow-client window: the third
//! argument `photo`, `video` or `game` sets that content type on the surface.
use super::*;
use wayland_client::{globals::GlobalList, protocol::wl_surface};
use wayland_protocols::wp::content_type::v1::client::{
    wp_content_type_manager_v1 as manager, wp_content_type_v1 as content,
};

delegate_noop!(Client: ignore manager::WpContentTypeManagerV1);
delegate_noop!(Client: ignore content::WpContentTypeV1);

/// True for the argument values this module handles.
pub(super) fn is_kind(name: &str) -> bool {
    matches!(name, "photo" | "video" | "game")
}

pub(super) fn set_kind(
    globals: &GlobalList,
    surface: &wl_surface::WlSurface,
    queue: &QueueHandle<Client>,
    name: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let manager = globals.bind::<manager::WpContentTypeManagerV1, _, _>(queue, 1..=1, ())?;
    let object = manager.get_surface_content_type(surface, queue, ());
    manager.destroy();

    object.set_content_type(match name {
        "photo" => content::Type::Photo,
        "video" => content::Type::Video,
        _ => content::Type::Game,
    });

    Ok(())
}
