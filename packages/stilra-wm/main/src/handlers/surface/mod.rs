//! The `wl_surface` and subsurface requests, which drive commits. The other surface protocols
//! live in `wm-surface-proto`.

pub(super) mod compositor;
pub(crate) mod subcompositor;

pub(crate) use wm_surface_proto::{
    alpha_modifier, color_management, color_representation, commit_timing, content_type,
    linux_dmabuf, linux_drm_syncobj, presentation, single_pixel_buffer, tearing_control,
    viewporter,
};
pub(super) use wm_surface_proto::{background_effect, shm};

#[cfg(feature = "unit-tests")]
mod color_creator_tests;
#[cfg(feature = "unit-tests")]
mod color_management_tests;
#[cfg(feature = "unit-tests")]
mod dmabuf_parameters_tests;
#[cfg(feature = "unit-tests")]
mod presentation_tests;
