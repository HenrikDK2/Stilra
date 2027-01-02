//! Surface protocols (viewport, colour, dma-buf, sync, presentation and their kin) and the
//! deferred dma-buf commits they produce.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![forbid(unsafe_code)]

#[macro_use]
extern crate wm_dispatch_base;

mod user_data {
    // Public so whole-compositor tests can create these objects without a client request.
    wm_dispatch_base::user_data!(pub);
}
pub use user_data::Data;

pub mod alpha_modifier;
pub mod background_effect;
pub mod color_management;
pub mod color_representation;
pub mod commit_timing;
pub mod content_type;
pub mod dmabuf_fence;
pub mod linux_dmabuf;
pub mod linux_drm_syncobj;
pub mod presentation;
pub mod region;
pub mod shm;
pub mod single_pixel_buffer;
pub mod subcompositor_place;
pub mod tearing_control;
pub mod viewporter;
