//! Lives in `wm_gpu_frame`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
use crate::state::State as WmState;
#[cfg(feature = "unit-tests")]
use std::collections::HashMap;
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
#[cfg(feature = "unit-tests")]
use wayland_server::protocol::wl_buffer::WlBuffer;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_frame::dmabuf::retention::*;
#[cfg(feature = "unit-tests")]
use wm_gpu_model::dmabuf::Imports;

#[cfg(feature = "unit-tests")]
mod tests;
