//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use crate::commit::dmabuf::lease::DmabufLeaseStateOps as _;
#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
#[cfg(feature = "unit-tests")]
use wayland_server::protocol::wl_buffer::WlBuffer;
#[cfg(feature = "unit-tests")]
use wm_buffer::dmabuf::Image;
pub(crate) use wm_commit_pixels::dmabuf::lease::recovery::DmabufLeaseRecoveryStateOps;
#[cfg(feature = "unit-tests")]
mod tests;
#[cfg(feature = "unit-tests")]
use wm_commit_pixels::dmabuf::lease::recovery::DmabufLeaseRecoveryStateLocal as _;
