//! What the compositor draws, short of the GPU renderer: frame entry and presentation, each
//! monitor's view and visibility, frame callbacks, window animations and the overview.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
pub mod animation;
pub mod color_announce;
pub mod damage;
pub mod direct_source;
pub mod entry;
pub mod frame_callbacks;
pub mod gpu_view;
pub mod hdr_shown;
pub mod overview;
pub mod presentation;
pub mod sprite;
pub mod stress_dump;
pub mod views;
pub mod visibility;

use wm_core_api::layout::Rect;
use wm_state::Surface;

/// The part of `surface`'s buffer inside its content area.
#[inline]
pub fn image_rect(surface: &Surface) -> Rect {
    surface.buffer_rect().clip(surface.content())
}

/// The surface draws its own rounded outline (not a tiled one).
#[inline]
pub fn uses_rounded_outline(surface: &Surface) -> bool {
    surface.decoration.border
        && !surface.decoration.tiled_outline
        && surface.decoration.corners.rounded()
}
pub mod capture_hdr;
pub mod commit_damage;
pub mod gpu_capture;
pub mod hdr_stream;
pub mod subsurface_cache;
