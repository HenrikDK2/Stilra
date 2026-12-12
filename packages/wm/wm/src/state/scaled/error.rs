//! Protocol errors from buffer placement.
use crate::scale::surface::Invalid;
use wayland_protocols::wp::viewporter::server::wp_viewport;
use wayland_server::Resource;
use wayland_server::protocol::wl_surface;

pub(super) fn post_placement_error(
    surface: &wl_surface::WlSurface,
    viewport: Option<&wp_viewport::WpViewport>,
    problem: Invalid,
) {
    match (problem, viewport) {
        (Invalid::TooLarge, Some(viewport)) => {
            viewport.post_error(wp_viewport::Error::BadSize, "destination too large")
        }
        (Invalid::TooLarge, None) => {
            surface.post_error(wl_surface::Error::InvalidSize, "surface too large")
        }
        (Invalid::BufferSize, _) => surface.post_error(
            wl_surface::Error::InvalidSize,
            "buffer size is not a multiple of the buffer scale",
        ),
        (Invalid::SourceSize, Some(viewport)) => viewport.post_error(
            wp_viewport::Error::BadSize,
            "source size is not integer and no destination is set",
        ),
        (Invalid::OutOfBuffer, Some(viewport)) => viewport.post_error(
            wp_viewport::Error::OutOfBuffer,
            "source rectangle extends outside the buffer",
        ),
        (_, None) => surface.post_error(0u32, "invalid viewport"),
    }
}
