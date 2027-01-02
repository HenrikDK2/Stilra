//! Applying what clients commit: staged state, buffers copied or shared with the GPU, and commits
//! that wait for a fence, a copy, a time or their parent.
//!
//! `apply` runs one commit. Shared memory goes through `shm` (`shm_copy` copies off the event
//! loop, `shm_gpu` lets the GPU read the client's pages, `lazy` keeps the pixels in the texture
//! only), dma-bufs through `dmabuf` and `syncobj`, and `scaled` fits buffers that do not match the
//! physical size.

pub(crate) mod apply;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_intake::cursor_surface;
pub(crate) mod dmabuf;
pub(crate) mod drain;
pub(crate) mod shm_warm;
pub(crate) mod subsurfaces;
pub(crate) mod timing;

#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use wayland_server::protocol::wl_surface::WlSurface;
