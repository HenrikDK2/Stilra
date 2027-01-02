pub(crate) mod animation;
#[cfg(feature = "unit-tests")]
use wm_view_model::hdr_white;
pub(crate) mod color_announce;
pub(crate) mod effects;
pub(crate) mod gpu;
pub(crate) mod hdr_surface;
pub(crate) mod panel_color;
pub(crate) mod visibility;

#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;
pub(super) use wm_render::image_rect;
#[cfg(feature = "unit-tests")]
pub(super) use wm_render::uses_rounded_outline;
pub(crate) mod animated;
pub(crate) mod brightness_white;
pub(crate) mod color_control;
pub(crate) mod damage;
pub(crate) mod direct;
pub(crate) mod direct_source;
pub(crate) mod entry;
pub(crate) mod frame_callbacks;
pub(crate) mod night_light;
pub(crate) mod output_color;
pub(crate) mod output_icc;
mod output_kernel;
pub(crate) mod planes;
pub(crate) mod presentation;
pub(crate) mod sdr_hardware;
pub(crate) mod sdr_output;
pub(crate) mod sprite;
pub(crate) mod views;
pub(crate) mod white_ease;
pub use damage::Damage;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_scene::fill;

pub(crate) mod corner_key;
pub(crate) mod outline;
pub(crate) mod overview;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_anim::tile_preview;
pub(crate) use wm_commit::pad;
