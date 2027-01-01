pub(crate) mod animation;
pub(crate) mod color_announce;
pub(crate) mod effects;
pub(crate) mod gpu;
pub(crate) mod hdr_surface;
pub(crate) mod panel_color;
pub(crate) mod popup_place;
pub(crate) mod visibility;
use crate::state::State;
use crate::state::Surface;
use wm_core::layout::Rect;
pub(crate) mod animated;
pub(crate) mod brightness_white;
pub(crate) mod color_control;
pub(crate) mod damage;
pub(crate) mod direct;
pub(crate) mod direct_source;
pub(crate) mod entry;
pub(crate) mod frame_callbacks;
use wm_view_model::hdr_icc;
use wm_view_model::hdr_white;
pub(crate) mod night_light;
pub(crate) mod output_color;
pub(crate) mod output_icc;
mod output_kernel;
use wm_view_model::parallel;
pub(crate) mod plane_lease;
pub(crate) mod planes;
pub(crate) mod presentation;
mod renderer;
pub(crate) mod sdr_hardware;
pub(crate) mod sdr_output;
pub(crate) mod sprite;
pub(crate) mod views;
pub(crate) mod white_ease;
pub use damage::Damage;
pub use renderer::Renderer;
pub(crate) mod fill;
pub(crate) use wm_core::layout::strips;

pub(crate) mod corner_key;
pub(crate) mod outline;
pub(crate) mod overview;
pub(crate) mod pad;
pub(crate) mod tile_preview;

/// The part of `surface`'s buffer inside its content area.
pub(super) fn image_rect(surface: &Surface) -> Rect {
    surface.buffer_rect().clip(surface.content())
}

/// The surface draws its own rounded outline (not a tiled one).
pub(super) fn uses_rounded_outline(surface: &Surface) -> bool {
    surface.decoration.border
        && !surface.decoration.tiled_outline
        && surface.decoration.corners.rounded()
}
