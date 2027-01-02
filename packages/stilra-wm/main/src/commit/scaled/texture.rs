//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::scaled::texture::ScaledTextureSurfaceOps;
