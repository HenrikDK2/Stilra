//! Explicit sync lives in `wm_window::syncobj`; the release points' tests need the whole
//! compositor.

pub(crate) mod acquire;
pub(crate) mod release;

#[cfg(feature = "unit-tests")]
use wayland_protocols::wp::linux_drm_syncobj::v1::server::{
    wp_linux_drm_syncobj_surface_v1 as surface, wp_linux_drm_syncobj_timeline_v1 as timeline,
};
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_model::syncobj::SurfaceSync;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_window::syncobj::SyncobjSurfaceOps;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_window::syncobj::{Acquire, Point};
